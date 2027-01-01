//! Scheduler persistence (#207, Slice 2).
//!
//! Automatic-execution policy, task assignment and atomic claim, dispatch intents, budget reservations, Heartbeat
//! state/history and immutable execution origins.
//!
//! Every function takes `now` explicitly so the scheduler is deterministic under a controlled clock. Nothing here
//! talks to an Engine or a provider: dispatch itself belongs to the Execution Manager.
#![allow(clippy::too_many_arguments, clippy::missing_errors_doc)]

use serde::Serialize;
use sqlx::{Connection, SqlitePool};

use crate::error::{Result, StoreError};
use crate::repo::task_progress::TaskProgressRepository;

/// Newest Heartbeat history rows kept per Crew Member.
pub const HEARTBEAT_RETENTION: i64 = 200;
/// Automatic executions that may be queued or running at the same time, workspace wide. Manual runs keep the rest of
/// the Execution Manager's capacity.
pub const AUTO_MAX_ACTIVE: i64 = 2;
pub const PRIORITIES: [&str; 4] = ["low", "medium", "high", "critical"];

// ---------------------------------------------------------------- policy

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PolicyRow {
    pub crew_id: String,
    pub authorized: bool,
    #[sqlx(rename = "projects_json")]
    pub projects: String,
    #[sqlx(rename = "priorities_json")]
    pub priorities: String,
    pub allow_unassigned: bool,
    pub allow_events: bool,
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_fallbacks: i64,
    pub period_executions: i64,
    pub period_requests: i64,
    pub period_tokens: i64,
    pub period_fallbacks: i64,
    pub revision: i64,
    pub row_version: i64,
    pub revoked_at: Option<i64>,
    pub updated_at: i64,
}

