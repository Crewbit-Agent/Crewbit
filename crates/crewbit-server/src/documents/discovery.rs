//! Owner-only Project Discovery API (#226). Every route needs the owner session; every change also needs CSRF.
//! Nothing here creates a Project, Task or repository.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, StatusCode, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::AuthProblem;
use crate::crew_exec::discovery::PLANNING_SKILLS;
use crewbit_core::agent::{cannot_plan, engine_caps};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::repo::crew_auto::contains_secret;
use crewbit_store::repo::discovery::{
    Ask, BriefRevision, DiscoveryRepository as Repo, Session, SessionConfig, Turn,
};
use crewbit_store::repo::discovery_brief::Brief;
use crewbit_store::{CrewRepository, StoreError};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The single local owner, as recorded on executions.
const OWNER: &str = "owner";
const MAX_MESSAGE: usize = 8000;
const MAX_SKILLS: usize = 10;
const MAX_SOURCE_CHARS: usize = 4000;
/// Bound the source scan (chars) before truncating: source tables can hold much larger documents.
const SOURCE_SCAN: i64 = 20_000;

fn hex_digest(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    format!("{:x}", h.finalize())
}

/// Bounded starting-point source content: fine for the owner's own configured Template/Project, never a credential
/// copy. Secret-looking content is withheld; nothing is modified in the source. Empty or unsupported sources are
/// represented honestly as not imported instead of pretending the name alone imported content.
fn source_from(kind: &str, raw: Option<String>, empty_limitation: &str) -> Value {
    let Some(raw) = raw else {
        return json!({"kind": kind, "imported": false, "limitation": "SOURCE_CONTENT_UNAVAILABLE"});
    };
    if raw.trim().is_empty() {
        return json!({"kind": kind, "imported": false, "limitation": empty_limitation});
    }
    if contains_secret(&raw) {
        return json!({"kind": kind, "imported": false, "limitation": "SOURCE_CONTENT_WITHHELD_SECRET"});
    }
    let total = raw.chars().count();
    let truncated = total > MAX_SOURCE_CHARS;
    let excerpt: String = raw.chars().take(MAX_SOURCE_CHARS).collect();
    json!({
        "kind": kind, "imported": true, "chars": total, "truncated": truncated,
        "digest": hex_digest(&excerpt), "excerpt": excerpt,
    })
}

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/crew", axum::routing::get(crew))
        .route("/sessions", axum::routing::get(list).post(create))
        .route(
            "/sessions/{id}",
            axum::routing::get(detail).patch(update).delete(remove),
        )
        .route("/sessions/{id}/budget", axum::routing::put(budget))
        .route(
            "/sessions/{id}/messages",
            axum::routing::get(messages).post(send),
        )
        .route("/sessions/{id}/cancel", axum::routing::post(cancel))
        .route(
            "/sessions/{id}/turns/{turn}/retry",
            axum::routing::post(retry),
        )
        .route(
            "/sessions/{id}/turns/{turn}/events",
            axum::routing::get(events),
        )
        .route(
            "/sessions/{id}/brief",
            axum::routing::get(brief).put(save_brief),
        )
        .route(
            "/sessions/{id}/brief/revisions",
            axum::routing::get(revisions),
        )
        .route("/sessions/{id}/brief/accept", axum::routing::post(accept))
        .route("/sessions/{id}/brief/reject", axum::routing::post(reject))
}

/// A problem response carrying a stable machine code.
fn refuse(code: &str, rid: &str) -> Response {
    let kind = match code {
        "NOT_FOUND" | "CREW_NOT_FOUND" => ErrorCode::NotFound,
        "TURN_ACTIVE"
        | "CREW_BUSY"
        | "EXECUTION_LIMIT"
        | "DUPLICATE_MESSAGE"
        | "CONVERSATION_CHANGED"
        | "REVISION_CONFLICT"
        | "BRIEF_REVISION_CONFLICT"
        | "PROPOSAL_NOT_PENDING"
        | "OWNER_EDIT_CONFLICT"
        | "RETRY_NOT_ELIGIBLE"
        | "RETRY_LIMIT"
        | "SESSION_PROVISIONED"
        | "DISCOVERY_BUDGET_EXHAUSTED"
        | "ENGINE_PLANNING_BOUNDARY_UNVERIFIED"
        | "ENGINE_RUNNER_UNAVAILABLE"
        | "ENGINE_CANNOT_ENFORCE_BRAIN"
        | "ENGINE_CANNOT_START"
        | "CREW_ENGINE_BRAIN_INCOMPATIBLE" => ErrorCode::Conflict,
        "INTERNAL" | "VAULT_UNAVAILABLE" | "CONTEXT_UNAVAILABLE" => ErrorCode::InternalError,
        _ => ErrorCode::InvalidRequest,
    };
    problem_response(
        AuthProblem::new(kind, rid).with_field_errors(vec![FieldError {
            field: "discovery".into(),
            code: code.into(),
            message: "Project Discovery could not do this.".into(),
        }]),
    )
}

