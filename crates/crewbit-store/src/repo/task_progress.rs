//! Persistent Task progress and application-level checkpoints (#207, Slice 3b).
//!
//! A Task has one `task_progress` row; every change appends an immutable `task_progress_revisions` row in the SAME
//! transaction, so a revision is the checkpoint and a failed write leaves the previous checkpoint untouched. Progress
//! is a *claim* until verified: a Crew Member's report only ever produces `claimed` steps; `verified` is set by the
//! backend after it checked evidence itself, or by the owner. Nothing here resumes an Engine (that stays
//! `RESUME_UNSUPPORTED`) and nothing here stores conversations, reasoning or credentials.
#![allow(
    clippy::too_many_arguments,
    clippy::missing_errors_doc,
    clippy::too_many_lines
)]

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, SqlitePool};

use crate::error::{Result, StoreError};
use crate::repo::crew_auto::contains_secret;

pub const MAX_STEPS: usize = 40;
pub const MAX_EVIDENCE: usize = 5;
pub const MAX_BLOCKERS: usize = 10;
pub const MAX_DECISIONS: usize = 20;
pub const MAX_ARTIFACTS: usize = 40;
pub const MAX_EXECUTIONS: usize = 20;
pub const TEXT_CAP: usize = 300;
/// Automatic or owner-started continuations after failed attempts before the owner has to look at the Task.
pub const MAX_FAILED_ATTEMPTS: i64 = 3;

/// Stable, public codes (the tool and API answer with these and nothing else).
#[must_use]
pub fn static_code(c: &str) -> &'static str {
    const KNOWN: [&str; 27] = [
        "TASK_BUDGET_EXECUTIONS",
        "TASK_BUDGET_REQUESTS",
        "TASK_BUDGET_TOKENS",
        "TASK_BUDGET_DURATION",
        "TASK_BUDGET_FALLBACKS",
        "VERSION_CONFLICT",
        "TASK_PROGRESS_STALE",
        "TASK_ALREADY_COMPLETE",
        "STEP_UNKNOWN",
        "STEP_INVALID",
        "STEP_INVALIDATED",
        "TOO_MANY_STEPS",
        "TOO_MUCH_EVIDENCE",
        "TOO_MANY_BLOCKERS",
        "TOO_MANY_ARTIFACTS",
        "BLOCKER_INVALID",
        "DECISION_INVALID",
        "NEXT_ACTION_INVALID",
        "REPO_REF_INVALID",
        "EVIDENCE_INVALID",
        "ARTIFACT_PATH_INVALID",
        "EVIDENCE_NOT_VERIFIED",
        "CONTINUATION_INVALID",
        "TASK_NOT_CLAIMABLE",
        "TASK_NOT_FOUND",
        "PROGRESS_INVALID",
        "RECRUITMENT_PENDING",
    ];
    KNOWN
        .iter()
        .find(|k| **k == c)
        .copied()
        .unwrap_or("PROGRESS_INVALID")
}

