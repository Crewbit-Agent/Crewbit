use axum::extract::{Extension, Request};
use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use crewbit_core::{Config, ErrorCode, Problem};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::sync::Arc;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::agent_routes::{AgentRouteState, routes as agent_routes};
use crate::auth::routes::{AuthRouteState, auth_status, change_password, login, logout, setup};
use crate::auth::service::{AuthState, SharedAuthState};
use crate::documents::{DocumentRouteState, routes as document_routes};
use crate::integrations::{
    IntegrationOptions, IntegrationRouteState, routes as integration_routes,
};
use crate::projects::{ProjectRouteState, routes as project_routes};
use crate::prototype::{PrototypeRouteState, routes as prototype_routes};
use crate::provisioning::{ProvisioningRouteState, routes as provisioning_routes};
use crate::roadmap::{RoadmapState, routes as roadmap_routes};
use crate::scm::{ScmRouteState, routes as scm_routes};

/// Minimal public liveness response. It must not expose build or host details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthResponse {
    /// Fixed `ok` status for a live process.
    pub status: String,
}

impl HealthResponse {
    /// Construct the fixed liveness payload.
    #[must_use]
    pub fn ok() -> Self {
        Self {
            status: "ok".to_owned(),
        }
    }
}

/// Correlation identifier attached to every request and response.
#[derive(Debug, Clone)]
pub struct RequestId(pub(crate) String);

/// Build the full application router including owner authentication routes.
///
/// Auth routes are static paths under `/api/v1/auth/*`, which take precedence
/// over the `/api/{*path}` problem fallback registered by [`build_router`].
///
/// # Errors
///
/// Propagates store-open failures so startup fails closed.
pub async fn build_app(config: &Config) -> Result<Router, crewbit_store::StoreError> {
    let store = crewbit_store::Store::open(&config.database_path).await?;
    Ok(build_app_with_pool(config, store.pool))
}

/// Like [`build_app`], also returning the shared scheduler (#207) so the binary can start and stop it. Tests that use
/// [`build_app`] never start a scheduler, so nothing dispatches in the background there.
///
/// # Errors
///
/// Propagates store-open failures so startup fails closed.
pub async fn build_app_runtime(
    config: &Config,
) -> Result<(Router, Arc<crate::scheduler::Scheduler>), crewbit_store::StoreError> {
    let store = crewbit_store::Store::open(&config.database_path).await?;
    // Restart recovery (no Engine, no polling): every still-pending recruitment request is visible to the owner again
    // even if its notification was lost or pruned. Failure never blocks startup; the request rows stay authoritative.
    if let Err(error) =
        crewbit_store::repo::recruitment::RecruitmentRepository::reconcile(&store.pool).await
    {
        tracing::warn!(error = ?error, "recruitment notification recovery failed; will retry on next start");
    }
    // A discovery turn cannot survive the process that ran it: it is interrupted, never re-run.
    if let Err(error) =
        crewbit_store::repo::discovery::DiscoveryRepository::interrupt_open(&store.pool).await
    {
        tracing::warn!(error = ?error, "discovery turn recovery failed; will retry on next start");
    }
    // An interrupted repository step has an unknown external outcome: it is reconciled by the owner, never replayed.
    if let Err(error) =
        crewbit_store::repo::provisioning::ProvisioningRepository::interrupt_open(&store.pool).await
    {
        tracing::warn!(error = ?error, "provisioning recovery failed; will retry on next start");
    }
    Ok(build_parts(
        config,
        store.pool,
        IntegrationOptions::new(config.master_key_file.clone()),
    ))
}

/// Build the application router over an existing SQLite pool (tests, CLI).
pub fn build_app_with_pool(config: &Config, pool: SqlitePool) -> Router {
    build_app_with_integration_options(
        config,
        pool,
        IntegrationOptions::new(config.master_key_file.clone()),
    )
}

/// Like [`build_app_with_pool`] with an explicit runtime CLI search path (tests).
pub fn build_app_with_runtime_path(
    config: &Config,
    pool: SqlitePool,
    search_path: Option<std::ffi::OsString>,
) -> Router {
    let mut options = IntegrationOptions::new(config.master_key_file.clone());
    options.search_path = search_path;
    build_app_with_integration_options(config, pool, options)
}

/// Full control over integration runtime options (search path, key file, backoff) for tests.
pub fn build_app_with_integration_options(
    config: &Config,
    pool: SqlitePool,
    integration_options: IntegrationOptions,
) -> Router {
    build_parts(config, pool, integration_options).0
}