fn store(e: &StoreError, rid: &str) -> Response {
    match e {
        StoreError::NotFound(_) => refuse("NOT_FOUND", rid),
        StoreError::Conflict(c) => refuse(c, rid),
        StoreError::Invalid(_) => refuse("INVALID", rid),
        _ => refuse("INTERNAL", rid),
    }
}

macro_rules! guard {
    ($s:ident, $h:ident, $rid:ident, $mutation:literal) => {
        if let Err(r) = owner(&$s, &$h, &$rid.0, $mutation).await {
            return r;
        }
    };
}
macro_rules! attempt {
    ($e:expr, $rid:ident) => {
        match $e {
            Ok(v) => v,
            Err(e) => return store(&e, &$rid.0),
        }
    };
}

async fn integration_json(pool: &sqlx::SqlitePool, id: Option<&str>) -> Result<Value, StoreError> {
    let Some(id) = id else {
        return Ok(Value::Null);
    };
    let row: Option<(String, String, String, bool, String)> =
        sqlx::query_as("SELECT id,kind,name,enabled,status FROM integrations WHERE id=?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map_or(Value::Null, |(id, kind, name, enabled, status)| {
        json!({"id": id, "kind": kind, "name": name, "enabled": enabled, "status": status})
    }))
}

/// Every configured Crew Member with whether it can run discovery now, and why not. Nothing is preselected.
async fn crew(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    guard!(s, headers, rid, false);
    let pool = s.auth.pool();
    let ids: Vec<String> = attempt!(
        sqlx::query_scalar(
            "SELECT id FROM crew_members WHERE archived_at IS NULL ORDER BY name,id LIMIT 200"
        )
        .fetch_all(pool)
        .await
        .map_err(StoreError::from),
        rid
    );
    let mut items = Vec::new();
    for id in ids {
        let Ok(detail) = CrewRepository::get(pool, &id).await else {
            return refuse("INTERNAL", &rid.0);
        };
        let m = &detail.member;
        let engine = attempt!(
            integration_json(pool, m.engine_integration_id.as_deref()).await,
            rid
        );
        let brain = attempt!(
            integration_json(pool, m.brain_integration_id.as_deref()).await,
            rid
        );
        let engine_kind = engine
            .get("kind")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let boundary_enforced = engine_kind
            .as_deref()
            .is_some_and(|k| s.hub.planning_boundary_enforced(k));
        let static_block = engine_kind
            .as_deref()
            .and_then(|k| cannot_plan(&engine_caps(k, s.hub.has_runner(k))));
        // Relevant planning Skills actually assigned and enabled; deterministic priority order.
        let mut relevant: Vec<String> = detail
            .skills
            .iter()
            .filter(|sk| sk.enabled && PLANNING_SKILLS.contains(&sk.slug.as_str()))
            .map(|sk| sk.slug.clone())
            .collect();
        relevant.sort_by_key(|slug| {
            PLANNING_SKILLS
                .iter()
                .position(|p| p == slug)
                .unwrap_or(usize::MAX)
        });
        relevant.dedup();
        let skills: Vec<Value> = detail
            .skills
            .iter()
            .map(|sk| {
                json!({
                    "id": sk.skill_id, "slug": sk.slug, "name": sk.name, "origin": sk.origin,
                    "enabled": sk.enabled, "relevant": sk.enabled && PLANNING_SKILLS.contains(&sk.slug.as_str()),
                    "stale": sk.stale, "pinned_revision": sk.pinned_revision,
                })
            })
            .collect();
        let readiness = serde_json::to_value(&detail.readiness).unwrap_or(Value::Null);
        let reason = s.hub.discovery_eligibility(&id).await.err().map(|r| r.0);
        let busy: i64 = attempt!(
            sqlx::query_scalar("SELECT (SELECT COUNT(*) FROM crew_executions WHERE crew_id=?1 AND state IN ('queued','running'))
                 + (SELECT COUNT(*) FROM discovery_turns WHERE crew_id=?1 AND state IN ('queued','running'))")
                .bind(&id)
                .fetch_one(pool)
                .await
                .map_err(StoreError::from),
            rid
        );
        items.push(json!({
            "id": m.id, "name": m.name, "role": m.role, "avatar": m.avatar, "description": m.description,
            "model": m.brain_model,
            "engine_integration_id": m.engine_integration_id, "brain_integration_id": m.brain_integration_id,
            "engine": engine, "brain": brain, "readiness": readiness,
            "skills": skills, "relevant_skills": relevant,
            "eligible": reason.is_none(), "reason": reason,
            "recommended": reason.is_none() && !relevant.is_empty(),
            // The static capability and the actual runtime boundary check are both surfaced truthfully.
            "planning_boundary": {
                "static_blocked_by": static_block,
                "enforced": boundary_enforced,
            },
            "busy": busy > 0,
        }));
    }
    Json(json!({"items": items})).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
enum StartingPoint {
    Blank,
    Template { id: String },
    Project { id: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
enum RepositoryIntent {
    None,
    Existing { name: String },
    New { name: String },
}

/// `name` or `owner/name`: an intent only, never a URL (which could carry a credential).
fn repository_name(n: &str) -> bool {
    n.len() <= 140
        && n.split('/').count() <= 2
        && n.split('/').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigBody {
    crew_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    skill_ids: Vec<String>,
    starting_point: Option<StartingPoint>,
    repository_intent: Option<RepositoryIntent>,
}

#[allow(clippy::too_many_lines)] // validation is linear across all config sections
async fn configure(
    pool: &sqlx::SqlitePool,
    b: ConfigBody,
    review_ready: bool,
) -> Result<SessionConfig, &'static str> {
    let title = b.title.trim().to_owned();
    if title.chars().count() > 120 || contains_secret(&title) {
        return Err("TITLE_INVALID");
    }
    let crew = CrewRepository::get(pool, &b.crew_id)
        .await
        .map_err(|_| "CREW_NOT_FOUND")?;
    if !crew.member.enabled || crew.member.archived_at.is_some() {
        return Err("CREW_DISABLED");
    }
    if b.skill_ids.len() > MAX_SKILLS
        || b.skill_ids.len()
            != b.skill_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
        || b.skill_ids
            .iter()
            .any(|id| !crew.skills.iter().any(|s| &s.skill_id == id && s.enabled))
    {
        return Err("SKILL_NOT_ASSIGNED");
    }
    let starting_point = match b.starting_point.unwrap_or(StartingPoint::Blank) {
        StartingPoint::Blank => json!({"kind":"blank"}),
        StartingPoint::Template { id } => {
            let name: Option<String> = sqlx::query_scalar(
                "SELECT title FROM template_items WHERE id=? AND scope_project_id IS NULL AND status='draft'",
            )
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let name = name.ok_or("STARTING_POINT_NOT_FOUND")?;
            // Bounded, read-only reuse of the template's latest version markdown; source rows are never modified.
            let raw: Option<String> = sqlx::query_scalar(
                "SELECT COALESCE(json_extract(v.payload_json,'$.markdown'),'') FROM template_versions v
                 WHERE v.template_id=? ORDER BY v.version_no DESC LIMIT 1",
            )
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let source = source_from("template_markdown", raw, "SOURCE_CONTENT_EMPTY");
            json!({"kind":"template","id":id,"name":name,"source":source})
        }
        StartingPoint::Project { id } => {
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT name,COALESCE(description,'') FROM projects WHERE id=? AND archived_at IS NULL",
            )
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let (name, description) = row.ok_or("STARTING_POINT_NOT_FOUND")?;
            // Previous-project reference: bounded reuse of the description and latest PRD snapshot; credentials and
            // repository connection secrets are never read.
            let prd: Option<String> = sqlx::query_scalar(
                "SELECT substr(v.sections_json,1,?) FROM prd_versions v JOIN prd_documents d ON d.id=v.document_id
                 WHERE d.project_id=? ORDER BY v.version_no DESC LIMIT 1",
            )
            .bind(SOURCE_SCAN)
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let mut combined = String::new();
            if !description.trim().is_empty() {
                combined.push_str("Project description:\n");
                combined.push_str(&description);
            }
            if let Some(p) = prd.filter(|p| !p.trim().is_empty()) {
                if !combined.is_empty() {
                    combined.push_str("\n\n");
                }
                combined.push_str("Latest PRD sections (JSON, reference only):\n");
                combined.push_str(&p);
            }
            let source = source_from(
                "project_reference",
                (!combined.is_empty()).then_some(combined),
                "SOURCE_CONTENT_EMPTY",
            );
            json!({"kind":"project","id":id,"name":name,"source":source})
        }
    };
    let repository_intent = match b.repository_intent.unwrap_or(RepositoryIntent::None) {
        RepositoryIntent::None => json!({"kind":"none"}),
        RepositoryIntent::Existing { name } if repository_name(&name) => {
            json!({"kind":"existing","name":name})
        }
        RepositoryIntent::New { name } if repository_name(&name) => {
            json!({"kind":"new","name":name})
        }
        _ => return Err("REPOSITORY_NAME_INVALID"),
    };
    Ok(SessionConfig {
        crew_id: b.crew_id,
        title,
        skill_ids: b.skill_ids,
        starting_point,
        repository_intent,
        review_ready,
    })
}

#[derive(Deserialize)]
struct PageQuery {
    offset: Option<i64>,
    limit: Option<i64>,
}

async fn list(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> Response {
    guard!(s, headers, rid, false);
    let pool = s.auth.pool();
    let sessions = attempt!(
        Repo::list(pool, OWNER, q.offset.unwrap_or(0), q.limit.unwrap_or(20)).await,
        rid
    );
    let mut items = Vec::with_capacity(sessions.len());
    for session in sessions {
        let latest = attempt!(Repo::latest_turn(pool, &session.id).await, rid);
        let budget = attempt!(Repo::budget(pool, OWNER, &session.id).await, rid);
        let crew_name: String = attempt!(
            sqlx::query_scalar("SELECT COALESCE((SELECT name FROM crew_members WHERE id=?),'')")
                .bind(&session.crew_id)
                .fetch_one(pool)
                .await
                .map_err(StoreError::from),
            rid
        );
        let (message_count, turn_count): (i64, i64) = attempt!(
            sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM discovery_messages WHERE session_id=?1),
                        (SELECT COUNT(*) FROM discovery_turns WHERE session_id=?1)"
            )
            .bind(&session.id)
            .fetch_one(pool)
            .await
            .map_err(StoreError::from),
            rid
        );
        let project = attempt!(project_of(pool, &session.id).await, rid);
        let state = if project.is_some() {
            "provisioned"
        } else {
            state_of(&session, latest.as_ref())
        };
        let mut item = serde_json::to_value(&session).unwrap_or_else(|_| json!({}));
        if let Some(obj) = item.as_object_mut() {
            obj.insert("state".into(), json!(state));
            obj.insert("project_id".into(), json!(project));
            obj.insert("crew_name".into(), json!(crew_name));
            obj.insert("latest_turn".into(), json!(latest));
            obj.insert("message_count".into(), json!(message_count));
            obj.insert("turn_count".into(), json!(turn_count));
            obj.insert("budget".into(), json!(budget));
        }
        items.push(item);
    }
    Json(json!({"items": items})).into_response()
}

async fn create(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(b): Json<ConfigBody>,
) -> Response {
    guard!(s, headers, rid, true);
    let config = match configure(s.auth.pool(), b, false).await {
        Ok(c) => c,
        Err(code) => return refuse(code, &rid.0),
    };
    let session = attempt!(Repo::create(s.auth.pool(), OWNER, &config).await, rid);
    (StatusCode::CREATED, Json(session)).into_response()
}

/// The Project this draft produced, if any.
async fn project_of(pool: &sqlx::SqlitePool, session: &str) -> Result<Option<String>, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT project_id FROM project_provisionings WHERE session_id=?")
            .bind(session)
            .fetch_optional(pool)
            .await?,
    )
}

