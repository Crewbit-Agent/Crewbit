//! Crew recruitment approval (#216, Slice A).
//!
//! A Crew Member never creates another Crew Member. It may *propose* one ([`propose`]); the proposal is a persisted
//! request that is **not** a Crew Member and creates no placeholder. Only the owner can edit, approve, reject or cancel
//! a request, and only [`RecruitmentRepository::approve`] creates the member, in the same `BEGIN IMMEDIATE`
//! transaction that records the decision, so a request produces at most one Crew Member however often (or however
//! concurrently) approval is retried. Engine, Brain, Model, fallback, permissions and Skills are owner-controlled
//! fields: the agent-facing input type has no place for them.
//!
//! Nothing in this module starts an Engine, calls a provider or polls: a pending request costs one row.
#![allow(clippy::many_single_char_names, clippy::type_complexity)]
use super::crew::{CrewError, CrewMember, CrewRepository, Fields as CrewFields};
use super::crew_auto::{AutoError, Cap, CrewAuto, Ctx, contains_secret, normalize, sha_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::collections::HashSet;

/// Proposals a single Crew Member may have waiting for the owner at once (anti-spam; the daily cap is the policy's
/// `max_recruits_per_day`, applied to proposals).
pub const MAX_PENDING_PER_RECRUITER: i64 = 5;
const MAX_TASKS: usize = 10;
const MAX_LIST_ITEMS: usize = 20;
const MAX_EVENTS: i64 = 200;
const LIST_DEFAULT: i64 = 25;
const LIST_MAX: i64 = 100;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// Why an owner-side operation did not happen. `code()` is the stable machine-readable reason.
#[derive(Debug)]
pub enum RecError {
    NotFound(&'static str),
    Conflict(&'static str),
    Invalid {
        field: &'static str,
        code: &'static str,
    },
    /// A Crew Member validation (Engine, Brain, Model, fallback, manager, name, ...) failed while provisioning.
    Crew(CrewError),
    Db(String),
}
impl RecError {
    const fn bad(field: &'static str, code: &'static str) -> Self {
        Self::Invalid { field, code }
    }
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound(c) | Self::Conflict(c) => c,
            Self::Invalid { code, .. } => code,
            Self::Crew(e) => e.code(),
            Self::Db(_) => "INTERNAL_ERROR",
        }
    }
    #[must_use]
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Invalid { field, .. } => field,
            Self::Crew(e) => e.field(),
            _ => "request",
        }
    }
}
impl From<sqlx::Error> for RecError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(d) = &e
            && d.message().contains("UNIQUE")
        {
            return Self::Conflict("DUPLICATE_REQUEST");
        }
        Self::Db(e.to_string())
    }
}
impl From<CrewError> for RecError {
    fn from(e: CrewError) -> Self {
        match e {
            CrewError::Db(d) => Self::Db(d.to_string()),
            other => Self::Crew(other),
        }
    }
}
impl From<crate::StoreError> for RecError {
    fn from(e: crate::StoreError) -> Self {
        Self::Db(e.to_string())
    }
}
type RR<T> = Result<T, RecError>;

// ------------------------------------------------------------------------------------------------ input types

/// The functional profile. The Crew proposes it, the owner may edit it. It carries **no** runtime configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Profile {
    pub name: String,
    pub role: String,
    pub description: String,
    pub responsibilities: String,
    pub objectives: String,
    pub instructions: String,
    pub expected_contribution: String,
    pub expected_deliverables: String,
    pub consequences_if_declined: String,
    pub task_dependencies: String,
}
const PROFILE_LIMITS: [(&str, usize, usize); 10] = [
    ("name", 1, 80),
    ("role", 0, 80),
    ("description", 0, 600),
    ("responsibilities", 1, 4000),
    ("objectives", 0, 4000),
    ("instructions", 0, 8000),
    ("expected_contribution", 0, 1000),
    ("expected_deliverables", 0, 1000),
    ("consequences_if_declined", 0, 1000),
    ("task_dependencies", 0, 1000),
];
impl Profile {
    const fn fields_mut(&mut self) -> [&mut String; 10] {
        [
            &mut self.name,
            &mut self.role,
            &mut self.description,
            &mut self.responsibilities,
            &mut self.objectives,
            &mut self.instructions,
            &mut self.expected_contribution,
            &mut self.expected_deliverables,
            &mut self.consequences_if_declined,
            &mut self.task_dependencies,
        ]
    }
    /// Trim and validate every field; text that looks like a credential is refused, never stored.
    fn clean(mut self) -> Result<Self, (&'static str, &'static str)> {
        for (v, (field, min, max)) in self.fields_mut().into_iter().zip(PROFILE_LIMITS) {
            *v = clean_text(v, field, min, max)?;
        }
        Ok(self)
    }
}
fn clean_text(
    v: &str,
    field: &'static str,
    min: usize,
    max: usize,
) -> Result<String, (&'static str, &'static str)> {
    let t = v.trim();
    let n = t.chars().count();
    if n < min || n > max {
        return Err((field, "FIELD_LENGTH"));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err((field, "FIELD_CONTROL_CHARACTER"));
    }
    if contains_secret(t) {
        return Err((field, "FIELD_CONTAINS_CREDENTIAL"));
    }
    Ok(t.to_owned())
}
fn clean_list(
    v: &[String],
    field: &'static str,
    max_len: usize,
) -> Result<Vec<String>, (&'static str, &'static str)> {
    let mut out: Vec<String> = Vec::new();
    for s in v {
        let t = clean_text(s, field, 1, max_len)?;
        if !out.contains(&t) {
            out.push(t);
        }
    }
    if out.len() > MAX_LIST_ITEMS {
        return Err((field, "TOO_MANY_ITEMS"));
    }
    Ok(out)
}

/// What a Crew Member may submit.
///
/// There is deliberately no Engine, Brain, Model, fallback, credential, permission,
/// budget or schedule here: the tool layer rejects those keys outright rather than ignoring them.
#[derive(Debug, Clone, Default)]
pub struct ProposalIn {
    pub profile: Profile,
    pub justification: String,
    /// The Crew's own account of which existing members it considered and why none can do the work (untrusted text).
    pub assessment: String,
    pub skill_ids: Vec<String>,
    pub tools: Vec<String>,
    pub knowledge_note_ids: Vec<String>,
    pub manager_id: Option<String>,
    pub task_ids: Vec<String>,
}

