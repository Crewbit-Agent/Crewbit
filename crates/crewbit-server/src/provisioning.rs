//! Crew-assisted Project creation (#226 Slice C).
//!
//! Review preview, owner-confirmed provisioning, the optional repository
//! step and its recovery. No Engine, Brain or model is contacted. The Project and its PRD are written by the same
//! services as manual creation, in one transaction with the link to the discovery draft.

use std::path::PathBuf;

use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_core::FieldError;
use crewbit_store::repo::crew::CrewRepository;
use crewbit_store::repo::discovery::{BriefRevision, DiscoveryRepository, Session};
use crewbit_store::repo::provisioning::{
    NewProvisioning, Provisioning, ProvisioningRepository as Repo,
};
use crewbit_store::repo::{EventsRepository, PrdRepository, ScmState};
use crewbit_store::{ProjectRepository, StoreError};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqlitePool};

use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use crate::integrations::{IntegrationRouteState, github_ops, live_input};
use crate::projects::{CreateError, NewProject, create_local};
use crate::provisioning_plan::{Source, plan, split_markdown};

const OWNER: &str = "owner";

#[derive(Clone)]
pub struct ProvisioningRouteState {
    pub data_dir: PathBuf,
    pub integrations: IntegrationRouteState,
}

impl ProvisioningRouteState {
    fn auth(&self) -> &AuthState {
        &self.integrations.auth
    }
    fn pool(&self) -> &SqlitePool {
        self.integrations.auth.pool()
    }
}

pub fn routes(state: ProvisioningRouteState) -> Router {
    Router::new()
        .route(
            "/api/v1/discovery/sessions/{id}/provisioning",
            get(read).post(provision),
        )
        .route(
            "/api/v1/discovery/sessions/{id}/provisioning/preview",
            post(preview),
        )
        .route(
            "/api/v1/discovery/sessions/{id}/provisioning/repository",
            post(repository_step),
        )
        .route(
            "/api/v1/projects/{project_id}/provisioning",
            get(read_by_project),
        )
        .with_state(state)
}

fn refuse(code: &str, rid: &str) -> Response {
    let kind = match code {
        "NOT_FOUND" | "CREW_NOT_FOUND" | "STARTING_POINT_NOT_FOUND" => ErrorCode::NotFound,
        "BRIEF_REVISION_CONFLICT"
        | "REVIEW_STALE"
        | "ALREADY_PROVISIONED"
        | "SLUG_TAKEN"
        | "TURN_ACTIVE"
        | "REPOSITORY_STATE_CHANGED"
        | "REPOSITORY_ACTION_UNAVAILABLE" => ErrorCode::Conflict,
        "INTERNAL" => ErrorCode::InternalError,
        _ => ErrorCode::InvalidRequest,
    };
    problem_response(
        AuthProblem::new(kind, rid).with_field_errors(vec![FieldError {
            field: "provisioning".into(),
            code: code.into(),
            message: "The Project could not be created or configured.".into(),
        }]),
    )
}

fn store(e: &StoreError) -> &str {
    match e {
        StoreError::NotFound(_) => "NOT_FOUND",
        StoreError::Conflict(c) if c.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') => c,
        _ => "INTERNAL",
    }
}

