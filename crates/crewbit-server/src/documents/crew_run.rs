//! Owner-authorised Crew execution entry point and records (#186). Starting, cancelling and reading executions are
//! owner actions (session + CSRF); a Crew Member cannot start itself or another Crew Member here.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, StatusCode, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::AuthProblem;
use crate::crew_exec::{DEFAULT_LIMITS, StartRequest};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::repo::crew_exec::{CrewExecRepository, Limits};
use serde::Deserialize;

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list))
        .route("/{id}", axum::routing::get(detail))
        .route("/{id}/events", axum::routing::get(events))
        .route("/{id}/cancel", axum::routing::post(cancel))
}
pub(super) fn start_route() -> axum::routing::MethodRouter<DocumentRouteState> {
    axum::routing::post(start)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StartBody {
    project_id: String,
    task: String,
    task_ref: Option<String>,
    max_duration_s: Option<i64>,
    max_requests: Option<i64>,
    max_tokens: Option<i64>,
    max_fallbacks: Option<i64>,
}

fn refuse(code: &'static str, rid: &str) -> Response {
    let (err, status) = match code {
        "CREW_NOT_FOUND" | "PROJECT_NOT_FOUND" | "NOT_FOUND" => {
            (ErrorCode::NotFound, StatusCode::NOT_FOUND)
        }
        "CREW_BUSY"
        | "EXECUTION_LIMIT"
        | "DUPLICATE_EXECUTION"
        | "ENGINE_RUNNER_UNAVAILABLE"
        | "ENGINE_CANNOT_ENFORCE_BRAIN"
        | "ENGINE_CANNOT_START"
        | "CREW_ENGINE_BRAIN_INCOMPATIBLE" => (ErrorCode::Conflict, StatusCode::CONFLICT),
        "INTERNAL" | "VAULT_UNAVAILABLE" => {
            (ErrorCode::InternalError, StatusCode::INTERNAL_SERVER_ERROR)
        }
        _ => (ErrorCode::InvalidRequest, StatusCode::BAD_REQUEST),
    };
    let _ = status;
    problem_response(
        AuthProblem::new(err, rid).with_field_errors(vec![FieldError {
            field: "execution".into(),
            code: code.into(),
            message: "This execution cannot be started.".into(),
        }]),
    )
}

async fn start(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<StartBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let d = DEFAULT_LIMITS;
    let limits = Limits {
        max_duration_s: b.max_duration_s.unwrap_or(d.max_duration_s),
        max_requests: b.max_requests.unwrap_or(d.max_requests),
        max_tokens: b.max_tokens.unwrap_or(d.max_tokens),
        max_fallbacks: b.max_fallbacks.unwrap_or(d.max_fallbacks),
    };
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 100)
        .map(|v| format!("crew-exec-key:{v}"));
    let _ = CrewExecRepository::reap_interrupted(s.auth.pool()).await;
    match s
        .hub
        .start(StartRequest {
            crew_id: id,
            project_id: b.project_id,
            task: b.task,
            task_ref: b.task_ref,
            limits,
            requested_by: "owner".into(),
            idempotency_key: key,
        })
        .await
    {
        Ok(e) => (StatusCode::ACCEPTED, Json(e)).into_response(),
        Err(r) => refuse(r.0, &rid.0),
    }
}

#[derive(Deserialize)]
struct ListQuery {
    crew_id: Option<String>,
    limit: Option<i64>,
}
async fn list(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let _ = CrewExecRepository::reap_interrupted(s.auth.pool()).await;
    match CrewExecRepository::list(s.auth.pool(), q.crew_id.as_deref(), q.limit.unwrap_or(50)).await
    {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => super::err(&e, &rid.0),
    }
}
async fn detail(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let _ = CrewExecRepository::reap_interrupted(s.auth.pool()).await;
    match CrewExecRepository::get(s.auth.pool(), &id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => super::err(&e, &rid.0),
    }
}
async fn events(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match CrewExecRepository::events(s.auth.pool(), &id, 500).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => super::err(&e, &rid.0),
    }
}
async fn cancel(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    match s.hub.cancel(&id).await {
        Ok(state) => Json(serde_json::json!({ "state": state })).into_response(),
        Err(r) => refuse(r.0, &rid.0),
    }
}
