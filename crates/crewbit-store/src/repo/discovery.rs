//! Project Discovery persistence (#226): planning sessions, their conversation, brief revisions and the turn ledger.
//!
//! A turn is one execution on the shared `execution_jobs` lease. It is read back as a [`CrewExecution`] so the Brain
//! Gateway and Engine runners enforce exactly the same limits as for any execution; `project_id` is empty because no
//! Project exists. Nothing here writes a Project, Task, repository or usage row of one.

use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool};

use super::crew_exec::{CrewExecEvent, CrewExecution, Limits, Usage};
use super::discovery_brief::{Brief, SECTIONS};
use super::execution::{ExecutionRepository, JobLease};
use crate::error::{Result, StoreError};

pub const JOB_KIND: &str = "discovery_turn";
/// Default cumulative limits for newly created discovery drafts. Existing drafts keep the limits they were created
/// with; later owner edits never reset usage.
pub const DEFAULT_MAX_TURNS: i64 = 20;
pub const DEFAULT_MAX_REQUESTS: i64 = 100;
pub const DEFAULT_MAX_TOKENS: i64 = 200_000;
/// Owner-initiated retries of one message.
pub const MAX_TURN_RETRIES: i64 = 3;
/// Smallest token budget worth starting a turn with.
const MIN_TURN_TOKENS: i64 = 1000;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
fn conflict(code: &str) -> StoreError {
    StoreError::Conflict(code.to_owned())
}
fn missing() -> StoreError {
    StoreError::NotFound("discovery".into())
}
fn parsed(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: String,
    pub owner_id: String,
    pub crew_id: String,
    pub title: String,
    pub skill_ids_json: String,
    pub starting_point_json: String,
    pub repository_intent_json: String,
    pub review_ready: bool,
    pub conversation_revision: i64,
    pub brief_revision: i64,
    pub max_turns: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub row_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub crew_id: String,
    pub title: String,
    pub skill_ids: Vec<String>,
    pub starting_point: Value,
    pub repository_intent: Value,
    pub review_ready: bool,
    pub conversation_revision: i64,
    pub brief_revision: i64,
    pub row_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<SessionRow> for Session {
    fn from(r: SessionRow) -> Self {
        Self {
            skill_ids: serde_json::from_str(&r.skill_ids_json).unwrap_or_default(),
            starting_point: parsed(&r.starting_point_json),
            repository_intent: parsed(&r.repository_intent_json),
            id: r.id,
            crew_id: r.crew_id,
            title: r.title,
            review_ready: r.review_ready,
            conversation_revision: r.conversation_revision,
            brief_revision: r.brief_revision,
            row_version: r.row_version,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// The owner-editable configuration of a session.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    pub crew_id: String,
    pub title: String,
    pub skill_ids: Vec<String>,
    pub starting_point: Value,
    pub repository_intent: Value,
    pub review_ready: bool,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Message {
    pub seq: i64,
    pub role: String,
    pub content: String,
    pub turn_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Turn {
    pub id: String,
    pub session_id: String,
    pub message_seq: i64,
    pub intent: String,
    pub crew_id: String,
    pub crew_name: String,
    pub engine_integration_id: String,
    pub engine_kind: String,
    pub brain_integration_id: String,
    pub model: String,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    pub fallback_used: bool,
    pub state: String,
    pub outcome_code: Option<String>,
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub provider_requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub usage_basis: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub retry_of: Option<String>,
}

#[derive(sqlx::FromRow)]
struct TurnExtra {
    session_id: String,
    message_seq: i64,
    intent: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Budget {
    pub max_turns: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub used_turns: i64,
    /// Requests and tokens counted against the budget. A turn whose provider reported no usage counts as its full
    /// per-turn allowance; cost is not known and not estimated.
    pub used_requests: i64,
    pub used_tokens: i64,
}

#[derive(Debug, Clone)]
pub struct NewTurn {
    pub crew_id: String,
    pub crew_name: String,
    pub engine_integration_id: String,
    pub engine_kind: String,
    pub brain_integration_id: String,
    pub model: String,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    pub compat_state: String,
    pub limits: Limits,
    pub requested_by: String,
}

/// What a turn answers: a new owner message, or again the message of a turn that did not complete.
#[derive(Debug, Clone)]
pub enum Ask {
    Message {
        content: String,
        client_id: String,
        conversation_revision: i64,
        intent: String,
    },
    Retry(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct BriefRevision {
    pub revision: i64,
    pub source: String,
    pub status: String,
    pub base_revision: i64,
    pub brief: Brief,
    /// Sections whose current content was written by the owner.
    pub owner_sections: Vec<String>,
    pub turn_id: Option<String>,
    pub created_at: i64,
}

#[derive(sqlx::FromRow)]
struct BriefRow {
    revision: i64,
    source: String,
    status: String,
    base_revision: i64,
    body_json: String,
    owner_sections_json: String,
    turn_id: Option<String>,
    created_at: i64,
}

impl From<BriefRow> for BriefRevision {
    fn from(r: BriefRow) -> Self {
        Self {
            brief: serde_json::from_str(&r.body_json).unwrap_or_default(),
            owner_sections: serde_json::from_str(&r.owner_sections_json).unwrap_or_default(),
            revision: r.revision,
            source: r.source,
            status: r.status,
            base_revision: r.base_revision,
            turn_id: r.turn_id,
            created_at: r.created_at,
        }
    }
}

macro_rules! session_cols {
    () => {
        "id,owner_id,crew_id,title,skill_ids_json,starting_point_json,repository_intent_json,review_ready,
         conversation_revision,brief_revision,max_turns,max_requests,max_tokens,row_version,created_at,updated_at"
    };
}
/// A turn in the shape of a [`CrewExecution`].
macro_rules! exec_cols {
    () => {
        "id,job_id,crew_id,crew_name,'' AS project_id,NULL AS task_ref,engine_integration_id,engine_kind,
         brain_integration_id,model,fallback_enabled,fallback_brain_integration_id,fallback_model,compat_state,state,
         outcome_code,max_duration_s,max_requests,max_tokens,max_fallbacks,provider_requests,input_tokens,output_tokens,
         usage_basis,fallback_used,active_brain_integration_id,active_model,side_effects,requested_by,created_at,
         started_at,finished_at,retry_of"
    };
}
macro_rules! brief_cols {
    () => {
        "revision,source,status,base_revision,body_json,owner_sections_json,turn_id,created_at"
    };
}

async fn session_row(c: &mut SqliteConnection, owner: &str, id: &str) -> Result<SessionRow> {
    sqlx::query_as(concat!(
        "SELECT ",
        session_cols!(),
        " FROM discovery_sessions WHERE id=? AND owner_id=?"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(c)
    .await?
    .ok_or_else(missing)
}

async fn active_turn(c: &mut SqliteConnection, session: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM discovery_turns WHERE session_id=? AND state IN ('queued','running')",
    )
    .bind(session)
    .fetch_optional(c)
    .await?)
}

async fn budget_of(c: &mut SqliteConnection, s: &SessionRow) -> Result<Budget> {
    let (turns, requests, tokens): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*),
            COALESCE(SUM(CASE WHEN state IN ('queued','running') THEN max_requests WHEN provider_requests=0 THEN 0
                              WHEN usage_basis<>'measured' THEN max(max_requests,provider_requests) ELSE provider_requests END),0),
            COALESCE(SUM(CASE WHEN state IN ('queued','running') THEN max_tokens WHEN provider_requests=0 THEN 0
                              WHEN usage_basis<>'measured' THEN max(max_tokens,input_tokens+output_tokens) ELSE input_tokens+output_tokens END),0)
         FROM discovery_turns WHERE session_id=?",
    )
    .bind(&s.id)
    .fetch_one(c)
    .await?;
    Ok(Budget {
        max_turns: s.max_turns,
        max_requests: s.max_requests,
        max_tokens: s.max_tokens,
        used_turns: turns,
        used_requests: requests,
        used_tokens: tokens,
    })
}

async fn current_brief(c: &mut SqliteConnection, session: &str) -> Result<Option<BriefRevision>> {
    Ok(sqlx::query_as::<_, BriefRow>(concat!(
        "SELECT ",
        brief_cols!(),
        " FROM discovery_briefs WHERE session_id=? AND status='current'"
    ))
    .bind(session)
    .fetch_optional(c)
    .await?
    .map(Into::into))
}

/// Append a brief revision and advance the session's counter.
#[allow(clippy::too_many_arguments)]
async fn put_brief(
    c: &mut SqliteConnection,
    session: &str,
    source: &str,
    status: &str,
    base: i64,
    brief: &Brief,
    owner_sections: &[String],
    turn: Option<&str>,
) -> Result<i64> {
    let t = now();
    let revision: i64 = sqlx::query_scalar(
        "UPDATE discovery_sessions SET brief_revision=brief_revision+1,updated_at=?2 WHERE id=?1 RETURNING brief_revision",
    )
    .bind(session)
    .bind(t)
    .fetch_one(&mut *c)
    .await?;
    let body = serde_json::to_string(brief).map_err(|_| StoreError::Invalid("brief".into()))?;
    sqlx::query("INSERT INTO discovery_briefs(session_id,revision,source,status,base_revision,body_json,owner_sections_json,turn_id,created_at) VALUES(?,?,?,?,?,?,?,?,?)")
        .bind(session).bind(revision).bind(source).bind(status).bind(base).bind(body)
        .bind(json!(owner_sections).to_string()).bind(turn).bind(t)
        .execute(c).await?;
    Ok(revision)
}

/// The revision number of the current brief (0 before any brief exists).
async fn require_current(
    c: &mut SqliteConnection,
    session: &str,
    expected: i64,
) -> Result<Option<BriefRevision>> {
    let current = current_brief(c, session).await?;
    if current.as_ref().map_or(0, |b| b.revision) != expected {
        return Err(conflict("BRIEF_REVISION_CONFLICT"));
    }
    Ok(current)
}

pub struct DiscoveryRepository;

/// A draft that already produced its Project is read-only history. Call inside the writing transaction.
async fn require_open(conn: &mut SqliteConnection, session: &str) -> Result<()> {
    let done: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM project_provisionings WHERE session_id=?")
            .bind(session)
            .fetch_optional(conn)
            .await?;
    if done.is_some() {
        return Err(conflict("SESSION_PROVISIONED"));
    }
    Ok(())
}

impl DiscoveryRepository {
    /// # Errors
    /// Query errors.
    pub async fn create(pool: &SqlitePool, owner: &str, c: &SessionConfig) -> Result<Session> {
        let id = uuid::Uuid::new_v4().to_string();
        let t = now();
        sqlx::query("INSERT INTO discovery_sessions(id,owner_id,crew_id,title,skill_ids_json,starting_point_json,repository_intent_json,max_turns,max_requests,max_tokens,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&id).bind(owner).bind(&c.crew_id).bind(&c.title).bind(json!(c.skill_ids).to_string())
            .bind(c.starting_point.to_string()).bind(c.repository_intent.to_string())
            .bind(DEFAULT_MAX_TURNS).bind(DEFAULT_MAX_REQUESTS).bind(DEFAULT_MAX_TOKENS)
            .bind(t).bind(t)
            .execute(pool).await?;
        Self::get(pool, owner, &id).await
    }

    /// # Errors
    /// `NotFound` (also for another owner's session) or a query error.
    pub async fn get(pool: &SqlitePool, owner: &str, id: &str) -> Result<Session> {
        let mut c = pool.acquire().await?;
        Ok(session_row(&mut c, owner, id).await?.into())
    }

    /// Newest first, bounded.
    ///
    /// # Errors
    /// Query errors.
    pub async fn list(
        pool: &SqlitePool,
        owner: &str,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<Session>> {
        let rows: Vec<SessionRow> = sqlx::query_as(concat!(
            "SELECT ",
            session_cols!(),
            " FROM discovery_sessions WHERE owner_id=? ORDER BY updated_at DESC,id LIMIT ? OFFSET ?"
        ))
        .bind(owner)
        .bind(limit.clamp(1, 100))
        .bind(offset.clamp(0, 100_000))
        .fetch_all(pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// # Errors
    /// `Conflict("REVISION_CONFLICT" | "TURN_ACTIVE")`, `NotFound` or a query error.
    pub async fn update(
        pool: &SqlitePool,
        owner: &str,
        id: &str,
        row_version: i64,
        cfg: &SessionConfig,
    ) -> Result<Session> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let row = session_row(&mut tx, owner, id).await?;
        require_open(&mut tx, id).await?;
        if row.row_version != row_version {
            return Err(conflict("REVISION_CONFLICT"));
        }
        // the Crew answering cannot be swapped while it is answering
        if row.crew_id != cfg.crew_id && active_turn(&mut tx, id).await?.is_some() {
            return Err(conflict("TURN_ACTIVE"));
        }
        sqlx::query("UPDATE discovery_sessions SET crew_id=?,title=?,skill_ids_json=?,starting_point_json=?,repository_intent_json=?,review_ready=?,row_version=row_version+1,updated_at=? WHERE id=?")
            .bind(&cfg.crew_id).bind(&cfg.title).bind(json!(cfg.skill_ids).to_string())
            .bind(cfg.starting_point.to_string()).bind(cfg.repository_intent.to_string())
            .bind(cfg.review_ready).bind(now()).bind(id)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Self::get(pool, owner, id).await
    }

    /// Delete a draft's content (conversation and briefs). Execution and usage records stay.
    ///
    /// # Errors
    /// `Conflict("REVISION_CONFLICT" | "TURN_ACTIVE")`, `NotFound` or a query error.
    pub async fn delete(pool: &SqlitePool, owner: &str, id: &str, row_version: i64) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        require_open(&mut tx, id).await?;
        if session_row(&mut tx, owner, id).await?.row_version != row_version {
            return Err(conflict("REVISION_CONFLICT"));
        }
        if active_turn(&mut tx, id).await?.is_some() {
            return Err(conflict("TURN_ACTIVE"));
        }
        sqlx::query("DELETE FROM discovery_sessions WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// # Errors
    /// `NotFound` or a query error.
    pub async fn budget(pool: &SqlitePool, owner: &str, id: &str) -> Result<Budget> {
        let mut c = pool.acquire().await?;
        let row = session_row(&mut c, owner, id).await?;
        budget_of(&mut c, &row).await
    }

    /// Owner decision, audited.
    ///
    /// # Errors
    /// `Invalid`, `Conflict("REVISION_CONFLICT")`, `NotFound` or a query error.
    pub async fn set_budget(
        pool: &SqlitePool,
        owner: &str,
        id: &str,
        row_version: i64,
        (turns, requests, tokens): (i64, i64, i64),
    ) -> Result<Session> {
        if !(1..=500).contains(&turns)
            || !(1..=10_000).contains(&requests)
            || !(1..=100_000_000).contains(&tokens)
        {
            return Err(StoreError::Invalid("budget".into()));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let row = session_row(&mut tx, owner, id).await?;
        require_open(&mut tx, id).await?;
        if row.row_version != row_version {
            return Err(conflict("REVISION_CONFLICT"));
        }
        let t = now();
        sqlx::query("UPDATE discovery_sessions SET max_turns=?,max_requests=?,max_tokens=?,row_version=row_version+1,updated_at=? WHERE id=?")
            .bind(turns).bind(requests).bind(tokens).bind(t).bind(id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO discovery_budget_audit(session_id,actor,before_json,after_json,created_at) VALUES(?,?,?,?,?)")
            .bind(id).bind(owner)
            .bind(json!({"max_turns":row.max_turns,"max_requests":row.max_requests,"max_tokens":row.max_tokens}).to_string())
            .bind(json!({"max_turns":turns,"max_requests":requests,"max_tokens":tokens}).to_string())
            .bind(t).execute(&mut *tx).await?;
        tx.commit().await?;
        Self::get(pool, owner, id).await
    }

    /// A page of the conversation, oldest first, ending before `before` (the newest page when `None`).
    ///
    /// # Errors
    /// `NotFound` or a query error.
    pub async fn messages(
        pool: &SqlitePool,
        owner: &str,
        id: &str,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<Message>> {
        let mut c = pool.acquire().await?;
        session_row(&mut c, owner, id).await?;
        let mut rows: Vec<Message> = sqlx::query_as(
            "SELECT seq,role,content,turn_id,created_at FROM discovery_messages
             WHERE session_id=? AND seq < ? ORDER BY seq DESC LIMIT ?",
        )
        .bind(id)
        .bind(before.unwrap_or(i64::MAX))
        .bind(limit.clamp(1, 100))
        .fetch_all(&mut *c)
        .await?;
        rows.reverse();
        Ok(rows)
    }

    /// The turn already created for this client message id, if any (duplicate submissions start nothing).
    ///
    /// # Errors
    /// `NotFound` or a query error.
    pub async fn turn_for_client(
        pool: &SqlitePool,
        owner: &str,
        id: &str,
        client_id: &str,
    ) -> Result<Option<Turn>> {
        let mut c = pool.acquire().await?;
        session_row(&mut c, owner, id).await?;
        let found: Option<String> = sqlx::query_scalar("SELECT t.id FROM discovery_messages m JOIN discovery_turns t ON t.session_id=m.session_id AND t.message_seq=m.seq
             WHERE m.session_id=? AND m.client_id=? ORDER BY t.created_at DESC,t.rowid DESC LIMIT 1")
            .bind(id).bind(client_id).fetch_optional(&mut *c).await?;
        match found {
            Some(t) => Ok(Some(Self::turn(pool, id, &t).await?)),
            None => Ok(None),
        }
    }

    /// Create a queued turn, its job and (for a new message) the owner's message in one transaction. Enforces one
    /// active turn per session, one active execution per Crew Member, the workspace limit and the session budget.
    ///
    /// # Errors
    /// `Conflict` with a stable code, `NotFound`, or a query error.
    #[allow(clippy::too_many_lines)]
    pub async fn create_turn(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
        ask: &Ask,
        n: &NewTurn,
        max_active: i64,
    ) -> Result<String> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let row = session_row(&mut tx, owner, session).await?;
        require_open(&mut tx, session).await?;
        if row.crew_id != n.crew_id {
            return Err(conflict("REVISION_CONFLICT"));
        }
        if active_turn(&mut tx, session).await?.is_some() {
            return Err(conflict("TURN_ACTIVE"));
        }
        let (busy, active): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(crew_id=?),0),COUNT(*) FROM (
                SELECT crew_id FROM crew_executions WHERE state IN ('queued','running')
                UNION ALL SELECT crew_id FROM discovery_turns WHERE state IN ('queued','running'))",
        )
        .bind(&n.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        if busy > 0 {
            return Err(conflict("CREW_BUSY"));
        }
        if active >= max_active {
            return Err(conflict("EXECUTION_LIMIT"));
        }
        let budget = budget_of(&mut tx, &row).await?;
        let requests = n
            .limits
            .max_requests
            .min(budget.max_requests - budget.used_requests);
        let tokens = n
            .limits
            .max_tokens
            .min(budget.max_tokens - budget.used_tokens);
        if budget.used_turns >= budget.max_turns || requests < 1 || tokens < MIN_TURN_TOKENS {
            return Err(conflict("DISCOVERY_BUDGET_EXHAUSTED"));
        }
        let t = now();
        let (seq, intent, retry_of, key) = match ask {
            Ask::Message {
                content,
                client_id,
                conversation_revision,
                intent,
            } => {
                if *conversation_revision != row.conversation_revision {
                    return Err(conflict("CONVERSATION_CHANGED"));
                }
                let seq: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(seq),0)+1 FROM discovery_messages WHERE session_id=?",
                )
                .bind(session)
                .fetch_one(&mut *tx)
                .await?;
                sqlx::query("INSERT INTO discovery_messages(session_id,seq,role,content,client_id,created_at) VALUES(?,?,'owner',?,?,?)")
                    .bind(session).bind(seq).bind(content).bind(client_id).bind(t).execute(&mut *tx).await?;
                sqlx::query("UPDATE discovery_sessions SET conversation_revision=conversation_revision+1,review_ready=0,updated_at=? WHERE id=?")
                    .bind(t).bind(session).execute(&mut *tx).await?;
                (
                    seq,
                    intent.clone(),
                    None,
                    format!("discovery:{session}:{client_id}"),
                )
            }
            Ask::Retry(original) => {
                let found: Option<(String, i64, String)> = sqlx::query_as(
                    "SELECT state,message_seq,intent FROM discovery_turns WHERE id=? AND session_id=?",
                )
                .bind(original)
                .bind(session)
                .fetch_optional(&mut *tx)
                .await?;
                let (state, seq, intent) = found.ok_or_else(missing)?;
                // only the unanswered latest message can be asked again
                let (latest, tries, done): (i64, i64, i64) = sqlx::query_as(
                    "SELECT (SELECT MAX(seq) FROM discovery_messages WHERE session_id=?1),
                            COUNT(*),COALESCE(SUM(state='completed'),0) FROM discovery_turns WHERE session_id=?1 AND message_seq=?2",
                )
                .bind(session)
                .bind(seq)
                .fetch_one(&mut *tx)
                .await?;
                if state == "completed" || done > 0 || latest != seq {
                    return Err(conflict("RETRY_NOT_ELIGIBLE"));
                }
                if tries > MAX_TURN_RETRIES {
                    return Err(conflict("RETRY_LIMIT"));
                }
                (
                    seq,
                    intent,
                    Some(original.clone()),
                    format!("discovery:{session}:retry:{original}:{tries}"),
                )
            }
        };
        let jobs = ExecutionRepository;
        let job = jobs
            .enqueue(
                &mut tx,
                &key,
                JOB_KIND,
                &json!({"crew":n.crew_id}),
                1,
                Some(t + n.limits.max_duration_s * 1000 + 60_000),
                None,
                t,
            )
            .await?;
        let fallback = n.fallback_brain_integration_id.is_some();
        sqlx::query("INSERT INTO discovery_turns(id,job_id,session_id,message_seq,intent,crew_id,crew_name,engine_integration_id,engine_kind,
             brain_integration_id,model,fallback_enabled,fallback_brain_integration_id,fallback_model,compat_state,state,max_duration_s,
             max_requests,max_tokens,max_fallbacks,requested_by,created_at,retry_of) VALUES(?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,'queued',?15,?16,?17,?18,?19,?20,?21)")
            .bind(&job.id).bind(session).bind(seq).bind(&intent).bind(&n.crew_id).bind(&n.crew_name)
            .bind(&n.engine_integration_id).bind(&n.engine_kind).bind(&n.brain_integration_id).bind(&n.model)
            .bind(fallback).bind(&n.fallback_brain_integration_id).bind(&n.fallback_model).bind(&n.compat_state)
            .bind(n.limits.max_duration_s).bind(requests).bind(tokens).bind(n.limits.max_fallbacks)
            .bind(&n.requested_by).bind(t).bind(&retry_of)
            .execute(&mut *tx).await?;
        Self::event_tx(
            &mut tx,
            &job.id,
            "turn_requested",
            &json!({"engine_kind":n.engine_kind,"intent":intent,"retry_of":retry_of}),
            t,
        )
        .await?;
        tx.commit().await?;
        Ok(job.id)
    }

    async fn event_tx(
        c: &mut SqliteConnection,
        turn: &str,
        kind: &str,
        detail: &Value,
        t: i64,
    ) -> Result<()> {
        sqlx::query("INSERT INTO discovery_turn_events(turn_id,kind,detail_json,occurred_at) VALUES(?,?,?,?)")
            .bind(turn).bind(kind).bind(detail.to_string()).bind(t).execute(c).await?;
        Ok(())
    }

    /// Append an event (no message or brief content).
    ///
    /// # Errors
    /// Query errors.
    pub async fn event(pool: &SqlitePool, turn: &str, kind: &str, detail: &Value) -> Result<()> {
        let mut c = pool.acquire().await?;
        Self::event_tx(&mut c, turn, kind, detail, now()).await
    }

    /// # Errors
    /// `NotFound` or a query error.
    pub async fn events(
        pool: &SqlitePool,
        session: &str,
        turn: &str,
    ) -> Result<Vec<CrewExecEvent>> {
        Self::turn(pool, session, turn).await?;
        Ok(sqlx::query_as("SELECT e.sequence,e.turn_id AS execution_id,t.crew_id,e.kind,e.detail_json AS detail,e.occurred_at
             FROM discovery_turn_events e JOIN discovery_turns t ON t.id=e.turn_id WHERE e.turn_id=? ORDER BY e.sequence LIMIT 500")
            .bind(turn).fetch_all(pool).await?)
    }

    /// The turn as the Gateway and runners see it.
    ///
    /// # Errors
    /// `NotFound` or a query error.
    pub async fn execution(pool: &SqlitePool, turn: &str) -> Result<CrewExecution> {
        sqlx::query_as(concat!(
            "SELECT ",
            exec_cols!(),
            " FROM discovery_turns WHERE id=?"
        ))
        .bind(turn)
        .fetch_optional(pool)
        .await?
        .ok_or_else(missing)
    }

    async fn view(pool: &SqlitePool, x: TurnExtra, id: &str) -> Result<Turn> {
        let e = Self::execution(pool, id).await?;
        Ok(Turn {
            id: e.id,
            session_id: x.session_id,
            message_seq: x.message_seq,
            intent: x.intent,
            crew_id: e.crew_id,
            crew_name: e.crew_name,
            engine_integration_id: e.engine_integration_id,
            engine_kind: e.engine_kind,
            brain_integration_id: e.brain_integration_id,
            model: e.model,
            fallback_brain_integration_id: e.fallback_brain_integration_id,
            fallback_model: e.fallback_model,
            fallback_used: e.fallback_used,
            state: e.state,
            outcome_code: e.outcome_code,
            max_duration_s: e.max_duration_s,
            max_requests: e.max_requests,
            max_tokens: e.max_tokens,
            provider_requests: e.provider_requests,
            input_tokens: e.input_tokens,
            output_tokens: e.output_tokens,
            usage_basis: e.usage_basis,
            created_at: e.created_at,
            started_at: e.started_at,
            finished_at: e.finished_at,
            retry_of: e.retry_of,
        })
    }

    /// # Errors
    /// `NotFound` (also when the turn belongs to another session) or a query error.
    pub async fn turn(pool: &SqlitePool, session: &str, id: &str) -> Result<Turn> {
        let x: TurnExtra = sqlx::query_as(
            "SELECT session_id,message_seq,intent FROM discovery_turns WHERE id=? AND session_id=?",
        )
        .bind(id)
        .bind(session)
        .fetch_optional(pool)
        .await?
        .ok_or_else(missing)?;
        Self::view(pool, x, id).await
    }

    /// # Errors
    /// Query errors.
    pub async fn latest_turn(pool: &SqlitePool, session: &str) -> Result<Option<Turn>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id FROM discovery_turns WHERE session_id=? ORDER BY created_at DESC,rowid DESC LIMIT 1",
        )
        .bind(session)
        .fetch_optional(pool)
        .await?;
        match id {
            Some(id) => Ok(Some(Self::turn(pool, session, &id).await?)),
            None => Ok(None),
        }
    }

    /// Queued → running under the job's lease. `None` when it is no longer queued (cancelled): nothing runs.
    ///
    /// # Errors
    /// Query errors.
    pub async fn start(pool: &SqlitePool, turn: &str, owner: &str) -> Result<Option<JobLease>> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let Some((duration, fence, key)) = sqlx::query_as::<_, (i64, i64, String)>(
            "SELECT d.max_duration_s,j.fence,j.idempotency_key FROM discovery_turns d JOIN execution_jobs j ON j.id=d.job_id
             WHERE d.id=? AND d.state='queued' AND j.status='queued'").bind(turn).fetch_optional(&mut *tx).await? else { return Ok(None) };
        sqlx::query("UPDATE execution_jobs SET status='running',lease_owner=?2,lease_expires_at=?3,fence=?4,attempts=attempts+1,updated_at=?5 WHERE id=?1")
            .bind(turn).bind(owner).bind(t + duration * 1000 + 30_000).bind(fence + 1).bind(t).execute(&mut *tx).await?;
        sqlx::query("UPDATE discovery_turns SET state='running',started_at=?2 WHERE id=?1")
            .bind(turn)
            .bind(t)
            .execute(&mut *tx)
            .await?;
        Self::event_tx(&mut tx, turn, "turn_started", &json!({}), t).await?;
        tx.commit().await?;
        Ok(Some(JobLease {
            id: turn.to_owned(),
            idempotency_key: key,
            fence: fence + 1,
        }))
    }

    /// Record the real outcome and, when completed, the Crew's reply, in one transaction.
    ///
    /// # Errors
    /// `Conflict` for a stale lease or a turn that is no longer running.
    pub async fn finish(
        pool: &SqlitePool,
        lease: &JobLease,
        state: &str,
        code: Option<&str>,
        reply: Option<&str>,
    ) -> Result<()> {
        if !matches!(state, "completed" | "failed" | "cancelled" | "interrupted") {
            return Err(StoreError::Invalid("terminal state".into()));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let jobs = ExecutionRepository;
        if state == "completed" {
            jobs.complete(&mut tx, lease, t).await?;
        } else {
            jobs.fail(&mut tx, lease, code.unwrap_or(state), false, 0, t)
                .await?;
        }
        let session: Option<String> = sqlx::query_scalar("UPDATE discovery_turns SET state=?2,outcome_code=?3,finished_at=?4 WHERE id=?1 AND state='running' RETURNING session_id")
            .bind(&lease.id).bind(state).bind(code).bind(t).fetch_optional(&mut *tx).await?;
        let session = session.ok_or_else(|| conflict("turn is not running"))?;
        if state == "completed"
            && let Some(reply) = reply
        {
            sqlx::query("INSERT INTO discovery_messages(session_id,seq,role,content,turn_id,created_at)
                 SELECT ?1,COALESCE(MAX(seq),0)+1,'crew',?2,?3,?4 FROM discovery_messages WHERE session_id=?1")
                .bind(&session).bind(reply).bind(&lease.id).bind(t).execute(&mut *tx).await?;
            sqlx::query("UPDATE discovery_sessions SET conversation_revision=conversation_revision+1,updated_at=? WHERE id=?")
                .bind(t).bind(&session).execute(&mut *tx).await?;
        }
        Self::event_tx(
            &mut tx,
            &lease.id,
            &format!("turn_{state}"),
            &json!({"code":code}),
            t,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Cancel a turn that has not started. Returns the state after the call.
    ///
    /// # Errors
    /// `NotFound` or a query error.
    pub async fn cancel_queued(pool: &SqlitePool, turn: &str) -> Result<String> {
        Self::end_unowned(pool, turn, "cancelled", "CANCELLED", false).await
    }

    async fn end_unowned(
        pool: &SqlitePool,
        turn: &str,
        state: &str,
        code: &str,
        running_too: bool,
    ) -> Result<String> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let changed = sqlx::query("UPDATE discovery_turns SET state=?2,outcome_code=?3,finished_at=?4 WHERE id=?1 AND (state='queued' OR (?5 AND state='running'))")
            .bind(turn).bind(state).bind(code).bind(t).bind(running_too).execute(&mut *tx).await?;
        if changed.rows_affected() == 1 {
            sqlx::query("UPDATE execution_jobs SET status='failed',last_error=?2,lease_owner=NULL,lease_expires_at=NULL,updated_at=?3 WHERE id=?1 AND status IN ('queued','running')")
                .bind(turn).bind(code).bind(t).execute(&mut *tx).await?;
            Self::event_tx(
                &mut tx,
                turn,
                &format!("turn_{state}"),
                &json!({"code":code}),
                t,
            )
            .await?;
        }
        let out: String = sqlx::query_scalar("SELECT state FROM discovery_turns WHERE id=?")
            .bind(turn)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(missing)?;
        tx.commit().await?;
        Ok(out)
    }

    /// Server start: no turn can still be running in this process. They are interrupted, never re-run.
    ///
    /// # Errors
    /// Query errors.
    pub async fn interrupt_open(pool: &SqlitePool) -> Result<usize> {
        let open: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM discovery_turns WHERE state IN ('queued','running')",
        )
        .fetch_all(pool)
        .await?;
        for id in &open {
            Self::end_unowned(pool, id, "interrupted", "SERVER_RESTARTED", true).await?;
        }
        Ok(open.len())
    }

    /// One provider request's usage. No Project usage row is written: there is no Project.
    ///
    /// # Errors
    /// Query errors.
    pub async fn add_usage(pool: &SqlitePool, turn: &str, u: &Usage) -> Result<()> {
        let measured = u.input_tokens.is_some() || u.output_tokens.is_some();
        let (i, o) = (
            i64::try_from(u.input_tokens.unwrap_or(0)).unwrap_or(i64::MAX),
            i64::try_from(u.output_tokens.unwrap_or(0)).unwrap_or(i64::MAX),
        );
        sqlx::query("UPDATE discovery_turns SET provider_requests=provider_requests+1,input_tokens=input_tokens+?2,output_tokens=output_tokens+?3,
             usage_basis=CASE WHEN ?4=1 AND (provider_requests=0 OR usage_basis='measured') THEN 'measured'
                              WHEN ?4=0 AND provider_requests=0 THEN 'unavailable' ELSE 'partial' END,
             fallback_used=fallback_used OR ?5,active_brain_integration_id=?6,active_model=?7 WHERE id=?1")
            .bind(turn).bind(i).bind(o).bind(measured).bind(u.fallback).bind(&u.brain_integration_id).bind(&u.model)
            .execute(pool).await?;
        Ok(())
    }

    /// # Errors
    /// Query errors.
    pub async fn note_failed_request(pool: &SqlitePool, turn: &str) -> Result<()> {
        sqlx::query("UPDATE discovery_turns SET provider_requests=provider_requests+1 WHERE id=?")
            .bind(turn)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// # Errors
    /// `NotFound` or a query error.
    pub async fn brief(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
    ) -> Result<(Option<BriefRevision>, Option<BriefRevision>)> {
        let mut c = pool.acquire().await?;
        session_row(&mut c, owner, session).await?;
        let current = current_brief(&mut c, session).await?;
        let proposed = sqlx::query_as::<_, BriefRow>(concat!(
            "SELECT ",
            brief_cols!(),
            " FROM discovery_briefs WHERE session_id=? AND status='proposed'"
        ))
        .bind(session)
        .fetch_optional(&mut *c)
        .await?
        .map(Into::into);
        Ok((current, proposed))
    }

    /// Newest first, bounded.
    ///
    /// # Errors
    /// `NotFound` or a query error.
    pub async fn revisions(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
        before: Option<i64>,
    ) -> Result<Vec<BriefRevision>> {
        let mut c = pool.acquire().await?;
        session_row(&mut c, owner, session).await?;
        let rows: Vec<BriefRow> = sqlx::query_as(concat!(
            "SELECT ",
            brief_cols!(),
            " FROM discovery_briefs WHERE session_id=? AND revision < ? ORDER BY revision DESC LIMIT 20"
        ))
        .bind(session)
        .bind(before.unwrap_or(i64::MAX))
        .fetch_all(&mut *c)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// The owner writes the brief. `expected` is the current revision they edited (0 for the first).
    ///
    /// # Errors
    /// `Conflict("BRIEF_REVISION_CONFLICT")`, `NotFound` or a query error.
    pub async fn save_brief(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
        expected: i64,
        brief: &Brief,
    ) -> Result<i64> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        session_row(&mut tx, owner, session).await?;
        require_open(&mut tx, session).await?;
        let current = require_current(&mut tx, session, expected).await?;
        let mut authored = current
            .as_ref()
            .map_or_else(Vec::new, |c| c.owner_sections.clone());
        let before = current
            .as_ref()
            .map_or_else(Brief::default, |c| c.brief.clone());
        for s in before.changed(brief) {
            if !authored.iter().any(|x| x == s) {
                authored.push(s.to_owned());
            }
        }
        sqlx::query("UPDATE discovery_briefs SET status='superseded' WHERE session_id=? AND status='current'")
            .bind(session).execute(&mut *tx).await?;
        let rev = put_brief(
            &mut tx, session, "owner", "current", expected, brief, &authored, None,
        )
        .await?;
        sqlx::query("UPDATE discovery_sessions SET review_ready=0 WHERE id=?")
            .bind(session)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rev)
    }

    /// Store a Crew proposal. It never changes the current brief; a newer one replaces an unanswered one.
    ///
    /// # Errors
    /// `Conflict("TURN_NOT_RUNNING")` or a query error.
    pub async fn propose(pool: &SqlitePool, turn: &str, brief: &Brief) -> Result<i64> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let session: Option<String> = sqlx::query_scalar(
            "SELECT t.session_id FROM discovery_turns t JOIN discovery_sessions s ON s.id=t.session_id WHERE t.id=? AND t.state='running'",
        )
        .bind(turn)
        .fetch_optional(&mut *tx)
        .await?;
        let session = session.ok_or_else(|| conflict("TURN_NOT_RUNNING"))?;
        let current = current_brief(&mut tx, &session).await?;
        let (base, before) =
            current.map_or_else(|| (0, Brief::default()), |c| (c.revision, c.brief));
        let mut brief = brief.clone();
        brief.keep_confirmed(&before);
        sqlx::query("UPDATE discovery_briefs SET status='superseded' WHERE session_id=? AND status='proposed'")
            .bind(&session).execute(&mut *tx).await?;
        let rev = put_brief(
            &mut tx,
            &session,
            "crew",
            "proposed",
            base,
            &brief,
            &[],
            Some(turn),
        )
        .await?;
        tx.commit().await?;
        Ok(rev)
    }

    /// Apply the named sections of the pending proposal. Sections the owner wrote are replaced only with
    /// `overwrite_owner_edits`.
    ///
    /// # Errors
    /// `Invalid`, `Conflict("BRIEF_REVISION_CONFLICT" | "PROPOSAL_NOT_PENDING" | "OWNER_EDIT_CONFLICT")`, `NotFound`.
    pub async fn accept(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
        proposal: i64,
        expected: i64,
        sections: &[String],
        overwrite_owner_edits: bool,
    ) -> Result<i64> {
        if sections.is_empty() || sections.iter().any(|s| !SECTIONS.contains(&s.as_str())) {
            return Err(StoreError::Invalid("sections".into()));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        session_row(&mut tx, owner, session).await?;
        require_open(&mut tx, session).await?;
        let current = require_current(&mut tx, session, expected).await?;
        let body: Option<String> = sqlx::query_scalar(
            "SELECT body_json FROM discovery_briefs WHERE session_id=? AND revision=? AND status='proposed'",
        )
        .bind(session)
        .bind(proposal)
        .fetch_optional(&mut *tx)
        .await?;
        let body = body.ok_or_else(|| conflict("PROPOSAL_NOT_PENDING"))?;
        let proposed: Brief =
            serde_json::from_str(&body).map_err(|_| StoreError::Invalid("brief".into()))?;
        let (before, mut authored) = current.map_or_else(
            || (Brief::default(), Vec::new()),
            |c| (c.brief, c.owner_sections),
        );
        let merged = before.take(&proposed, sections);
        let changed = before.changed(&merged);
        if !overwrite_owner_edits && changed.iter().any(|s| authored.iter().any(|o| o == s)) {
            return Err(conflict("OWNER_EDIT_CONFLICT"));
        }
        authored.retain(|o| !changed.iter().any(|s| s == o));
        sqlx::query("UPDATE discovery_briefs SET status=CASE status WHEN 'proposed' THEN 'accepted' ELSE 'superseded' END
             WHERE session_id=? AND status IN ('current','proposed')")
            .bind(session).execute(&mut *tx).await?;
        let rev = put_brief(
            &mut tx, session, "crew", "current", expected, &merged, &authored, None,
        )
        .await?;
        sqlx::query("UPDATE discovery_sessions SET review_ready=0 WHERE id=?")
            .bind(session)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(rev)
    }

    /// # Errors
    /// `Conflict("PROPOSAL_NOT_PENDING")`, `NotFound` or a query error.
    pub async fn reject(
        pool: &SqlitePool,
        owner: &str,
        session: &str,
        proposal: i64,
    ) -> Result<()> {
        let mut c = pool.acquire().await?;
        session_row(&mut c, owner, session).await?;
        require_open(&mut c, session).await?;
        let done = sqlx::query("UPDATE discovery_briefs SET status='rejected' WHERE session_id=? AND revision=? AND status='proposed'")
            .bind(session).bind(proposal).execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(conflict("PROPOSAL_NOT_PENDING"));
        }
        Ok(())
    }
}