fn build_parts(
    config: &Config,
    pool: SqlitePool,
    integration_options: IntegrationOptions,
) -> (Router, Arc<crate::scheduler::Scheduler>) {
    let auth: SharedAuthState = Arc::new(AuthState::new(
        pool,
        i64::try_from(config.session_idle_seconds).unwrap_or(900),
        i64::try_from(config.session_absolute_seconds).unwrap_or(43_200),
        config.bootstrap_enabled,
    ));
    let auth_routes = Router::new()
        .route("/api/v1/auth/status", get(auth_status))
        .route("/api/v1/auth/login", axum::routing::post(login))
        .route("/api/v1/auth/logout", axum::routing::post(logout))
        .route(
            "/api/v1/auth/change-password",
            axum::routing::post(change_password),
        )
        .route("/api/v1/auth/setup", axum::routing::post(setup))
        .with_state(AuthRouteState::new(auth.clone()));
    let project_routes = project_routes(ProjectRouteState {
        auth: auth.clone(),
        data_dir: config.data_dir.clone(),
    });
    let agent_routes = agent_routes(AgentRouteState { auth: auth.clone() });
    let integration_state = IntegrationRouteState::new(auth.clone(), integration_options);
    let gateway_host = if config.bind.ip().is_unspecified() {
        "127.0.0.1".to_owned()
    } else {
        config.bind.ip().to_string()
    };
    let hub = crate::crew_exec::Hub::new(
        auth.pool().clone(),
        integration_state.net.clone(),
        integration_state.options.key_file.clone(),
        format!("http://{gateway_host}:{}/gateway/v1", config.bind.port()),
    );
    hub.set_data_dir(config.data_dir.clone());
    // Production Engine runners (OpenCode, Codex). Leftovers of a previous server process are removed first.
    let _ = crate::crew_exec::runner::sweep_stale(&config.data_dir);
    for kind in [
        crate::crew_exec::runner::Kind::OpenCode,
        crate::crew_exec::runner::Kind::Codex,
    ] {
        hub.register_runner(
            kind.engine_kind(),
            std::sync::Arc::new(crate::crew_exec::runner::ProcessRunner::new(
                kind,
                auth.pool().clone(),
                config.data_dir.clone(),
                integration_state.options.search_path.clone(),
            )),
        );
    }
    let gateway_routes = crate::crew_exec::gateway::routes(hub.clone());
    let scheduler = crate::scheduler::Scheduler::new(hub.clone());
    let document_routes = document_routes(DocumentRouteState::new(
        auth.clone(),
        hub,
        scheduler.clone(),
    ));
    let roadmap_routes = roadmap_routes(RoadmapState { auth: auth.clone() });
    let scm_routes = scm_routes(ScmRouteState { auth: auth.clone() });
    let provisioning_routes = provisioning_routes(ProvisioningRouteState {
        data_dir: config.data_dir.clone(),
        integrations: integration_state.clone(),
    });
    let integration_routes = integration_routes(integration_state);
    let prototype_routes = prototype_routes(PrototypeRouteState { auth });

    // Auth routes are merged before the middleware layers wrap the whole
    // router, so `attach_request_id` runs for them too. Static routes win
    // over the `{*path}` catch-all for the same path prefixes. The setup
    // loopback guard reads the real peer address via `ConnectInfo`, supplied
    // by `into_make_service_with_connect_info` in `main` (tests inject
    // `MockConnectInfo` instead).
    let router = base_router(
        config,
        Some(
            auth_routes
                .merge(project_routes)
                .merge(provisioning_routes)
                .merge(agent_routes)
                .merge(document_routes)
                .merge(gateway_routes)
                .merge(roadmap_routes)
                .merge(scm_routes)
                .merge(integration_routes)
                .merge(prototype_routes),
        ),
    );
    (router, scheduler)
}

/// Build the HTTP router for T01.
///
/// Unknown `/api` paths return a typed problem JSON response; non-API paths
/// are served from the built SPA directory with `index.html` fallback for
/// client-side routes. When `auth_routes` is provided, the owner auth
/// endpoints are registered and the common middleware wraps the whole router.
fn base_router(config: &Config, auth_routes: Option<Router>) -> Router {
    let web_dir = config.web_dir.clone();
    let index_file = web_dir.join("index.html");
    let static_service = ServeDir::new(web_dir).fallback(ServeFile::new(index_file));
    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/api", axum::routing::any(api_not_found))
        .route("/api/", axum::routing::any(api_not_found))
        .route("/api/{*path}", axum::routing::any(api_not_found))
        .route("/readyz", axum::routing::any(api_not_found));
    let router = match auth_routes {
        Some(extra) => router.merge(extra),
        None => router,
    };
    router
        .fallback_service(static_service)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(attach_request_id))
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request| {
                // Never record the URI/query, authorization headers or cookies.
                tracing::info_span!("http_request", method = %request.method())
            }),
        )
}

/// Build the HTTP router for T01.
///
/// Unknown `/api` paths return a typed problem JSON response; non-API paths
/// are served from the built SPA directory with `index.html` fallback for
/// client-side routes.
pub fn build_router(config: &Config) -> Router {
    base_router(config, None)
}

async fn healthz() -> Json<HealthResponse> {
    Json(HealthResponse::ok())
}

async fn api_not_found(Extension(request_id): Extension<RequestId>) -> ApiError {
    ApiError::from_code(ErrorCode::NotFound, &request_id.0)
}

