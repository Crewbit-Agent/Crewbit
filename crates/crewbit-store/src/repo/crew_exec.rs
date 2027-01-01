//! Crew execution records (#186): attribution, lifecycle, cumulative accounting and the append-only event trail.
//!
//! Each execution is 1:1 with a durable `execution_jobs` row; leases, fencing, idempotency and the project-scoped
//! `usage_events` / `execution_logs` are reused from there. This module never stores prompts, credentials or provider
//! payloads.

use serde::Serialize;
use sqlx::{Connection, SqlitePool};

use super::execution::{ExecutionRepository, JobLease};
use crate::error::{Result, StoreError};

pub const KIND: &str = "crew_execution";
/// Most retries one failed execution may ever have (bounded, owner-initiated only).
pub const MAX_RETRIES: i64 = 3;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_fallbacks: i64,
}

#[derive(Debug, Clone)]
pub struct NewExecution {
    pub crew_id: String,
    pub crew_name: String,
    pub project_id: String,
    pub task_ref: Option<String>,
    pub engine_integration_id: String,
    pub engine_kind: String,
    pub brain_integration_id: String,
    pub model: String,
    pub fallback_enabled: bool,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    pub compat_state: String,
    pub limits: Limits,
    pub requested_by: String,
    pub idempotency_key: String,
    /// Original execution this one retries (Recovery). Validated inside the creating transaction.
    pub retry_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[allow(clippy::struct_excessive_bools)]
pub struct CrewExecution {
    pub id: String,
    pub job_id: String,
    pub crew_id: String,
    pub crew_name: String,
    pub project_id: String,
    pub task_ref: Option<String>,
    pub engine_integration_id: String,
    pub engine_kind: String,
    pub brain_integration_id: String,
    pub model: String,
    pub fallback_enabled: bool,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    pub compat_state: String,
    pub state: String,
    pub outcome_code: Option<String>,
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_fallbacks: i64,
    pub provider_requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub usage_basis: String,
    pub fallback_used: bool,
    pub active_brain_integration_id: Option<String>,
    pub active_model: Option<String>,
    pub side_effects: String,
    pub requested_by: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub retry_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CrewExecEvent {
    pub sequence: i64,
    pub execution_id: String,
    pub crew_id: String,
    pub kind: String,
    pub detail: String,
    pub occurred_at: i64,
}

macro_rules! cols {
    () => {
        "id,job_id,crew_id,crew_name,project_id,task_ref,engine_integration_id,engine_kind,brain_integration_id,model,
         fallback_enabled,fallback_brain_integration_id,fallback_model,compat_state,state,outcome_code,max_duration_s,
         max_requests,max_tokens,max_fallbacks,provider_requests,input_tokens,output_tokens,usage_basis,fallback_used,
         active_brain_integration_id,active_model,side_effects,requested_by,created_at,started_at,finished_at,retry_of"
    };
}

/// One provider request's measured outcome, added to the cumulative totals.
#[derive(Debug, Clone)]
pub struct Usage {
    pub brain_integration_id: String,
    pub provider: String,
    pub model: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub fallback: bool,
}

/// Optional equality filters for [`CrewExecRepository::page`].
#[derive(Default, Clone, Copy)]
pub struct Filter<'a> {
    pub crew_id: Option<&'a str>,
    pub project_id: Option<&'a str>,
    pub state: Option<&'a str>,
    pub engine_kind: Option<&'a str>,
}

pub struct CrewExecRepository;

impl CrewExecRepository {
    /// Create a queued execution and its job in one transaction. A crew member runs one execution at a time and the
    /// workspace has a bounded number of active executions (queued or running).
    ///
    /// # Errors
    /// `Conflict("CREW_BUSY" | "EXECUTION_LIMIT")`, or a query error.
    pub async fn create(
        pool: &SqlitePool,
        n: &NewExecution,
        max_active: i64,
    ) -> Result<CrewExecution> {
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        // Project Discovery turns (#226) occupy the Crew Member and a workspace slot like any execution.
        let (busy, active): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(crew_id=?),0),COUNT(*) FROM (
                SELECT crew_id FROM crew_executions WHERE state IN ('queued','running')
                UNION ALL SELECT crew_id FROM discovery_turns WHERE state IN ('queued','running'))",
        )
        .bind(&n.crew_id)
        .fetch_one(&mut *tx)
        .await?;
        if busy > 0 {
            return Err(StoreError::Conflict("CREW_BUSY".into()));
        }
        if active >= max_active {
            return Err(StoreError::Conflict("EXECUTION_LIMIT".into()));
        }
        if let Some(orig) = &n.retry_of {
            Self::check_retry(&mut tx, orig, n).await?;
        }
        let t = now();
        let job = ExecutionRepository
            .enqueue(
                &mut tx,
                &n.idempotency_key,
                KIND,
                &serde_json::json!({"crew":n.crew_id}),
                1,
                Some(t + n.limits.max_duration_s * 1000 + 60_000),
                None,
                t,
            )
            .await?;
        if sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM crew_executions WHERE job_id=?")
            .bind(&job.id)
            .fetch_one(&mut *tx)
            .await?
            > 0
        {
            return Err(StoreError::Conflict("DUPLICATE_EXECUTION".into()));
        }
        ExecutionRepository
            .bind_project(&mut tx, &job.id, &n.project_id)
            .await?;
        sqlx::query("INSERT INTO crew_executions(id,job_id,crew_id,crew_name,project_id,task_ref,engine_integration_id,engine_kind,
             brain_integration_id,model,fallback_enabled,fallback_brain_integration_id,fallback_model,compat_state,state,max_duration_s,
             max_requests,max_tokens,max_fallbacks,requested_by,created_at,retry_of) VALUES (?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'queued',?14,?15,?16,?17,?18,?19,?20)")
            .bind(&job.id).bind(&n.crew_id).bind(&n.crew_name).bind(&n.project_id).bind(&n.task_ref)
            .bind(&n.engine_integration_id).bind(&n.engine_kind).bind(&n.brain_integration_id).bind(&n.model)
            .bind(i64::from(n.fallback_enabled)).bind(&n.fallback_brain_integration_id).bind(&n.fallback_model)
            .bind(&n.compat_state).bind(n.limits.max_duration_s).bind(n.limits.max_requests).bind(n.limits.max_tokens)
            .bind(n.limits.max_fallbacks).bind(&n.requested_by).bind(t).bind(&n.retry_of)
            .execute(&mut *tx).await?;
        if let Some(orig) = &n.retry_of {
            Self::event_tx(
                &mut tx,
                orig,
                "retry_started",
                &serde_json::json!({"retry_execution_id": job.id}),
                t,
            )
            .await?;
            Self::event_tx(
                &mut tx,
                &job.id,
                "retry_of",
                &serde_json::json!({"original_execution_id": orig}),
                t,
            )
            .await?;
        }
        Self::event_tx(
            &mut tx,
            &job.id,
            "execution_requested",
            &serde_json::json!({"engine_kind":n.engine_kind,"compat":n.compat_state}),
            t,
        )
        .await?;
        let row = sqlx::query_as(concat!(
            "SELECT ",
            cols!(),
            " FROM crew_executions WHERE id=?"
        ))
        .bind(&job.id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(row)
    }

