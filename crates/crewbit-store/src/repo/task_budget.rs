//! Cumulative per-Task budget (#207 Slice 3b corrective).
//!
//! Consumption is DERIVED from `crew_executions` (one accounting system, shared with the Execution Manager, the Brain
//! Gateway settlement and the scheduler's per-period ledger). Rules, all fail-closed:
//! * a finished execution with `usage_basis = 'measured'` is charged what it used;
//! * a queued or running execution, and any finished execution whose usage is `partial` or `unavailable`, is charged its
//!   full limits (unknown is never zero, so unknown usage can neither release a reservation nor allow endless
//!   continuation);
//! * an execution cancelled before it ever started cost nothing (it has no `started_at`);
//! * failed, interrupted, cancelled and timed-out executions all count: nothing resets.
//! Cost in money is NOT tracked: no reliable provider pricing exists, and a made-up price would be a fabricated number.
#![allow(
    clippy::doc_lazy_continuation,
    clippy::too_long_first_doc_paragraph,
    clippy::missing_errors_doc,
    clippy::type_complexity,
    clippy::too_many_lines
)]
use serde::Serialize;
use sqlx::{Connection, SqliteConnection, SqlitePool};

use crate::error::{Result, StoreError};
use crate::repo::crew_exec::Limits;

/// Without an owner decision an automatic or manual continuation may use this many executions and this multiple of the
/// per-execution limits it asks for in total. Finite on purpose: the implicit budget is never unlimited.
pub const DEFAULT_EXECUTIONS: i64 = 3;
pub const DEFAULT_MULTIPLE: i64 = 3;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Totals {
    pub executions: i64,
    pub requests: i64,
    pub tokens: i64,
    pub duration_s: i64,
    pub fallbacks: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Usage {
    /// What counts against the budget (measured usage, plus full limits for in-flight and unmeasured executions).
    pub charged: Totals,
    /// Executions whose usage is unknown or only partly measured (charged at their limits).
    pub unmeasured_executions: i64,
    /// Executions that are queued or running now (charged at their limits until they settle).
    pub in_flight: i64,
    /// Measured input and output tokens, separately, for display only.
    pub measured_input_tokens: i64,
    pub measured_output_tokens: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Budget {
    pub limits: Totals,
    /// `true` = set by the owner; `false` = the finite implicit default.
    pub explicit: bool,
    pub row_version: i64,
    pub set_by: Option<String>,
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
pub struct BudgetInput {
    pub max_executions: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_duration_s: i64,
    pub max_fallbacks: i64,
}

pub struct TaskBudgetRepository;

impl TaskBudgetRepository {
    pub async fn usage_in(conn: &mut SqliteConnection, task_id: &str) -> Result<Usage> {
        let r: (i64, i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*),
                COALESCE(SUM(CASE WHEN state IN ('queued','running') OR usage_basis<>'measured' THEN max_requests ELSE provider_requests END),0),
                COALESCE(SUM(CASE WHEN state IN ('queued','running') OR usage_basis<>'measured' THEN max_tokens ELSE input_tokens+output_tokens END),0),
                COALESCE(SUM(CASE WHEN state IN ('queued','running') OR usage_basis<>'measured' OR started_at IS NULL OR finished_at IS NULL
                                  THEN max_duration_s ELSE MIN(max_duration_s,(MAX(finished_at-started_at,0)+999)/1000) END),0),
                COALESCE(SUM(CASE WHEN state IN ('queued','running') OR usage_basis<>'measured' THEN max_fallbacks ELSE fallback_used END),0),
                COALESCE(SUM(state NOT IN ('queued','running') AND usage_basis<>'measured'),0),
                COALESCE(SUM(state IN ('queued','running')),0),
                COALESCE(SUM(CASE WHEN usage_basis='measured' THEN input_tokens ELSE 0 END),0)
             FROM crew_executions WHERE task_ref=?1 AND NOT (state='cancelled' AND started_at IS NULL)",
        )
        .bind(task_id)
        .fetch_one(&mut *conn)
        .await?;
        let out: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(output_tokens),0) FROM crew_executions WHERE task_ref=?1 AND usage_basis='measured'",
        )
        .bind(task_id)
        .fetch_one(&mut *conn)
        .await?;
        Ok(Usage {
            charged: Totals {
                executions: r.0,
                requests: r.1,
                tokens: r.2,
                duration_s: r.3,
                fallbacks: r.4,
            },
            unmeasured_executions: r.5,
            in_flight: r.6,
            measured_input_tokens: r.7,
            measured_output_tokens: out,
        })
    }

    /// Effective limits: the owner's row, or the finite implicit default derived from the limits being requested now.
    pub async fn limits_in(
        conn: &mut SqliteConnection,
        task_id: &str,
        ask: &Limits,
    ) -> Result<Budget> {
        let row: Option<(i64, i64, i64, i64, i64, i64, String, i64)> = sqlx::query_as(
            "SELECT max_executions,max_requests,max_tokens,max_duration_s,max_fallbacks,row_version,set_by,updated_at FROM task_budget WHERE task_id=?",
        )
        .bind(task_id)
        .fetch_optional(&mut *conn)
        .await?;
        Ok(match row {
            Some(r) => Budget {
                limits: Totals {
                    executions: r.0,
                    requests: r.1,
                    tokens: r.2,
                    duration_s: r.3,
                    fallbacks: r.4,
                },
                explicit: true,
                row_version: r.5,
                set_by: Some(r.6),
                updated_at: Some(r.7),
            },
            None => Budget {
                limits: Totals {
                    executions: DEFAULT_EXECUTIONS,
                    requests: ask.max_requests * DEFAULT_MULTIPLE,
                    tokens: ask.max_tokens * DEFAULT_MULTIPLE,
                    duration_s: ask.max_duration_s * DEFAULT_MULTIPLE,
                    fallbacks: ask.max_fallbacks * DEFAULT_MULTIPLE,
                },
                explicit: false,
                row_version: 0,
                set_by: None,
                updated_at: None,
            },
        })
    }

    /// Would one more execution with limits `ask` stay inside EVERY cumulative limit? Returns the first exhausted
    /// dimension as a stable code. Call inside the claim transaction (`BEGIN IMMEDIATE`) so concurrent claims serialise.
    pub async fn check_in(
        conn: &mut SqliteConnection,
        task_id: &str,
        ask: &Limits,
    ) -> Result<Option<&'static str>> {
        let used = Self::usage_in(conn, task_id).await?;
        let b = Self::limits_in(conn, task_id, ask).await?;
        let (u, l) = (used.charged, b.limits);
        Ok(if u.executions + 1 > l.executions {
            Some("TASK_BUDGET_EXECUTIONS")
        } else if u.requests + ask.max_requests > l.requests {
            Some("TASK_BUDGET_REQUESTS")
        } else if u.tokens + ask.max_tokens > l.tokens {
            Some("TASK_BUDGET_TOKENS")
        } else if u.duration_s + ask.max_duration_s > l.duration_s {
            Some("TASK_BUDGET_DURATION")
        } else if u.fallbacks + ask.max_fallbacks > l.fallbacks {
            Some("TASK_BUDGET_FALLBACKS")
        } else {
            None
        })
    }

    pub async fn get(pool: &SqlitePool, task_id: &str, ask: &Limits) -> Result<(Budget, Usage)> {
        let mut c = pool.acquire().await?;
        let b = Self::limits_in(&mut c, task_id, ask).await?;
        let u = Self::usage_in(&mut c, task_id).await?;
        Ok((b, u))
    }

    /// Owner decision (the only writer). Optimistic `row_version` (0 = no explicit row yet). Raising a limit is an
    /// explicit act recorded in the audit table; a Task that was blocked only by the budget becomes continuable again.
    pub async fn save(
        pool: &SqlitePool,
        task_id: &str,
        i: &BudgetInput,
        row_version: i64,
        actor: &str,
        now: i64,
    ) -> Result<()> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE id=?")
            .bind(task_id)
            .fetch_optional(&mut *tx)
            .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("task".to_owned()));
        }
        let before: Option<String> = sqlx::query_scalar(
            "SELECT json_object('max_executions',max_executions,'max_requests',max_requests,'max_tokens',max_tokens,'max_duration_s',max_duration_s,'max_fallbacks',max_fallbacks,'row_version',row_version) FROM task_budget WHERE task_id=?",
        )
        .bind(task_id)
        .fetch_optional(&mut *tx)
        .await?;
        let after = serde_json::json!({"max_executions": i.max_executions, "max_requests": i.max_requests, "max_tokens": i.max_tokens,
            "max_duration_s": i.max_duration_s, "max_fallbacks": i.max_fallbacks, "row_version": row_version + 1});
        let n = if row_version == 0 {
            sqlx::query("INSERT OR IGNORE INTO task_budget(task_id,max_executions,max_requests,max_tokens,max_duration_s,max_fallbacks,row_version,set_by,updated_at) VALUES(?,?,?,?,?,?,1,?,?)")
                .bind(task_id).bind(i.max_executions).bind(i.max_requests).bind(i.max_tokens).bind(i.max_duration_s).bind(i.max_fallbacks).bind(actor).bind(now)
                .execute(&mut *tx).await?.rows_affected()
        } else {
            sqlx::query("UPDATE task_budget SET max_executions=?2,max_requests=?3,max_tokens=?4,max_duration_s=?5,max_fallbacks=?6,row_version=row_version+1,set_by=?7,updated_at=?8 WHERE task_id=?1 AND row_version=?9")
                .bind(task_id).bind(i.max_executions).bind(i.max_requests).bind(i.max_tokens).bind(i.max_duration_s).bind(i.max_fallbacks).bind(actor).bind(now).bind(row_version)
                .execute(&mut *tx).await?.rows_affected()
        };
        if n == 0 {
            return Err(StoreError::Conflict("VERSION_CONFLICT".to_owned()));
        }
        sqlx::query("INSERT INTO task_budget_audit(task_id,actor,before_json,after_json,created_at) VALUES(?,?,?,?,?)")
            .bind(task_id).bind(actor).bind(before).bind(after.to_string()).bind(now)
            .execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