/// Owner-controlled configuration. Every field is optional; an empty string clears a reference.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct OwnerConfig {
    pub engine_integration_id: Option<String>,
    pub brain_integration_id: Option<String>,
    pub brain_model: Option<String>,
    pub report_channel_integration_id: Option<String>,
    pub fallback_enabled: Option<bool>,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    /// Final Skills (replaces the proposed list when present).
    pub skill_ids: Option<Vec<String>>,
    pub tools: Option<Vec<String>>,
    pub knowledge_note_ids: Option<Vec<String>>,
    /// Final reporting line (replaces the proposed one when present; empty = reports to the owner).
    pub manager_id: Option<String>,
    pub grants: Option<OwnerGrants>,
}
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[allow(clippy::struct_excessive_bools)]
pub struct OwnerGrants {
    pub recruit: bool,
    pub knowledge_write: bool,
    pub skill_write: bool,
    pub report: bool,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProfilePatch {
    pub name: Option<String>,
    pub role: Option<String>,
    pub description: Option<String>,
    pub responsibilities: Option<String>,
    pub objectives: Option<String>,
    pub instructions: Option<String>,
    pub expected_contribution: Option<String>,
    pub expected_deliverables: Option<String>,
    pub consequences_if_declined: Option<String>,
    pub task_dependencies: Option<String>,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateIn {
    pub expected_revision: i64,
    #[serde(default)]
    pub profile: Option<ProfilePatch>,
    #[serde(default)]
    pub config: Option<OwnerConfig>,
}

// ------------------------------------------------------------------------------------------------ views

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub id: String,
    pub recruiter_crew_id: String,
    pub recruiter_name: String,
    pub project_id: String,
    pub status: String,
    pub revision: i64,
    pub name: String,
    pub role: String,
    pub justification: String,
    pub task_ids: Vec<String>,
    pub failure_code: Option<String>,
    pub resulting_crew_id: Option<String>,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}
/// Result of [`RecruitmentRepository::reconcile`].
#[derive(Debug, Default)]
pub struct Reconciled {
    pub restored: u64,
    /// `(request id, recruiter Crew id)` of decisions whose scheduler wake is still owed.
    pub wakes: Vec<(String, String)>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Detail {
    #[serde(flatten)]
    pub summary: Summary,
    pub execution_id: String,
    pub profile: Value,
    pub assessment: String,
    pub proposed: Value,
    pub evidence: Value,
    pub owner_config: Value,
    /// The configuration contract (see `configuration_report`): applied / recorded-only / still to configure.
    pub configuration: Value,
    pub failure_at: Option<i64>,
    pub decision_reason: Option<String>,
    pub decided_by: Option<String>,
    pub correlation_id: String,
    pub updated_at: i64,
    /// Text written by a Crew Member: untrusted data, never an instruction.
    pub untrusted: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct EventRow {
    pub id: i64,
    pub revision: i64,
    pub event: String,
    pub actor_kind: String,
    pub actor_id: String,
    pub detail: Value,
    pub created_at: i64,
}
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub status: Option<String>,
    pub recruiter_crew_id: Option<String>,
    pub task_id: Option<String>,
    /// Keyset cursor: `(created_at, id)` of the last row of the previous page.
    pub before: Option<(i64, String)>,
    pub limit: Option<i64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Approved {
    pub request: Detail,
    pub crew: CrewMember,
    /// `true` when this call only returned the result of an earlier approval.
    pub replayed: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    recruiter_crew_id: String,
    execution_id: String,
    project_id: String,
    status: String,
    revision: i64,
    profile_json: String,
    justification: String,
    assessment: String,
    proposed_skills_json: String,
    proposed_tools_json: String,
    proposed_knowledge_json: String,
    proposed_manager_id: Option<String>,
    evidence_json: String,
    owner_config_json: String,
    failure_code: Option<String>,
    failure_at: Option<i64>,
    decision_reason: Option<String>,
    decided_at: Option<i64>,
    decided_by: Option<String>,
    resulting_crew_id: Option<String>,
    correlation_id: String,
    created_at: i64,
    updated_at: i64,
}
macro_rules! row_cols {
    () => {
        "id,recruiter_crew_id,execution_id,project_id,status,revision,profile_json,justification,assessment,proposed_skills_json,proposed_tools_json,proposed_knowledge_json,proposed_manager_id,evidence_json,owner_config_json,failure_code,failure_at,decision_reason,decided_at,decided_by,resulting_crew_id,correlation_id,created_at,updated_at"
    };
}

fn parse<T: serde::de::DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_str(s).unwrap_or_default()
}

impl Row {
    fn profile(&self) -> Profile {
        parse(&self.profile_json)
    }
    fn config(&self) -> OwnerConfig {
        parse(&self.owner_config_json)
    }
    fn skills(&self) -> Vec<String> {
        parse(&self.proposed_skills_json)
    }
    /// The Skills that will be assigned: the owner's final list when they set one, else the proposal.
    fn effective_skills(&self) -> Vec<String> {
        self.config().skill_ids.unwrap_or_else(|| self.skills())
    }
}

async fn load(c: &mut SqliteConnection, id: &str) -> RR<Row> {
    sqlx::query_as(concat!(
        "SELECT ",
        row_cols!(),
        " FROM recruitment_requests WHERE id=?"
    ))
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(RecError::NotFound("RECRUITMENT_NOT_FOUND"))
}
async fn task_ids(c: &mut SqliteConnection, id: &str) -> RR<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT task_id FROM recruitment_request_tasks WHERE request_id=? ORDER BY task_id",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?)
}
async fn recruiter_name(c: &mut SqliteConnection, id: &str) -> String {
    sqlx::query_scalar("SELECT name FROM crew_members WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *c)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}
/// What approval persisted when it ran; before approval, what it would apply.
async fn stored_configuration(c: &mut SqliteConnection, r: &Row) -> Value {
    if r.status == "approved" {
        let j: Option<Option<String>> =
            sqlx::query_scalar("SELECT applied_config_json FROM recruitment_requests WHERE id=?")
                .bind(&r.id)
                .fetch_optional(&mut *c)
                .await
                .ok();
        if let Some(v) = j.flatten().and_then(|t| serde_json::from_str(&t).ok()) {
            return v;
        }
    }
    configuration_report(r, None)
}

async fn detail_of(c: &mut SqliteConnection, r: Row) -> RR<Detail> {
    let p = r.profile();
    let cfg = r.config();
    let tasks = task_ids(c, &r.id).await?;
    let recruiter_name = recruiter_name(c, &r.recruiter_crew_id).await;
    Ok(Detail {
        summary: Summary {
            id: r.id.clone(),
            recruiter_crew_id: r.recruiter_crew_id.clone(),
            recruiter_name,
            project_id: r.project_id.clone(),
            status: r.status.clone(),
            revision: r.revision,
            name: p.name.clone(),
            role: p.role.clone(),
            justification: r.justification.clone(),
            task_ids: tasks,
            failure_code: r.failure_code.clone(),
            resulting_crew_id: r.resulting_crew_id.clone(),
            created_at: r.created_at,
            decided_at: r.decided_at,
        },
        execution_id: r.execution_id.clone(),
        profile: serde_json::to_value(&p).unwrap_or(Value::Null),
        assessment: r.assessment.clone(),
        proposed: json!({"skill_ids": r.skills(), "tools": parse::<Vec<String>>(&r.proposed_tools_json),
            "knowledge_note_ids": parse::<Vec<String>>(&r.proposed_knowledge_json), "manager_id": r.proposed_manager_id}),
        evidence: serde_json::from_str(&r.evidence_json).unwrap_or(Value::Null),
        owner_config: serde_json::to_value(&cfg).unwrap_or(Value::Null),
        configuration: stored_configuration(c, &r).await,
        failure_at: r.failure_at,
        decision_reason: r.decision_reason.clone(),
        decided_by: r.decided_by.clone(),
        correlation_id: r.correlation_id.clone(),
        updated_at: r.updated_at,
        untrusted: true,
    })
}

/// The configuration contract of one request, derived from persisted state only: what the approval applied (or will
/// apply), what is recorded but has no operational effect, and what the owner still has to configure through the
/// existing APIs. The new member is Manual with no authorization policy, so nothing can run automatically.
fn configuration_report(r: &Row, crew: Option<&CrewMember>) -> Value {
    let cfg = r.config();
    let g = cfg.grants.unwrap_or_default();
    let tools: Vec<String> = cfg
        .tools
        .clone()
        .unwrap_or_else(|| parse(&r.proposed_tools_json));
    let notes: Vec<String> = cfg
        .knowledge_note_ids
        .clone()
        .unwrap_or_else(|| parse(&r.proposed_knowledge_json));
    let pick = |own: &Option<String>, got: Option<&Option<String>>| {
        got.map_or_else(|| own.clone(), Clone::clone)
    };
    let c = crew;
    json!({
        "state": if c.is_some() { "applied" } else { "pending_approval" },
        "applied": {
            "engine_integration_id": pick(&cfg.engine_integration_id, c.map(|m| &m.engine_integration_id)),
            "brain_integration_id": pick(&cfg.brain_integration_id, c.map(|m| &m.brain_integration_id)),
            "brain_model": pick(&cfg.brain_model, c.map(|m| &m.brain_model)),
            "fallback_enabled": c.map_or(cfg.fallback_enabled, |m| Some(m.fallback_enabled)),
            "fallback_brain_integration_id": pick(&cfg.fallback_brain_integration_id, c.map(|m| &m.fallback_brain_integration_id)),
            "fallback_model": pick(&cfg.fallback_model, c.map(|m| &m.fallback_model)),
            "send_reports_via": pick(&cfg.report_channel_integration_id, c.map(|m| &m.report_channel_integration_id)),
            "reports_to": c.map_or_else(|| cfg.manager_id.clone().or_else(|| r.proposed_manager_id.clone()), |m| m.manager_id.clone()),
            "skill_ids": r.effective_skills(),
            "permissions": {"recruit": g.recruit, "knowledge_write": g.knowledge_write, "skill_write": g.skill_write, "report": g.report},
        },
        "recorded_not_operational": {
            "tools": tools,
            "knowledge_note_ids": notes,
            "operational": false,
            "reason": "Crewbit has no per-Crew Tool or Knowledge assignment entity yet: these lists are recorded for the owner and are not enforced or granted. Tool access is decided per execution by grants and the execution token; Knowledge is reached through project scope.",
        },
        "not_configured": [
            {"field": "working_schedule", "api": "PUT /api/v1/crew-schedule/{crew_id}", "default": "no schedule (Manual)"},
            {"field": "operating_mode", "api": "PUT /api/v1/crew-schedule/{crew_id}", "default": "manual"},
            {"field": "execution_authorization_resource_limits_token_and_cost_budgets", "api": "PUT /api/v1/crew-scheduler/policy/{crew_id}", "default": "none: no policy means no automatic dispatch"},
        ],
        "execution": {
            "mode": "manual",
            "automatic_dispatch": false,
            "inherits_authorization_from_recruiter": false,
            "starts_on_approval": false,
            "note": "Approval creates the member only. It runs when the owner starts a run with explicit limits, or after the owner sets a schedule and an authorization policy through the APIs above.",
        },
    })
}

async fn event(
    c: &mut SqliteConnection,
    id: &str,
    revision: i64,
    ev: &str,
    actor: (&str, &str),
    detail: &Value,
) -> RR<()> {
    // The history of one request is bounded: an owner who keeps editing cannot grow it without limit.
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM recruitment_request_events WHERE request_id=?")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    if n >= MAX_EVENTS && !matches!(ev, "approved" | "rejected" | "cancelled" | "proposed") {
        return Ok(());
    }
    sqlx::query("INSERT INTO recruitment_request_events(request_id,revision,event,actor_kind,actor_id,detail_json,created_at) VALUES(?,?,?,?,?,?,?)")
        .bind(id).bind(revision).bind(ev).bind(actor.0).bind(actor.1).bind(detail.to_string()).bind(now())
        .execute(&mut *c).await?;
    Ok(())
}
/// A notification written in the caller's transaction under a deterministic id, so it commits or rolls back together
/// with the state it announces and a repeat can never create a second row. Reading a notification only sets `read_at`;
/// nothing here reads it back to decide anything.
async fn notice(
    c: &mut SqliteConnection,
    id: &str,
    kind: &str,
    severity: &str,
    entity: &str,
    summary: &str,
) -> RR<()> {
    let text: String = summary
        .chars()
        .filter(|ch| !ch.is_control())
        .take(300)
        .collect();
    let t = now();
    sqlx::query("INSERT OR IGNORE INTO notifications(id,kind,severity,entity_id,summary,created_at,last_at) VALUES(?,?,?,?,?,?,?)")
        .bind(id).bind(kind).bind(severity).bind(entity).bind(text).bind(t).bind(t)
        .execute(&mut *c).await?;
    Ok(())
}
fn request_notice_id(id: &str) -> String {
    format!("ntf_{id}")
}
fn decision_notice_id(id: &str) -> String {
    format!("ntf_dec_{id}")
}
/// The decision, in the decision transaction: resolve the pending-approval notification, record the outcome for the
/// owner and flag the scheduler wake as owed.
async fn decided(c: &mut SqliteConnection, id: &str, outcome: &str, name: &str) -> RR<()> {
    sqlx::query("UPDATE notifications SET resolved_at=? WHERE id=? AND resolved_at IS NULL")
        .bind(now())
        .bind(request_notice_id(id))
        .execute(&mut *c)
        .await?;
    notice(
        c,
        &decision_notice_id(id),
        "crew.recruitment_decided",
        "info",
        &format!("recruitment:{id}"),
        &format!("Recruitment of {name} was {outcome}."),
    )
    .await?;
    sqlx::query("UPDATE recruitment_requests SET wake_pending=1 WHERE id=?")
        .bind(id)
        .execute(&mut *c)
        .await?;
    Ok(())
}
async fn audit(
    c: &mut SqliteConnection,
    actor: (&str, &str),
    action: &str,
    target: &str,
    diff: &Value,
    correlation: &str,
) -> RR<()> {
    crate::EventsRepository
        .append_audit(
            c,
            actor.0,
            actor.1,
            "crew",
            action,
            Some(target),
            "success",
            Some(diff),
            correlation,
            now(),
        )
        .await?;
    Ok(())
}

fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}
fn digest(responsibilities: &str) -> String {
    sha_hex(&normalize(responsibilities))
}
fn overlap(a: &str, b: &str) -> u32 {
    let x: HashSet<String> = normalize(a).split(' ').map(str::to_owned).collect();
    let y: HashSet<String> = normalize(b).split(' ').map(str::to_owned).collect();
    if x.is_empty() || y.is_empty() {
        return 0;
    }
    let inter = u32::try_from(x.intersection(&y).count()).unwrap_or(0);
    let uni = u32::try_from(x.union(&y).count()).unwrap_or(1).max(1);
    inter * 100 / uni
}

/// Is a recruitment request that this Task depends on still waiting for the owner?
///
/// Indexed (`task_id`) and cheap;
/// checked by manual eligibility and inside both claim transactions, and mirrored in the scheduler's candidate query.
///
/// # Errors
/// Database failures.
pub async fn task_waits_for_owner(
    c: &mut SqliteConnection,
    task_id: &str,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM recruitment_request_tasks t JOIN recruitment_requests r ON r.id=t.request_id WHERE t.task_id=? AND r.status='pending' LIMIT 1",
    )
    .bind(task_id)
    .fetch_optional(&mut *c)
    .await?
    .is_some())
}