    /// Retry gate, evaluated inside the creating `BEGIN IMMEDIATE` transaction so two concurrent retries of the same
    /// incident cannot both pass. The original must be a failed or interrupted execution of the same Crew Member and
    /// project, must have no possible external side effects, and may have at most one non-failed retry and
    /// `MAX_RETRIES` retries in total. Nothing about the original is modified.
    async fn check_retry(
        tx: &mut sqlx::SqliteConnection,
        orig: &str,
        n: &NewExecution,
    ) -> Result<()> {
        let row: Option<(String, String, String, String)> = sqlx::query_as(
            "SELECT state,crew_id,project_id,side_effects FROM crew_executions WHERE id=?",
        )
        .bind(orig)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((state, crew, project, side)) = row else {
            return Err(StoreError::NotFound("execution".into()));
        };
        if !matches!(state.as_str(), "failed" | "interrupted")
            || crew != n.crew_id
            || project != n.project_id
        {
            return Err(StoreError::Conflict("RETRY_NOT_ELIGIBLE".into()));
        }
        if side != "none" {
            return Err(StoreError::Conflict("RETRY_SIDE_EFFECTS".into()));
        }
        let (total, open): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(state IN ('queued','running','completed')),0) FROM crew_executions WHERE retry_of=?",
        )
        .bind(orig)
        .fetch_one(&mut *tx)
        .await?;
        if open > 0 {
            return Err(StoreError::Conflict("RETRY_EXISTS".into()));
        }
        if total >= MAX_RETRIES {
            return Err(StoreError::Conflict("RETRY_LIMIT".into()));
        }
        Ok(())
    }

    pub(super) async fn event_tx(
        c: &mut sqlx::SqliteConnection,
        id: &str,
        kind: &str,
        detail: &serde_json::Value,
        t: i64,
    ) -> Result<()> {
        sqlx::query("INSERT INTO crew_execution_events(execution_id,crew_id,project_id,kind,detail_json,occurred_at)
             SELECT id,crew_id,project_id,?2,?3,?4 FROM crew_executions WHERE id=?1")
            .bind(id).bind(kind).bind(detail.to_string()).bind(t).execute(c).await?;
        Ok(())
    }

    /// Append an event (safe, content-free detail only).
    ///
    /// # Errors
    /// Query errors.
    pub async fn event(
        pool: &SqlitePool,
        id: &str,
        kind: &str,
        detail: &serde_json::Value,
    ) -> Result<()> {
        let mut c = pool.acquire().await?;
        Self::event_tx(&mut c, id, kind, detail, now()).await
    }

    /// # Errors
    /// `NotFound` or a query error.
    pub async fn get(pool: &SqlitePool, id: &str) -> Result<CrewExecution> {
        sqlx::query_as(concat!(
            "SELECT ",
            cols!(),
            " FROM crew_executions WHERE id=?"
        ))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| StoreError::NotFound("execution".into()))
    }

    /// # Errors
    /// Query errors.
    pub async fn list(
        pool: &SqlitePool,
        crew_id: Option<&str>,
        limit: i64,
    ) -> Result<Vec<CrewExecution>> {
        Self::page(
            pool,
            &Filter {
                crew_id,
                ..Filter::default()
            },
            0,
            limit,
        )
        .await
    }

    /// Filtered, bounded page (newest first). `offset` is clamped to `0..=100_000`, `limit` to `1..=200`.
    ///
    /// # Errors
    /// Query errors.
    pub async fn page(
        pool: &SqlitePool,
        f: &Filter<'_>,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<CrewExecution>> {
        Ok(sqlx::query_as(concat!("SELECT ", cols!(), " FROM crew_executions
             WHERE (?1 IS NULL OR crew_id=?1) AND (?2 IS NULL OR project_id=?2) AND (?3 IS NULL OR state=?3)
               AND (?4 IS NULL OR engine_kind=?4)
             ORDER BY created_at DESC, id DESC LIMIT ?5 OFFSET ?6"))
            .bind(f.crew_id).bind(f.project_id).bind(f.state).bind(f.engine_kind)
            .bind(limit.clamp(1, 200)).bind(offset.clamp(0, 100_000)).fetch_all(pool).await?)
    }

    /// # Errors
    /// Query errors.
    pub async fn events(pool: &SqlitePool, id: &str, limit: i64) -> Result<Vec<CrewExecEvent>> {
        Ok(sqlx::query_as("SELECT sequence,execution_id,crew_id,kind,detail_json AS detail,occurred_at FROM crew_execution_events
             WHERE execution_id=? ORDER BY sequence LIMIT ?").bind(id).bind(limit.clamp(1, 500)).fetch_all(pool).await?)
    }

    /// Claim the execution's own job (queued → running) with a lease long enough for its whole duration limit.
    /// `None` when it is no longer queued (cancelled, already claimed): nothing runs.
    ///
    /// # Errors
    /// Query errors.
    pub async fn start(pool: &SqlitePool, id: &str, owner: &str) -> Result<Option<JobLease>> {
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let Some((dur, fence, key)) = sqlx::query_as::<_, (i64, i64, String)>(
            "SELECT e.max_duration_s, j.fence, j.idempotency_key FROM crew_executions e JOIN execution_jobs j ON j.id=e.job_id
             WHERE e.id=? AND e.state='queued' AND j.status='queued'").bind(id).fetch_optional(&mut *tx).await? else { return Ok(None) };
        let upd = sqlx::query("UPDATE execution_jobs SET status='running',lease_owner=?2,lease_expires_at=?3,fence=?4,attempts=attempts+1,updated_at=?5
             WHERE id=?1 AND status='queued'").bind(id).bind(owner).bind(t + dur * 1000 + 30_000).bind(fence + 1).bind(t).execute(&mut *tx).await?;
        if upd.rows_affected() == 0 {
            return Ok(None);
        }
        sqlx::query("UPDATE crew_executions SET state='running',started_at=?2 WHERE id=?1 AND state='queued'").bind(id).bind(t).execute(&mut *tx).await?;
        Self::event_tx(&mut tx, id, "execution_started", &serde_json::json!({}), t).await?;
        tx.commit().await?;
        Ok(Some(JobLease {
            id: id.to_owned(),
            idempotency_key: key,
            fence: fence + 1,
        }))
    }

    /// Add one provider request's usage to the cumulative totals and the project-scoped `usage_events`.
    /// Usage the provider did not report is *unavailable*, never zero-filled as measured.
    ///
    /// # Errors
    /// Query errors.
    pub async fn add_usage(pool: &SqlitePool, id: &str, u: &Usage) -> Result<CrewExecution> {
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let measured = u.input_tokens.is_some() || u.output_tokens.is_some();
        let (i, o) = (
            i64::try_from(u.input_tokens.unwrap_or(0)).unwrap_or(i64::MAX),
            i64::try_from(u.output_tokens.unwrap_or(0)).unwrap_or(i64::MAX),
        );
        sqlx::query("UPDATE crew_executions SET provider_requests=provider_requests+1,input_tokens=input_tokens+?2,output_tokens=output_tokens+?3,
             usage_basis=CASE WHEN ?4=1 AND (provider_requests=0 OR usage_basis='measured') THEN 'measured'
                              WHEN ?4=0 AND provider_requests=0 THEN 'unavailable' ELSE 'partial' END,
             fallback_used=fallback_used OR ?5,active_brain_integration_id=?6,active_model=?7 WHERE id=?1")
            .bind(id).bind(i).bind(o).bind(i64::from(measured)).bind(i64::from(u.fallback)).bind(&u.brain_integration_id).bind(&u.model)
            .execute(&mut *tx).await?;
        if measured {
            sqlx::query("INSERT INTO usage_events(provider,request_id,project_id,job_id,model,input_tokens,output_tokens,cost_micros,currency,pricing_source,occurred_at)
                 SELECT ?2,?3,project_id,job_id,?4,?5,?6,NULL,NULL,'provider',?7 FROM crew_executions WHERE id=?1")
                .bind(id).bind(&u.provider).bind(uuid::Uuid::new_v4().to_string()).bind(&u.model).bind(i).bind(o).bind(t)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Self::get(pool, id).await
    }

    /// Count a provider request that produced no usable reply (still a request against the budget).
    ///
    /// # Errors
    /// Query errors.
    pub async fn note_failed_request(pool: &SqlitePool, id: &str) -> Result<()> {
        sqlx::query("UPDATE crew_executions SET provider_requests=provider_requests+1 WHERE id=?")
            .bind(id)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Mark that the Engine may have produced external side effects (ambiguous failures must not be retried or fallen back).
    ///
    /// # Errors
    /// Query errors.
    pub async fn note_side_effects(pool: &SqlitePool, id: &str) -> Result<()> {
        sqlx::query("UPDATE crew_executions SET side_effects='possible' WHERE id=?")
            .bind(id)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Finish a running execution with its real outcome; only the current lease holder can do it.
    ///
    /// # Errors
    /// `Conflict` for a stale lease or an execution that is no longer running.
    pub async fn finish(
        pool: &SqlitePool,
        lease: &JobLease,
        state: &str,
        code: Option<&str>,
    ) -> Result<()> {
        if !matches!(state, "completed" | "failed" | "cancelled" | "interrupted") {
            return Err(StoreError::Invalid("terminal state".into()));
        }
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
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
        let upd = sqlx::query("UPDATE crew_executions SET state=?2,outcome_code=?3,finished_at=?4 WHERE id=?1 AND state='running'")
            .bind(&lease.id).bind(state).bind(code).bind(t).execute(&mut *tx).await?;
        if upd.rows_affected() == 0 {
            return Err(StoreError::Conflict("execution is not running".into()));
        }
        let kind = format!("execution_{state}");
        Self::event_tx(
            &mut tx,
            &lease.id,
            &kind,
            &serde_json::json!({"code":code}),
            t,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Cancel a queued execution immediately. A running one is stopped by its runner (which then calls `finish`).
    /// Returns the state after the call.
    ///
    /// # Errors
    /// `NotFound`, or a query error.
    pub async fn cancel_queued(pool: &SqlitePool, id: &str) -> Result<String> {
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let upd = sqlx::query("UPDATE crew_executions SET state='cancelled',outcome_code='CANCELLED',finished_at=?2 WHERE id=?1 AND state='queued'")
            .bind(id).bind(t).execute(&mut *tx).await?;
        if upd.rows_affected() == 1 {
            sqlx::query("UPDATE execution_jobs SET status='failed',last_error='CANCELLED',updated_at=?2 WHERE id=?1 AND status='queued'").bind(id).bind(t).execute(&mut *tx).await?;
            Self::event_tx(
                &mut tx,
                id,
                "execution_cancelled",
                &serde_json::json!({"code":"CANCELLED"}),
                t,
            )
            .await?;
        }
        let state: String = sqlx::query_scalar("SELECT state FROM crew_executions WHERE id=?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| StoreError::NotFound("execution".into()))?;
        tx.commit().await?;
        Ok(state)
    }

    /// Detect executions whose runner is gone (restart, crash): a `running` execution whose lease has expired is
    /// `interrupted`, never reported as working. No automatic retry: interrupted work may have had side effects.
    ///
    /// # Errors
    /// Query errors.
    pub async fn reap_interrupted(pool: &SqlitePool) -> Result<u64> {
        // IMMEDIATE: a deferred read-then-write transaction fails at once with "database is locked" under contention
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        // A queued row is picked up at once; one that is still queued a minute later has no supervisor left.
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT e.id FROM crew_executions e JOIN execution_jobs j ON j.id=e.job_id
             WHERE (e.state='running' AND j.lease_expires_at<=?1) OR (e.state='queued' AND e.created_at<=?1-60000)",
        )
        .bind(t)
        .fetch_all(&mut *tx)
        .await?;
        for id in &ids {
            sqlx::query("UPDATE crew_executions SET state='interrupted',outcome_code='RUNNER_LOST',finished_at=?2 WHERE id=?1").bind(id).bind(t).execute(&mut *tx).await?;
            sqlx::query("UPDATE execution_jobs SET status='failed',last_error='RUNNER_LOST',lease_owner=NULL,lease_expires_at=NULL,updated_at=?2 WHERE id=?1").bind(id).bind(t).execute(&mut *tx).await?;
            Self::event_tx(
                &mut tx,
                id,
                "execution_interrupted",
                &serde_json::json!({"code":"RUNNER_LOST"}),
                t,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(ids.len() as u64)
    }
}
