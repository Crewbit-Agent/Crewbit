//! HTTP handlers for the owner authentication endpoints (`API.md` §auth).
//!
//! Routes are registered only when a store is wired into the router. Every
//! handler returns typed problem responses; success bodies never contain
//! tokens other than the freshly issued CSRF value.

use axum::Json;
use axum::extract::{ConnectInfo, Extension, State};
use axum::http::HeaderMap;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Response};
use crewbit_core::ErrorCode;
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;

use crate::auth::service::{AuthProblem, AuthState, CSRF_HEADER, LoginOutcome, SESSION_COOKIE};
use crate::auth::session::SessionContext;

/// Shared handler state pairing the auth service with request correlation.
#[derive(Clone)]
pub struct AuthRouteState {
    pub(crate) auth: Arc<AuthState>,
}

impl AuthRouteState {
    /// Construct from the shared auth service state.
    #[must_use]
    pub const fn new(auth: Arc<AuthState>) -> Self {
        Self { auth }
    }
}

/// Request body for `POST /api/v1/auth/login` and setup.
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    /// Owner passphrase; never logged.
    password: String,
}

/// Session status payload for `GET /api/v1/auth/status`.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct AuthStatusResponse {
    /// Whether the owner auth singleton is initialized.
    pub initialized: bool,
    /// Whether the caller presented a valid session.
    pub authenticated: bool,
}

/// CSRF token payload for `GET /api/v1/auth/csrf`.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CsrfResponse {
    /// Raw synchronizer token to send back in `X-CSRF-Token`.
    pub csrf_token: String,
}

/// Request body for `POST /api/v1/auth/change-password`.
#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    /// Current passphrase.
    current_password: String,
    /// New passphrase (policy-checked server-side).
    new_password: String,
}

/// Empty success payload used by logout and change-password.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct OkResponse {
    /// Fixed `ok` marker.
    pub status: String,
}

/// Extract the raw session cookie value from request headers.
#[must_use]
pub fn session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let pair = pair.trim();
        let (name, value) = pair.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case(SESSION_COOKIE)
            .then(|| value.trim().to_owned())
    })
}

/// Extract the CSRF synchronizer header value.
#[must_use]
pub fn csrf_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Build a `Set-Cookie` header value for a fresh session.
#[must_use]
pub fn session_cookie_set(session: &SessionContext) -> String {
    format!(
        "{SESSION_COOKIE}={}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
        session.raw_token(),
        session.idle_seconds()
    )
}

/// Build an expiring `Set-Cookie` header value.
#[must_use]
pub fn session_cookie_clear() -> String {
    format!("{SESSION_COOKIE}=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0")
}

pub(crate) fn problem_response(problem: AuthProblem) -> Response {
    let status = problem.status();
    let mut response = (status, Json(problem.into_problem())).into_response();
    response.headers_mut().insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::header::HeaderValue::from_static("application/problem+json"),
    );
    response
}

pub(crate) async fn auth_status(
    State(state): State<AuthRouteState>,
    Extension(request_id): Extension<crate::app::RequestId>,
    headers: HeaderMap,
) -> Response {
    let status = auth_status_inner(&state, &request_id.0, &headers).await;
    Json(status).into_response()
}

async fn auth_status_inner(
    state: &AuthRouteState,
    request_id: &str,
    headers: &HeaderMap,
) -> AuthStatusResponse {
    let initialized = state.auth.is_initialized().await;
    let authenticated = match session_cookie(headers) {
        Some(token) => state.auth.authenticate(&token, request_id).await.is_ok(),
        None => false,
    };
    AuthStatusResponse {
        initialized,
        authenticated,
    }
}

pub(crate) async fn login(
    State(state): State<AuthRouteState>,
    Extension(request_id): Extension<crate::app::RequestId>,
    Json(payload): Json<LoginRequest>,
) -> Response {
    if payload.password.is_empty() {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &request_id.0));
    }
    match state.auth.login(&payload.password, &request_id.0).await {
        Ok(LoginOutcome::Authenticated(session)) => {
            let mut response = Json(CsrfResponse {
                csrf_token: session.csrf_token().to_owned(),
            })
            .into_response();
            if let Ok(value) = axum::http::HeaderValue::from_str(&session_cookie_set(&session)) {
                response.headers_mut().insert(SET_COOKIE, value);
            }
            response
        }
        Ok(LoginOutcome::InvalidCredentials) => {
            // Uniform failure: never reveal whether the password was close.
            problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0))
        }
        Ok(LoginOutcome::RateLimited(remaining_ms)) => problem_response(
            AuthProblem::new(ErrorCode::TooManyRequests, &request_id.0)
                .with_retry_after(remaining_ms),
        ),
        Err(problem) => problem_response(problem),
    }
}