/// The persisted state: never inferred from anything but the latest turn and the owner's review mark.
fn state_of(session: &Session, latest: Option<&Turn>) -> &'static str {
    match latest.map(|t| t.state.as_str()) {
        Some("queued" | "running") => "processing",
        _ if session.review_ready => "ready_for_review",
        Some("failed") => "failed",
        Some("cancelled") => "cancelled",
        Some("interrupted") => "interrupted",
        Some(_) => "ready",
        None => "draft",
    }
}

async fn view(s: &DocumentRouteState, id: &str) -> Result<Value, StoreError> {
    let pool = s.auth.pool();
    let session = Repo::get(pool, OWNER, id).await?;
    let latest = Repo::latest_turn(pool, id).await?;
    let budget = Repo::budget(pool, OWNER, id).await?;
    let project = project_of(pool, id).await?;
    Ok(json!({
        "state": if project.is_some() { "provisioned" } else { state_of(&session, latest.as_ref()) },
        "project_id": project,
        "session": session, "latest_turn": latest, "budget": budget,
    }))
}

async fn detail(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    guard!(s, headers, rid, false);
    Json(attempt!(view(&s, &id).await, rid)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateBody {
    row_version: i64,
    #[serde(default)]
    review_ready: bool,
    config: ConfigBody,
}

async fn update(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<UpdateBody>,
) -> Response {
    guard!(s, headers, rid, true);
    let pool = s.auth.pool();
    let config = match configure(pool, b.config, b.review_ready).await {
        Ok(c) => c,
        Err(code) => return refuse(code, &rid.0),
    };
    if config.review_ready {
        let (current, _) = attempt!(Repo::brief(pool, OWNER, &id).await, rid);
        if current.is_none_or(|c| c.brief.overview.name.trim().is_empty()) {
            return refuse("BRIEF_NAME_REQUIRED", &rid.0);
        }
    }
    attempt!(
        Repo::update(pool, OWNER, &id, b.row_version, &config).await,
        rid
    );
    Json(attempt!(view(&s, &id).await, rid)).into_response()
}

#[derive(Deserialize)]
struct VersionQuery {
    row_version: i64,
}

async fn remove(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<VersionQuery>,
) -> Response {
    guard!(s, headers, rid, true);
    attempt!(
        Repo::delete(s.auth.pool(), OWNER, &id, q.row_version).await,
        rid
    );
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetBody {
    row_version: i64,
    max_turns: i64,
    max_requests: i64,
    max_tokens: i64,
}

async fn budget(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<BudgetBody>,
) -> Response {
    guard!(s, headers, rid, true);
    attempt!(
        Repo::set_budget(
            s.auth.pool(),
            OWNER,
            &id,
            b.row_version,
            (b.max_turns, b.max_requests, b.max_tokens)
        )
        .await,
        rid
    );
    Json(attempt!(view(&s, &id).await, rid)).into_response()
}

#[derive(Deserialize)]
struct MessagesQuery {
    before: Option<i64>,
    limit: Option<i64>,
}

async fn messages(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<MessagesQuery>,
) -> Response {
    guard!(s, headers, rid, false);
    let items = attempt!(
        Repo::messages(s.auth.pool(), OWNER, &id, q.before, q.limit.unwrap_or(50)).await,
        rid
    );
    Json(json!({"items": items})).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendBody {
    content: String,
    client_id: String,
    conversation_revision: i64,
    #[serde(default)]
    intent: Option<String>,
}

async fn send(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SendBody>,
) -> Response {
    guard!(s, headers, rid, true);
    let content = b.content.trim().to_owned();
    let intent = b.intent.unwrap_or_else(|| "chat".into());
    if content.is_empty() || content.len() > MAX_MESSAGE {
        return refuse("MESSAGE_INVALID", &rid.0);
    }
    if contains_secret(&content) {
        return refuse("SECRET_IN_CONTENT", &rid.0);
    }
    if !(8..=64).contains(&b.client_id.len())
        || !b
            .client_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || !matches!(intent.as_str(), "chat" | "brief")
    {
        return refuse("MESSAGE_INVALID", &rid.0);
    }
    // a repeated submission returns the turn it already created
    if let Some(turn) = attempt!(
        Repo::turn_for_client(s.auth.pool(), OWNER, &id, &b.client_id).await,
        rid
    ) {
        return Json(json!({"turn": turn, "duplicate": true})).into_response();
    }
    let ask = Ask::Message {
        content,
        client_id: b.client_id,
        conversation_revision: b.conversation_revision,
        intent,
    };
    match s.hub.discovery_turn(OWNER, &id, ask).await {
        Ok(turn) => (
            StatusCode::ACCEPTED,
            Json(json!({"turn": turn, "duplicate": false})),
        )
            .into_response(),
        Err(r) => refuse(r.0, &rid.0),
    }
}

async fn retry(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, turn)): Path<(String, String)>,
) -> Response {
    guard!(s, headers, rid, true);
    match s.hub.discovery_turn(OWNER, &id, Ask::Retry(turn)).await {
        Ok(turn) => (
            StatusCode::ACCEPTED,
            Json(json!({"turn": turn, "duplicate": false})),
        )
            .into_response(),
        Err(r) => refuse(r.0, &rid.0),
    }
}

async fn cancel(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    guard!(s, headers, rid, true);
    attempt!(Repo::get(s.auth.pool(), OWNER, &id).await, rid);
    let latest = attempt!(Repo::latest_turn(s.auth.pool(), &id).await, rid);
    let Some(turn) = latest.filter(|t| matches!(t.state.as_str(), "queued" | "running")) else {
        return refuse("NOT_FOUND", &rid.0);
    };
    if let Err(r) = s.hub.cancel_discovery(&turn.id).await {
        return refuse(r.0, &rid.0);
    }
    (StatusCode::ACCEPTED, Json(json!({"turn_id": turn.id}))).into_response()
}

async fn events(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, turn)): Path<(String, String)>,
) -> Response {
    guard!(s, headers, rid, false);
    attempt!(Repo::get(s.auth.pool(), OWNER, &id).await, rid);
    let items = attempt!(Repo::events(s.auth.pool(), &id, &turn).await, rid);
    Json(json!({"items": items})).into_response()
}

