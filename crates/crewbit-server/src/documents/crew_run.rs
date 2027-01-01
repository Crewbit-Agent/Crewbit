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
use crewbit_store::repo::crew_auto::{CrewAuto, Grants as CrewGrants, Policy as CrewPolicy};
use crewbit_store::repo::crew_exec::{CrewExecRepository, Filter, Limits};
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
        | "TASK_CLAIMED"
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
    reap(&s).await;
    if task_claimed(&s, b.task_ref.as_deref()).await {
        return refuse("TASK_CLAIMED", &rid.0);
    }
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

/// A Task the scheduler (or Continue Task) has claimed is already being worked on: a second run would collide.
pub(super) async fn task_claimed(s: &DocumentRouteState, task_ref: Option<&str>) -> bool {
    let Some(id) = task_ref else {
        return false;
    };
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM roadmap_tasks WHERE id=? AND claim_intent_id IS NOT NULL",
    )
    .bind(id)
    .fetch_one(s.auth.pool())
    .await
    .map_or(true, |n| n > 0)
}

/// Close executions whose runner is gone and tell the owner once (grouped by the notification store).
pub(super) async fn reap(s: &DocumentRouteState) {
    let reaped = CrewExecRepository::reap_interrupted(s.auth.pool()).await;
    crate::crew_exec::sweep_incidents(s.auth.pool()).await;
    if let Ok(n) = reaped
        && n > 0
    {
        crate::crew_exec::notify_pool(
            s.auth.pool(),
            "crew.execution_interrupted",
            "warning",
            "crew-exec:interrupted",
            format!("{n} Crew execution(s) were interrupted because their runner was lost (restart or crash). Nothing was retried; review the execution detail."),
        )
        .await;
    }
}

#[derive(Deserialize)]
struct ListQuery {
    crew_id: Option<String>,
    project_id: Option<String>,
    state: Option<String>,
    engine_kind: Option<String>,
    offset: Option<i64>,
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
    reap(&s).await;
    let f = Filter {
        crew_id: q.crew_id.as_deref(),
        project_id: q.project_id.as_deref(),
        state: q.state.as_deref().filter(|v| !v.is_empty()),
        engine_kind: q.engine_kind.as_deref().filter(|v| !v.is_empty()),
    };
    match CrewExecRepository::page(
        s.auth.pool(),
        &f,
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(50),
    )
    .await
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
    reap(&s).await;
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

// ---------------------------------------------------------------- autonomy policy and grants (owner only)

pub(super) fn policy_route() -> axum::routing::MethodRouter<DocumentRouteState> {
    axum::routing::get(policy_get).put(policy_put)
}
pub(super) fn grants_route() -> axum::routing::MethodRouter<DocumentRouteState> {
    axum::routing::get(grants_get).put(grants_put)
}

fn auto_problem(code: &'static str, rid: &str) -> Response {
    let err = match code {
        "CREW_NOT_FOUND" => ErrorCode::NotFound,
        "POLICY_VERSION_CONFLICT" => ErrorCode::Conflict,
        "INTERNAL" => ErrorCode::InternalError,
        _ => ErrorCode::InvalidRequest,
    };
    problem_response(
        AuthProblem::new(err, rid).with_field_errors(vec![FieldError {
            field: "policy".into(),
            code: code.into(),
            message: "The autonomy settings were not changed.".into(),
        }]),
    )
}

async fn policy_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match CrewAuto::policy(s.auth.pool()).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => auto_problem(e.code(), &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PolicyBody {
    expected_version: i64,
    autonomy_enabled: bool,
    max_crew_members: i64,
    max_recruits_per_day: i64,
    max_depth: i64,
    #[serde(default)]
    allowed_engines: Vec<String>,
    #[serde(default)]
    allowed_brains: Vec<String>,
    #[serde(default)]
    allowed_models: Vec<String>,
    #[serde(default)]
    allowed_skills: Vec<String>,
}

async fn policy_put(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(b): Json<PolicyBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let p = CrewPolicy {
        autonomy_enabled: b.autonomy_enabled,
        max_crew_members: b.max_crew_members,
        max_recruits_per_day: b.max_recruits_per_day,
        max_depth: b.max_depth,
        allowed_engines: b.allowed_engines,
        allowed_brains: b.allowed_brains,
        allowed_models: b.allowed_models,
        allowed_skills: b.allowed_skills,
        row_version: 0,
        updated_at: 0,
    };
    match CrewAuto::set_policy(s.auth.pool(), &p, b.expected_version).await {
        Ok(v) => {
            audit(
                &s,
                "crew_policy.updated",
                "policy",
                &serde_json::json!({"autonomy_enabled": v.autonomy_enabled}),
            )
            .await;
            Json(v).into_response()
        }
        Err(e) => auto_problem(e.code(), &rid.0),
    }
}

async fn grants_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match CrewAuto::grants(s.auth.pool(), &id).await {
        Ok(g) => Json(g).into_response(),
        Err(e) => auto_problem(e.code(), &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub(super) struct GrantsBody {
    recruit: bool,
    knowledge_write: bool,
    skill_write: bool,
    report: bool,
}

async fn grants_put(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<GrantsBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let g = CrewGrants {
        recruit: b.recruit,
        knowledge_write: b.knowledge_write,
        skill_write: b.skill_write,
        report: b.report,
    };
    match CrewAuto::set_grants(s.auth.pool(), &id, g).await {
        Ok(v) => {
            audit(&s, "crew_grants.updated", &id, &serde_json::json!({"recruit": v.recruit, "knowledge_write": v.knowledge_write, "skill_write": v.skill_write, "report": v.report})).await;
            Json(v).into_response()
        }
        Err(e) => auto_problem(e.code(), &rid.0),
    }
}

pub(super) async fn audit(
    s: &DocumentRouteState,
    action: &str,
    target: &str,
    diff: &serde_json::Value,
) {
    if let Ok(mut c) = s.auth.pool().acquire().await {
        let _ = crewbit_store::EventsRepository
            .append_audit(
                &mut c,
                "owner",
                "owner",
                "crew",
                action,
                Some(target),
                "success",
                Some(diff),
                "crew",
                crate::auth::service::now_ms(),
            )
            .await;
    }
}