async fn owner(
    s: &ProvisioningRouteState,
    headers: &HeaderMap,
    rid: &str,
    mutation: bool,
) -> Result<(), Response> {
    let deny = |code| problem_response(AuthProblem::new(code, rid));
    let Some(token) = session_cookie(headers) else {
        return Err(deny(ErrorCode::Unauthenticated));
    };
    let Ok(session) = s.auth().authenticate(&token, rid).await else {
        return Err(deny(ErrorCode::Unauthenticated));
    };
    if mutation && !csrf_header(headers).is_some_and(|c| AuthState::validate_csrf(&session, &c)) {
        return Err(deny(ErrorCode::CsrfFailure));
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum RepositoryChoice {
    None,
    Existing {
        integration_id: String,
        full_name: String,
    },
    New {
        integration_id: String,
        full_name: String,
        private: bool,
    },
}

impl RepositoryChoice {
    fn parts(&self) -> (&'static str, Option<&str>, Option<&str>, bool) {
        match self {
            Self::None => ("none", None, None, true),
            Self::Existing {
                integration_id,
                full_name,
            } => ("existing", Some(integration_id), Some(full_name), true),
            Self::New {
                integration_id,
                full_name,
                private,
            } => ("new", Some(integration_id), Some(full_name), *private),
        }
    }
}

/// What the owner configures on the review step. Everything else comes from the persisted draft.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    brief_revision: i64,
    name: String,
    slug: String,
    #[serde(default)]
    description: String,
    output_locale: String,
    repository: RepositoryChoice,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProvisionBody {
    config: Config,
    /// The digest of the preview the owner reviewed.
    plan_digest: String,
    confirm: bool,
    /// Separate, explicit authorization to create a repository on GitHub.
    #[serde(default)]
    authorize_external: bool,
}

/// Everything provisioning would write, computed from persisted state.
struct Prepared {
    session: Session,
    brief: BriefRevision,
    crew_name: String,
    skills: Vec<Value>,
    starting_point: Value,
    template_origin: Option<String>,
    sections: Value,
    provenance: Value,
    skipped: Vec<Value>,
    digest: String,
}

fn repository_name(n: &str) -> bool {
    n.len() <= 140
        && n.split_once('/').is_some_and(|(o, r)| {
            let ok = |s: &str| {
                !s.is_empty()
                    && s != "."
                    && s != ".."
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            };
            ok(o) && ok(r)
        })
}

async fn source_of(
    pool: &SqlitePool,
    starting_point: &Value,
) -> Result<(Value, Option<Source>), &'static str> {
    let kind = starting_point["kind"].as_str().unwrap_or("blank");
    let id = starting_point["id"].as_str().unwrap_or_default();
    match kind {
        "template" => {
            let row: Option<(String, i64, String, String)> = sqlx::query_as(
                "SELECT i.title,v.version_no,v.digest,COALESCE(json_extract(v.payload_json,'$.markdown'),'')
                 FROM template_items i JOIN template_versions v ON v.template_id=i.id
                 WHERE i.id=? AND i.scope_project_id IS NULL AND i.status='draft' ORDER BY v.version_no DESC LIMIT 1",
            )
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let (name, version, digest, markdown) = row.ok_or("STARTING_POINT_NOT_FOUND")?;
            let (sections, reference) = split_markdown(&markdown);
            Ok((
                json!({"kind":"template","id":id,"name":name,"version":version,"digest":digest}),
                Some(Source {
                    kind: "template",
                    name,
                    sections,
                    reference,
                }),
            ))
        }
        "project" => {
            let row: Option<(String, String)> = sqlx::query_as(
                "SELECT name,COALESCE(description,'') FROM projects WHERE id=? AND archived_at IS NULL",
            )
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let (name, description) = row.ok_or("STARTING_POINT_NOT_FOUND")?;
            // Only the description and the latest PRD snapshot: no credential, connection, session, job or budget row
            // of the source is ever read.
            let prd: Option<(String, String)> = sqlx::query_as(
                "SELECT v.sections_json,v.digest FROM prd_versions v JOIN prd_documents d ON d.current_version_id=v.id
                 WHERE d.project_id=?",
            )
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|_| "INTERNAL")?;
            let (raw, digest) = prd.unzip();
            let stored: Value = raw
                .and_then(|r| serde_json::from_str(&r).ok())
                .unwrap_or(Value::Null);
            let sections = crewbit_store::PRD_SECTION_KEYS
                .into_iter()
                .filter_map(|k| {
                    let text = stored[k].as_str()?.trim();
                    (!text.is_empty()).then(|| (k, text.to_owned()))
                })
                .collect();
            Ok((
                json!({"kind":"project","id":id,"name":name,"prd_digest":digest}),
                Some(Source {
                    kind: "project",
                    name,
                    sections,
                    reference: description,
                }),
            ))
        }
        _ => Ok((json!({"kind":"blank"}), None)),
    }
}