impl PolicyRow {
    #[must_use]
    pub fn project_ids(&self) -> Vec<String> {
        serde_json::from_str(&self.projects).unwrap_or_default()
    }
    #[must_use]
    pub fn priority_list(&self) -> Vec<String> {
        serde_json::from_str(&self.priorities).unwrap_or_default()
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct PolicyInput {
    pub authorized: bool,
    pub projects: Vec<String>,
    pub priorities: Vec<String>,
    pub allow_unassigned: bool,
    pub allow_events: bool,
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_fallbacks: i64,
    pub period_executions: i64,
    pub period_requests: i64,
    pub period_tokens: i64,
    pub period_fallbacks: i64,
}

macro_rules! policy_select {
    ($tail:literal) => {
        concat!(
            "SELECT crew_id,authorized,projects_json,priorities_json,allow_unassigned,allow_events,max_duration_s,max_requests,
             max_tokens,max_fallbacks,period_executions,period_requests,period_tokens,period_fallbacks,revision,row_version,
             revoked_at,updated_at FROM crew_auto_policy",
            $tail
        )
    };
}

fn invalid<T>(code: &str) -> Result<T> {
    Err(StoreError::Invalid(code.into()))
}

impl PolicyInput {
    fn validate(&self) -> Result<()> {
        if self.projects.len() > 100 || self.projects.iter().any(|p| p.is_empty() || p.len() > 64) {
            return invalid("POLICY_PROJECTS_INVALID");
        }
        if self.priorities.is_empty()
            || self
                .priorities
                .iter()
                .any(|p| !PRIORITIES.contains(&p.as_str()))
        {
            return invalid("POLICY_PRIORITIES_INVALID");
        }
        if !(1..=86_400).contains(&self.max_duration_s)
            || !(1..=1000).contains(&self.max_requests)
            || !(1..=100_000_000).contains(&self.max_tokens)
            || !(0..=3).contains(&self.max_fallbacks)
            || !(1..=1000).contains(&self.period_executions)
            || !(1..=100_000).contains(&self.period_requests)
            || !(1..=1_000_000_000).contains(&self.period_tokens)
            || !(0..=1000).contains(&self.period_fallbacks)
        {
            return invalid("POLICY_LIMIT_INVALID");
        }
        // one execution must fit inside its period, otherwise the policy could never dispatch anything
        if self.max_requests > self.period_requests
            || self.max_tokens > self.period_tokens
            || self.max_fallbacks > self.period_fallbacks
        {
            return invalid("POLICY_PERIOD_TOO_SMALL");
        }
        Ok(())
    }
}

macro_rules! intent_select {
    ($tail:literal) => {
        concat!(
            "SELECT id,crew_id,project_id,task_id,trigger,trigger_event,eval_id,policy_revision,schedule_row_version,idempotency_key,
             state,failure_code,execution_id,settled_at,created_at FROM crew_dispatch_intents",
            $tail
        )
    };
}
macro_rules! heartbeat_select {
    ($tail:literal) => {
        concat!(
            "SELECT crew_id,last_at,next_due_at,last_outcome,last_signal,evaluations,consecutive_failures,backoff_until,blocked_code,
             last_execution_id,last_notified FROM crew_heartbeat_state",
            $tail
        )
    };
}

pub struct CrewSchedulerRepository;

impl CrewSchedulerRepository {
    pub async fn policy(pool: &SqlitePool, crew_id: &str) -> Result<Option<PolicyRow>> {
        Ok(sqlx::query_as(policy_select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_optional(pool)
            .await?)
    }

    /// Create (`expected_version == 0`) or replace the policy. Every save bumps `revision`; a policy that was revoked
    /// stays revoked until an explicit save with `authorized = true`.
    ///
    /// # Errors
    /// `Invalid(code)`, `Conflict` for a stale version, `NotFound` for an unknown Crew Member or project.
    pub async fn save_policy(
        pool: &SqlitePool,
        crew_id: &str,
        i: &PolicyInput,
        expected_version: i64,
        now: i64,
    ) -> Result<PolicyRow> {
        i.validate()?;
        let projects =
            serde_json::to_string(&i.projects).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let priorities =
            serde_json::to_string(&i.priorities).map_err(|e| StoreError::Invalid(e.to_string()))?;
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let crew: Option<i64> = sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=?")
            .bind(crew_id)
            .fetch_optional(&mut *tx)
            .await?;
        if crew.is_none() {
            return Err(StoreError::NotFound("crew".into()));
        }
        for p in &i.projects {
            let known: Option<i64> = sqlx::query_scalar("SELECT 1 FROM projects WHERE id=?")
                .bind(p)
                .fetch_optional(&mut *tx)
                .await?;
            if known.is_none() {
                return invalid("POLICY_PROJECT_UNKNOWN");
            }
        }
        let current: Option<i64> =
            sqlx::query_scalar("SELECT row_version FROM crew_auto_policy WHERE crew_id=?")
                .bind(crew_id)
                .fetch_optional(&mut *tx)
                .await?;
        match current {
            None if expected_version == 0 => {
                sqlx::query("INSERT INTO crew_auto_policy(crew_id,authorized,projects_json,priorities_json,allow_unassigned,allow_events,
                    max_duration_s,max_requests,max_tokens,max_fallbacks,period_executions,period_requests,period_tokens,period_fallbacks,
                    revision,row_version,revoked_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,1,1,NULL,?)")
                    .bind(crew_id).bind(i64::from(i.authorized)).bind(&projects).bind(&priorities)
                    .bind(i64::from(i.allow_unassigned)).bind(i64::from(i.allow_events)).bind(i.max_duration_s)
                    .bind(i.max_requests).bind(i.max_tokens).bind(i.max_fallbacks).bind(i.period_executions)
                    .bind(i.period_requests).bind(i.period_tokens).bind(i.period_fallbacks).bind(now)
                    .execute(&mut *tx).await?;
            }
            Some(v) if v == expected_version => {
                sqlx::query("UPDATE crew_auto_policy SET authorized=?,projects_json=?,priorities_json=?,allow_unassigned=?,allow_events=?,
                    max_duration_s=?,max_requests=?,max_tokens=?,max_fallbacks=?,period_executions=?,period_requests=?,period_tokens=?,
                    period_fallbacks=?,revision=revision+1,row_version=row_version+1,
                    revoked_at=CASE WHEN ?=1 THEN NULL ELSE COALESCE(revoked_at,?) END,updated_at=? WHERE crew_id=?")
                    .bind(i64::from(i.authorized)).bind(&projects).bind(&priorities).bind(i64::from(i.allow_unassigned))
                    .bind(i64::from(i.allow_events)).bind(i.max_duration_s).bind(i.max_requests).bind(i.max_tokens)
                    .bind(i.max_fallbacks).bind(i.period_executions).bind(i.period_requests).bind(i.period_tokens)
                    .bind(i.period_fallbacks).bind(i64::from(i.authorized)).bind(now).bind(now).bind(crew_id)
                    .execute(&mut *tx).await?;
            }
            _ => return Err(StoreError::Conflict("VERSION_CONFLICT".into())),
        }
        let row = sqlx::query_as(policy_select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row)
    }

    /// Revoke: dispatch stops at once. Returns whether a policy existed and was authorized.
    pub async fn revoke_policy(pool: &SqlitePool, crew_id: &str, now: i64) -> Result<bool> {
        let r = sqlx::query("UPDATE crew_auto_policy SET authorized=0,revoked_at=?2,revision=revision+1,row_version=row_version+1,updated_at=?2
                WHERE crew_id=?1 AND authorized=1")
            .bind(crew_id).bind(now).execute(pool).await?;
        Ok(r.rows_affected() > 0)
    }

    /// Every stored policy keyed by Crew id.
    pub async fn policies(
        pool: &SqlitePool,
    ) -> Result<std::collections::HashMap<String, PolicyRow>> {
        let rows: Vec<PolicyRow> = sqlx::query_as(policy_select!("")).fetch_all(pool).await?;
        Ok(rows.into_iter().map(|p| (p.crew_id.clone(), p)).collect())
    }

    // ------------------------------------------------------------ global switch

    pub async fn global_paused(pool: &SqlitePool) -> Result<(bool, Option<i64>)> {
        let r: (i64, Option<i64>) =
            sqlx::query_as("SELECT paused,paused_at FROM scheduler_settings WHERE id=1")
                .fetch_one(pool)
                .await?;
        Ok((r.0 != 0, r.1))
    }
    /// Idempotent. Returns `true` when the state changed.
    pub async fn set_global_paused(pool: &SqlitePool, paused: bool, now: i64) -> Result<bool> {
        let r = sqlx::query("UPDATE scheduler_settings SET paused=?1,paused_at=CASE WHEN ?1=1 THEN ?2 ELSE NULL END,
                row_version=row_version+1,updated_at=?2 WHERE id=1 AND paused<>?1")
            .bind(i64::from(paused)).bind(now).execute(pool).await?;
        Ok(r.rows_affected() > 0)
    }

    // ------------------------------------------------------------ assignment

    /// Assign (or unassign) a task and, with `ready`, approve it for automatic start (`Some(true)`: `draft` →
    /// `ready` in the `planned` lane; `Some(false)`: back to `draft`). Only an unclaimed `draft` or `ready` task can
    /// change hands; nothing is dispatched by this call. Nothing else in the product moves a task to `ready`, so this
    /// owner action is the explicit approval. `expected_version` is the task's `row_version`.
    pub async fn assign_task(
        pool: &SqlitePool,
        task_id: &str,
        crew_id: Option<&str>,
        ready: Option<bool>,
        expected_version: i64,
        now: i64,
    ) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(c) = crew_id {
            let k: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=? AND archived_at IS NULL")
                    .bind(c)
                    .fetch_optional(&mut *tx)
                    .await?;
            if k.is_none() {
                return Err(StoreError::NotFound("crew".into()));
            }
        }
        let cur: Option<(String, i64, Option<String>, String)> = sqlx::query_as(
            "SELECT status,row_version,claim_intent_id,lane FROM roadmap_tasks WHERE id=?",
        )
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((status, version, claim, lane)) = cur else {
            return Err(StoreError::NotFound("task".into()));
        };
        if version != expected_version {
            return Err(StoreError::Conflict("VERSION_CONFLICT".into()));
        }
        if claim.is_some() || !matches!(status.as_str(), "draft" | "ready") {
            return Err(StoreError::Conflict("TASK_NOT_ASSIGNABLE".into()));
        }
        let (new_status, new_lane) = match ready {
            Some(true) if matches!(lane.as_str(), "backlog" | "planned") => ("ready", "planned"),
            Some(true) => return Err(StoreError::Conflict("TASK_NOT_ASSIGNABLE".into())),
            Some(false) => ("draft", lane.as_str()),
            None => (status.as_str(), lane.as_str()),
        };
        sqlx::query("UPDATE roadmap_tasks SET assignee_crew_id=?2,status=?4,lane=?5,row_version=row_version+1,updated_at=?3 WHERE id=?1")
            .bind(task_id).bind(crew_id).bind(now).bind(new_status).bind(new_lane).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    // ------------------------------------------------------------ Stage A: local eligibility

    /// Deterministic local evaluation, no network and no provider: the oldest-highest-priority tasks this Crew Member
    /// may be given right now. A task is eligible when it is `ready` in the `planned` lane, unclaimed, every dependency
    /// is `done`, its project and priority are allowed by the policy and it is assigned to the member (or, only when
    /// `unassigned_ok`, to nobody).
    pub async fn eligible(
        pool: &SqlitePool,
        crew_id: &str,
        policy: &PolicyRow,
        unassigned_ok: bool,
        limit: i64,
    ) -> Result<Vec<Candidate>> {
        Ok(sqlx::query_as(
            "SELECT t.id AS task_id,t.project_id,t.title,t.description,t.acceptance_json,t.priority,t.assignee_crew_id,(tp.task_id IS NOT NULL) AS resumed
             FROM roadmap_tasks t
             LEFT JOIN task_progress tp ON tp.task_id=t.id
             WHERE t.status='ready' AND t.lane='planned' AND t.claim_intent_id IS NULL
               AND (tp.task_id IS NULL OR tp.continuation='continuable')
               AND (t.assignee_crew_id=?1 OR (?2=1 AND t.assignee_crew_id IS NULL))
               AND t.project_id IN (SELECT value FROM json_each(?3))
               AND t.priority IN (SELECT value FROM json_each(?4))
               AND NOT EXISTS (SELECT 1 FROM task_dependencies d JOIN roadmap_tasks dep ON dep.id=d.depends_on_id
                               WHERE d.task_id=t.id AND dep.lane<>'done')
               AND NOT EXISTS (SELECT 1 FROM recruitment_request_tasks rt JOIN recruitment_requests rr ON rr.id=rt.request_id
                               WHERE rt.task_id=t.id AND rr.status='pending')
             ORDER BY (tp.task_id IS NOT NULL) DESC, CASE t.priority WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, t.created_at, t.id
             LIMIT ?5",
        )
        .bind(crew_id)
        .bind(i64::from(unassigned_ok))
        .bind(&policy.projects)
        .bind(&policy.priorities)
        .bind(limit)
        .fetch_all(pool)
        .await?)
    }

    // ------------------------------------------------------------ atomic claim + reservation

    /// One transaction: verify the task is still claimable, enforce the per-period budget and the concurrency caps,
    /// then create the dispatch intent, the budget reservation and the task claim together.
    pub async fn claim(pool: &SqlitePool, r: &ClaimRequest<'_>) -> Result<Claim> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let (pending, active): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(state='pending'),0), COALESCE(SUM(state='dispatched' AND settled_at IS NULL),0) FROM crew_dispatch_intents WHERE settled_at IS NULL",
        )
        .fetch_one(&mut *tx)
        .await?;
        if pending + active >= AUTO_MAX_ACTIVE {
            return Ok(Claim::Refused("WORKSPACE_AUTOMATIC_LIMIT"));
        }
        let crew_open: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM crew_dispatch_intents WHERE crew_id=? AND settled_at IS NULL",
        )
        .bind(r.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        let crew_exec: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM crew_executions WHERE crew_id=?1 AND state IN ('queued','running'))
                  + (SELECT COUNT(*) FROM discovery_turns WHERE crew_id=?1 AND state IN ('queued','running'))",
        )
        .bind(r.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        if crew_open > 0 || crew_exec > 0 {
            return Ok(Claim::Refused("CREW_BUSY"));
        }
        let u: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(executions),0),COALESCE(SUM(requests),0),COALESCE(SUM(tokens),0),COALESCE(SUM(fallbacks),0)
             FROM crew_budget_ledger WHERE crew_id=? AND period_start=? AND state<>'released'",
        )
        .bind(r.crew_id)
        .bind(r.period_start)
        .fetch_one(&mut *tx)
        .await?;
        let p = r.policy;
        if u.0 + 1 > p.period_executions
            || u.1 + p.max_requests > p.period_requests
            || u.2 + p.max_tokens > p.period_tokens
            || u.3 + p.max_fallbacks > p.period_fallbacks
        {
            return Ok(Claim::Refused("BUDGET_EXHAUSTED"));
        }
        // Cumulative per-Task budget (same transaction, so concurrent claims serialise): every limit of the Task must
        // still hold with this execution's limits added. Repeated, individually valid executions cannot add up past it.
        let ask = crate::repo::crew_exec::Limits {
            max_duration_s: p.max_duration_s,
            max_requests: p.max_requests,
            max_tokens: p.max_tokens,
            max_fallbacks: p.max_fallbacks,
        };
        if crate::repo::task_budget::TaskBudgetRepository::check_in(&mut tx, r.task_id, &ask)
            .await?
            .is_some()
        {
            return Ok(Claim::Refused("TASK_BUDGET_EXHAUSTED"));
        }
        if crate::repo::recruitment::task_waits_for_owner(&mut tx, r.task_id).await? {
            return Ok(Claim::Refused("RECRUITMENT_PENDING"));
        }
        let intent = format!("int_{}", uuid::Uuid::new_v4().simple());
        let claimed = sqlx::query(
            "UPDATE roadmap_tasks SET claim_intent_id=?2,claimed_at=?3,status='running',lane='in_progress',
                assignee_crew_id=COALESCE(assignee_crew_id,?4),row_version=row_version+1,updated_at=?3
             WHERE id=?1 AND status='ready' AND lane='planned' AND claim_intent_id IS NULL
               AND (assignee_crew_id=?4 OR (?5=1 AND assignee_crew_id IS NULL))",
        )
        .bind(r.task_id)
        .bind(&intent)
        .bind(r.now)
        .bind(r.crew_id)
        .bind(i64::from(r.unassigned_ok))
        .execute(&mut *tx)
        .await?;
        if claimed.rows_affected() == 0 {
            return Ok(Claim::Refused("TASK_NOT_CLAIMABLE"));
        }
        let key = format!("auto-dispatch:{intent}");
        sqlx::query("INSERT INTO crew_dispatch_intents(id,crew_id,project_id,task_id,trigger,trigger_event,eval_id,policy_revision,
                schedule_row_version,idempotency_key,state,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'pending',?11,?11)")
            .bind(&intent).bind(r.crew_id).bind(r.project_id).bind(r.task_id).bind(r.trigger).bind(r.trigger_event)
            .bind(r.eval_id).bind(p.revision).bind(r.schedule_row_version).bind(&key).bind(r.now)
            .execute(&mut *tx).await?;
        sqlx::query("INSERT INTO crew_budget_ledger(crew_id,period_start,period_end,intent_id,state,executions,requests,tokens,fallbacks,created_at)
                VALUES(?,?,?,?,'reserved',1,?,?,?,?)")
            .bind(r.crew_id).bind(r.period_start).bind(r.period_end).bind(&intent)
            .bind(p.max_requests).bind(p.max_tokens).bind(p.max_fallbacks).bind(r.now)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Claim::Granted(Intent {
            id: intent,
            idempotency_key: key,
        }))
    }

    /// The Execution Manager created the execution: record it and its immutable origin in one transaction.
    pub async fn bind_execution(
        pool: &SqlitePool,
        intent_id: &str,
        execution_id: &str,
        now: i64,
    ) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let i: Option<IntentRow> = sqlx::query_as(intent_select!(" WHERE id=?"))
            .bind(intent_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(i) = i else {
            return Err(StoreError::NotFound("intent".into()));
        };
        if i.state != "pending" {
            return Ok(());
        }
        sqlx::query("UPDATE crew_dispatch_intents SET state='dispatched',execution_id=?2,updated_at=?3 WHERE id=?1")
            .bind(intent_id).bind(execution_id).bind(now).execute(&mut *tx).await?;
        let origin = match i.trigger.as_str() {
            "heartbeat" => "heartbeat",
            "schedule" => "scheduled",
            _ => "event",
        };
        sqlx::query("INSERT OR IGNORE INTO crew_execution_origins(execution_id,crew_id,origin,task_id,intent_id,eval_id,trigger_event,
                policy_revision,schedule_row_version,created_at) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind(execution_id).bind(&i.crew_id).bind(origin).bind(&i.task_id).bind(&i.id).bind(&i.eval_id)
            .bind(&i.trigger_event).bind(i.policy_revision).bind(i.schedule_row_version).bind(now)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// No execution was created: release the reservation and the task so nothing stays locked. Idempotent.
    pub async fn release(pool: &SqlitePool, intent_id: &str, code: &str, now: i64) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query("UPDATE crew_dispatch_intents SET state=CASE WHEN ?3='ABANDONED_AT_RESTART' THEN 'abandoned' ELSE 'failed' END,
                failure_code=?3,settled_at=?2,updated_at=?2 WHERE id=?1 AND state='pending'")
            .bind(intent_id).bind(now).bind(code).execute(&mut *tx).await?;
        if n.rows_affected() > 0 {
            sqlx::query("UPDATE crew_budget_ledger SET state='released',settled_at=? WHERE intent_id=? AND state='reserved'")
                .bind(now).bind(intent_id).execute(&mut *tx).await?;
            sqlx::query("UPDATE roadmap_tasks SET claim_intent_id=NULL,claimed_at=NULL,status='ready',lane='planned',row_version=row_version+1,updated_at=?2
                    WHERE claim_intent_id=?1")
                .bind(intent_id).bind(now).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn pending_intents(pool: &SqlitePool) -> Result<Vec<IntentRow>> {
        Ok(sqlx::query_as(intent_select!(
            " WHERE state='pending' ORDER BY created_at LIMIT 100"
        ))
        .fetch_all(pool)
        .await?)
    }

    /// Execution created for an idempotency key, if any (crash reconciliation).
    pub async fn execution_for_key(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT e.id FROM crew_executions e JOIN execution_jobs j ON j.id=e.job_id WHERE j.idempotency_key=?",
        )
        .bind(key)
        .fetch_optional(pool)
        .await?)
    }

    /// Dispatched intents whose execution reached a terminal state and that were not settled yet.
    pub async fn unsettled_finished(pool: &SqlitePool) -> Result<Vec<Finished>> {
        Ok(sqlx::query_as(
            "SELECT i.id AS intent_id,i.crew_id,i.task_id,i.execution_id,e.state,e.outcome_code,e.provider_requests,e.input_tokens,
                    e.output_tokens,e.usage_basis,e.side_effects,e.fallback_used,
                    (SELECT json_extract(v.detail_json,'$.class') FROM crew_execution_events v WHERE v.execution_id=e.id
                        AND v.kind='provider_request_failed' ORDER BY v.sequence DESC LIMIT 1) AS provider_class
             FROM crew_dispatch_intents i JOIN crew_executions e ON e.id=i.execution_id
             WHERE i.state='dispatched' AND i.settled_at IS NULL AND e.state IN ('completed','failed','cancelled','interrupted')
             LIMIT 100",
        )
        .fetch_all(pool)
        .await?)
    }

    /// Settle one finished execution: the ledger takes the measured usage (an unmeasured one keeps the reservation),
    /// the claim is cleared and the task follows the existing lifecycle (`completed` → review, otherwise it is NOT put
    /// back in the queue: a failed or cancelled task needs the owner).
    pub async fn settle(pool: &SqlitePool, f: &Finished, now: i64) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query("UPDATE crew_dispatch_intents SET settled_at=?2,updated_at=?2 WHERE id=?1 AND settled_at IS NULL")
            .bind(&f.intent_id).bind(now).execute(&mut *tx).await?;
        if n.rows_affected() == 0 {
            return Ok(());
        }
        if f.usage_basis == "measured" {
            sqlx::query("UPDATE crew_budget_ledger SET state='settled',settled_at=?2,requests=MIN(requests,?3),
                    tokens=MIN(tokens,?4),fallbacks=MIN(fallbacks,?5) WHERE intent_id=?1")
                .bind(&f.intent_id).bind(now).bind(f.provider_requests.max(0))
                .bind((f.input_tokens + f.output_tokens).max(0)).bind(i64::from(f.fallback_used))
                .execute(&mut *tx).await?;
        } else {
            sqlx::query(
                "UPDATE crew_budget_ledger SET state='settled',settled_at=?2 WHERE intent_id=?1",
            )
            .bind(&f.intent_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        // The Task follows its real progress, not the Engine's exit code (#207 Slice 3b): a successful Execution that left
        // steps unverified puts the Task back in the queue as `continuable`; only verified completion reaches review.
        let (status, lane, retry) = TaskProgressRepository::settle_in(
            &mut tx,
            &f.task_id,
            &f.execution_id,
            &f.state,
            f.outcome_code.as_deref(),
            &f.side_effects,
            now,
        )
        .await?;
        sqlx::query("UPDATE roadmap_tasks SET claim_intent_id=NULL,claimed_at=NULL,status=?2,lane=?3,retry_count=retry_count+?4,
                row_version=row_version+1,updated_at=?5 WHERE claim_intent_id=?1")
            .bind(&f.intent_id).bind(status).bind(lane).bind(retry).bind(now).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Budget consumed in the period (reservations count until released).
    pub async fn period_usage(
        pool: &SqlitePool,
        crew_id: &str,
        period_start: i64,
    ) -> Result<Usage> {
        let u: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(executions),0),COALESCE(SUM(requests),0),COALESCE(SUM(tokens),0),COALESCE(SUM(fallbacks),0)
             FROM crew_budget_ledger WHERE crew_id=? AND period_start=? AND state<>'released'",
        )
        .bind(crew_id)
        .bind(period_start)
        .fetch_one(pool)
        .await?;
        Ok(Usage {
            executions: u.0,
            requests: u.1,
            tokens: u.2,
            fallbacks: u.3,
        })
    }

    /// Active automatic executions of one Crew Member (those with an origin row), for revocation.
    pub async fn active_auto_executions(pool: &SqlitePool, crew_id: &str) -> Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT e.id FROM crew_executions e JOIN crew_execution_origins o ON o.execution_id=e.id
             WHERE e.crew_id=? AND e.state IN ('queued','running')",
        )
        .bind(crew_id)
        .fetch_all(pool)
        .await?)
    }

    pub async fn origin(pool: &SqlitePool, execution_id: &str) -> Result<Option<OriginRow>> {
        Ok(sqlx::query_as(
            "SELECT execution_id,crew_id,origin,task_id,intent_id,eval_id,trigger_event,policy_revision,schedule_row_version,created_at
             FROM crew_execution_origins WHERE execution_id=?",
        )
        .bind(execution_id)
        .fetch_optional(pool)
        .await?)
    }

    // ------------------------------------------------------------ Heartbeat

    pub async fn heartbeat(pool: &SqlitePool, crew_id: &str) -> Result<Option<HeartbeatState>> {
        Ok(sqlx::query_as(heartbeat_select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_optional(pool)
            .await?)
    }
    pub async fn heartbeats(pool: &SqlitePool) -> Result<Vec<HeartbeatState>> {
        Ok(sqlx::query_as(heartbeat_select!(""))
            .fetch_all(pool)
            .await?)
    }

    /// Record one evaluation: state always, history unless `append` is false (repeated identical event outcomes).
    pub async fn record(pool: &SqlitePool, e: &Evaluation<'_>) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let failed = matches!(e.outcome, "dispatch_failed");
        sqlx::query("INSERT INTO crew_heartbeat_state(crew_id,last_at,next_due_at,last_outcome,last_signal,evaluations,consecutive_failures,
                backoff_until,blocked_code,last_execution_id,last_notified,updated_at) VALUES(?1,?2,?3,?4,?5,1,?6,?7,?8,?9,?10,?2)
             ON CONFLICT(crew_id) DO UPDATE SET last_at=?2,next_due_at=?3,last_outcome=?4,last_signal=?5,evaluations=evaluations+1,
                consecutive_failures=CASE WHEN ?11=1 THEN consecutive_failures+1 WHEN ?4 IN ('no_work','dispatched') THEN 0 ELSE consecutive_failures END,
                backoff_until=?7,blocked_code=COALESCE(?8,blocked_code),last_execution_id=COALESCE(?9,last_execution_id),
                last_notified=COALESCE(?10,last_notified),updated_at=?2")
            .bind(e.crew_id).bind(e.now).bind(e.next_due_at).bind(e.outcome).bind(e.signal)
            .bind(i64::from(failed)).bind(e.backoff_until).bind(e.blocked_code).bind(e.execution_id)
            .bind(e.notified).bind(i64::from(failed))
            .execute(&mut *tx).await?;
        if e.append {
            sqlx::query("INSERT INTO crew_heartbeat_events(crew_id,eval_id,trigger,outcome,task_id,execution_id,detail_json,occurred_at)
                    VALUES(?,?,?,?,?,?,?,?)")
                .bind(e.crew_id).bind(e.eval_id).bind(e.trigger).bind(e.outcome).bind(e.task_id).bind(e.execution_id)
                .bind(e.detail.to_string()).bind(e.now)
                .execute(&mut *tx).await?;
            sqlx::query("DELETE FROM crew_heartbeat_events WHERE crew_id=?1 AND id NOT IN
                    (SELECT id FROM crew_heartbeat_events WHERE crew_id=?1 ORDER BY id DESC LIMIT ?2)")
                .bind(e.crew_id).bind(HEARTBEAT_RETENTION).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Failure bookkeeping outside an evaluation (an execution that ended badly): exponential backoff, or a block
    /// that only an owner action lifts.
    pub async fn note_execution_result(
        pool: &SqlitePool,
        crew_id: &str,
        success: bool,
        backoff_until: Option<i64>,
        blocked_code: Option<&str>,
        execution_id: &str,
        now: i64,
    ) -> Result<()> {
        sqlx::query("INSERT INTO crew_heartbeat_state(crew_id,consecutive_failures,backoff_until,last_execution_id,updated_at,blocked_code)
                VALUES(?1,?2,?3,?4,?5,?7)
             ON CONFLICT(crew_id) DO UPDATE SET consecutive_failures=CASE WHEN ?6=1 THEN 0 ELSE consecutive_failures+1 END,
                backoff_until=?3,last_execution_id=?4,updated_at=?5,blocked_code=COALESCE(?7,blocked_code)")
            .bind(crew_id).bind(i64::from(!success)).bind(backoff_until).bind(execution_id).bind(now)
            .bind(i64::from(success))
            .bind(blocked_code)
            .execute(pool).await?;
        Ok(())
    }

    /// An owner configuration change (schedule, policy, resume) lifts a block and a backoff.
    pub async fn clear_block(pool: &SqlitePool, crew_id: &str, now: i64) -> Result<()> {
        sqlx::query("UPDATE crew_heartbeat_state SET blocked_code=NULL,backoff_until=NULL,consecutive_failures=0,updated_at=? WHERE crew_id=?")
            .bind(now).bind(crew_id).execute(pool).await?;
        Ok(())
    }

    pub async fn history(
        pool: &SqlitePool,
        crew_id: &str,
        before: Option<i64>,
        limit: i64,
    ) -> Result<Vec<HeartbeatEvent>> {
        Ok(sqlx::query_as(
            "SELECT id,crew_id,eval_id,trigger,outcome,task_id,execution_id,detail_json,occurred_at FROM crew_heartbeat_events
             WHERE crew_id=?1 AND id<COALESCE(?2,9223372036854775807) ORDER BY id DESC LIMIT ?3",
        )
        .bind(crew_id)
        .bind(before)
        .bind(limit.clamp(1, 100))
        .fetch_all(pool)
        .await?)
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Candidate {
    pub task_id: String,
    pub project_id: String,
    pub title: String,
    pub description: Option<String>,
    pub acceptance_json: String,
    pub priority: String,
    pub assignee_crew_id: Option<String>,
    /// The Task already has persisted progress: it is unfinished work being continued, not a fresh start.
    pub resumed: bool,
}

pub struct ClaimRequest<'a> {
    pub crew_id: &'a str,
    pub task_id: &'a str,
    pub project_id: &'a str,
    pub trigger: &'a str,
    pub trigger_event: Option<&'a str>,
    pub eval_id: &'a str,
    pub policy: &'a PolicyRow,
    pub schedule_row_version: i64,
    pub period_start: i64,
    pub period_end: i64,
    pub unassigned_ok: bool,
    pub now: i64,
}
pub struct Intent {
    pub id: String,
    pub idempotency_key: String,
}
pub enum Claim {
    Granted(Intent),
    /// Stable refusal code; nothing was changed.
    Refused(&'static str),
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct IntentRow {
    pub id: String,
    pub crew_id: String,
    pub project_id: String,
    pub task_id: String,
    pub trigger: String,
    pub trigger_event: Option<String>,
    pub eval_id: String,
    pub policy_revision: i64,
    pub schedule_row_version: i64,
    pub idempotency_key: String,
    pub state: String,
    pub failure_code: Option<String>,
    pub execution_id: Option<String>,
    pub settled_at: Option<i64>,
    pub created_at: i64,
}
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Finished {
    pub intent_id: String,
    pub crew_id: String,
    pub task_id: String,
    pub execution_id: String,
    pub state: String,
    pub outcome_code: Option<String>,
    pub provider_requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub usage_basis: String,
    pub side_effects: String,
    pub fallback_used: bool,
    /// Class of the last refused provider request, if any.
    pub provider_class: Option<String>,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Usage {
    pub executions: i64,
    pub requests: i64,
    pub tokens: i64,
    pub fallbacks: i64,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct OriginRow {
    pub execution_id: String,
    pub crew_id: String,
    pub origin: String,
    pub task_id: String,
    pub intent_id: String,
    pub eval_id: String,
    pub trigger_event: Option<String>,
    pub policy_revision: i64,
    pub schedule_row_version: i64,
    pub created_at: i64,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct HeartbeatState {
    pub crew_id: String,
    pub last_at: Option<i64>,
    pub next_due_at: Option<i64>,
    pub last_outcome: Option<String>,
    pub last_signal: Option<String>,
    pub evaluations: i64,
    pub consecutive_failures: i64,
    pub backoff_until: Option<i64>,
    pub blocked_code: Option<String>,
    pub last_execution_id: Option<String>,
    pub last_notified: Option<String>,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct HeartbeatEvent {
    pub id: i64,
    pub crew_id: String,
    pub eval_id: String,
    pub trigger: String,
    pub outcome: String,
    pub task_id: Option<String>,
    pub execution_id: Option<String>,
    #[sqlx(rename = "detail_json")]
    pub detail: String,
    pub occurred_at: i64,
}
pub struct Evaluation<'a> {
    pub crew_id: &'a str,
    pub eval_id: &'a str,
    pub trigger: &'a str,
    pub outcome: &'a str,
    pub signal: Option<&'a str>,
    pub task_id: Option<&'a str>,
    pub execution_id: Option<&'a str>,
    pub detail: serde_json::Value,
    pub now: i64,
    pub next_due_at: Option<i64>,
    pub backoff_until: Option<i64>,
    pub blocked_code: Option<&'a str>,
    pub notified: Option<&'a str>,
    pub append: bool,
}