fn invalid(code: &str) -> StoreError {
    StoreError::Invalid(code.to_owned())
}
fn conflict(code: &str) -> StoreError {
    StoreError::Conflict(code.to_owned())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Evidence {
    /// `artifact` (a file in the project storage), `commit`, `test`, `owner` or `note`.
    pub kind: String,
    pub reference: String,
    pub digest: Option<String>,
    /// Set only by the backend after it checked the evidence itself (or by the owner).
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub title: String,
    /// `criterion` (derived from the Task's acceptance criteria) or `step` (reported by the Crew Member).
    pub kind: String,
    /// `pending` | `claimed` | `verified` | `stale` | `invalidated`
    pub state: String,
    pub evidence: Vec<Evidence>,
    pub execution_id: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArtifactRef {
    pub path: String,
    pub digest: Option<String>,
    pub size: Option<u64>,
    pub step_id: Option<String>,
    pub recorded_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub task_id: String,
    pub project_id: String,
    pub crew_id: Option<String>,
    pub revision: i64,
    pub requirements_digest: String,
    pub steps: Vec<Step>,
    pub current_step: Option<String>,
    pub last_completed_step: Option<String>,
    pub next_action: Option<String>,
    pub blockers: Vec<String>,
    pub decisions: Vec<String>,
    pub artifacts: Vec<ArtifactRef>,
    pub repo: Value,
    pub continuation: String,
    pub end_reason: Option<String>,
    pub last_execution_id: Option<String>,
    pub executions: Vec<String>,
    pub checkpoint_revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Progress {
    /// Step-based progress, only when there is a meaningful defined set of steps (never an invented percentage).
    #[must_use]
    pub fn counts(&self) -> Value {
        let n = |s: &str| self.steps.iter().filter(|x| x.state == s).count();
        json!({"total": self.steps.len(), "verified": n("verified"), "claimed": n("claimed"), "pending": n("pending"),
               "stale": n("stale"), "invalidated": n("invalidated")})
    }
    #[must_use]
    pub fn percent(&self) -> Option<u32> {
        let live: Vec<&Step> = self
            .steps
            .iter()
            .filter(|s| s.state != "invalidated")
            .collect();
        if live.is_empty() {
            return None;
        }
        let v = live.iter().filter(|s| s.state == "verified").count();
        u32::try_from(v * 100 / live.len()).ok()
    }
    #[must_use]
    pub fn unfinished(&self) -> bool {
        self.steps
            .iter()
            .any(|s| s.state != "verified" && s.state != "invalidated")
    }
}

#[derive(sqlx::FromRow)]
struct Row {
    task_id: String,
    project_id: String,
    crew_id: Option<String>,
    revision: i64,
    requirements_digest: String,
    steps_json: String,
    current_step: Option<String>,
    last_completed_step: Option<String>,
    next_action: Option<String>,
    blockers_json: String,
    decisions_json: String,
    artifacts_json: String,
    repo_json: String,
    continuation: String,
    end_reason: Option<String>,
    last_execution_id: Option<String>,
    executions_json: String,
    checkpoint_revision: i64,
    created_at: i64,
    updated_at: i64,
}
const SELECT: &str = "SELECT task_id,project_id,crew_id,revision,requirements_digest,steps_json,current_step,last_completed_step,next_action,blockers_json,decisions_json,artifacts_json,repo_json,continuation,end_reason,last_execution_id,executions_json,checkpoint_revision,created_at,updated_at FROM task_progress WHERE task_id=?";

impl From<Row> for Progress {
    fn from(r: Row) -> Self {
        Self {
            task_id: r.task_id,
            project_id: r.project_id,
            crew_id: r.crew_id,
            revision: r.revision,
            requirements_digest: r.requirements_digest,
            steps: serde_json::from_str(&r.steps_json).unwrap_or_default(),
            current_step: r.current_step,
            last_completed_step: r.last_completed_step,
            next_action: r.next_action,
            blockers: serde_json::from_str(&r.blockers_json).unwrap_or_default(),
            decisions: serde_json::from_str(&r.decisions_json).unwrap_or_default(),
            artifacts: serde_json::from_str(&r.artifacts_json).unwrap_or_default(),
            repo: serde_json::from_str(&r.repo_json).unwrap_or_else(|_| json!({})),
            continuation: r.continuation,
            end_reason: r.end_reason,
            last_execution_id: r.last_execution_id,
            executions: serde_json::from_str(&r.executions_json).unwrap_or_default(),
            checkpoint_revision: r.checkpoint_revision,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}
fn sha(s: &str) -> String {
    hex(&Sha256::digest(s.as_bytes()))
}
fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Stable id of an acceptance criterion: derived from its normalised text, so it survives re-ordering and edits to
/// other criteria, and changes only when that criterion's own text changes.
#[must_use]
pub fn criterion_id(text: &str) -> String {
    format!("ac-{}", &sha(&norm(text).to_lowercase())[..10])
}

struct Requirements {
    project_id: String,
    objective: String,
    criteria: Vec<String>,
}
fn digest_parts(r: &Requirements) -> (String, String) {
    (sha(&r.objective), sha(&r.criteria.join("\n")))
}
async fn requirements(c: &mut SqliteConnection, task_id: &str) -> Result<Requirements> {
    let t: Option<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT project_id,title,description,acceptance_json FROM roadmap_tasks WHERE id=?",
    )
    .bind(task_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some((project_id, title, desc, acc)) = t else {
        return Err(StoreError::NotFound("task".into()));
    };
    let criteria = match serde_json::from_str::<Value>(&acc) {
        Ok(Value::Array(a)) => a
            .iter()
            .map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned))
            .map(|s| norm(&s))
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    };
    Ok(Requirements {
        project_id,
        objective: format!("{}\n{}", norm(&title), norm(&desc.unwrap_or_default())),
        criteria,
    })
}
fn criterion_steps(r: &Requirements, now: i64) -> Vec<Step> {
    r.criteria
        .iter()
        .take(MAX_STEPS)
        .map(|c| Step {
            id: criterion_id(c),
            title: c.chars().take(TEXT_CAP).collect(),
            kind: "criterion".into(),
            state: "pending".into(),
            evidence: Vec::new(),
            execution_id: None,
            at: now,
        })
        .collect()
}

fn snapshot(p: &Progress) -> Value {
    json!({
        "revision": p.revision, "continuation": p.continuation, "steps": p.steps, "current_step": p.current_step,
        "last_completed_step": p.last_completed_step, "next_action": p.next_action, "blockers": p.blockers,
        "decisions": p.decisions, "artifacts": p.artifacts, "repo": p.repo, "end_reason": p.end_reason,
        "executions": p.executions, "requirements_digest": p.requirements_digest,
    })
}

async fn load(c: &mut SqliteConnection, task_id: &str) -> Result<Option<Progress>> {
    Ok(sqlx::query_as::<_, Row>(SELECT)
        .bind(task_id)
        .fetch_optional(&mut *c)
        .await?
        .map(Progress::from))
}

/// Overwrite the progress row and append the revision, atomically (the caller owns the transaction).
async fn write(
    c: &mut SqliteConnection,
    p: &Progress,
    boundary: &str,
    actor: &str,
    execution_id: Option<&str>,
    insert: bool,
) -> Result<()> {
    let snap = snapshot(p).to_string();
    sqlx::query("INSERT INTO task_progress_revisions(task_id,revision,boundary,actor,execution_id,snapshot_json,created_at) VALUES(?,?,?,?,?,?,?)")
        .bind(&p.task_id).bind(p.revision).bind(boundary).bind(actor).bind(execution_id).bind(&snap).bind(p.updated_at)
        .execute(&mut *c).await?;
    let steps = serde_json::to_string(&p.steps).unwrap_or_default();
    let blockers = serde_json::to_string(&p.blockers).unwrap_or_default();
    let decisions = serde_json::to_string(&p.decisions).unwrap_or_default();
    let artifacts = serde_json::to_string(&p.artifacts).unwrap_or_default();
    let repo = p.repo.to_string();
    let execs = serde_json::to_string(&p.executions).unwrap_or_default();
    if insert {
        sqlx::query("INSERT INTO task_progress(task_id,project_id,crew_id,revision,requirements_digest,steps_json,current_step,last_completed_step,next_action,blockers_json,decisions_json,artifacts_json,repo_json,continuation,end_reason,last_execution_id,executions_json,checkpoint_revision,created_at,updated_at)
                     VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&p.task_id).bind(&p.project_id).bind(&p.crew_id).bind(p.revision).bind(&p.requirements_digest).bind(&steps)
            .bind(&p.current_step).bind(&p.last_completed_step).bind(&p.next_action).bind(&blockers).bind(&decisions)
            .bind(&artifacts).bind(&repo).bind(&p.continuation).bind(&p.end_reason).bind(&p.last_execution_id).bind(&execs)
            .bind(p.checkpoint_revision).bind(p.created_at).bind(p.updated_at)
            .execute(&mut *c).await?;
    } else {
        sqlx::query("UPDATE task_progress SET crew_id=?,revision=?,requirements_digest=?,steps_json=?,current_step=?,last_completed_step=?,next_action=?,blockers_json=?,decisions_json=?,artifacts_json=?,repo_json=?,continuation=?,end_reason=?,last_execution_id=?,executions_json=?,checkpoint_revision=?,updated_at=? WHERE task_id=?")
            .bind(&p.crew_id).bind(p.revision).bind(&p.requirements_digest).bind(&steps).bind(&p.current_step)
            .bind(&p.last_completed_step).bind(&p.next_action).bind(&blockers).bind(&decisions).bind(&artifacts)
            .bind(&repo).bind(&p.continuation).bind(&p.end_reason).bind(&p.last_execution_id).bind(&execs)
            .bind(p.checkpoint_revision).bind(p.updated_at).bind(&p.task_id)
            .execute(&mut *c).await?;
    }
    Ok(())
}

/// Create the progress row when a Task first needs one (steps = its acceptance criteria), or bring an existing one in
/// line with the Task's current requirements. Returns the up-to-date progress.
async fn ensure_tx(c: &mut SqliteConnection, task_id: &str, now: i64) -> Result<Progress> {
    let req = requirements(c, task_id).await?;
    let (obj, crit) = digest_parts(&req);
    let digest = format!("{obj}:{crit}");
    let Some(mut p) = load(c, task_id).await? else {
        let p = Progress {
            task_id: task_id.to_owned(),
            project_id: req.project_id.clone(),
            crew_id: None,
            revision: 1,
            requirements_digest: digest,
            steps: criterion_steps(&req, now),
            current_step: None,
            last_completed_step: None,
            next_action: None,
            blockers: Vec::new(),
            decisions: Vec::new(),
            artifacts: Vec::new(),
            repo: json!({}),
            continuation: "continuable".into(),
            end_reason: None,
            last_execution_id: None,
            executions: Vec::new(),
            checkpoint_revision: 1,
            created_at: now,
            updated_at: now,
        };
        write(c, &p, "init", "system", None, true).await?;
        return Ok(p);
    };
    if p.requirements_digest == digest {
        return Ok(p);
    }
    // The requirements changed after the last checkpoint (#207 §16). The impact is determined deterministically where it
    // can be: criteria are identified by their own text, so unchanged criteria keep their state, removed ones are
    // invalidated and new ones start pending. A changed objective cannot be assessed mechanically: reported steps are
    // marked stale and the owner has to review.
    let (old_obj, _) = p.requirements_digest.split_once(':').unwrap_or(("", ""));
    let want: Vec<Step> = criterion_steps(&req, now);
    for s in &mut p.steps {
        if s.kind == "criterion" && !want.iter().any(|w| w.id == s.id) && s.state != "invalidated" {
            s.state = "invalidated".into();
        }
    }
    for w in want {
        match p.steps.iter_mut().find(|s| s.id == w.id) {
            Some(s) if s.state == "invalidated" => {
                s.state = "pending".into();
                s.evidence.clear();
            }
            Some(_) => {}
            None => p.steps.push(w),
        }
    }
    p.steps.truncate(MAX_STEPS * 2);
    let objective_changed = old_obj != obj;
    if objective_changed {
        for s in &mut p.steps {
            if s.kind == "step" && (s.state == "verified" || s.state == "claimed") {
                s.state = "stale".into();
            }
        }
        p.continuation = "review_required".into();
        p.end_reason = Some("OBJECTIVE_CHANGED".into());
    } else if p.continuation == "complete" || p.continuation == "awaiting_verification" {
        p.continuation = if p.unfinished() {
            "continuable"
        } else {
            "complete"
        }
        .into();
    }
    p.requirements_digest = digest;
    p.revision += 1;
    p.checkpoint_revision = p.revision;
    p.updated_at = now;
    write(c, &p, "requirements_change", "system", None, false).await?;
    Ok(p)
}

// ------------------------------------------------------------------------------------------- input

#[derive(Debug, Clone, Deserialize)]
pub struct StepIn {
    /// Existing step id (a criterion or an earlier step). Omit to add a new step.
    pub id: Option<String>,
    pub title: Option<String>,
    pub done: bool,
    #[serde(default)]
    pub evidence: Vec<EvidenceIn>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct EvidenceIn {
    pub kind: String,
    pub reference: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct ArtifactIn {
    pub path: String,
    pub step_id: Option<String>,
    /// Filled in by the backend after it read the file; never trusted from the Model.
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReportIn {
    #[serde(default)]
    pub steps: Vec<StepIn>,
    pub blockers: Option<Vec<String>>,
    #[serde(default)]
    pub decisions: Vec<String>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactIn>,
    pub next_action: Option<String>,
    pub current_step: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub base_commit: Option<String>,
}

fn text(s: &str, code: &str) -> Result<String> {
    let t = norm(s);
    if t.is_empty()
        || t.chars().count() > TEXT_CAP
        || contains_secret(&t)
        || t.chars().any(char::is_control)
    {
        return Err(invalid(code));
    }
    Ok(t)
}
/// A path inside the project storage: relative, no traversal, no separators tricks.
pub fn safe_path(p: &str) -> Result<String> {
    let ok = !p.is_empty()
        && p.len() <= 200
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains('\0')
        && !p.contains(':')
        && p.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && !contains_secret(p);
    if ok {
        Ok(p.to_owned())
    } else {
        Err(invalid("ARTIFACT_PATH_INVALID"))
    }
}
fn valid_ref(kind: &str, reference: &str) -> Result<()> {
    match kind {
        "artifact" => safe_path(reference).map(|_| ()),
        "commit" => {
            if (7..=40).contains(&reference.len())
                && reference.chars().all(|c| c.is_ascii_hexdigit())
            {
                Ok(())
            } else {
                Err(invalid("EVIDENCE_INVALID"))
            }
        }
        "test" | "note" => text(reference, "EVIDENCE_INVALID").map(|_| ()),
        _ => Err(invalid("EVIDENCE_INVALID")),
    }
}
fn branch_ok(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 100
        && !b.contains("..")
        && b.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

fn recompute(p: &mut Progress) {
    p.last_completed_step = p
        .steps
        .iter()
        .filter(|s| s.state == "verified")
        .max_by_key(|s| s.at)
        .map(|s| s.id.clone());
    let live = p.steps.iter().filter(|s| s.state != "invalidated").count();
    p.continuation = if !p.blockers.is_empty() {
        "blocked"
    } else if live > 0 && !p.unfinished() {
        "complete"
    } else if p.steps.iter().any(|s| s.state == "claimed")
        && !p.steps.iter().any(|s| s.state == "pending")
    {
        "awaiting_verification"
    } else if p.continuation == "recovery_required" || p.continuation == "review_required" {
        return;
    } else {
        "continuable"
    }
    .into();
}

pub struct TaskProgressRepository;

impl TaskProgressRepository {
    pub async fn get(pool: &SqlitePool, task_id: &str) -> Result<Option<Progress>> {
        let mut c = pool.acquire().await?;
        load(&mut c, task_id).await
    }

    /// The progress of a Task, created (from its acceptance criteria) or brought in line with its current requirements.
    pub async fn ensure(pool: &SqlitePool, task_id: &str, now: i64) -> Result<Progress> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let p = ensure_tx(&mut tx, task_id, now).await?;
        tx.commit().await?;
        Ok(p)
    }

    /// A report from a running Execution. Every field is validated; the result is a *claim*: steps become `claimed`,
    /// never `verified`, and a verified step is never downgraded by a Model.
    pub async fn report(
        pool: &SqlitePool,
        task_id: &str,
        crew_id: &str,
        execution_id: &str,
        base_revision: Option<i64>,
        r: &ReportIn,
        now: i64,
    ) -> Result<Progress> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if base_revision.is_some_and(|b| b != p.revision) {
            return Err(conflict("TASK_PROGRESS_STALE"));
        }
        if matches!(p.continuation.as_str(), "complete") && !p.unfinished() {
            return Err(conflict("TASK_ALREADY_COMPLETE"));
        }
        for s in &r.steps {
            let existing =
                s.id.as_deref()
                    .and_then(|id| p.steps.iter().position(|x| x.id == id));
            let idx = match (existing, &s.id, &s.title) {
                (Some(i), _, _) => i,
                (None, Some(_), _) => return Err(invalid("STEP_UNKNOWN")),
                (None, None, Some(t)) => {
                    let title = text(t, "STEP_INVALID")?;
                    if p.steps.len() >= MAX_STEPS {
                        return Err(invalid("TOO_MANY_STEPS"));
                    }
                    let id = format!("st-{}", &sha(&title.to_lowercase())[..8]);
                    if let Some(i) = p.steps.iter().position(|x| x.id == id) {
                        i
                    } else {
                        p.steps.push(Step {
                            id,
                            title,
                            kind: "step".into(),
                            state: "pending".into(),
                            evidence: Vec::new(),
                            execution_id: None,
                            at: now,
                        });
                        p.steps.len() - 1
                    }
                }
                (None, None, None) => return Err(invalid("STEP_INVALID")),
            };
            if s.evidence.len() > MAX_EVIDENCE {
                return Err(invalid("TOO_MUCH_EVIDENCE"));
            }
            let mut ev = Vec::new();
            for e in &s.evidence {
                valid_ref(&e.kind, &e.reference)?;
                ev.push(Evidence {
                    kind: e.kind.clone(),
                    reference: e.reference.clone(),
                    digest: None,
                    verified: false,
                });
            }
            let step = &mut p.steps[idx];
            if matches!(step.state.as_str(), "invalidated") {
                return Err(invalid("STEP_INVALIDATED"));
            }
            if step.state != "verified" {
                step.state = if s.done { "claimed" } else { "pending" }.into();
                if !ev.is_empty() {
                    step.evidence = ev;
                }
                step.execution_id = Some(execution_id.to_owned());
                step.at = now;
            }
        }
        if let Some(b) = &r.blockers {
            if b.len() > MAX_BLOCKERS {
                return Err(invalid("TOO_MANY_BLOCKERS"));
            }
            p.blockers = b
                .iter()
                .map(|x| text(x, "BLOCKER_INVALID"))
                .collect::<Result<_>>()?;
        }
        for d in &r.decisions {
            let d = text(d, "DECISION_INVALID")?;
            if !p.decisions.contains(&d) {
                p.decisions.push(d);
            }
        }
        if p.decisions.len() > MAX_DECISIONS {
            let drop = p.decisions.len() - MAX_DECISIONS;
            p.decisions.drain(..drop);
        }
        for a in &r.artifacts {
            let path = safe_path(&a.path)?;
            if let Some(sid) = &a.step_id
                && !p.steps.iter().any(|x| &x.id == sid)
            {
                return Err(invalid("STEP_UNKNOWN"));
            }
            let item = ArtifactRef {
                path: path.clone(),
                digest: a.digest.clone(),
                size: a.size,
                step_id: a.step_id.clone(),
                recorded_at: now,
            };
            if let Some(i) = p.artifacts.iter().position(|x| x.path == path) {
                p.artifacts[i] = item;
            } else if p.artifacts.len() < MAX_ARTIFACTS {
                p.artifacts.push(item);
            } else {
                return Err(invalid("TOO_MANY_ARTIFACTS"));
            }
        }
        if let Some(n) = &r.next_action {
            p.next_action = Some(text(n, "NEXT_ACTION_INVALID")?);
        }
        if let Some(c) = &r.current_step {
            if !p.steps.iter().any(|x| &x.id == c) {
                return Err(invalid("STEP_UNKNOWN"));
            }
            p.current_step = Some(c.clone());
        }
        let mut repo = p.repo.clone();
        if let Some(b) = &r.branch {
            if !branch_ok(b) {
                return Err(invalid("REPO_REF_INVALID"));
            }
            repo["branch"] = json!(b);
        }
        for (k, v) in [("last_commit", &r.commit), ("base_commit", &r.base_commit)] {
            if let Some(c) = v {
                valid_ref("commit", c)?;
                repo[k] = json!(c);
            }
        }
        p.repo = repo;
        if !p.executions.iter().any(|e| e == execution_id) {
            p.executions.push(execution_id.to_owned());
            if p.executions.len() > MAX_EXECUTIONS {
                p.executions.remove(0);
            }
        }
        p.crew_id = Some(crew_id.to_owned());
        p.last_execution_id = Some(execution_id.to_owned());
        recompute(&mut p);
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(
            &mut tx,
            &p,
            "report",
            &format!("execution:{execution_id}"),
            Some(execution_id),
            false,
        )
        .await?;
        tx.commit().await?;
        Ok(p)
    }

    /// The backend (after checking evidence itself) or the owner marks steps verified. `results` = (step id, evidence
    /// index → digest verified by the caller). A step without any verified evidence is verified only with `owner`.
    pub async fn verify(
        pool: &SqlitePool,
        task_id: &str,
        step_ids: &[String],
        verified_evidence: &[(String, String, String)],
        owner: bool,
        base_revision: Option<i64>,
        actor: &str,
        execution_id: Option<&str>,
        now: i64,
    ) -> Result<Progress> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if base_revision.is_some_and(|b| b != p.revision) {
            return Err(conflict("TASK_PROGRESS_STALE"));
        }
        for (sid, reference, digest) in verified_evidence {
            if let Some(s) = p.steps.iter_mut().find(|s| &s.id == sid)
                && let Some(e) = s.evidence.iter_mut().find(|e| &e.reference == reference)
            {
                e.digest = Some(digest.clone());
                e.verified = true;
            }
        }
        for sid in step_ids {
            let Some(s) = p.steps.iter_mut().find(|s| &s.id == sid) else {
                return Err(invalid("STEP_UNKNOWN"));
            };
            if s.state == "invalidated" {
                return Err(invalid("STEP_INVALIDATED"));
            }
            let backend_ok = s.evidence.iter().any(|e| e.verified);
            if !(owner || (backend_ok && matches!(s.state.as_str(), "claimed" | "verified"))) {
                return Err(conflict("EVIDENCE_NOT_VERIFIED"));
            }
            if owner && !backend_ok {
                s.evidence.push(Evidence {
                    kind: "owner".into(),
                    reference: "owner-verified".into(),
                    digest: None,
                    verified: true,
                });
            }
            s.state = "verified".into();
            s.at = now;
        }
        recompute(&mut p);
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "verification", actor, execution_id, false).await?;
        tx.commit().await?;
        Ok(p)
    }

    /// Revalidation found that evidence no longer holds (a file is missing or changed): the affected steps become
    /// `stale` and the Task needs the owner before it may continue automatically.
    pub async fn mark_stale(
        pool: &SqlitePool,
        task_id: &str,
        step_ids: &[String],
        reason: &str,
        now: i64,
    ) -> Result<Progress> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        let mut changed = false;
        for s in &mut p.steps {
            if step_ids.contains(&s.id) && (s.state == "verified" || s.state == "claimed") {
                s.state = "stale".into();
                changed = true;
            }
        }
        if changed {
            p.continuation = "review_required".into();
            p.end_reason = Some(reason.chars().take(120).collect());
            recompute_keep(&mut p);
            p.revision += 1;
            p.checkpoint_revision = p.revision;
            p.updated_at = now;
            write(&mut tx, &p, "verification", "system", None, false).await?;
        }
        tx.commit().await?;
        Ok(p)
    }

    /// Owner decision on a Task that needed review: `continuable` again, `blocked`, or acknowledged as is.
    pub async fn owner_set(
        pool: &SqlitePool,
        task_id: &str,
        continuation: &str,
        base_revision: i64,
        now: i64,
    ) -> Result<Progress> {
        if !matches!(continuation, "continuable" | "blocked") {
            return Err(invalid("CONTINUATION_INVALID"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if p.revision != base_revision {
            return Err(conflict("TASK_PROGRESS_STALE"));
        }
        for s in &mut p.steps {
            if s.state == "stale" {
                s.state = "pending".into();
            }
        }
        p.continuation = continuation.to_owned();
        p.end_reason = None;
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "owner", "owner", None, false).await?;
        tx.commit().await?;
        Ok(p)
    }

    /// Safety could not be established (changed repository, evidence that cannot be checked): keep the progress, stop
    /// automatic continuation and ask the owner. Idempotent while the same reason stands.
    pub async fn require_review(
        pool: &SqlitePool,
        task_id: &str,
        reason: &str,
        now: i64,
    ) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if p.continuation == "review_required" && p.end_reason.as_deref() == Some(reason) {
            return Ok(());
        }
        p.continuation = "review_required".into();
        p.end_reason = Some(reason.chars().take(120).collect());
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "verification", "system", None, false).await?;
        tx.commit().await?;
        Ok(())
    }

    /// The cumulative Task budget is used up: progress is kept untouched, the Task stops being continuable (so a
    /// Heartbeat costs nothing and nothing loops) and only an explicit owner budget decision lifts it. Returns `true`
    /// when this call changed the state (the caller then notifies once).
    pub async fn block_for_budget(
        pool: &SqlitePool,
        task_id: &str,
        code: &str,
        now: i64,
    ) -> Result<bool> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if p.continuation == "blocked" && p.end_reason.as_deref() == Some(code) {
            return Ok(false);
        }
        p.continuation = "blocked".into();
        p.end_reason = Some(code.chars().take(120).collect());
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "budget", "system", None, false).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// The owner accepts the repository as it is now: the recorded branch/commit are replaced by `repo`.
    pub async fn set_repo(
        pool: &SqlitePool,
        task_id: &str,
        repo: Value,
        base_revision: i64,
        now: i64,
    ) -> Result<Progress> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        if p.revision != base_revision {
            return Err(conflict("TASK_PROGRESS_STALE"));
        }
        p.repo = repo;
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "owner", "owner", None, false).await?;
        tx.commit().await?;
        Ok(p)
    }

    /// Persist the bounded working-tree evidence captured at the end of an execution as a checkpoint (`handoff`
    /// revision). A no-op when it equals what is already recorded, so an idle Task never grows.
    pub async fn record_worktree(
        pool: &SqlitePool,
        task_id: &str,
        wt: Value,
        now: i64,
    ) -> Result<bool> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let mut p = ensure_tx(&mut tx, task_id, now).await?;
        let same = |a: &Value, b: &Value| {
            [
                "identity",
                "root_commit",
                "branch",
                "commit",
                "detached",
                "staged",
                "unstaged",
                "untracked",
                "conflicts",
                "fingerprint",
            ]
            .iter()
            .all(|k| a.get(k) == b.get(k))
        };
        if p.repo.get("worktree").is_some_and(|w| same(w, &wt)) {
            return Ok(false);
        }
        if !p.repo.is_object() {
            p.repo = json!({});
        }
        p.repo["worktree"] = wt;
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(&mut tx, &p, "handoff", "system", None, false).await?;
        tx.commit().await?;
        Ok(true)
    }

    pub async fn revisions(
        pool: &SqlitePool,
        task_id: &str,
        before: Option<i64>,
        limit: i64,
        execution_id: Option<&str>,
    ) -> Result<Vec<Value>> {
        let rows: Vec<(i64, String, String, Option<String>, i64, String)> = sqlx::query_as(
            "SELECT revision,boundary,actor,execution_id,created_at,snapshot_json FROM task_progress_revisions
             WHERE task_id=?1 AND (?2 IS NULL OR revision<?2) AND (?4 IS NULL OR execution_id=?4) ORDER BY revision DESC LIMIT ?3",
        )
        .bind(task_id)
        .bind(before)
        .bind(limit.clamp(1, 100))
        .bind(execution_id)
        .fetch_all(pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(revision, boundary, actor, exec, at, snap)| {
                let s: Value = serde_json::from_str(&snap).unwrap_or_else(|_| json!({}));
                json!({"revision": revision, "boundary": boundary, "actor": actor, "execution_id": exec, "at": at,
                       "continuation": s["continuation"], "steps": s["steps"].as_array().map_or(0, Vec::len)})
            })
            .collect())
    }

    /// One immutable revision with its full snapshot (read-only; revisions are never edited).
    pub async fn revision(
        pool: &SqlitePool,
        task_id: &str,
        revision: i64,
    ) -> Result<Option<Value>> {
        let r: Option<(String, String, Option<String>, i64, String)> = sqlx::query_as(
            "SELECT boundary,actor,execution_id,created_at,snapshot_json FROM task_progress_revisions WHERE task_id=? AND revision=?",
        )
        .bind(task_id)
        .bind(revision)
        .fetch_optional(pool)
        .await?;
        Ok(r.map(|(boundary, actor, exec, at, snap)| {
            json!({"revision": revision, "boundary": boundary, "actor": actor, "execution_id": exec, "at": at,
                   "snapshot": serde_json::from_str::<Value>(&snap).unwrap_or_else(|_| json!({})),
                   "native_engine_checkpoint": false})
        }))
    }

    /// The snapshot recorded at the latest safe checkpoint.
    pub async fn checkpoint(pool: &SqlitePool, task_id: &str) -> Result<Option<Value>> {
        let r: Option<(i64, String, String, i64, String)> = sqlx::query_as(
            "SELECT r.revision,r.boundary,r.actor,r.created_at,r.snapshot_json FROM task_progress p
             JOIN task_progress_revisions r ON r.task_id=p.task_id AND r.revision=p.checkpoint_revision WHERE p.task_id=?",
        )
        .bind(task_id)
        .fetch_optional(pool)
        .await?;
        Ok(r.map(|(revision, boundary, actor, at, snap)| {
            json!({"revision": revision, "boundary": boundary, "actor": actor, "at": at,
                   "snapshot": serde_json::from_str::<Value>(&snap).unwrap_or_else(|_| json!({})),
                   "native_engine_checkpoint": false})
        }))
    }

    /// An Execution ended: decide what the Task's outcome actually is. Idempotent per execution. Returns the Task row
    /// transition `(status, lane, retry_increment)`, which the caller applies in the same transaction when it owns
    /// one; [`Self::settle_execution`] is the self-contained variant.
    pub async fn settle_in(
        c: &mut SqliteConnection,
        task_id: &str,
        execution_id: &str,
        state: &str,
        outcome_code: Option<&str>,
        side_effects: &str,
        now: i64,
    ) -> Result<(&'static str, &'static str, i64)> {
        let mut p = ensure_tx(c, task_id, now).await?;
        let done: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM task_progress_revisions WHERE execution_id=? AND boundary='execution_end'",
        )
        .bind(execution_id)
        .fetch_optional(&mut *c)
        .await?;
        let progressed: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM task_progress_revisions WHERE task_id=? AND execution_id=? AND boundary IN ('report','verification') LIMIT 1",
        )
        .bind(task_id)
        .bind(execution_id)
        .fetch_optional(&mut *c)
        .await?;
        let transition = Self::transition(&p, state, progressed.is_some());
        if done.is_some() {
            return Ok(transition);
        }
        let boundary = if outcome_code.is_some_and(|c| c.contains("BUDGET") || c.contains("LIMIT"))
        {
            "budget"
        } else {
            "execution_end"
        };
        match state {
            "completed" => {
                if p.continuation == "complete" {
                    p.end_reason = None;
                } else if p.continuation == "blocked" {
                    p.end_reason = Some("BLOCKED".into());
                } else if !p.steps.is_empty() && progressed.is_none() {
                    p.continuation = "review_required".into();
                    p.end_reason = Some("NO_PROGRESS_REPORTED".into());
                } else if p.steps.is_empty() {
                    p.continuation = "awaiting_verification".into();
                    p.end_reason = Some("NO_DEFINED_STEPS".into());
                } else {
                    p.continuation = if p.steps.iter().any(|s| s.state == "claimed")
                        && !p.steps.iter().any(|s| s.state == "pending")
                    {
                        "awaiting_verification"
                    } else {
                        "continuable"
                    }
                    .into();
                    p.end_reason = Some("EXECUTION_ENDED_UNFINISHED".into());
                }
            }
            "cancelled" => {
                p.end_reason = Some("CANCELLED".into());
            }
            _ => {
                p.continuation = "recovery_required".into();
                p.end_reason = Some(if side_effects == "possible" {
                    "SIDE_EFFECTS_POSSIBLE".to_owned()
                } else {
                    outcome_code
                        .unwrap_or("EXECUTION_FAILED")
                        .chars()
                        .take(120)
                        .collect()
                });
            }
        }
        if !p.executions.iter().any(|e| e == execution_id) {
            p.executions.push(execution_id.to_owned());
            if p.executions.len() > MAX_EXECUTIONS {
                p.executions.remove(0);
            }
        }
        p.last_execution_id = Some(execution_id.to_owned());
        p.revision += 1;
        p.checkpoint_revision = p.revision;
        p.updated_at = now;
        write(
            c,
            &p,
            boundary,
            &format!("execution:{execution_id}"),
            Some(execution_id),
            false,
        )
        .await?;
        Ok(Self::transition(&p, state, progressed.is_some()))
    }

    fn transition(
        p: &Progress,
        state: &str,
        progressed: bool,
    ) -> (&'static str, &'static str, i64) {
        match state {
            "completed" => match p.continuation.as_str() {
                "complete" => ("completed", "review", 0),
                "continuable" => ("ready", "planned", 0),
                "awaiting_verification" => ("paused", "review", 0),
                "blocked" => ("paused", "in_progress", 0),
                _ => {
                    let _ = progressed;
                    ("paused", "review", 0)
                }
            },
            "cancelled" => ("paused", "in_progress", 0),
            _ => ("failed", "in_progress", 1),
        }
    }

    /// Self-contained settlement for an Execution that has no dispatch intent (a manual Continue Task or run).
    pub async fn settle_execution(
        pool: &SqlitePool,
        task_id: &str,
        execution_id: &str,
        state: &str,
        outcome_code: Option<&str>,
        side_effects: &str,
        now: i64,
    ) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let (status, lane, retry) = Self::settle_in(
            &mut tx,
            task_id,
            execution_id,
            state,
            outcome_code,
            side_effects,
            now,
        )
        .await?;
        sqlx::query("UPDATE roadmap_tasks SET claim_intent_id=NULL,claimed_at=NULL,status=?2,lane=?3,retry_count=retry_count+?4,row_version=row_version+1,updated_at=?5
                     WHERE id=?1 AND (claim_intent_id IS NULL OR claim_intent_id LIKE 'manual:%')")
            .bind(task_id).bind(status).bind(lane).bind(retry).bind(now)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Finished executions that belong to a Task and were not settled yet (manual runs; dispatch intents settle their
    /// own through the scheduler). Bounded.
    pub async fn unsettled_manual(
        pool: &SqlitePool,
    ) -> Result<Vec<(String, String, String, Option<String>, String)>> {
        Ok(sqlx::query_as(
            "SELECT e.task_ref,e.id,e.state,e.outcome_code,e.side_effects FROM crew_executions e
             WHERE e.task_ref IS NOT NULL AND e.state IN ('completed','failed','cancelled','interrupted')
               AND EXISTS (SELECT 1 FROM roadmap_tasks t WHERE t.id=e.task_ref AND t.claim_intent_id LIKE 'manual:%')
               AND NOT EXISTS (SELECT 1 FROM task_progress_revisions r WHERE r.execution_id=e.id AND r.boundary IN ('execution_end','budget'))
             LIMIT 50",
        )
        .fetch_all(pool)
        .await?)
    }

    /// Atomic owner claim for a manual Continue Task: exactly one caller wins, and an automatic dispatch cannot
    /// claim the same Task meanwhile (same `claim_intent_id` column and index).
    pub async fn claim_manual(
        pool: &SqlitePool,
        task_id: &str,
        crew_id: &str,
        ask: &crate::repo::crew_exec::Limits,
        now: i64,
    ) -> Result<String> {
        let claim = format!("manual:{}", uuid::Uuid::new_v4().simple());
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        if super::recruitment::task_waits_for_owner(&mut tx, task_id).await? {
            return Err(conflict("RECRUITMENT_PENDING"));
        }
        // the cumulative Task budget is checked in the claim transaction, exactly like an automatic dispatch
        if let Some(code) =
            crate::repo::task_budget::TaskBudgetRepository::check_in(&mut tx, task_id, ask).await?
        {
            return Err(conflict(code));
        }
        let n = sqlx::query("UPDATE roadmap_tasks SET claim_intent_id=?2,claimed_at=?3,status='running',lane='in_progress',row_version=row_version+1,updated_at=?3
                WHERE id=?1 AND claim_intent_id IS NULL AND status IN ('ready','paused','failed') AND assignee_crew_id=?4")
            .bind(task_id).bind(&claim).bind(now).bind(crew_id).execute(&mut *tx).await?;
        if n.rows_affected() == 0 {
            return Err(conflict("TASK_NOT_CLAIMABLE"));
        }
        tx.commit().await?;
        Ok(claim)
    }
    /// Give a manual claim back when no Execution was created.
    pub async fn release_manual(
        pool: &SqlitePool,
        task_id: &str,
        claim: &str,
        status: &str,
        lane: &str,
        now: i64,
    ) -> Result<()> {
        sqlx::query("UPDATE roadmap_tasks SET claim_intent_id=NULL,claimed_at=NULL,status=?3,lane=?4,row_version=row_version+1,updated_at=?5 WHERE id=?1 AND claim_intent_id=?2")
            .bind(task_id).bind(claim).bind(status).bind(lane).bind(now).execute(pool).await?;
        Ok(())
    }

    /// May this Task be continued, and by whom? Pure local checks; nothing here touches an Engine or provider.
    /// `automatic = false` is the owner's explicit Continue Task. Recovery is never bypassed: a failed or interrupted
    /// Execution has to be reviewed (resolved) first, and possible side effects need the owner's acknowledgement.
    pub async fn eligibility(
        pool: &SqlitePool,
        task_id: &str,
        automatic: bool,
        ack_side_effects: bool,
        _now: i64,
    ) -> Result<Eligibility> {
        let mut conn = pool.acquire().await?;
        let t: Option<(String, Option<String>, Option<String>, i64)> = sqlx::query_as(
            "SELECT status,assignee_crew_id,claim_intent_id,retry_count FROM roadmap_tasks WHERE id=?",
        )
        .bind(task_id)
        .fetch_optional(&mut *conn)
        .await?;
        let Some((status, assignee, claim, retries)) = t else {
            return Err(StoreError::NotFound("task".into()));
        };
        let p = load(&mut conn, task_id).await?;
        let rev = p.as_ref().map_or(0, |x| x.revision);
        let refuse = |code: &'static str| {
            Ok(Eligibility {
                eligible: false,
                code: Some(code),
                assignee: assignee.clone(),
                revision: rev,
            })
        };
        if claim.is_some() {
            return refuse("TASK_CLAIMED");
        }
        if status == "completed" {
            return refuse("TASK_COMPLETED");
        }
        if assignee.is_none() {
            return refuse("TASK_NOT_ASSIGNED");
        }
        // No progress row yet: a Task nobody worked on, continuable from the beginning (its row is created on dispatch).
        let continuation = p
            .as_ref()
            .map_or("continuable", |x| x.continuation.as_str());
        if p.as_ref().is_some_and(|x| {
            x.continuation == "complete" || (!x.unfinished() && !x.steps.is_empty())
        }) {
            return refuse("TASK_COMPLETE");
        }
        // The Task depends on a recruitment request the owner has not decided: nothing may start it (no polling, no cost).
        if super::recruitment::task_waits_for_owner(&mut conn, task_id).await? {
            return refuse("RECRUITMENT_PENDING");
        }
        if automatic && status != "ready" {
            return refuse("TASK_NOT_READY");
        }
        if !matches!(status.as_str(), "ready" | "paused" | "failed") {
            return refuse("TASK_NOT_CONTINUABLE");
        }
        match continuation {
            "blocked" => return refuse("TASK_BLOCKED"),
            "review_required" => return refuse("OWNER_REVIEW_REQUIRED"),
            "awaiting_verification" => return refuse("AWAITING_VERIFICATION"),
            "recovery_required" if automatic => return refuse("RECOVERY_REQUIRED"),
            _ => {}
        }
        // Recovery (#205): the newest failed/interrupted Execution of this Task must have been reviewed and resolved.
        let last: Option<(String, String, String, Option<String>)> = sqlx::query_as(
            "SELECT e.id,e.state,e.side_effects,r.state FROM crew_executions e
             LEFT JOIN crew_incident_reviews r ON r.execution_id=e.id
             WHERE e.task_ref=? ORDER BY e.created_at DESC,e.id DESC LIMIT 1",
        )
        .bind(task_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((_, st, side, review)) = last {
            if matches!(st.as_str(), "queued" | "running") {
                return refuse("TASK_CLAIMED");
            }
            if matches!(st.as_str(), "failed" | "interrupted") {
                if automatic || review.as_deref() != Some("resolved") {
                    return refuse("RECOVERY_REQUIRED");
                }
                if side == "possible" && !ack_side_effects {
                    return refuse("SIDE_EFFECTS_UNRESOLVED");
                }
            }
        }
        if retries >= MAX_FAILED_ATTEMPTS {
            return refuse("CONTINUATION_LIMIT");
        }
        Ok(Eligibility {
            eligible: true,
            code: None,
            assignee,
            revision: rev,
        })
    }
}

fn recompute_keep(p: &mut Progress) {
    let keep = p.continuation.clone();
    recompute(p);
    if keep == "review_required" {
        p.continuation = keep;
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Eligibility {
    pub eligible: bool,
    pub code: Option<&'static str>,
    pub assignee: Option<String>,
    pub revision: i64,
}