async fn prepare(pool: &SqlitePool, id: &str, c: &Config) -> Result<Prepared, &'static str> {
    let failed = |e: &StoreError| match e {
        StoreError::NotFound(_) => "NOT_FOUND",
        _ => "INTERNAL",
    };
    let session = DiscoveryRepository::get(pool, OWNER, id)
        .await
        .map_err(|e| failed(&e))?;
    let (current, _) = DiscoveryRepository::brief(pool, OWNER, id)
        .await
        .map_err(|e| failed(&e))?;
    let brief = current.ok_or("BRIEF_NAME_REQUIRED")?;
    if brief.revision != c.brief_revision {
        return Err("BRIEF_REVISION_CONFLICT");
    }
    if brief.brief.overview.name.trim().is_empty() {
        return Err("BRIEF_NAME_REQUIRED");
    }
    let name = c.name.trim();
    if name.is_empty() || name.len() > 200 {
        return Err("NAME_INVALID");
    }
    let new = NewProject {
        name,
        slug: &c.slug,
        description: None,
        output_locale: None,
        template_origin: None,
    };
    if !new.is_valid() {
        return Err("SLUG_INVALID");
    }
    if c.description.len() > 8000 || !matches!(c.output_locale.as_str(), "en" | "id") {
        return Err("CONFIGURATION_INVALID");
    }
    if [name, c.description.as_str()]
        .iter()
        .any(|s| crewbit_store::repo::crew_auto::contains_secret(s))
    {
        return Err("SECRET_IN_CONTENT");
    }
    let (action, integration, repo, private) = c.repository.parts();
    if repo.is_some_and(|r| !repository_name(r)) {
        return Err("REPOSITORY_NAME_INVALID");
    }
    // The Crew Member and Skills are recorded as they are; nothing is recruited, granted or added.
    let crew = CrewRepository::get(pool, &session.crew_id)
        .await
        .map_err(|_| "CREW_NOT_FOUND")?;
    let mut skills = Vec::new();
    for skill in &session.skill_ids {
        let s = crew
            .skills
            .iter()
            .find(|s| &s.skill_id == skill && s.enabled)
            .ok_or("SKILL_NOT_ASSIGNED")?;
        skills.push(json!({"id":s.skill_id,"name":s.name,"revision":s.pinned_revision,"digest":s.pinned_digest}));
    }
    let (starting_point, source) = source_of(pool, &session.starting_point).await?;
    let built = plan(
        &brief.brief,
        &brief.owner_sections,
        source.as_ref(),
        &c.output_locale,
    );
    let sections = json!(built.sections);
    let digest = {
        let canonical = json!({
            "session": id, "brief_revision": brief.revision, "name": name, "slug": c.slug,
            "description": c.description, "output_locale": c.output_locale,
            "repository": [action, integration, repo, private],
            "crew": session.crew_id, "skills": skills, "starting_point": starting_point, "sections": sections,
        });
        let mut h = Sha256::new();
        h.update(canonical.to_string().as_bytes());
        format!("{:x}", h.finalize())
    };
    Ok(Prepared {
        template_origin: (starting_point["kind"] == "template")
            .then(|| starting_point["id"].as_str().unwrap_or_default().to_owned()),
        session,
        brief,
        crew_name: crew.member.name,
        skills,
        starting_point,
        sections,
        provenance: json!({"sections": built.provenance, "skipped": built.skipped}),
        skipped: built.skipped,
        digest,
    })
}

async fn record(pool: &SqlitePool, id: &str) -> Result<Option<Provisioning>, &'static str> {
    // ownership first: another owner's draft reads as absent
    DiscoveryRepository::get(pool, OWNER, id)
        .await
        .map_err(|_| "NOT_FOUND")?;
    let mut c = pool.acquire().await.map_err(|_| "INTERNAL")?;
    Repo::by_session(&mut c, id).await.map_err(|_| "INTERNAL")
}

async fn answer(pool: &SqlitePool, id: &str, status: StatusCode, rid: &str) -> Response {
    match record(pool, id).await {
        Ok(found) => (status, Json(json!({"provisioning": found}))).into_response(),
        Err(code) => refuse(code, rid),
    }
}

async fn read(
    State(s): State<ProvisioningRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    answer(s.pool(), &id, StatusCode::OK, &rid.0).await
}

async fn read_by_project(
    State(s): State<ProvisioningRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match Repo::by_project(s.pool(), &project_id).await {
        Ok(found) => Json(json!({"provisioning": found})).into_response(),
        Err(_) => refuse("INTERNAL", &rid.0),
    }
}

async fn preview(
    State(s): State<ProvisioningRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(config): Json<Config>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let p = match prepare(s.pool(), &id, &config).await {
        Ok(p) => p,
        Err(code) => return refuse(code, &rid.0),
    };
    Json(json!({
        "plan_digest": p.digest,
        "brief_revision": p.brief.revision,
        "brief": p.brief.brief,
        "owner_sections": p.brief.owner_sections,
        "crew": {"id": p.session.crew_id, "name": p.crew_name},
        "skills": p.skills,
        "starting_point": p.starting_point,
        "sections": p.sections,
        "provenance": p.provenance["sections"],
        "skipped": p.skipped,
    }))
    .into_response()
}

