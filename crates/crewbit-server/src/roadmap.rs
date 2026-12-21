//! Authenticated roadmap and Kanban endpoints.
#![allow(clippy::many_single_char_names)]
use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_store::RoadmapRepository;
use serde::Deserialize;
use std::sync::Arc;
#[derive(Clone)]
pub struct RoadmapState {
    pub auth: Arc<AuthState>,
}
#[derive(Debug, Deserialize)]
pub struct MilestoneIn {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub position: i64,
}
#[derive(Debug, Deserialize)]
pub struct TaskIn {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub milestone_id: Option<String>,
    #[serde(default = "default_lane")]
    pub lane: String,
    #[serde(default = "default_priority")]
    pub priority: String,
    #[serde(default)]
    pub acceptance: serde_json::Value,
    #[serde(default)]
    pub dependencies: Vec<String>,
}
#[derive(Debug, Deserialize)]
pub struct DependencyIn {
    pub depends_on_id: String,
}
#[derive(Debug, Deserialize)]
pub struct LaneQuery {
    pub lane: Option<String>,
}
fn default_lane() -> String {
    "backlog".into()
}
fn default_priority() -> String {
    "medium".into()
}
pub fn routes(state: RoadmapState) -> Router {
    Router::new()
        .route(
            "/api/v1/projects/{project_id}/roadmap",
            axum::routing::get(plan).patch(change_plan),
        )
        .route(
            "/api/v1/projects/{project_id}/roadmap/milestones",
            axum::routing::get(milestones).post(create_milestone),
        )
        .route(
            "/api/v1/projects/{project_id}/tasks",
            axum::routing::get(tasks).post(create_task),
        )
        .route(
            "/api/v1/projects/{project_id}/tasks/{task_id}/dependencies",
            axum::routing::get(dependencies).post(add_dependency),
        )
        .route(
            "/api/v1/projects/{project_id}/tasks/{task_id}",
            axum::routing::put(edit_task),
        )
        .route(
            "/api/v1/projects/{project_id}/tasks/{task_id}/history",
            axum::routing::get(history),
        )
        .with_state(state)
}
async fn guard(s: &RoadmapState, h: &HeaderMap, id: &str, mutate: bool) -> Result<(), Response> {
    let Some(t) = session_cookie(h) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    let Ok(sess) = s.auth.authenticate(&t, id).await else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    if mutate {
        let Some(c) = csrf_header(h) else {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        };
        if !AuthState::validate_csrf(&sess, &c) {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        }
    }
    Ok(())
}
fn map(e: &crewbit_store::StoreError, id: &str) -> Response {
    let c = match e {
        crewbit_store::StoreError::NotFound(_) => ErrorCode::NotFound,
        crewbit_store::StoreError::Conflict(_) => ErrorCode::Conflict,
        crewbit_store::StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        _ => ErrorCode::InternalError,
    };
    problem_response(AuthProblem::new(c, id))
}
async fn milestones(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository.list_milestones(&mut c, &p).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map(&e, &r.0),
    }
}
async fn create_milestone(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
    Json(b): Json<MilestoneIn>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    if b.title.trim().is_empty() || b.title.len() > 200 {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &r.0));
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    let id = format!("ms_{}", uuid::Uuid::new_v4().simple());
    match RoadmapRepository
        .create_milestone(
            &mut c,
            &id,
            &p,
            b.title.trim(),
            b.description.as_deref(),
            b.position,
            now_ms(),
        )
        .await
    {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => map(&e, &r.0),
    }
}
async fn tasks(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
    Query(q): Query<LaneQuery>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository
        .list_tasks(&mut c, &p, q.lane.as_deref())
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => map(&e, &r.0),
    }
}
async fn create_task(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
    Json(b): Json<TaskIn>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    if b.title.trim().is_empty() || b.title.len() > 300 {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &r.0));
    }
    if b.dependencies.len() > 256 {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &r.0));
    }
    let id = format!("task_{}", uuid::Uuid::new_v4().simple());
    let Ok(mut tx) = s.auth.pool().begin().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository
        .create_task(
            &mut tx,
            &id,
            &p,
            b.milestone_id.as_deref(),
            b.title.trim(),
            b.description.as_deref(),
            &b.lane,
            &b.priority,
            &b.acceptance,
            now_ms(),
        )
        .await
    {
        Ok(v) => {
            for dep in &b.dependencies {
                if let Err(e) = RoadmapRepository
                    .add_dependency(&mut tx, &p, &id, dep)
                    .await
                {
                    return map(&e, &r.0);
                }
            }
            if tx.commit().await.is_err() {
                return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
            }
            (StatusCode::CREATED, Json(v)).into_response()
        }
        Err(e) => map(&e, &r.0),
    }
}
async fn dependencies(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, t)): Path<(String, String)>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository.dependencies(&mut c, &p, &t).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map(&e, &r.0),
    }
}
async fn add_dependency(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, t)): Path<(String, String)>,
    Json(b): Json<DependencyIn>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository
        .add_dependency(&mut c, &p, &t, &b.depends_on_id)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => map(&e, &r.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftEdit {
    title: String,
    description: Option<String>,
    priority: String,
    acceptance: Vec<String>,
    row_version: i64,
}
async fn edit_task(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, t)): Path<(String, String)>,
    Json(b): Json<DraftEdit>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    let Ok(mut tx) = s.auth.pool().begin().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    let result = RoadmapRepository
        .edit_draft(
            &mut tx,
            &p,
            &t,
            b.row_version,
            &b.title,
            b.description.as_deref(),
            &b.priority,
            &serde_json::json!(b.acceptance),
            now_ms(),
        )
        .await;
    match result {
        Ok(task) => {
            if tx.commit().await.is_err() {
                return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
            }
            Json(task).into_response()
        }
        Err(e) => map(&e, &r.0),
    }
}

async fn history(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, t)): Path<(String, String)>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut conn) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match RoadmapRepository.history(&mut conn, &p, &t).await {
        Ok(data) => Json(data).into_response(),
        Err(e) => map(&e, &r.0),
    }
}

use crewbit_store::repo::planning;
async fn plan(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
) -> Response {
    handle_plan(s, r, h, p, None).await
}
async fn change_plan(
    State(s): State<RoadmapState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
    Json(input): Json<planning::Change>,
) -> Response {
    handle_plan(s, r, h, p, Some(input)).await
}
async fn handle_plan(
    s: RoadmapState,
    r: RequestId,
    h: HeaderMap,
    p: String,
    input: Option<planning::Change>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, input.is_some()).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    let result = match input {
        Some(command) => planning::change(&mut c, &p, command, now_ms()).await,
        None => planning::read(&mut c, &p).await,
    };
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => map(&e, &r.0),
    }
}
