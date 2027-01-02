//! Authenticated PRD Studio and Wiki Codebase endpoints.
mod automation;
mod catalog;
mod configuration;
mod crew;
mod crew_health;
mod crew_recruitment;
mod crew_reports;
mod crew_run;
mod crew_schedule;
mod crew_scheduler;
mod discovery;
mod library;
mod monitoring;
mod skill_import;
mod skills;
mod system;
mod usage;
use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_store::{KnowledgeRepository, PrdRepository, SourceKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use std::sync::Arc;

#[derive(Clone)]
pub struct DocumentRouteState {
    pub auth: Arc<AuthState>,
    pub skills: Arc<skill_import::SkillEnv>,
    pub hub: Arc<crate::crew_exec::Hub>,
    pub scheduler: Arc<crate::scheduler::Scheduler>,
}
impl DocumentRouteState {
    #[must_use]
    pub fn new(
        auth: Arc<AuthState>,
        hub: Arc<crate::crew_exec::Hub>,
        scheduler: Arc<crate::scheduler::Scheduler>,
    ) -> Self {
        Self {
            auth,
            skills: Arc::new(skill_import::SkillEnv::from_env()),
            hub,
            scheduler,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdVersionRequest {
    pub sections: serde_json::Value,
    pub base_version_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdConvertRequest {
    pub base_version_id: String,
    pub confirmed: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdApproveRequest {
    pub version_id: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrdReviseRequest {
    pub base_version_id: String,
    pub section: String,
    pub content: String,
}
#[derive(Debug, Deserialize)]
pub struct WikiSearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<i64>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WikiCreateRequest {
    pub title: String,
    pub markdown: String,
}
#[derive(Debug, Serialize)]
struct WikiResponse {
    pub note: crewbit_store::KnowledgeNote,
    pub version: crewbit_store::KnowledgeVersionRow,
}

#[allow(clippy::too_many_lines)]
pub fn routes(state: DocumentRouteState) -> Router {
    Router::new()
        .route(
            "/api/v1/projects/{project_id}/prd",
            axum::routing::get(prd_get),
        )
        .route(
            "/api/v1/projects/{project_id}/prd/versions",
            axum::routing::get(prd_versions).post(prd_version),
        )
        .route(
            "/api/v1/projects/{project_id}/prd/convert",
            axum::routing::post(prd_convert),
        )
        .route(
            "/api/v1/projects/{project_id}/prd/approve",
            axum::routing::post(prd_approve),
        )
        .route(
            "/api/v1/projects/{project_id}/prd/revise",
            axum::routing::post(prd_revise),
        )
        .route(
            "/api/v1/projects/{project_id}/wiki",
            axum::routing::get(wiki_list).post(wiki_create),
        )
        .route(
            "/api/v1/projects/{project_id}/wiki/search",
            axum::routing::get(wiki_search),
        )
        .route(
            "/api/v1/projects/{project_id}/wiki/{note_id}/versions",
            axum::routing::get(wiki_versions).post(wiki_version),
        )
        .route(
            "/api/v1/knowledge/notes",
            axum::routing::get(library::list).post(library::create),
        )
        .route(
            "/api/v1/knowledge/search",
            axum::routing::get(library::list),
        )
        .route(
            "/api/v1/knowledge/notes/{note_id}/versions",
            axum::routing::get(library::versions),
        )
        .route(
            "/api/v1/knowledge/notes/{note_id}/draft",
            axum::routing::patch(library::edit),
        )
        .route(
            "/api/v1/knowledge/notes/{note_id}/restore",
            axum::routing::post(library::restore),
        )
        .route(
            "/api/v1/templates",
            axum::routing::get(catalog::list).post(catalog::create),
        )
        .route(
            "/api/v1/templates/{id}",
            axum::routing::patch(catalog::edit),
        )
        .route(
            "/api/v1/templates/{id}/versions",
            axum::routing::get(catalog::versions),
        )
        .route(
            "/api/v1/templates/{id}/pin",
            axum::routing::post(catalog::pin),
        )
        .route("/api/v1/history", axum::routing::get(catalog::history))
        .nest("/api/v1/agents", automation::routes("agents"))
        .nest("/api/v1/skills", skills::routes())
        .route("/api/v1/crew/{id}/executions", crew_run::start_route())
        .route("/api/v1/crew/{id}/grants", crew_run::grants_route())
        .route("/api/v1/crew-policy", crew_run::policy_route())
        .nest("/api/v1/crew-executions", crew_run::routes())
        .nest("/api/v1/crew-health", crew_health::health_routes())
        .nest("/api/v1/crew-recovery", crew_health::recovery_routes())
        .nest("/api/v1/crew-schedule", crew_schedule::routes())
        .nest("/api/v1/crew-scheduler", crew_scheduler::routes())
        .nest("/api/v1/crew-recruitment", crew_recruitment::routes())
        .nest("/api/v1/crew-reports", crew_reports::routes())
        .nest("/api/v1/discovery", discovery::routes())
        .route(
            "/api/v1/crew/{id}/report-policy",
            crew_reports::policy_route(),
        )
        .nest("/api/v1/crew", crew::routes())
        .nest("/api/v1/workflows", automation::routes("workflows"))
        .route(
            "/api/v1/recovery/incidents",
            axum::routing::get(monitoring::incidents),
        )
        .route(
            "/api/v1/projects/{project_id}/usage/summary",
            axum::routing::get(usage::summary),
        )
        .route(
            "/api/v1/projects/{project_id}/usage/crew",
            axum::routing::get(usage::crew),
        )
        .route(
            "/api/v1/projects/{project_id}/usage/events",
            axum::routing::post(usage::import),
        )
        .route(
            "/api/v1/projects/{project_id}/logs",
            axum::routing::get(monitoring::logs),
        )
        .route(
            "/api/v1/resources/current",
            axum::routing::get(monitoring::resources),
        )
        .merge(system::routes())
        .with_state(state)
}

async fn owner(
    state: &DocumentRouteState,
    headers: &HeaderMap,
    request_id: &str,
    mutation: bool,
) -> Result<(), Response> {
    let Some(token) = session_cookie(headers) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    };
    let Ok(session) = state.auth.authenticate(&token, request_id).await else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    };
    if mutation {
        let Some(csrf) = csrf_header(headers) else {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                request_id,
            )));
        };
        if !AuthState::validate_csrf(&session, &csrf) {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                request_id,
            )));
        }
    }
    Ok(())
}
fn err(error: &crewbit_store::StoreError, request_id: &str) -> Response {
    let code = match error {
        crewbit_store::StoreError::NotFound(_) => ErrorCode::NotFound,
        crewbit_store::StoreError::Conflict(_) => ErrorCode::Conflict,
        crewbit_store::StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        _ => ErrorCode::InternalError,
    };
    problem_response(AuthProblem::new(code, request_id))
}
fn safe_markdown(markdown: &str) -> bool {
    markdown.len() <= 200_000
        && !markdown.to_ascii_lowercase().contains("<script")
        && !markdown.to_ascii_lowercase().contains("javascript:")
}
fn digest(markdown: &str) -> String {
    let mut h = Sha256::new();
    h.update(markdown.as_bytes());
    format!("{:x}", h.finalize())
}