/// Create the Project, its PRD and the link in one transaction. The draft is the idempotency key: repeating the same
/// confirmation returns the Project already created.
#[allow(clippy::too_many_lines)] // one linear transaction
async fn commit(
    s: &ProvisioningRouteState,
    id: &str,
    body: &ProvisionBody,
    rid: &str,
) -> Result<bool, &'static str> {
    let existing = record(s.pool(), id).await?;
    if let Some(done) = existing {
        return if done.plan_digest == body.plan_digest {
            Ok(false)
        } else {
            Err("ALREADY_PROVISIONED")
        };
    }
    let c = &body.config;
    let (action, integration, repo, private) = c.repository.parts();
    if action == "new" && !body.authorize_external {
        return Err("EXTERNAL_AUTHORIZATION_REQUIRED");
    }
    if let Some(integration) = integration {
        // an unusable integration is refused before anything is written; no other account is substituted
        live_input(&s.integrations, rid, integration, "github")
            .await
            .map_err(|_| "REPOSITORY_INTEGRATION_UNAVAILABLE")?;
    }
    let mut conn = s.pool().acquire().await.map_err(|_| "INTERNAL")?;
    let mut tx = conn
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| "INTERNAL")?;
    // under the write lock: a concurrent request that won is returned, and the draft cannot change while we read it
    if let Some(done) = Repo::by_session(&mut tx, id)
        .await
        .map_err(|_| "INTERNAL")?
    {
        return if done.plan_digest == body.plan_digest {
            Ok(false)
        } else {
            Err("ALREADY_PROVISIONED")
        };
    }
    let active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM discovery_turns WHERE session_id=? AND state IN ('queued','running')",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| "INTERNAL")?;
    if active > 0 {
        return Err("TURN_ACTIVE");
    }
    let p = prepare(s.pool(), id, c).await?;
    if p.digest != body.plan_digest {
        return Err("REVIEW_STALE");
    }
    let new = NewProject {
        name: c.name.trim(),
        slug: &c.slug,
        description: Some(c.description.trim()).filter(|d| !d.is_empty()),
        output_locale: Some(&c.output_locale),
        template_origin: p.template_origin.as_deref(),
    };
    let (project, dir) = create_local(&mut tx, &s.data_dir, &new)
        .await
        .map_err(|e| match e {
            CreateError::Store(StoreError::Conflict(_)) => "SLUG_TAKEN",
            CreateError::Invalid => "SLUG_INVALID",
            _ => "INTERNAL",
        })?;
    let written = async {
        let now = now_ms();
        PrdRepository
            .initialize(
                &mut tx,
                &project.id,
                "Product Requirements",
                &p.sections,
                "generated",
                now,
            )
            .await?;
        Repo::insert(
            &mut tx,
            &NewProvisioning {
                session_id: id,
                project_id: &project.id,
                owner_id: OWNER,
                brief_revision: p.brief.revision,
                plan_digest: &p.digest,
                crew_id: &p.session.crew_id,
                crew_name: &p.crew_name,
                skills: &json!(p.skills),
                starting_point: &p.starting_point,
                provenance: &p.provenance,
                repo_action: action,
                repo_integration_id: integration,
                repo_full_name: repo,
                repo_private: private,
                now,
            },
        )
        .await?;
        EventsRepository
            .append_audit(
                &mut tx,
                OWNER,
                OWNER,
                "projects",
                "project.provision",
                Some(&project.id),
                "ok",
                Some(&json!({"discovery_session": id, "brief_revision": p.brief.revision, "repository": action})),
                rid,
                now,
            )
            .await
    }
    .await;
    if written.is_err() || tx.commit().await.is_err() {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return Err("INTERNAL");
    }
    Ok(true)
}