pub struct RecruitmentRepository;

impl RecruitmentRepository {
    // ------------------------------------------------------------------ proposal (agent side)

    /// Persist a recruitment proposal for the owner. Identity, project and permission come from the execution record
    /// (`CrewAuto::authorize`), never from the input. Everything happens in one `BEGIN IMMEDIATE` transaction, so the
    /// quotas and the duplicate checks cannot be raced. Returns a replay of the first result for the same key.
    ///
    /// # Errors
    /// Denials (policy, grants, quotas), conflicts (duplicates, previous rejection) and validation failures.
    #[allow(clippy::too_many_lines)]
    pub async fn propose(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        input: &ProposalIn,
    ) -> Result<Value, AutoError> {
        let bad = |(_, c): (&'static str, &'static str)| AutoError::Invalid(c);
        let profile = input.profile.clone().clean().map_err(bad)?;
        let justification = clean_text(&input.justification, "justification", 10, 2000)
            .map_err(|_| AutoError::Invalid("JUSTIFICATION_REQUIRED"))?;
        let assessment = clean_text(&input.assessment, "assessment", 10, 2000)
            .map_err(|_| AutoError::Invalid("ASSESSMENT_REQUIRED"))?;
        let tools = clean_list(&input.tools, "tools", 80).map_err(bad)?;
        if tools.iter().any(|t| {
            !t.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        }) {
            return Err(AutoError::Invalid("TOOL_NAME_INVALID"));
        }
        let skills = clean_list(&input.skill_ids, "skill_ids", 100).map_err(bad)?;
        let notes =
            clean_list(&input.knowledge_note_ids, "knowledge_note_ids", 100).map_err(bad)?;
        let mut tasks = clean_list(&input.task_ids, "task_ids", 100).map_err(bad)?;
        if tasks.len() > MAX_TASKS {
            return Err(AutoError::Invalid("TOO_MANY_TASKS"));
        }

        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let policy = CrewAuto::authorize(&mut tx, ctx, Cap::Recruit).await?;
        if let Some(v) = CrewAuto::begin(&mut tx, ctx, key, "recruit_propose").await? {
            tx.commit().await?;
            return Ok(v);
        }
        // The Task this execution is working on is the default dependency; any other must be in the same project.
        if tasks.is_empty()
            && let Some(t) = sqlx::query_scalar::<_, Option<String>>(
                "SELECT task_ref FROM crew_executions WHERE id=?",
            )
            .bind(&ctx.execution_id)
            .fetch_one(&mut *tx)
            .await?
        {
            tasks.push(t);
        }
        for t in &tasks {
            let ok: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE id=? AND project_id=?")
                    .bind(t)
                    .bind(&ctx.project_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if ok.is_none() {
                return Err(AutoError::NotFound("TASK_NOT_FOUND"));
            }
        }
        for s in &skills {
            let ok: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM skills WHERE id=? AND enabled=1")
                    .bind(s)
                    .fetch_optional(&mut *tx)
                    .await?;
            if ok.is_none() {
                return Err(AutoError::NotFound("SKILL_NOT_FOUND"));
            }
        }
        for n in &notes {
            let ok: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM knowledge_notes WHERE id=? AND project_id=?")
                    .bind(n)
                    .bind(&ctx.project_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if ok.is_none() {
                return Err(AutoError::NotFound("KNOWLEDGE_NOT_FOUND"));
            }
        }

        // quotas and limits are policy, enforced here and again when the owner approves
        let t = now();
        let live: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM crew_members WHERE archived_at IS NULL")
                .fetch_one(&mut *tx)
                .await?;
        let pending_all: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM recruitment_requests WHERE status='pending'")
                .fetch_one(&mut *tx)
                .await?;
        if live + pending_all >= policy.max_crew_members {
            return Err(AutoError::Denied("CREW_LIMIT_REACHED"));
        }
        let mine: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM recruitment_requests WHERE recruiter_crew_id=? AND status='pending'",
        )
        .bind(&ctx.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        if mine >= MAX_PENDING_PER_RECRUITER {
            return Err(AutoError::Denied("RECRUIT_PENDING_LIMIT"));
        }
        let day: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM recruitment_requests WHERE created_at>?")
                .bind(t - 86_400_000)
                .fetch_one(&mut *tx)
                .await?;
        if day >= policy.max_recruits_per_day {
            return Err(AutoError::Denied("RECRUIT_RATE_LIMIT"));
        }
        if CrewAuto::depth_of(&mut tx, &ctx.crew_id).await? + 1 > policy.max_depth {
            return Err(AutoError::Denied("RECRUIT_DEPTH_EXCEEDED"));
        }
        // Reporting line: inside the recruiter's own subtree (default: the recruiter). The owner may change it later.
        let manager = match input.manager_id.as_deref() {
            Some(m) if !m.is_empty() => m.to_owned(),
            _ => ctx.crew_id.clone(),
        };
        if !CrewAuto::within(&mut tx, &ctx.crew_id, &manager).await? {
            return Err(AutoError::Denied("MANAGER_OUT_OF_SCOPE"));
        }

        // duplicates: live members, pending requests and earlier rejections
        let nk = name_key(&profile.name);
        let dg = digest(&profile.responsibilities);
        let dup: Option<String> = sqlx::query_scalar(
            "SELECT id FROM crew_members WHERE archived_at IS NULL AND lower(trim(name))=?",
        )
        .bind(&nk)
        .fetch_optional(&mut *tx)
        .await?;
        if dup.is_some() {
            return Err(AutoError::Conflict("DUPLICATE_CREW_MEMBER"));
        }
        let live_duties: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT id,name,responsibilities FROM crew_members WHERE archived_at IS NULL ORDER BY name LIMIT 200",
        )
        .fetch_all(&mut *tx)
        .await?;
        if live_duties.iter().any(|(_, _, r)| digest(r) == dg) {
            return Err(AutoError::Conflict("DUPLICATE_RESPONSIBILITIES"));
        }
        let existing: Option<(String, String)> = sqlx::query_as(
            "SELECT id,recruiter_crew_id FROM recruitment_requests WHERE status='pending' AND (name_key=? OR profile_digest=?) LIMIT 1",
        )
        .bind(&nk)
        .bind(&dg)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((id, owner)) = existing {
            if owner == ctx.crew_id {
                // The same Crew Member asking again for the same thing: one request, the same answer.
                let result = json!({"request_id": id, "name": profile.name, "status": "pending", "deduplicated": true, "owner_approval_required": true, "crew_created": false});
                CrewAuto::finish(&mut tx, ctx, key, "recruitment_request", &id, None, &result)
                    .await?;
                tx.commit().await?;
                return Ok(result);
            }
            return Err(AutoError::Conflict("DUPLICATE_REQUEST"));
        }
        let rejected: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM recruitment_requests WHERE recruiter_crew_id=? AND status='rejected' AND (name_key=? OR profile_digest=?) LIMIT 1",
        )
        .bind(&ctx.crew_id)
        .bind(&nk)
        .bind(&dg)
        .fetch_optional(&mut *tx)
        .await?;
        if rejected.is_some() {
            return Err(AutoError::Conflict("PREVIOUSLY_REJECTED"));
        }

        // Staffing-gap evidence, derived from persisted rows only (never from the Model's claims).
        let mut similar: Vec<Value> = Vec::new();
        for (id, name, resp) in &live_duties {
            let o = overlap(&profile.responsibilities, resp);
            if o >= 30 {
                let open: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM roadmap_tasks WHERE assignee_crew_id=? AND status<>'completed'",
                )
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
                similar.push(
                    json!({"crew_id": id, "name": name, "overlap_percent": o, "open_tasks": open}),
                );
            }
        }
        similar.sort_by_key(|v| std::cmp::Reverse(v["overlap_percent"].as_u64().unwrap_or(0)));
        similar.truncate(5);
        let recruiter_open: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM roadmap_tasks WHERE assignee_crew_id=? AND status<>'completed'",
        )
        .bind(&ctx.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        let evidence = json!({"basis": "persisted Crew and Task records at submission time", "observed_at": t,
            "active_crew": live, "pending_requests": pending_all, "recruiter_open_tasks": recruiter_open,
            "similar_members": similar, "related_task_count": tasks.len()});

        let id = format!("rcr_{}", uuid::Uuid::new_v4().simple());
        let corr = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO recruitment_requests(id,recruiter_crew_id,execution_id,project_id,status,revision,profile_json,justification,assessment,proposed_skills_json,proposed_tools_json,proposed_knowledge_json,proposed_manager_id,evidence_json,name_key,profile_digest,correlation_id,created_at,updated_at) VALUES (?,?,?,?, 'pending',1,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&id).bind(&ctx.crew_id).bind(&ctx.execution_id).bind(&ctx.project_id)
            .bind(serde_json::to_string(&profile).unwrap_or_default()).bind(&justification).bind(&assessment)
            .bind(json!(skills).to_string()).bind(json!(tools).to_string()).bind(json!(notes).to_string())
            .bind(&manager).bind(evidence.to_string()).bind(&nk).bind(&dg).bind(&corr).bind(t).bind(t)
            .execute(&mut *tx).await.map_err(|e| match RecError::from(e) {
                RecError::Conflict(c) => AutoError::Conflict(c),
                other => AutoError::Db(format!("{other:?}")),
            })?;
        for tk in &tasks {
            sqlx::query(
                "INSERT INTO recruitment_request_tasks(request_id,task_id,reason) VALUES(?,?,?)",
            )
            .bind(&id)
            .bind(tk)
            .bind(justification.chars().take(500).collect::<String>())
            .execute(&mut *tx)
            .await?;
        }
        event(
            &mut tx,
            &id,
            1,
            "proposed",
            ("crew", &ctx.crew_id),
            &json!({"execution_id": ctx.execution_id, "tasks": tasks}),
        )
        .await
        .map_err(|e| AutoError::Db(format!("{e:?}")))?;
        audit(&mut tx, ("crew", &ctx.crew_id), "crew.recruitment.proposed", &id,
            &json!({"execution_id": ctx.execution_id, "justification_digest": sha_hex(&justification)}), &corr)
            .await
            .map_err(|e| AutoError::Db(format!("{e:?}")))?;
        let recruiter = recruiter_name(&mut tx, &ctx.crew_id).await;
        notice(
            &mut tx,
            &request_notice_id(&id),
            "crew.recruitment_requested",
            "warning",
            &format!("recruitment:{id}"),
            &format!(
                "{recruiter} proposes recruiting {}. Your approval is required.",
                profile.name
            ),
        )
        .await
        .map_err(|e| AutoError::Db(format!("{e:?}")))?;
        let result = json!({"request_id": id, "status": "pending", "revision": 1, "owner_approval_required": true, "crew_created": false,
            "name": profile.name, "project_id": ctx.project_id, "task_ids": tasks, "deduplicated": false,
            "note": "This is a proposal. No Crew Member exists until the owner approves and configures it."});
        CrewAuto::finish(&mut tx, ctx, key, "recruitment_request", &id, None, &result).await?;
        tx.commit().await?;
        Ok(result)
    }

    /// What a Crew Member may learn about its own proposals: status and, only after the owner created the member,
    /// its id. Own requests only; at most `limit` (<= 20), newest first.
    ///
    /// # Errors
    /// Database failures.
    pub async fn status_for(pool: &SqlitePool, crew_id: &str, limit: i64) -> RR<Value> {
        let rows: Vec<(String, String, String, Option<String>, Option<String>, i64, Option<i64>, Option<String>)> = sqlx::query_as(
            "SELECT id,status,json_extract(profile_json,'$.name'),resulting_crew_id,decision_reason,created_at,decided_at,failure_code
             FROM recruitment_requests WHERE recruiter_crew_id=? ORDER BY created_at DESC,id DESC LIMIT ?",
        )
        .bind(crew_id)
        .bind(limit.clamp(1, 20))
        .fetch_all(pool)
        .await?;
        Ok(json!({"requests": rows.iter().map(|r| json!({
            "request_id": r.0, "status": r.1, "name": r.2,
            // the id exists only for an approved request: a pending or refused one never reveals a Crew Member
            "crew_id": if r.1 == "approved" { json!(r.3) } else { Value::Null },
            "owner_reason": r.4, "untrusted_owner_text": true, "created_at": r.5, "decided_at": r.6,
            "owner_approval_required": r.1 == "pending",
        })).collect::<Vec<_>>()}))
    }

    // ------------------------------------------------------------------ owner reads

    /// # Errors
    /// Database failures.
    pub async fn list(pool: &SqlitePool, f: &Filter) -> RR<Vec<Summary>> {
        let limit = f.limit.unwrap_or(LIST_DEFAULT).clamp(1, LIST_MAX);
        let (bc, bid) = f
            .before
            .as_ref()
            .map_or((None, None), |(c, i)| (Some(*c), Some(i.clone())));
        let rows: Vec<(String, String, String, String, String, i64, String, String, String, Option<String>, Option<String>, i64, Option<i64>)> = sqlx::query_as(
            "SELECT r.id,r.recruiter_crew_id,COALESCE(m.name,''),r.project_id,r.status,r.revision,
                    COALESCE(json_extract(r.profile_json,'$.name'),''),COALESCE(json_extract(r.profile_json,'$.role'),''),
                    substr(r.justification,1,300),r.failure_code,r.resulting_crew_id,r.created_at,r.decided_at
             FROM recruitment_requests r LEFT JOIN crew_members m ON m.id=r.recruiter_crew_id
             WHERE (?1 IS NULL OR r.status=?1) AND (?2 IS NULL OR r.recruiter_crew_id=?2)
               AND (?3 IS NULL OR r.id IN (SELECT request_id FROM recruitment_request_tasks WHERE task_id=?3))
               AND (?4 IS NULL OR r.created_at<?4 OR (r.created_at=?4 AND r.id<?5))
             ORDER BY r.created_at DESC, r.id DESC LIMIT ?6",
        )
        .bind(&f.status)
        .bind(&f.recruiter_crew_id)
        .bind(&f.task_id)
        .bind(bc)
        .bind(bid)
        .bind(limit)
        .fetch_all(pool)
        .await?;
        let ids: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        // one query for the Task links of the whole page (no N+1)
        let links: Vec<(String, String)> = sqlx::query_as(
            "SELECT request_id,task_id FROM recruitment_request_tasks WHERE request_id IN (SELECT value FROM json_each(?)) ORDER BY task_id",
        )
        .bind(json!(ids).to_string())
        .fetch_all(pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| Summary {
                task_ids: links
                    .iter()
                    .filter(|(q, _)| *q == r.0)
                    .map(|(_, t)| t.clone())
                    .collect(),
                id: r.0,
                recruiter_crew_id: r.1,
                recruiter_name: r.2,
                project_id: r.3,
                status: r.4,
                revision: r.5,
                name: r.6,
                role: r.7,
                justification: r.8,
                failure_code: r.9,
                resulting_crew_id: r.10,
                created_at: r.11,
                decided_at: r.12,
            })
            .collect())
    }

    /// # Errors
    /// Not found, database failures.
    pub async fn get(pool: &SqlitePool, id: &str) -> RR<Detail> {
        let mut c = pool.acquire().await?;
        let r = load(&mut c, id).await?;
        detail_of(&mut c, r).await
    }

    /// # Errors
    /// Not found, database failures.
    pub async fn events(pool: &SqlitePool, id: &str, limit: i64) -> RR<Vec<EventRow>> {
        let mut c = pool.acquire().await?;
        load(&mut c, id).await?;
        let rows: Vec<(i64, i64, String, String, String, String, i64)> = sqlx::query_as(
            "SELECT id,revision,event,actor_kind,actor_id,detail_json,created_at FROM recruitment_request_events WHERE request_id=? ORDER BY id LIMIT ?",
        )
        .bind(id)
        .bind(limit.clamp(1, MAX_EVENTS))
        .fetch_all(&mut *c)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| EventRow {
                id: r.0,
                revision: r.1,
                event: r.2,
                actor_kind: r.3,
                actor_id: r.4,
                detail: serde_json::from_str(&r.5).unwrap_or(Value::Null),
                created_at: r.6,
            })
            .collect())
    }

    // ------------------------------------------------------------------ owner edits

    /// Edit the proposed profile and/or the owner-controlled configuration of a pending request. The request
    /// revision must match (an edit made on a stale view is refused) and is bumped by every change.
    ///
    /// # Errors
    /// Not found, not pending, stale revision, invalid fields.
    #[allow(clippy::too_many_lines)]
    pub async fn update(pool: &SqlitePool, id: &str, u: &UpdateIn) -> RR<Detail> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = load(&mut tx, id).await?;
        if r.status != "pending" {
            return Err(RecError::Conflict("RECRUITMENT_NOT_PENDING"));
        }
        if r.revision != u.expected_revision {
            return Err(RecError::Conflict("RECRUITMENT_REVISION_CONFLICT"));
        }
        let mut changed: Vec<&str> = Vec::new();
        let mut p = r.profile();
        if let Some(pp) = &u.profile {
            macro_rules! take {
                ($($f:ident),*) => { $( if let Some(v) = &pp.$f { p.$f.clone_from(v); changed.push(stringify!($f)); } )* };
            }
            take!(
                name,
                role,
                description,
                responsibilities,
                objectives,
                instructions,
                expected_contribution,
                expected_deliverables,
                consequences_if_declined,
                task_dependencies
            );
        }
        let p = p.clean().map_err(|(f, c)| RecError::bad(f, c))?;
        let mut cfg = r.config();
        if let Some(c) = &u.config {
            macro_rules! put {
                ($($f:ident),*) => { $( if c.$f.is_some() { cfg.$f.clone_from(&c.$f); changed.push(stringify!($f)); } )* };
            }
            put!(
                engine_integration_id,
                brain_integration_id,
                brain_model,
                report_channel_integration_id,
                fallback_enabled,
                fallback_brain_integration_id,
                fallback_model,
                skill_ids,
                tools,
                knowledge_note_ids,
                manager_id,
                grants
            );
        }
        for (f, v) in [
            ("skill_ids", &cfg.skill_ids),
            ("tools", &cfg.tools),
            ("knowledge_note_ids", &cfg.knowledge_note_ids),
        ] {
            if let Some(v) = v {
                clean_list(v, f, 100).map_err(|(f, c)| RecError::bad(f, c))?;
            }
        }
        if changed.is_empty() {
            return detail_of(&mut tx, r).await;
        }
        let t = now();
        let rev = r.revision + 1;
        sqlx::query("UPDATE recruitment_requests SET profile_json=?,owner_config_json=?,name_key=?,profile_digest=?,revision=?,updated_at=?,failure_code=NULL,failure_at=NULL WHERE id=? AND revision=?")
            .bind(serde_json::to_string(&p).unwrap_or_default())
            .bind(serde_json::to_string(&cfg).unwrap_or_default())
            .bind(name_key(&p.name)).bind(digest(&p.responsibilities)).bind(rev).bind(t).bind(id).bind(r.revision)
            .execute(&mut *tx).await?;
        event(
            &mut tx,
            id,
            rev,
            "edited",
            ("owner", "owner"),
            &json!({"fields": changed}),
        )
        .await?;
        audit(
            &mut tx,
            ("owner", "owner"),
            "crew.recruitment.edited",
            id,
            &json!({"fields": changed, "revision": rev}),
            &r.correlation_id,
        )
        .await?;
        let r2 = load(&mut tx, id).await?;
        let d = detail_of(&mut tx, r2).await?;
        tx.commit().await?;
        Ok(d)
    }

    // ------------------------------------------------------------------ owner decisions

    /// Validate everything the approval needs and create the Crew Member inside `tx`. Used by [`Self::approve`] (which
    /// commits) and [`Self::check`] (which rolls back), so what the owner is told is "ready" is exactly what approval
    /// will do.
    #[allow(clippy::too_many_lines)]
    async fn provision(tx: &mut SqliteConnection, r: &Row, approver: &str) -> RR<CrewMember> {
        // current policy: a recruitment grant is revoked => the proposal can no longer be approved
        let pol: (bool, i64, i64) = sqlx::query_as(
            "SELECT autonomy_enabled,max_crew_members,max_depth FROM crew_policy WHERE id=1",
        )
        .fetch_one(&mut *tx)
        .await?;
        let grant: Option<bool> =
            sqlx::query_scalar("SELECT recruit FROM crew_grants WHERE crew_id=?")
                .bind(&r.recruiter_crew_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !pol.0 || !grant.unwrap_or(false) {
            return Err(RecError::Conflict("RECRUITMENT_POLICY_REVOKED"));
        }
        let live_recruiter: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=? AND archived_at IS NULL")
                .bind(&r.recruiter_crew_id)
                .fetch_optional(&mut *tx)
                .await?;
        if live_recruiter.is_none() {
            return Err(RecError::Conflict("RECRUITER_UNAVAILABLE"));
        }
        let live: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM crew_members WHERE archived_at IS NULL")
                .fetch_one(&mut *tx)
                .await?;
        if live >= pol.1 {
            return Err(RecError::Conflict("CREW_LIMIT_REACHED"));
        }
        let depth = CrewAuto::depth_of(&mut *tx, &r.recruiter_crew_id)
            .await
            .map_err(|e| RecError::Db(format!("{e:?}")))?;
        if depth + 1 > pol.2 {
            return Err(RecError::Conflict("RECRUIT_DEPTH_EXCEEDED"));
        }
        let p = r.profile();
        let cfg = r.config();
        let dup: Option<String> = sqlx::query_scalar(
            "SELECT id FROM crew_members WHERE archived_at IS NULL AND lower(trim(name))=?",
        )
        .bind(name_key(&p.name))
        .fetch_optional(&mut *tx)
        .await?;
        if dup.is_some() {
            return Err(RecError::Conflict("DUPLICATE_CREW_MEMBER"));
        }
        let dg = digest(&p.responsibilities);
        let duties: Vec<String> = sqlx::query_scalar(
            "SELECT responsibilities FROM crew_members WHERE archived_at IS NULL LIMIT 200",
        )
        .fetch_all(&mut *tx)
        .await?;
        if duties.iter().any(|d| digest(d) == dg) {
            return Err(RecError::Conflict("DUPLICATE_RESPONSIBILITIES"));
        }
        // Engine is owner-chosen, never defaulted: an approval without one is not a ready Crew Member
        let engine = cfg.engine_integration_id.clone().unwrap_or_default();
        if engine.is_empty() {
            return Err(RecError::bad("engine_integration_id", "ENGINE_REQUIRED"));
        }
        // Reporting line: the owner's choice wins; the proposed one must still be inside the recruiter's subtree
        let manager = if let Some(m) = cfg.manager_id.as_deref() {
            m.to_owned()
        } else {
            let pm = r
                .proposed_manager_id
                .clone()
                .unwrap_or_else(|| r.recruiter_crew_id.clone());
            if !CrewAuto::within(&mut *tx, &r.recruiter_crew_id, &pm)
                .await
                .map_err(|e| RecError::Db(format!("{e:?}")))?
            {
                return Err(RecError::Conflict("MANAGER_OUT_OF_SCOPE"));
            }
            pm
        };
        let fields = CrewFields {
            name: Some(p.name.clone()),
            role: Some(p.role.clone()),
            description: Some(p.description.clone()),
            responsibilities: Some(p.responsibilities.clone()),
            objectives: Some(p.objectives.clone()),
            instructions: Some(p.instructions.clone()),
            engine_integration_id: Some(engine),
            brain_integration_id: cfg.brain_integration_id.clone(),
            brain_model: cfg.brain_model.clone(),
            manager_id: Some(manager),
            report_channel_integration_id: cfg.report_channel_integration_id.clone(),
            fallback_enabled: cfg.fallback_enabled,
            fallback_brain_integration_id: cfg.fallback_brain_integration_id.clone(),
            fallback_model: cfg.fallback_model.clone(),
        };
        let m = CrewRepository::insert_approved_recruit(
            &mut *tx,
            &r.recruiter_crew_id,
            approver,
            &fields,
        )
        .await?;
        for s in r.effective_skills() {
            let pin: Option<(i64, String)> = sqlx::query_as("SELECT s.current_revision, r.digest FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.id=? AND s.enabled=1")
                .bind(&s).fetch_optional(&mut *tx).await?;
            let Some((rev, dig)) = pin else {
                return Err(RecError::bad("skill_ids", "SKILL_NOT_FOUND"));
            };
            sqlx::query("INSERT OR IGNORE INTO crew_member_skills(crew_id,skill_id,pinned_revision,pinned_digest,assigned_by_kind,assigned_by_id,assigned_at) VALUES (?,?,?,?, 'owner', ?, ?)")
                .bind(&m.id).bind(&s).bind(rev).bind(dig).bind(approver).bind(now()).execute(&mut *tx).await?;
        }
        // Nothing the owner configured may be silently ignored: read back what was actually persisted and refuse the
        // approval (nothing is created) if any of it differs from what the owner approved.
        let pinned: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM crew_member_skills WHERE crew_id=?")
                .bind(&m.id)
                .fetch_one(&mut *tx)
                .await?;
        let want: std::collections::BTreeSet<String> = r.effective_skills().into_iter().collect();
        let set = |v: &Option<String>| v.as_deref().filter(|x| !x.is_empty()).map(str::to_owned);
        let differs = |want: &Option<String>, got: &Option<String>| {
            set(want).is_some() && set(want) != set(got)
        };
        if usize::try_from(pinned).unwrap_or(usize::MAX) != want.len()
            || m.engine_integration_id.as_deref() != fields.engine_integration_id.as_deref()
            || differs(&cfg.brain_integration_id, &m.brain_integration_id)
            || differs(&cfg.brain_model, &m.brain_model)
            || differs(
                &cfg.report_channel_integration_id,
                &m.report_channel_integration_id,
            )
            || differs(
                &cfg.fallback_brain_integration_id,
                &m.fallback_brain_integration_id,
            )
            || differs(&cfg.fallback_model, &m.fallback_model)
            || cfg
                .fallback_enabled
                .is_some_and(|f| f != m.fallback_enabled)
            || m.manager_id.as_deref() != fields.manager_id.as_deref()
        {
            return Err(RecError::Conflict("CONFIG_NOT_APPLIED"));
        }
        // Nothing is inherited from the recruiter: the new member starts with exactly what the owner set (default none)
        let g = cfg.grants.unwrap_or_default();
        sqlx::query("INSERT INTO crew_grants(crew_id,recruit,knowledge_write,skill_write,report,updated_at) VALUES(?,?,?,?,?,?)")
            .bind(&m.id).bind(g.recruit).bind(g.knowledge_write).bind(g.skill_write).bind(g.report).bind(now())
            .execute(&mut *tx).await?;
        Ok(m)
    }

    /// Dry-run of an approval: would it succeed right now? Nothing is written.
    ///
    /// # Errors
    /// The reason approval would currently be refused.
    pub async fn check(pool: &SqlitePool, id: &str) -> RR<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = load(&mut tx, id).await?;
        if r.status != "pending" {
            return Err(RecError::Conflict("RECRUITMENT_NOT_PENDING"));
        }
        let res = Self::provision(&mut tx, &r, "owner").await.map(|_| ());
        tx.rollback().await?;
        res
    }

    /// Approve and create the Crew Member, atomically. A repeat of an approval that already succeeded returns its
    /// result (`replayed`) and creates nothing; a stale revision, or a request that is not pending, is refused. If a
    /// validation fails the request stays pending with the actual failure recorded, and no Crew Member exists.
    ///
    /// # Errors
    /// Not found, conflicts (revision, state, quotas, duplicates, revoked policy) and Crew validation failures.
    pub async fn approve(
        pool: &SqlitePool,
        id: &str,
        expected_revision: i64,
        approver: &str,
        reason: Option<&str>,
    ) -> RR<Approved> {
        let reason = match reason {
            Some(t) if !t.trim().is_empty() => {
                Some(clean_text(t, "reason", 1, 1000).map_err(|(f, c)| RecError::bad(f, c))?)
            }
            _ => None,
        };
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = load(&mut tx, id).await?;
        if r.status == "approved" {
            let Some(cid) = r.resulting_crew_id.clone() else {
                return Err(RecError::Conflict("RECRUITMENT_NOT_PENDING"));
            };
            if r.revision != expected_revision {
                return Err(RecError::Conflict("RECRUITMENT_REVISION_CONFLICT"));
            }
            // same connection: a second pool checkout while holding this one would deadlock concurrent replays
            let crew = CrewRepository::load(&mut tx, &cid).await?;
            let d = detail_of(&mut tx, r).await?;
            return Ok(Approved {
                request: d,
                crew,
                replayed: true,
            });
        }
        if r.status != "pending" {
            return Err(RecError::Conflict("RECRUITMENT_NOT_PENDING"));
        }
        if r.revision != expected_revision {
            return Err(RecError::Conflict("RECRUITMENT_REVISION_CONFLICT"));
        }
        let m = match Self::provision(&mut tx, &r, approver).await {
            Ok(m) => m,
            Err(e) => {
                drop(tx);
                drop(conn);
                Self::record_failure(pool, id, r.revision, e.code()).await;
                return Err(e);
            }
        };
        let t = now();
        let report = configuration_report(&r, Some(&m));
        sqlx::query("UPDATE recruitment_requests SET status='approved',resulting_crew_id=?,decided_at=?,decided_by=?,decision_reason=?,failure_code=NULL,failure_at=NULL,applied_config_json=?,updated_at=? WHERE id=? AND status='pending' AND revision=?")
            .bind(&m.id).bind(t).bind(approver).bind(&reason).bind(report.to_string()).bind(t).bind(id).bind(r.revision)
            .execute(&mut *tx).await?;
        decided(&mut tx, id, "approved", &r.profile().name).await?;
        event(
            &mut tx,
            id,
            r.revision,
            "approved",
            ("owner", approver),
            &json!({"crew_id": m.id}),
        )
        .await?;
        audit(
            &mut tx,
            ("owner", approver),
            "crew.recruitment.approved",
            id,
            &json!({"crew_id": m.id, "recruiter": r.recruiter_crew_id, "revision": r.revision}),
            &r.correlation_id,
        )
        .await?;
        // the recruiter's own audit trail records who the new member is (owner-approved, not Crew-created)
        audit(&mut tx, ("owner", approver), "crew.recruited", &m.id,
            &json!({"request_id": id, "recruited_by": r.recruiter_crew_id, "approved_by": approver}), &r.correlation_id).await?;
        let r2 = load(&mut tx, id).await?;
        let d = detail_of(&mut tx, r2).await?;
        tx.commit().await?;
        Ok(Approved {
            request: d,
            crew: m,
            replayed: false,
        })
    }

    /// Startup recovery (no Engine, no polling): restore the owner's pending-approval notification of every request
    /// that is still pending (a deterministic id makes this idempotent and dedupes against the original), and return
    /// the decisions whose scheduler wake was owed when the process stopped. Bounded.
    ///
    /// # Errors
    /// Database failures.
    pub async fn reconcile(pool: &SqlitePool) -> RR<Reconciled> {
        let restored = sqlx::query("INSERT OR IGNORE INTO notifications(id,kind,severity,entity_id,summary,created_at,last_at)
             SELECT 'ntf_'||r.id,'crew.recruitment_requested','warning','recruitment:'||r.id,
                    substr(COALESCE((SELECT name FROM crew_members WHERE id=r.recruiter_crew_id),'A Crew Member')||' proposes recruiting '||COALESCE(json_extract(r.profile_json,'$.name'),'a Crew Member')||'. Your approval is required.',1,300),
                    r.created_at, r.created_at
             FROM recruitment_requests r WHERE r.status='pending'")
            .execute(pool).await?.rows_affected();
        let wakes: Vec<(String, String)> = sqlx::query_as(
            "SELECT id,recruiter_crew_id FROM recruitment_requests WHERE wake_pending=1 ORDER BY decided_at LIMIT 200",
        )
        .fetch_all(pool)
        .await?;
        Ok(Reconciled { restored, wakes })
    }

    /// The recruiter's scheduler has been told about this decision.
    ///
    /// # Errors
    /// Database failures.
    pub async fn wake_done(pool: &SqlitePool, id: &str) -> RR<()> {
        sqlx::query("UPDATE recruitment_requests SET wake_pending=0 WHERE id=?")
            .bind(id)
            .execute(pool)
            .await?;
        Ok(())
    }

    async fn record_failure(pool: &SqlitePool, id: &str, revision: i64, code: &str) {
        let Ok(mut conn) = pool.acquire().await else {
            return;
        };
        let Ok(mut tx) = conn.begin_with("BEGIN IMMEDIATE").await else {
            return;
        };
        let prev: Option<Option<String>> = sqlx::query_scalar(
            "SELECT failure_code FROM recruitment_requests WHERE id=? AND status='pending'",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .ok();
        let Some(prev) = prev else { return };
        if prev.as_deref() == Some(code) {
            return;
        }
        let _ = sqlx::query("UPDATE recruitment_requests SET failure_code=?,failure_at=? WHERE id=? AND status='pending'")
            .bind(code).bind(now()).bind(id).execute(&mut *tx).await;
        let _ = event(
            &mut tx,
            id,
            revision,
            "approval_failed",
            ("owner", "owner"),
            &json!({"code": code}),
        )
        .await;
        let _ = tx.commit().await;
    }

    async fn close(
        pool: &SqlitePool,
        id: &str,
        expected_revision: i64,
        to: &'static str,
        approver: &str,
        reason: Option<&str>,
    ) -> RR<Detail> {
        let reason = match reason {
            Some(t) if !t.trim().is_empty() => {
                Some(clean_text(t, "reason", 1, 1000).map_err(|(f, c)| RecError::bad(f, c))?)
            }
            _ => None,
        };
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = load(&mut tx, id).await?;
        if r.status == to {
            if r.revision != expected_revision {
                return Err(RecError::Conflict("RECRUITMENT_REVISION_CONFLICT"));
            }
            return detail_of(&mut tx, r).await; // replay of the same decision
        }
        if r.status != "pending" {
            return Err(RecError::Conflict("RECRUITMENT_NOT_PENDING"));
        }
        if r.revision != expected_revision {
            return Err(RecError::Conflict("RECRUITMENT_REVISION_CONFLICT"));
        }
        let t = now();
        sqlx::query("UPDATE recruitment_requests SET status=?,decided_at=?,decided_by=?,decision_reason=?,updated_at=? WHERE id=? AND status='pending' AND revision=?")
            .bind(to).bind(t).bind(approver).bind(&reason).bind(t).bind(id).bind(r.revision)
            .execute(&mut *tx).await?;
        decided(&mut tx, id, to, &r.profile().name).await?;
        event(
            &mut tx,
            id,
            r.revision,
            to,
            ("owner", approver),
            &json!({"has_reason": reason.is_some()}),
        )
        .await?;
        audit(
            &mut tx,
            ("owner", approver),
            &format!("crew.recruitment.{to}"),
            id,
            &json!({"revision": r.revision}),
            &r.correlation_id,
        )
        .await?;
        let r2 = load(&mut tx, id).await?;
        let d = detail_of(&mut tx, r2).await?;
        tx.commit().await?;
        Ok(d)
    }

    /// Owner rejection. Task progress is untouched; the proposal is not resubmitted automatically
    /// (`PREVIOUSLY_REJECTED` blocks the same name or duties from the same Crew Member).
    ///
    /// # Errors
    /// Not found, stale revision, not pending.
    pub async fn reject(
        pool: &SqlitePool,
        id: &str,
        expected_revision: i64,
        by: &str,
        reason: Option<&str>,
    ) -> RR<Detail> {
        Self::close(pool, id, expected_revision, "rejected", by, reason).await
    }

    /// Owner cancellation of a pending request (no decision on the merits).
    ///
    /// # Errors
    /// Not found, stale revision, not pending.
    pub async fn cancel(
        pool: &SqlitePool,
        id: &str,
        expected_revision: i64,
        by: &str,
        reason: Option<&str>,
    ) -> RR<Detail> {
        Self::close(pool, id, expected_revision, "cancelled", by, reason).await
    }
}