async fn prd_get(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    match PrdRepository
        .get_or_create(&mut c, &project_id, "Product Requirements", now_ms())
        .await
    {
        Ok(d) => Json(d).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn prd_versions(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let d = PrdRepository.get(&mut c, &project_id).await?;
        PrdRepository.versions(&mut c, &d.id).await
    }
    .await;
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn prd_version(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(body): Json<PrdVersionRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let d = PrdRepository
            .get_or_create(&mut c, &project_id, "Product Requirements", now_ms())
            .await?;
        PrdRepository
            .save(
                &mut c,
                &d.id,
                Some(&body.sections),
                body.source.as_deref().unwrap_or("manual"),
                body.base_version_id.as_deref(),
                now_ms(),
            )
            .await
    }
    .await;
    match result {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn prd_convert(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(body): Json<PrdConvertRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if !body.confirmed {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &req.0));
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let d = PrdRepository.get(&mut c, &project_id).await?;
        PrdRepository
            .save(
                &mut c,
                &d.id,
                None,
                "revision",
                Some(&body.base_version_id),
                now_ms(),
            )
            .await
    }
    .await;
    match result {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn prd_approve(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(body): Json<PrdApproveRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let d = PrdRepository.get(&mut c, &project_id).await?;
        PrdRepository
            .approve(&mut c, &d.id, &body.version_id, now_ms())
            .await
    }
    .await;
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn prd_revise(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(body): Json<PrdReviseRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let d = PrdRepository.get(&mut c, &project_id).await?;
        let base = PrdRepository
            .get_version_by_id(&mut c, &body.base_version_id)
            .await?;
        if base.document_id != d.id {
            return Err(crewbit_store::StoreError::NotFound(
                "PRD version".to_owned(),
            ));
        }
        let mut sections =
            base.sections.as_object().cloned().ok_or_else(|| {
                crewbit_store::StoreError::Invalid("invalid PRD snapshot".to_owned())
            })?;
        if !crewbit_store::PRD_SECTION_KEYS.contains(&body.section.as_str()) {
            return Err(crewbit_store::StoreError::Invalid(
                "unknown PRD section".to_owned(),
            ));
        }
        sections.insert(
            body.section.clone(),
            serde_json::Value::String(body.content.clone()),
        );
        PrdRepository
            .save(
                &mut c,
                &d.id,
                Some(&serde_json::Value::Object(sections)),
                "revision",
                Some(&body.base_version_id),
                now_ms(),
            )
            .await
    }
    .await;
    match result {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn wiki_list(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    match KnowledgeRepository
        .list_notes(&mut c, &project_id, 200)
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn wiki_create(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Json(body): Json<WikiCreateRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if body.title.trim().is_empty() || body.title.len() > 300 || !safe_markdown(&body.markdown) {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &req.0));
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let id = format!("wiki_{}", uuid::Uuid::new_v4().simple());
    let result = async {
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let note = KnowledgeRepository
            .create_note(
                &mut tx,
                &id,
                Some(&project_id),
                &format!("project:{project_id}"),
                SourceKind::Native,
                body.title.trim(),
                "draft",
                now_ms(),
            )
            .await?;
        let version = KnowledgeRepository
            .create_version(
                &mut tx,
                &id,
                &body.markdown,
                &digest(&body.markdown),
                None,
                now_ms(),
            )
            .await?;
        tx.commit().await?;
        Ok::<_, crewbit_store::StoreError>(WikiResponse { note, version })
    }
    .await;
    match result {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn wiki_versions(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path((project_id, note_id)): Path<(String, String)>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let owned = KnowledgeRepository.get_note_by_id(&mut c, &note_id).await;
    if !matches!(owned, Ok(ref note) if note.scope!="library" && note.project_id.as_deref() == Some(project_id.as_str()))
    {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &req.0));
    }
    match KnowledgeRepository.list_versions(&mut c, &note_id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn wiki_version(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path((project_id, note_id)): Path<(String, String)>,
    Json(body): Json<WikiCreateRequest>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if !safe_markdown(&body.markdown) {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &req.0));
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    let result = async {
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let note = KnowledgeRepository
            .get_note_by_id(&mut tx, &note_id)
            .await?;
        if note.scope == "library" || note.project_id.as_deref() != Some(project_id.as_str()) {
            return Err(crewbit_store::StoreError::NotFound("wiki note".into()));
        }
        if let Some(expected) = headers.get(axum::http::header::IF_MATCH) {
            let current = format!(
                "\"{}\"",
                note.current_version_id.as_deref().unwrap_or_default()
            );
            if expected.as_bytes() != current.as_bytes() {
                return Err(crewbit_store::StoreError::Conflict(
                    "stale wiki version".into(),
                ));
            }
        }
        let saved = KnowledgeRepository
            .create_version(
                &mut tx,
                &note_id,
                &body.markdown,
                &digest(&body.markdown),
                None,
                now_ms(),
            )
            .await?;
        tx.commit().await?;
        Ok(saved)
    }
    .await;
    match result {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn wiki_search(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
    Query(query): Query<WikiSearchQuery>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    if query.q.trim().is_empty() || query.q.len() > 200 {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &req.0));
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &req.0));
    };
    match KnowledgeRepository
        .search(
            &mut c,
            &project_id,
            query.q.trim(),
            query.limit.unwrap_or(50),
        )
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}

#[cfg(test)]
mod tests {
    use super::safe_markdown;

    #[test]
    fn markdown_rejects_script_and_javascript_urls() {
        assert!(safe_markdown("# Safe\n\nplain text"));
        assert!(!safe_markdown("<script>alert(1)</script>"));
        assert!(!safe_markdown("[x](javascript:alert(1))"));
    }
}