pub(crate) async fn logout(
    State(state): State<AuthRouteState>,
    Extension(request_id): Extension<crate::app::RequestId>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = session_cookie(&headers) else {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    };
    // CSRF is required even for logout to prevent forced sign-out.
    let Some(csrf) = csrf_header(&headers) else {
        return problem_response(AuthProblem::new(ErrorCode::CsrfFailure, &request_id.0));
    };
    let Ok(session) = state.auth.authenticate(&token, &request_id.0).await else {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    };
    if !AuthState::validate_csrf(&session, &csrf) {
        return problem_response(AuthProblem::new(ErrorCode::CsrfFailure, &request_id.0));
    }
    match state.auth.logout(&token, &request_id.0).await {
        Ok(()) => {
            let mut response = Json(OkResponse {
                status: "ok".to_owned(),
            })
            .into_response();
            if let Ok(value) = axum::http::HeaderValue::from_str(&session_cookie_clear()) {
                response.headers_mut().insert(SET_COOKIE, value);
            }
            response
        }
        Err(problem) => problem_response(problem),
    }
}

pub(crate) async fn change_password(
    State(state): State<AuthRouteState>,
    Extension(request_id): Extension<crate::app::RequestId>,
    headers: HeaderMap,
    Json(payload): Json<ChangePasswordRequest>,
) -> Response {
    let Some(token) = session_cookie(&headers) else {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    };
    let Some(csrf) = csrf_header(&headers) else {
        return problem_response(AuthProblem::new(ErrorCode::CsrfFailure, &request_id.0));
    };
    let Ok(session) = state.auth.authenticate(&token, &request_id.0).await else {
        return problem_response(AuthProblem::new(ErrorCode::Unauthenticated, &request_id.0));
    };
    if !AuthState::validate_csrf(&session, &csrf) {
        return problem_response(AuthProblem::new(ErrorCode::CsrfFailure, &request_id.0));
    }
    if payload.new_password.is_empty() || payload.current_password.is_empty() {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &request_id.0));
    }
    match state
        .auth
        .change_password(
            &payload.current_password,
            &payload.new_password,
            &request_id.0,
        )
        .await
    {
        Ok(()) => {
            let mut response = Json(OkResponse {
                status: "ok".to_owned(),
            })
            .into_response();
            // Every session is revoked; clear the client cookie too.
            if let Ok(value) = axum::http::HeaderValue::from_str(&session_cookie_clear()) {
                response.headers_mut().insert(SET_COOKIE, value);
            }
            response
        }
        Err(problem) => problem_response(problem),
    }
}

pub(crate) async fn setup(
    State(state): State<AuthRouteState>,
    Extension(request_id): Extension<crate::app::RequestId>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<LoginRequest>,
) -> Response {
    // Loopback-only bootstrap: reject any remote caller outright.
    if !addr.ip().is_loopback() {
        return problem_response(AuthProblem::new(ErrorCode::Forbidden, &request_id.0));
    }
    if !state.auth.bootstrap_enabled() {
        return problem_response(AuthProblem::new(ErrorCode::Forbidden, &request_id.0));
    }
    if payload.password.is_empty() {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &request_id.0));
    }
    match state.auth.setup(&payload.password, &request_id.0).await {
        Ok(()) => {
            // After setup the caller is immediately signed in; this reduces the
            // window in which the loopback-only bootstrap endpoint stays open.
            match state.auth.login(&payload.password, &request_id.0).await {
                Ok(LoginOutcome::Authenticated(session)) => {
                    let mut response = Json(CsrfResponse {
                        csrf_token: session.csrf_token().to_owned(),
                    })
                    .into_response();
                    if let Ok(value) =
                        axum::http::HeaderValue::from_str(&session_cookie_set(&session))
                    {
                        response.headers_mut().insert(SET_COOKIE, value);
                    }
                    response
                }
                _ => Json(OkResponse {
                    status: "ok".to_owned(),
                })
                .into_response(),
            }
        }
        Err(problem) => problem_response(problem),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::COOKIE;

    #[test]
    fn session_cookie_extraction_is_exact() {
        let mut headers = HeaderMap::new();
        headers.insert(
            COOKIE,
            axum::http::HeaderValue::from_static("__Host-crewbit_session=abc123; other=1"),
        );
        assert_eq!(session_cookie(&headers).as_deref(), Some("abc123"));

        headers.insert(COOKIE, axum::http::HeaderValue::from_static("other=1"));
        assert_eq!(session_cookie(&headers), None);
    }

    #[test]
    fn cookie_attributes_are_secure() {
        let session = SessionContext::new(
            &crewbit_store::SessionToken::generate().expect("token"),
            &crewbit_store::SessionToken::generate().expect("csrf"),
            900,
        );
        let value = session_cookie_set(&session);
        assert!(value.starts_with("__Host-crewbit_session="));
        assert!(value.contains("Secure"));
        assert!(value.contains("HttpOnly"));
        assert!(value.contains("SameSite=Strict"));
        assert!(value.contains("Path=/"));
        assert!(value.contains("Max-Age=900"));
        assert_eq!(
            session_cookie_clear(),
            "__Host-crewbit_session=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"
        );
    }
}