async fn method_not_allowed(Extension(request_id): Extension<RequestId>) -> ApiError {
    ApiError::from_code(ErrorCode::MethodNotAllowed, &request_id.0)
}

struct ApiError {
    status: StatusCode,
    problem: Problem,
}

impl ApiError {
    fn from_code(code: ErrorCode, request_id: &str) -> Self {
        Self {
            status: code.status(),
            problem: Problem::from_code(code, request_id),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (self.status, Json(self.problem)).into_response();
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        response
    }
}

async fn attach_request_id(mut request: Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get(HeaderName::from_static("x-request-id"))
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_request_id(value))
        .map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
    request
        .extensions_mut()
        .insert(RequestId(request_id.clone()));
    let mut response = next.run(request).await;
    for (name, value) in [
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
        ),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cache-control", "no-store"),
    ] {
        response.headers_mut().insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-request-id"), value);
    }
    response
}

fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use serde_json::Value;
    use tempfile::tempdir;
    use tower::ServiceExt;

    use super::*;

    fn test_app() -> (Router, tempfile::TempDir) {
        let dir = tempdir().expect("temp dir");
        std::fs::write(
            dir.path().join("index.html"),
            "<!doctype html><html><body><div id=\"app\"></div></body></html>",
        )
        .expect("write index");
        let mut config = Config::from_lookup(|_| None).expect("default config");
        config.web_dir = dir.path().to_path_buf();
        (build_router(&config), dir)
    }

    async fn send(app: &Router, method: &str, uri: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("request");
        app.clone().oneshot(request).await.expect("response")
    }

    async fn body_json(response: Response) -> Value {
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        serde_json::from_slice(&bytes).expect("valid json")
    }

    async fn body_text(response: Response) -> String {
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn healthz_returns_minimal_json_with_request_id() {
        let (app, _dir) = test_app();
        let response = send(&app, "GET", "/healthz").await;
        assert_eq!(response.status(), StatusCode::OK);
        let request_id = response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .expect("request id header")
            .to_owned();
        uuid::Uuid::parse_str(&request_id).expect("generated UUID correlation ID");
        let body = body_json(response).await;
        assert_eq!(body, serde_json::json!({"status": "ok"}));
    }

    #[tokio::test]
    async fn incoming_request_id_is_preserved() {
        let (app, _dir) = test_app();
        let request = Request::builder()
            .method("GET")
            .uri("/healthz")
            .header("x-request-id", "req-test-123")
            .body(Body::empty())
            .expect("request");
        let response = app.oneshot(request).await.expect("response");
        assert_eq!(
            response
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("req-test-123")
        );
    }

    #[tokio::test]
    async fn invalid_request_ids_are_replaced_and_security_headers_are_present() {
        let (app, _dir) = test_app();
        for invalid in ["", "contains spaces", "bad/slash", &"x".repeat(65)] {
            let request = Request::builder()
                .uri("/api/v1/missing")
                .header("x-request-id", invalid)
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            let id = response.headers()["x-request-id"]
                .to_str()
                .unwrap()
                .to_owned();
            uuid::Uuid::parse_str(&id).expect("invalid caller ID replaced by UUID");
            assert_eq!(response.headers()["x-content-type-options"], "nosniff");
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert!(
                response.headers()["content-security-policy"]
                    .to_str()
                    .unwrap()
                    .contains("script-src 'self'")
            );
            assert_eq!(body_json(response).await["request_id"], id);
        }
    }

    #[tokio::test]
    async fn method_not_allowed_returns_problem_json() {
        let (app, _dir) = test_app();
        let response = send(&app, "POST", "/healthz").await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        let request_id = response
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .expect("request id")
            .to_owned();
        let body = body_json(response).await;
        assert_eq!(body["code"], "METHOD_NOT_ALLOWED");
        assert_eq!(body["request_id"], request_id);
        assert_eq!(body["retryable"], false);
        assert!(body.get("field_errors").is_none());
    }

    #[tokio::test]
    async fn unknown_api_path_returns_not_found_problem() {
        let (app, _dir) = test_app();
        let response = send(&app, "GET", "/api/v1/not-a-route").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        let body = body_json(response).await;
        assert_eq!(body["code"], "NOT_FOUND");
        assert_eq!(body["retryable"], false);
        assert!(
            body["request_id"]
                .as_str()
                .is_some_and(|value| !value.is_empty())
        );
    }

    #[tokio::test]
    async fn serves_built_spa_and_client_routes() {
        let (app, _dir) = test_app();
        let root = send(&app, "GET", "/").await;
        assert_eq!(root.status(), StatusCode::OK);
        assert!(body_text(root).await.contains("id=\"app\""));

        let client_route = send(&app, "GET", "/projects/p_123/overview").await;
        assert_eq!(client_route.status(), StatusCode::OK);
        assert!(body_text(client_route).await.contains("id=\"app\""));
    }
}
