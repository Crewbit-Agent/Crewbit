//! Owner-authenticated, policy-gated GitHub development workflow metadata.
use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_store::{ScmRepository, StoreError};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone)]
pub struct ScmRouteState {
    pub auth: Arc<AuthState>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectInput {
    pub repository_owner: String,
    pub repository_name: String,
    pub actor_login: String,
    #[serde(default = "default_branch")]
    pub default_branch: String,
    #[serde(default)]
    pub policy_verified: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttributionInput {
    pub enabled: bool,
    pub consent_revision: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullRequestInput {
    pub task_id: Option<String>,
    pub issue_key: String,
    pub branch_name: String,
    pub base_branch: String,
    pub head_sha: String,
}
fn default_branch() -> String {
    "main".into()
}
fn map_error(e: &StoreError, id: &str) -> Response {
    let code = match e {
        StoreError::NotFound(_) => ErrorCode::NotFound,
        StoreError::Conflict(_) => ErrorCode::Conflict,
        StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        _ => ErrorCode::InternalError,
    };
    problem_response(AuthProblem::new(code, id))
}
async fn guard(
    state: &ScmRouteState,
    headers: &HeaderMap,
    id: &str,
    mutate: bool,
) -> Result<(), Response> {
    let Some(token) = session_cookie(headers) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    let Ok(session) = state.auth.authenticate(&token, id).await else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    if mutate {
        let Some(csrf) = csrf_header(headers) else {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        };
        if !AuthState::validate_csrf(&session, &csrf) {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        }
    }
    Ok(())
}
pub fn routes(state: ScmRouteState) -> Router {
    Router::new()
        .route(
            "/api/v1/projects/{project_id}/scm",
            axum::routing::get(summary),
        )
        .route(
            "/api/v1/projects/{project_id}/scm/connect",
            axum::routing::post(connect),
        )
        .route(
            "/api/v1/projects/{project_id}/scm/attribution",
            axum::routing::get(attribution).patch(set_attribution),
        )
        .route(
            "/api/v1/projects/{project_id}/scm/pull-requests",
            axum::routing::get(recent_requests).post(request_pr),
        )
        .route(
            "/api/v1/projects/{project_id}/ci/runs",
            axum::routing::get(ci_runs),
        )
        .route(
            "/api/v1/projects/{project_id}/releases",
            axum::routing::get(releases),
        )
        .with_state(state)
}
async fn summary(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, false).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ScmRepository.connection(&mut conn, &project_id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
async fn connect(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(input): Json<ConnectInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, true).await {
        return r;
    }
    if input.default_branch != "main" || !input.policy_verified {
        return problem_response(AuthProblem::new(ErrorCode::Forbidden, &request_id.0));
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    let id = format!("scm_{}", uuid::Uuid::new_v4().simple());
    match ScmRepository
        .upsert_connection(
            &mut conn,
            &id,
            &project_id,
            input.repository_owner.trim(),
            input.repository_name.trim(),
            input.actor_login.trim(),
            &input.default_branch,
            input.policy_verified,
            now_ms(),
        )
        .await
    {
        Ok(v) => (StatusCode::OK, Json(v)).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
async fn attribution(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, false).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ScmRepository
        .attribution(&mut conn, &project_id, now_ms())
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
async fn set_attribution(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(input): Json<AttributionInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, true).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ScmRepository
        .set_attribution(
            &mut conn,
            &project_id,
            input.enabled,
            input.consent_revision.trim(),
            now_ms(),
        )
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
async fn request_pr(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(input): Json<PullRequestInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, true).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    let id = format!("pr_{}", uuid::Uuid::new_v4().simple());
    match ScmRepository
        .request_pr(
            &mut conn,
            &id,
            &project_id,
            input.task_id.as_deref(),
            input.issue_key.trim(),
            input.branch_name.trim(),
            input.base_branch.trim(),
            input.head_sha.trim(),
            now_ms(),
        )
        .await
    {
        Ok(v) => (StatusCode::ACCEPTED, Json(v)).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}

async fn recent_requests(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, false).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ScmRepository.recent_requests(&mut conn, &project_id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
async fn ci_runs(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    delivery(state, request_id, headers, project_id, "ci").await
}
async fn releases(
    State(state): State<ScmRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    delivery(state, request_id, headers, project_id, "release").await
}
async fn delivery(
    state: ScmRouteState,
    request_id: RequestId,
    headers: HeaderMap,
    project_id: String,
    kind: &str,
) -> Response {
    if let Err(r) = guard(&state, &headers, &request_id.0, false).await {
        return r;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ScmRepository.delivery(&mut conn, &project_id, kind).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &request_id.0),
    }
}