fn brief_view((current, proposal): (Option<BriefRevision>, Option<BriefRevision>)) -> Value {
    let changed = proposal.as_ref().map_or_else(Vec::new, |p| {
        current
            .as_ref()
            .map_or_else(Brief::default, |c| c.brief.clone())
            .changed(&p.brief)
    });
    let conflicts: Vec<&str> = changed
        .iter()
        .copied()
        .filter(|s| {
            current
                .as_ref()
                .is_some_and(|c| c.owner_sections.iter().any(|o| o == s))
        })
        .collect();
    json!({"current": current, "proposal": proposal, "changed_sections": changed, "owner_edit_conflicts": conflicts})
}

async fn brief(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    guard!(s, headers, rid, false);
    let pair = attempt!(Repo::brief(s.auth.pool(), OWNER, &id).await, rid);
    Json(brief_view(pair)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBriefBody {
    expected_revision: i64,
    brief: Value,
}

async fn save_brief(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SaveBriefBody>,
) -> Response {
    guard!(s, headers, rid, true);
    let parsed = match Brief::parse(&b.brief) {
        Ok(p) => p,
        Err(code) => return refuse(code, &rid.0),
    };
    attempt!(
        Repo::save_brief(s.auth.pool(), OWNER, &id, b.expected_revision, &parsed).await,
        rid
    );
    let pair = attempt!(Repo::brief(s.auth.pool(), OWNER, &id).await, rid);
    Json(brief_view(pair)).into_response()
}

#[derive(Deserialize)]
struct RevisionQuery {
    before: Option<i64>,
}

async fn revisions(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<RevisionQuery>,
) -> Response {
    guard!(s, headers, rid, false);
    let items = attempt!(
        Repo::revisions(s.auth.pool(), OWNER, &id, q.before).await,
        rid
    );
    Json(json!({"items": items})).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptBody {
    proposal_revision: i64,
    expected_revision: i64,
    sections: Vec<String>,
    #[serde(default)]
    overwrite_owner_edits: bool,
}

async fn accept(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<AcceptBody>,
) -> Response {
    guard!(s, headers, rid, true);
    attempt!(
        Repo::accept(
            s.auth.pool(),
            OWNER,
            &id,
            b.proposal_revision,
            b.expected_revision,
            &b.sections,
            b.overwrite_owner_edits
        )
        .await,
        rid
    );
    let pair = attempt!(Repo::brief(s.auth.pool(), OWNER, &id).await, rid);
    Json(brief_view(pair)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RejectBody {
    proposal_revision: i64,
}

async fn reject(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<RejectBody>,
) -> Response {
    guard!(s, headers, rid, true);
    attempt!(
        Repo::reject(s.auth.pool(), OWNER, &id, b.proposal_revision).await,
        rid
    );
    let pair = attempt!(Repo::brief(s.auth.pool(), OWNER, &id).await, rid);
    Json(brief_view(pair)).into_response()
}
