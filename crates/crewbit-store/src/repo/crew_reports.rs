//! Hierarchical Crew reporting (#216, Slice C).
//!
//! Reports are built deterministically from persisted rows (Executions, Task progress revisions, working-period
//! reservations, recruitment requests) or submitted by a running Crew Member as a *claim*. Nothing here calls an
//! Engine or a provider. [`CrewReportRepository::sync`] is idempotent (one `dedupe_key` per source event), so it can
//! run after an execution, on the scheduler tick and at startup without ever duplicating a report.
//! Manager and executive reports are computed from the stored individual reports over the audience recorded when each
//! one was made: an execution is counted once at every level of the organisation.

mod consolidate;
mod generate;

use crate::error::{Result, StoreError};
use generate::{
    Draft, approval_reports, completion_reports, execution_reports, insert, period_reports,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool};

/// Most reports one consolidation reads; beyond this the result says it is truncated.
const CONSOLIDATE_CAP: i64 = 2000;
/// Most source rows one `sync` turns into reports.
const BATCH: i64 = 100;
const MAX_DEPTH: usize = 32;
const LIST_ITEMS: usize = 30;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Report {
    pub id: String,
    pub source: String,
    pub report_type: String,
    pub severity: String,
    pub author_crew_id: String,
    pub author_name: String,
    pub recipient_kind: String,
    pub recipient_crew_id: Option<String>,
    pub recipient_name: Option<String>,
    pub routing: String,
    pub root_crew_id: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub execution_id: Option<String>,
    pub source_ref: Option<String>,
    pub progress_revision: Option<i64>,
    pub period_start: Option<i64>,
    pub period_end: Option<i64>,
    pub title: String,
    #[serde(skip)]
    pub body_json: String,
    pub escalation: Option<String>,
    pub revision: i64,
    pub acknowledged_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Report {
    #[must_use]
    pub fn body(&self) -> Value {
        serde_json::from_str(&self.body_json).unwrap_or(Value::Null)
    }
    /// The report with its structured body, as the owner API returns it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(Value::Null);
        v["body"] = self.body();
        v
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Delivery {
    pub integration_id: String,
    pub transport: String,
    pub state: String,
    pub error_code: Option<String>,
    pub attempted_at: Option<i64>,
    pub updated_at: i64,
}

// six independent owner switches, one column each
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReportPolicy {
    pub on_completion: bool,
    pub on_period_end: bool,
    pub on_progress: bool,
    pub on_blocked: bool,
    pub on_failure: bool,
    pub on_budget: bool,
    /// `hold` (keep it for the manager and tell the owner) or `owner` (route to the owner).
    pub manager_unavailable: String,
    pub row_version: i64,
}

impl Default for ReportPolicy {
    fn default() -> Self {
        Self {
            on_completion: true,
            on_period_end: true,
            on_progress: false,
            on_blocked: true,
            on_failure: true,
            on_budget: true,
            manager_unavailable: "hold".into(),
            row_version: 0,
        }
    }
}

impl ReportPolicy {
    /// Whether the owner asked for this report to be delivered (external channel). Approval requests and safety
    /// escalations are not preferences.
    #[must_use]
    pub fn delivers(&self, r: &Report) -> bool {
        match (r.escalation.as_deref(), r.report_type.as_str()) {
            (Some(_), _) | (None, "approval_request") => true,
            (None, "completion") => self.on_completion,
            (None, "shift_end") => self.on_period_end,
            (None, "progress") => self.on_progress,
            (None, "blocker") => {
                let b = r.body();
                match b["outcome"]["state"].as_str() {
                    Some("failed" | "interrupted") => self.on_failure,
                    _ => self.on_blocked,
                }
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReportFilter {
    pub author: Option<String>,
    /// `owner` or a Crew Member id.
    pub recipient: Option<String>,
    pub project: Option<String>,
    pub task: Option<String>,
    pub execution: Option<String>,
    pub report_type: Option<String>,
    pub escalated: bool,
    /// Keyset cursor: `(created_at, id)` of the last row of the previous page.
    pub before: Option<(i64, String)>,
    pub limit: i64,
}

/// A claim submitted by a running Crew Member. Identity, Project, Task and recipient never come from the Model.
#[derive(Debug)]
pub struct Submission<'a> {
    pub crew_id: &'a str,
    pub execution_id: &'a str,
    pub project_id: &'a str,
    pub report_type: &'a str,
    pub severity: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
}

const RETENTION_MS: i64 = 365 * 86_400_000;

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

async fn policy_on(c: &mut SqliteConnection, crew_id: &str) -> Result<ReportPolicy> {
    Ok(sqlx::query_as::<_, ReportPolicy>(
        "SELECT on_completion,on_period_end,on_progress,on_blocked,on_failure,on_budget,manager_unavailable,row_version FROM crew_report_policy WHERE crew_id=?",
    )
    .bind(crew_id)
    .fetch_optional(&mut *c)
    .await?
    .unwrap_or_default())
}

pub(super) const SELECT: &str = "SELECT id,source,report_type,severity,author_crew_id,author_name,recipient_kind,recipient_crew_id,recipient_name,routing,root_crew_id,project_id,task_id,execution_id,source_ref,progress_revision,period_start,period_end,title,body_json,escalation,revision,acknowledged_at,created_at,updated_at FROM crew_reports";

pub struct CrewReportRepository;

impl CrewReportRepository {
    /// Turns every not-yet-reported source event into its report. Bounded and idempotent; returns the new ids.
    ///
    /// # Errors
    /// Query errors.
    pub async fn sync(pool: &SqlitePool, now: i64) -> Result<Vec<String>> {
        let since: i64 = sqlx::query_scalar("SELECT since FROM crew_report_state WHERE id=1")
            .fetch_one(pool)
            .await?;
        let mut out = execution_reports(pool, since).await?;
        out.extend(completion_reports(pool, since).await?);
        out.extend(period_reports(pool, since, now).await?);
        out.extend(approval_reports(pool, since).await?);
        Self::prune(pool, now).await?;
        Ok(out)
    }

    /// Retention: a routine report older than a year is removed, with the build watermark moved past it so it is never
    /// rebuilt. Blockers, approval requests, escalations, reports with delivery evidence and reports of unfinished Tasks
    /// are kept. The Execution, Task and recruitment records themselves are untouched.
    async fn prune(pool: &SqlitePool, now: i64) -> Result<()> {
        let cutoff = now - RETENTION_MS;
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let done = sqlx::query(
            "DELETE FROM crew_reports WHERE id IN (SELECT r.id FROM crew_reports r
               WHERE r.created_at < ?1 AND r.escalation IS NULL AND r.report_type IN ('progress','completion','shift_end')
                 AND NOT EXISTS (SELECT 1 FROM crew_report_deliveries d WHERE d.report_id = r.id)
                 AND NOT EXISTS (SELECT 1 FROM roadmap_tasks t WHERE t.id = r.task_id AND t.status <> 'completed')
               ORDER BY r.created_at LIMIT 200)",
        )
        .bind(cutoff)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() > 0 {
            sqlx::query("UPDATE crew_report_state SET since=MAX(since,?) WHERE id=1")
                .bind(cutoff)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// A claim from a running Crew Member. Repeating the same title in the same execution revises that report.
    ///
    /// # Errors
    /// `Invalid` for bad input, `NotFound` for an execution that is not running for this Crew Member.
    pub async fn submit(pool: &SqlitePool, s: &Submission<'_>, now: i64) -> Result<Report> {
        let report_type = match s.report_type {
            "progress" => "progress",
            "blocker" => "blocker",
            _ => return Err(StoreError::Invalid("REPORT_INVALID".into())),
        };
        let row: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT crew_name,task_ref FROM crew_executions WHERE id=? AND crew_id=? AND project_id=? AND state='running'",
        )
        .bind(s.execution_id)
        .bind(s.crew_id)
        .bind(s.project_id)
        .fetch_optional(pool)
        .await?;
        let Some((name, task)) = row else {
            return Err(StoreError::NotFound("execution".into()));
        };
        let dedupe = format!(
            "claim:{}:{report_type}:{}",
            s.execution_id,
            clip(s.title.trim(), 80)
        );
        let severity = match s.severity {
            "error" => "error",
            "warning" => "warning",
            _ => "info",
        };
        let body = json!({"summary": s.summary, "claim": true});
        let fresh = insert(
            pool,
            Draft {
                dedupe: dedupe.clone(),
                source: "submitted",
                report_type,
                severity,
                author: s.crew_id.to_owned(),
                author_name: name,
                project_id: Some(s.project_id.to_owned()),
                task_id: task,
                execution_id: Some(s.execution_id.to_owned()),
                source_ref: None,
                progress_revision: None,
                period: None,
                title: clip(s.title.trim(), 120),
                body: body.clone(),
                escalation: (severity == "error").then_some("critical_report"),
                created_at: now,
            },
        )
        .await?;
        if fresh.is_none() {
            sqlx::query("UPDATE crew_reports SET body_json=?2,revision=revision+1,updated_at=?3,acknowledged_at=NULL,acknowledged_by=NULL WHERE dedupe_key=?1 AND body_json<>?2")
                .bind(&dedupe)
                .bind(body.to_string())
                .bind(now)
                .execute(pool)
                .await?;
        }
        let q = format!("{SELECT} WHERE dedupe_key=?");
        Ok(sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .bind(&dedupe)
            .fetch_one(pool)
            .await?)
    }

    /// Reports whose delivery policy has not been applied yet.
    ///
    /// # Errors
    /// Query errors.
    pub async fn unrouted(pool: &SqlitePool) -> Result<Vec<Report>> {
        let q = format!("{SELECT} WHERE routed_at IS NULL ORDER BY created_at LIMIT 200");
        Ok(sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .fetch_all(pool)
            .await?)
    }

    /// Claims the routing of one report: true for exactly one caller.
    ///
    /// # Errors
    /// Query errors.
    pub async fn claim_routing(pool: &SqlitePool, id: &str, now: i64) -> Result<bool> {
        Ok(
            sqlx::query("UPDATE crew_reports SET routed_at=?2 WHERE id=?1 AND routed_at IS NULL")
                .bind(id)
                .bind(now)
                .execute(pool)
                .await?
                .rows_affected()
                == 1,
        )
    }

    /// # Errors
    /// Query errors.
    pub async fn list(pool: &SqlitePool, f: &ReportFilter) -> Result<Vec<Report>> {
        let q = format!(
            "{SELECT} WHERE (?1 IS NULL OR author_crew_id=?1)
               AND (?2 IS NULL OR (?2='owner' AND recipient_kind='owner') OR recipient_crew_id=?2)
               AND (?3 IS NULL OR project_id=?3) AND (?4 IS NULL OR task_id=?4) AND (?5 IS NULL OR report_type=?5)
               AND (?6=0 OR escalation IS NOT NULL) AND (?10 IS NULL OR execution_id=?10)
               AND (?7 IS NULL OR created_at<?7 OR (created_at=?7 AND id<?8))
             ORDER BY created_at DESC, id DESC LIMIT ?9"
        );
        Ok(sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .bind(&f.author)
            .bind(&f.recipient)
            .bind(&f.project)
            .bind(&f.task)
            .bind(&f.report_type)
            .bind(f.escalated)
            .bind(f.before.as_ref().map(|b| b.0))
            .bind(f.before.as_ref().map(|b| b.1.clone()))
            .bind(f.limit.clamp(1, 100))
            .bind(f.execution.as_deref())
            .fetch_all(pool)
            .await?)
    }

    /// # Errors
    /// `NotFound`, or a query error.
    pub async fn get(pool: &SqlitePool, id: &str) -> Result<Report> {
        let q = format!("{SELECT} WHERE id=?");
        sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .bind(id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| StoreError::NotFound("report".into()))
    }

    /// # Errors
    /// Query errors.
    pub async fn deliveries(pool: &SqlitePool, id: &str) -> Result<Vec<Delivery>> {
        Ok(sqlx::query_as(
            "SELECT integration_id,transport,state,error_code,attempted_at,updated_at FROM crew_report_deliveries WHERE report_id=? ORDER BY integration_id",
        )
        .bind(id)
        .fetch_all(pool)
        .await?)
    }

    /// Records what is known about an external delivery. Success is only ever written from transport evidence.
    ///
    /// # Errors
    /// Query errors.
    pub async fn set_delivery(
        pool: &SqlitePool,
        report: &str,
        integration: &str,
        transport: &str,
        state: &str,
        error: Option<&str>,
        now: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO crew_report_deliveries(report_id,integration_id,transport,state,error_code,attempted_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,CASE WHEN ?4='unavailable' THEN NULL ELSE ?6 END,?6)
             ON CONFLICT(report_id,integration_id) DO UPDATE SET state=excluded.state,error_code=excluded.error_code,updated_at=excluded.updated_at",
        )
        .bind(report)
        .bind(integration)
        .bind(transport)
        .bind(state)
        .bind(error)
        .bind(now)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// A send that was in flight when the server stopped may or may not have arrived: it is never sent again.
    ///
    /// # Errors
    /// Query errors.
    pub async fn fail_interrupted_deliveries(pool: &SqlitePool, now: i64) -> Result<u64> {
        Ok(sqlx::query("UPDATE crew_report_deliveries SET state='failed',error_code='DELIVERY_INTERRUPTED',updated_at=? WHERE state='pending'")
            .bind(now)
            .execute(pool)
            .await?
            .rows_affected())
    }

    /// Owner acknowledgement: independent of notification read state, delivery and any approval.
    ///
    /// # Errors
    /// `NotFound`, or a query error.
    pub async fn acknowledge(pool: &SqlitePool, id: &str, by: &str, now: i64) -> Result<Report> {
        sqlx::query("UPDATE crew_reports SET acknowledged_at=?2,acknowledged_by=?3,updated_at=?2 WHERE id=?1 AND acknowledged_at IS NULL")
            .bind(id)
            .bind(now)
            .bind(by)
            .execute(pool)
            .await?;
        Self::get(pool, id).await
    }

    /// # Errors
    /// Query errors.
    pub async fn policy(pool: &SqlitePool, crew_id: &str) -> Result<ReportPolicy> {
        let mut c = pool.acquire().await?;
        policy_on(&mut c, crew_id).await
    }

    /// # Errors
    /// `Conflict` when the stored revision is not `p.row_version`, `NotFound` for an unknown member.
    pub async fn set_policy(
        pool: &SqlitePool,
        crew_id: &str,
        p: &ReportPolicy,
        by: &str,
        now: i64,
    ) -> Result<ReportPolicy> {
        if !matches!(p.manager_unavailable.as_str(), "hold" | "owner") {
            return Err(StoreError::Invalid("REPORT_POLICY_INVALID".into()));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let known: Option<i64> = sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=?")
            .bind(crew_id)
            .fetch_optional(&mut *tx)
            .await?;
        if known.is_none() {
            return Err(StoreError::NotFound("crew".into()));
        }
        if policy_on(&mut tx, crew_id).await?.row_version != p.row_version {
            return Err(StoreError::Conflict("STALE_REVISION".into()));
        }
        sqlx::query(
            "INSERT INTO crew_report_policy(crew_id,on_completion,on_period_end,on_progress,on_blocked,on_failure,on_budget,manager_unavailable,row_version,updated_by,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,?9,?10)
             ON CONFLICT(crew_id) DO UPDATE SET on_completion=?2,on_period_end=?3,on_progress=?4,on_blocked=?5,on_failure=?6,on_budget=?7,manager_unavailable=?8,row_version=row_version+1,updated_by=?9,updated_at=?10",
        )
        .bind(crew_id)
        .bind(p.on_completion)
        .bind(p.on_period_end)
        .bind(p.on_progress)
        .bind(p.on_blocked)
        .bind(p.on_failure)
        .bind(p.on_budget)
        .bind(&p.manager_unavailable)
        .bind(by)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let out = policy_on(&mut tx, crew_id).await?;
        tx.commit().await?;
        Ok(out)
    }

    /// The latest reports of this member's direct reports on one Project, for its own execution context.
    ///
    /// # Errors
    /// Query errors.
    pub async fn for_manager(
        pool: &SqlitePool,
        manager: &str,
        project: &str,
        limit: i64,
    ) -> Result<Vec<Report>> {
        let q = format!(
            "{SELECT} WHERE recipient_crew_id=?1 AND project_id=?2 ORDER BY created_at DESC, id DESC LIMIT ?3"
        );
        Ok(sqlx::query_as::<_, Report>(sqlx::AssertSqlSafe(q))
            .bind(manager)
            .bind(project)
            .bind(limit.clamp(1, 20))
            .fetch_all(pool)
            .await?)
    }
}