async fn provision(
    State(s): State<ProvisioningRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<ProvisionBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    if !body.confirm {
        return refuse("CONFIRMATION_REQUIRED", &rid.0);
    }
    match commit(&s, &id, &body, &rid.0).await {
        Ok(true) => answer(s.pool(), &id, StatusCode::CREATED, &rid.0).await,
        Ok(false) => answer(s.pool(), &id, StatusCode::OK, &rid.0).await,
        Err(code) => refuse(code, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    /// First attempt, or a retry after a known refusal.
    Run,
    /// Read GitHub to learn what an interrupted or ambiguous attempt did. Never writes externally.
    Reconcile,
    /// Link an existing repository the owner names.
    Adopt,
    /// Keep the Project local only.
    Skip,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepBody {
    step: Step,
    #[serde(default)]
    full_name: Option<String>,
    confirm: bool,
}

fn facts(r: &github_ops::Repository) -> Value {
    json!({"id": r.id, "full_name": r.full_name, "private": r.private, "default_branch": r.default_branch, "can_push": r.can_push})
}

/// Record the verified repository as the Project's SCM connection. Branch policy is not verified here.
async fn link(
    pool: &SqlitePool,
    record: &Provisioning,
    repo: &github_ops::Repository,
    actor: &str,
) -> Result<(), StoreError> {
    let Some((owner_name, name)) = repo.full_name.split_once('/') else {
        return Err(StoreError::Invalid("repository".into()));
    };
    let mut conn = pool.acquire().await?;
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    let now = now_ms();
    crewbit_store::repo::ScmRepository
        .upsert_connection(
            &mut tx,
            &format!("scm_{}", uuid::Uuid::new_v4().simple()),
            &record.project_id,
            owner_name,
            name,
            actor,
            &repo.default_branch,
            false,
            now,
        )
        .await?;
    sqlx::query("UPDATE scm_connections SET repository_id=?,verified_at=NULL WHERE project_id=?")
        .bind(repo.id)
        .bind(&record.project_id)
        .execute(&mut *tx)
        .await?;
    let project = ProjectRepository
        .get_by_id(&mut tx, &record.project_id)
        .await?;
    ProjectRepository
        .set_scm_state(
            &mut tx,
            &project.id,
            ScmState::Pending,
            project.row_version,
            now,
        )
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn audit(
    pool: &SqlitePool,
    project: &str,
    action: &str,
    result: &str,
    detail: &Value,
    rid: &str,
) {
    if let Ok(mut c) = pool.acquire().await
        && let Err(error) = EventsRepository
            .append_audit(
                &mut c,
                OWNER,
                OWNER,
                "projects",
                action,
                Some(project),
                result,
                Some(detail),
                rid,
                now_ms(),
            )
            .await
    {
        tracing::warn!(error = ?error, "repository provisioning audit failed");
    }
}

/// The external part of one step, after `running` has been persisted. Returns the state to store.
async fn attempt(
    s: &ProvisioningRouteState,
    record: &Provisioning,
    step: &Step,
    target: &str,
    rid: &str,
) -> (&'static str, Option<&'static str>, Option<Value>) {
    // what "nothing learned" means: a read leaves the previous doubt in place
    let unresolved = if matches!(step, Step::Reconcile) {
        "unknown"
    } else {
        "failed"
    };
    let integration = record.repo_integration_id.as_deref().unwrap_or_default();
    let Ok(input) = live_input(&s.integrations, rid, integration, "github").await else {
        return (unresolved, Some("REPOSITORY_INTEGRATION_UNAVAILABLE"), None);
    };
    let Ok(_permit) = s.integrations.gate.acquire().await else {
        return (unresolved, Some("INTERNAL"), None);
    };
    let actor = match github_ops::actor(&input).await {
        Ok(a) => a,
        Err(e) => return (unresolved, Some(e), None),
    };
    let found = if record.repo_action == "new" && matches!(step, Step::Run) {
        // A new repository is never assumed: a name already taken is the owner's decision, not ours.
        match github_ops::create_repository(&input, target, record.repo_private).await {
            github_ops::Created::Done(repo) => {
                audit(
                    s.pool(),
                    &record.project_id,
                    "github.repository.create",
                    "ok",
                    &facts(&repo),
                    rid,
                )
                .await;
                repo
            }
            github_ops::Created::Refused(code) => return ("failed", Some(code), None),
            github_ops::Created::Unknown(code) => {
                audit(
                    s.pool(),
                    &record.project_id,
                    "github.repository.create",
                    "unknown",
                    &json!({"full_name": target, "code": code}),
                    rid,
                )
                .await;
                // reconcile at once by reading; the outcome is still the owner's to review
                return match github_ops::repository(&input, target).await {
                    Ok(Some(repo)) => (
                        "review",
                        Some("OUTCOME_UNKNOWN_REPOSITORY_EXISTS"),
                        Some(facts(&repo)),
                    ),
                    Ok(None) => ("failed", Some("NOT_CREATED"), None),
                    Err(_) => ("unknown", Some(code), None),
                };
            }
        }
    } else {
        match github_ops::repository(&input, target).await {
            Ok(Some(repo)) => {
                // an interrupted creation found on GitHub is shown to the owner, who links it explicitly
                if record.repo_action == "new" && matches!(step, Step::Reconcile) {
                    return (
                        "review",
                        Some("OUTCOME_UNKNOWN_REPOSITORY_EXISTS"),
                        Some(facts(&repo)),
                    );
                }
                repo
            }
            Ok(None) => {
                return (
                    "failed",
                    Some(
                        if record.repo_action == "new" && matches!(step, Step::Reconcile) {
                            "NOT_CREATED"
                        } else {
                            "NOT_FOUND"
                        },
                    ),
                    None,
                );
            }
            Err(e) => return (unresolved, Some(e), None),
        }
    };
    if !found.can_push {
        return ("failed", Some("FORBIDDEN"), Some(facts(&found)));
    }
    match link(s.pool(), record, &found, &actor).await {
        Ok(()) => ("linked", None, Some(facts(&found))),
        Err(error) => {
            tracing::warn!(error = ?error, "repository link could not be recorded");
            ("unknown", Some("LOCAL_RECORD_FAILED"), Some(facts(&found)))
        }
    }
}

async fn repository_step(
    State(s): State<ProvisioningRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<StepBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    if !body.confirm {
        return refuse("CONFIRMATION_REQUIRED", &rid.0);
    }
    let found = match record(s.pool(), &id).await {
        Ok(Some(r)) => r,
        Ok(None) => return refuse("NOT_FOUND", &rid.0),
        Err(code) => return refuse(code, &rid.0),
    };
    let state = found.repo_state.clone();
    // a repeated request after success changes nothing
    if state == "linked" || state == "none" {
        return answer(s.pool(), &id, StatusCode::OK, &rid.0).await;
    }
    let allowed = match body.step {
        Step::Run => {
            state == "pending"
                || state == "failed"
                // reading an existing repository again is always safe
                || (state == "unknown" && found.repo_action == "existing")
        }
        Step::Reconcile => state == "unknown" || state == "review",
        Step::Adopt => matches!(state.as_str(), "failed" | "unknown" | "review"),
        Step::Skip => matches!(state.as_str(), "pending" | "failed" | "unknown" | "review"),
    };
    if !allowed {
        return refuse("REPOSITORY_ACTION_UNAVAILABLE", &rid.0);
    }
    if matches!(body.step, Step::Skip) {
        if let Err(e) =
            Repo::transition(s.pool(), &id, &state, "skipped", None, None, now_ms()).await
        {
            return refuse(store(&e), &rid.0);
        }
        return answer(s.pool(), &id, StatusCode::OK, &rid.0).await;
    }
    let target = match (&body.step, &body.full_name) {
        (Step::Adopt, Some(name)) if repository_name(name) => name.clone(),
        (Step::Adopt, Some(_)) => return refuse("REPOSITORY_NAME_INVALID", &rid.0),
        _ => found.repo_full_name.clone().unwrap_or_default(),
    };
    if let Err(e) = Repo::transition(s.pool(), &id, &state, "running", None, None, now_ms()).await {
        return refuse(store(&e), &rid.0);
    }
    // Detached from the request: a client that goes away cannot cancel an external write half way.
    let task = {
        let (s, id, rid) = (s.clone(), id.clone(), rid.0.clone());
        tokio::spawn(async move {
            let (next, error, facts) = attempt(&s, &found, &body.step, &target, &rid).await;
            if next == "linked"
                && found.repo_full_name.as_deref() != Some(target.as_str())
                && let Err(error) = Repo::retarget(s.pool(), &id, &target).await
            {
                tracing::warn!(error = ?error, "repository target could not be recorded");
            }
            Repo::transition(
                s.pool(),
                &id,
                "running",
                next,
                error,
                facts.as_ref(),
                now_ms(),
            )
            .await
        })
    };
    if !matches!(task.await, Ok(Ok(()))) {
        return refuse("INTERNAL", &rid.0);
    }
    answer(s.pool(), &id, StatusCode::OK, &rid.0).await
}
