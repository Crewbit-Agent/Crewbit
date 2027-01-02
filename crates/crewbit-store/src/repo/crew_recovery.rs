//! Crew recovery incidents (#205).
//!
//! An incident is not a second record of what happened: it is a `failed` or `interrupted` row of `crew_executions`,
//! classified from its recorded outcome code (and, for generic provider failures, the class of the last recorded
//! `provider_request_failed` event). The owner's acknowledge / resolve decision lives in `crew_incident_reviews` and
//! never touches the execution. Nothing here starts, resumes or replays work: Retry goes through the execution manager,
//! which re-validates everything, and Resume is reported as unavailable because no production runner persists a
//! checkpoint or can continue an Engine session.

use serde::Serialize;
use sqlx::{Connection, SqlitePool};

use super::crew_exec::{CrewExecEvent, CrewExecRepository};
use crate::error::{Result, StoreError};

/// Upper bound of incidents scanned per request; filters and pagination apply within it (`truncated` says so).
pub const SCAN_LIMIT: i64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Eligibility {
    /// Retry is safe to offer as soon as the owner confirms; no configuration problem is known.
    Recoverable,
    /// Retry is possible only if live validation (Engine, Brain, Model, project, budget) passes at that moment.
    Conditional,
    /// No safe automated path; replay would repeat a security or compatibility failure.
    NotRecoverable,
    /// The owner must first fix, review or accept something (credentials, limits, ambiguous side effects).
    OwnerAction,
    /// The only sensible path would be continuation, which this installation cannot perform.
    Unavailable,
}

/// Failure category derived from evidence only. Raw codes stay available as `outcome_code`.
#[must_use]
pub fn classify(code: &str, provider_class: Option<&str>) -> &'static str {
    match code {
        "ENGINE_BINARY_NOT_FOUND"
        | "CREW_ENGINE_UNAVAILABLE"
        | "ENGINE_RUNNER_UNAVAILABLE"
        | "PROJECT_DIR_UNAVAILABLE"
        | "EXEC_DIR_UNAVAILABLE" => "engine_unavailable",
        "ENGINE_START_FAILED" | "ENGINE_EXIT_NONZERO" => "engine_process_failure",
        "ENGINE_BRAIN_PROTOCOL_UNSUPPORTED" | "ENGINE_CANNOT_ENFORCE_AUTONOMY" => {
            "incompatible_configuration"
        }
        "CREW_BRAIN_UNAVAILABLE" | "VAULT_UNAVAILABLE" => "brain_unavailable",
        "MODEL_NOT_ASSIGNED" => "model_unavailable",
        "FALLBACK_FAILED" => "fallback_failure",
        "BRAIN_REQUEST_FAILED" | "ATTEMPTS_EXHAUSTED" => match provider_class {
            Some("timeout" | "connection_failure") => "provider_timeout",
            Some("rate_limited" | "quota_exhausted") => "provider_rate_limit",
            Some("authentication_failed" | "access_denied") => "provider_authentication",
            Some("model_unavailable") => "model_unavailable",
            _ => "brain_unavailable",
        },
        "BUDGET_EXCEEDED" | "TOOL_BUDGET_EXCEEDED" => "budget_exceeded",
        "TIMEOUT" | "EXECUTION_TIMEOUT" => "execution_timeout",
        "RUNNER_LOST" => "execution_interrupted",
        "SAFE_CONTINUATION_UNAVAILABLE" => "safe_continuation_unavailable",
        "TOOL_NOT_AUTHORISED" | "TOOL_UNKNOWN" | "GATEWAY_UNAUTHORIZED" | "GATEWAY_LOCAL_ONLY" => {
            "tool_authorization"
        }
        _ => "other",
    }
}

/// Static eligibility of a classified failure.
///
/// Also returns the stable reason code when Retry must not be offered.
/// `side_effects` is the execution's recorded flag (`none` | `possible`); anything but `none` is ambiguous and stops
/// recovery for owner review.
#[must_use]
pub fn eligibility(category: &str, side_effects: &str) -> (Eligibility, Option<&'static str>) {
    if category == "safe_continuation_unavailable" {
        return (
            Eligibility::Unavailable,
            Some("SAFE_CONTINUATION_UNAVAILABLE"),
        );
    }
    if category == "tool_authorization" || category == "incompatible_configuration" {
        return (Eligibility::NotRecoverable, Some("RETRY_NOT_RECOVERABLE"));
    }
    if side_effects != "none" {
        return (Eligibility::OwnerAction, Some("RETRY_SIDE_EFFECTS"));
    }
    match category {
        "provider_timeout"
        | "provider_rate_limit"
        | "engine_process_failure"
        | "execution_interrupted" => (Eligibility::Recoverable, None),
        "engine_unavailable" | "brain_unavailable" | "fallback_failure" | "execution_timeout" => {
            (Eligibility::Conditional, None)
        }
        // credentials, model selection, limits and unclassified failures need the owner to look first
        _ => (Eligibility::OwnerAction, None),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Incident {
    /// The incident id is the failed execution's id (one incident per failed execution).
    pub id: String,
    pub crew_id: String,
    pub crew_name: String,
    pub project_id: String,
    pub task_ref: Option<String>,
    pub engine_kind: String,
    pub model: String,
    pub brain_integration_id: String,
    pub active_brain_integration_id: Option<String>,
    pub active_model: Option<String>,
    pub fallback_enabled: bool,
    pub fallback_used: bool,
    pub execution_state: String,
    pub outcome_code: Option<String>,
    pub category: &'static str,
    pub eligibility: Eligibility,
    /// Static reason Retry is not offered; `None` means it can be attempted subject to live validation.
    pub retry_blocked: Option<&'static str>,
    pub side_effects: String,
    pub occurred_at: i64,
    pub retry_of: Option<String>,
    pub retries: i64,
    /// `unacknowledged` | `acknowledged` | `resolved`
    pub review_state: &'static str,
    pub acknowledged_at: Option<i64>,
    pub acknowledged_by: Option<String>,
    pub resolved_at: Option<i64>,
    pub resolved_by: Option<String>,
    pub resolution_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Resume {
    pub available: bool,
    pub reason: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncidentDetail {
    #[serde(flatten)]
    pub incident: Incident,
    pub events: Vec<CrewExecEvent>,
    pub provider_failures: i64,
    pub limits: Limits,
    pub consumed: Consumed,
    /// Retry executions created from this incident (newest first), never modified by this module.
    pub retry_ids: Vec<String>,
    /// True only when the job row carries a non-empty checkpoint. Crew runners do not write one today.
    pub checkpoint_present: bool,
    pub resume: Resume,
}
#[derive(Debug, Clone, Serialize)]
pub struct Limits {
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
    pub max_fallbacks: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct Consumed {
    pub provider_requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub usage_basis: String,
}

#[derive(Default, Clone)]
pub struct IncidentFilter {
    pub q: Option<String>,
    pub crew_id: Option<String>,
    pub project_id: Option<String>,
    pub category: Option<String>,
    pub eligibility: Option<String>,
    /// `unacknowledged` | `acknowledged` | `resolved` | `unresolved`
    pub review: Option<String>,
    pub since: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IncidentPage {
    pub items: Vec<Incident>,
    pub total: usize,
    /// More incidents exist than the bounded scan covers.
    pub truncated: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    crew_id: String,
    crew_name: String,
    project_id: String,
    task_ref: Option<String>,
    engine_kind: String,
    model: String,
    brain_integration_id: String,
    active_brain_integration_id: Option<String>,
    active_model: Option<String>,
    fallback_enabled: bool,
    fallback_used: bool,
    state: String,
    outcome_code: Option<String>,
    side_effects: String,
    finished_at: Option<i64>,
    created_at: i64,
    retry_of: Option<String>,
    retries: i64,
    r_state: Option<String>,
    r_ack_at: Option<i64>,
    r_ack_by: Option<String>,
    r_res_at: Option<i64>,
    r_res_by: Option<String>,
    r_reason: Option<String>,
    provider_class: Option<String>,
}

macro_rules! select {
    () => {
        "SELECT e.id,e.crew_id,e.crew_name,e.project_id,e.task_ref,e.engine_kind,e.model,e.brain_integration_id,
    e.active_brain_integration_id,e.active_model,e.fallback_enabled,e.fallback_used,e.state,e.outcome_code,e.side_effects,
    e.finished_at,e.created_at,e.retry_of,
    (SELECT COUNT(*) FROM crew_executions x WHERE x.retry_of=e.id) AS retries,
    r.state AS r_state,r.acknowledged_at AS r_ack_at,r.acknowledged_by AS r_ack_by,r.resolved_at AS r_res_at,
    r.resolved_by AS r_res_by,r.resolution_reason AS r_reason,
    (SELECT json_extract(v.detail_json,'$.class') FROM crew_execution_events v WHERE v.execution_id=e.id
        AND v.kind='provider_request_failed' ORDER BY v.sequence DESC LIMIT 1) AS provider_class
    FROM crew_executions e LEFT JOIN crew_incident_reviews r ON r.execution_id=e.id
    WHERE e.state IN ('failed','interrupted')"
    };
}

fn build(r: Row) -> Incident {
    let category = classify(
        r.outcome_code.as_deref().unwrap_or(""),
        r.provider_class.as_deref(),
    );
    let (eligibility, retry_blocked) = eligibility(category, &r.side_effects);
    let review_state = match r.r_state.as_deref() {
        Some("resolved") => "resolved",
        Some(_) => "acknowledged",
        None => "unacknowledged",
    };
    Incident {
        id: r.id,
        crew_id: r.crew_id,
        crew_name: r.crew_name,
        project_id: r.project_id,
        task_ref: r.task_ref,
        engine_kind: r.engine_kind,
        model: r.model,
        brain_integration_id: r.brain_integration_id,
        active_brain_integration_id: r.active_brain_integration_id,
        active_model: r.active_model,
        fallback_enabled: r.fallback_enabled,
        fallback_used: r.fallback_used,
        execution_state: r.state,
        outcome_code: r.outcome_code,
        category,
        eligibility,
        retry_blocked,
        side_effects: r.side_effects,
        occurred_at: r.finished_at.unwrap_or(r.created_at),
        retry_of: r.retry_of,
        retries: r.retries,
        review_state,
        acknowledged_at: r.r_ack_at,
        acknowledged_by: r.r_ack_by,
        resolved_at: r.r_res_at,
        resolved_by: r.r_res_by,
        resolution_reason: r.r_reason,
    }
}

const fn eligibility_name(e: Eligibility) -> &'static str {
    match e {
        Eligibility::Recoverable => "recoverable",
        Eligibility::Conditional => "conditional",
        Eligibility::NotRecoverable => "not_recoverable",
        Eligibility::OwnerAction => "owner_action",
        Eligibility::Unavailable => "unavailable",
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub struct CrewRecoveryRepository;

impl CrewRecoveryRepository {
    /// Bounded, filtered incident page (newest first). `limit` is clamped to `1..=100`.
    ///
    /// # Errors
    /// Query errors.
    pub async fn list(
        pool: &SqlitePool,
        f: &IncidentFilter,
        offset: usize,
        limit: usize,
    ) -> Result<IncidentPage> {
        let rows: Vec<Row> = sqlx::query_as(concat!(
            select!(),
            " AND (?1 IS NULL OR e.crew_id=?1) AND (?2 IS NULL OR e.project_id=?2)
             AND (?3 IS NULL OR COALESCE(e.finished_at,e.created_at)>=?3)
             ORDER BY COALESCE(e.finished_at,e.created_at) DESC, e.id DESC LIMIT ?4"
        ))
        .bind(&f.crew_id)
        .bind(&f.project_id)
        .bind(f.since)
        .bind(SCAN_LIMIT + 1)
        .fetch_all(pool)
        .await?;
        let truncated = i64::try_from(rows.len()).unwrap_or(0) > SCAN_LIMIT;
        let q =
            f.q.as_deref()
                .map(str::to_lowercase)
                .filter(|v| !v.is_empty());
        let mut all: Vec<Incident> = rows
            .into_iter()
            .take(usize::try_from(SCAN_LIMIT).unwrap_or(0))
            .map(build)
            .collect();
        all.retain(|i| {
            f.category
                .as_deref()
                .is_none_or(|c| c.is_empty() || c == i.category)
                && f.eligibility
                    .as_deref()
                    .is_none_or(|c| c.is_empty() || c == eligibility_name(i.eligibility))
                && match f.review.as_deref() {
                    Some("unresolved") => i.review_state != "resolved",
                    Some(v) if !v.is_empty() => v == i.review_state,
                    _ => true,
                }
                && q.as_deref().is_none_or(|q| {
                    [
                        &i.id,
                        &i.crew_name,
                        &i.project_id,
                        i.task_ref.as_deref().unwrap_or(""),
                        i.outcome_code.as_deref().unwrap_or(""),
                        i.category,
                    ]
                    .iter()
                    .any(|v| v.to_lowercase().contains(q))
                })
        });
        let total = all.len();
        let items = all
            .into_iter()
            .skip(offset.min(100_000))
            .take(limit.clamp(1, 100))
            .collect();
        Ok(IncidentPage {
            items,
            total,
            truncated,
        })
    }

    /// # Errors
    /// `NotFound` when the id is not a failed or interrupted Crew execution.
    pub async fn get(pool: &SqlitePool, id: &str) -> Result<IncidentDetail> {
        let row: Row = sqlx::query_as(concat!(select!(), " AND e.id=?"))
            .bind(id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| StoreError::NotFound("incident".into()))?;
        let exec = CrewExecRepository::get(pool, id).await?;
        let events = CrewExecRepository::events(pool, id, 200).await?;
        let provider_failures = events
            .iter()
            .filter(|e| e.kind == "provider_request_failed")
            .count();
        let retry_ids: Vec<String> = sqlx::query_scalar("SELECT id FROM crew_executions WHERE retry_of=? ORDER BY created_at DESC, id DESC LIMIT 10")
            .bind(id)
            .fetch_all(pool)
            .await?;
        let checkpoint: Option<String> =
            sqlx::query_scalar("SELECT checkpoint_json FROM execution_jobs WHERE id=?")
                .bind(&exec.job_id)
                .fetch_optional(pool)
                .await?;
        let checkpoint_present =
            checkpoint.is_some_and(|c| c.trim() != "{}" && !c.trim().is_empty());
        Ok(IncidentDetail {
            incident: build(row),
            events,
            provider_failures: i64::try_from(provider_failures).unwrap_or(0),
            limits: Limits {
                max_duration_s: exec.max_duration_s,
                max_requests: exec.max_requests,
                max_tokens: exec.max_tokens,
                max_fallbacks: exec.max_fallbacks,
            },
            consumed: Consumed {
                provider_requests: exec.provider_requests,
                input_tokens: exec.input_tokens,
                output_tokens: exec.output_tokens,
                usage_basis: exec.usage_basis,
            },
            retry_ids,
            checkpoint_present,
            // Production runners neither persist checkpoints nor continue an Engine session: Resume never offered.
            resume: Resume {
                available: false,
                reason: "RUNNER_CANNOT_RESUME",
            },
        })
    }

    /// Unresolved incident count and latest incident time per Crew Member (resolved incidents are history only).
    ///
    /// # Errors
    /// Query errors.
    pub async fn unresolved_by_crew(pool: &SqlitePool) -> Result<Vec<(String, i64, Option<i64>)>> {
        Ok(sqlx::query_as(
            "SELECT e.crew_id, COALESCE(SUM(r.state IS NOT 'resolved'),0), MAX(COALESCE(e.finished_at,e.created_at))
             FROM crew_executions e LEFT JOIN crew_incident_reviews r ON r.execution_id=e.id
             WHERE e.state IN ('failed','interrupted') GROUP BY e.crew_id",
        )
        .fetch_all(pool)
        .await?)
    }

    /// Record the owner's review. `acknowledge` is idempotent; `resolve` also acknowledges. The execution row and its
    /// events are never modified; an audit event is appended to the execution's trail.
    ///
    /// # Errors
    /// `NotFound` (not an incident), `Invalid` (reason too long), or a query error.
    pub async fn review(
        pool: &SqlitePool,
        id: &str,
        resolve: bool,
        actor: &str,
        reason: Option<&str>,
    ) -> Result<IncidentDetail> {
        let reason = reason.map(str::trim).filter(|r| !r.is_empty());
        if reason.is_some_and(|r| r.chars().count() > 500) {
            return Err(StoreError::Invalid("reason".into()));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let ok: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM crew_executions WHERE id=? AND state IN ('failed','interrupted')",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if ok.is_none() {
            return Err(StoreError::NotFound("incident".into()));
        }
        let t = now();
        let current: Option<String> =
            sqlx::query_scalar("SELECT state FROM crew_incident_reviews WHERE execution_id=?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        match (current.as_deref(), resolve) {
            (Some("resolved"), _) | (Some(_), false) => {} // already at or beyond the requested state
            (None, false) => {
                sqlx::query("INSERT INTO crew_incident_reviews(execution_id,state,acknowledged_at,acknowledged_by) VALUES (?,'acknowledged',?,?)")
                    .bind(id).bind(t).bind(actor).execute(&mut *tx).await?;
                CrewExecRepository::event_tx(
                    &mut tx,
                    id,
                    "incident_acknowledged",
                    &serde_json::json!({"by": actor}),
                    t,
                )
                .await?;
            }
            (None, true) => {
                sqlx::query("INSERT INTO crew_incident_reviews(execution_id,state,acknowledged_at,acknowledged_by,resolved_at,resolved_by,resolution_reason) VALUES (?1,'resolved',?2,?3,?2,?3,?4)")
                    .bind(id).bind(t).bind(actor).bind(reason).execute(&mut *tx).await?;
                CrewExecRepository::event_tx(
                    &mut tx,
                    id,
                    "incident_acknowledged",
                    &serde_json::json!({"by": actor}),
                    t,
                )
                .await?;
                CrewExecRepository::event_tx(
                    &mut tx,
                    id,
                    "incident_resolved",
                    &serde_json::json!({"by": actor, "has_reason": reason.is_some()}),
                    t,
                )
                .await?;
            }
            (Some(_), true) => {
                sqlx::query("UPDATE crew_incident_reviews SET state='resolved',resolved_at=?2,resolved_by=?3,resolution_reason=?4 WHERE execution_id=?1")
                    .bind(id).bind(t).bind(actor).bind(reason).execute(&mut *tx).await?;
                CrewExecRepository::event_tx(
                    &mut tx,
                    id,
                    "incident_resolved",
                    &serde_json::json!({"by": actor, "has_reason": reason.is_some()}),
                    t,
                )
                .await?;
            }
        }
        tx.commit().await?;
        Self::get(pool, id).await
    }

    /// Append `incident_identified` (with the evaluated category and eligibility) to every failed or interrupted
    /// execution that does not have one yet, and return the ones needing the owner (for a single notification each).
    ///
    /// # Errors
    /// Query errors.
    pub async fn identify_new(pool: &SqlitePool) -> Result<Vec<Incident>> {
        const UNSEEN: &str = concat!(
            select!(),
            " AND NOT EXISTS (SELECT 1 FROM crew_execution_events n WHERE n.execution_id=e.id AND n.kind='incident_identified')
             ORDER BY e.created_at LIMIT 100"
        );
        // Sweeps run often and usually find nothing, so look without the write lock first. Events are append-only: the rows
        // are read again under the lock, otherwise two sweeps running together would both record the same incident.
        if sqlx::query(UNSEEN).fetch_optional(pool).await?.is_none() {
            return Ok(vec![]);
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let rows: Vec<Row> = sqlx::query_as(UNSEEN).fetch_all(&mut *tx).await?;
        let mut out = vec![];
        for r in rows {
            let i = build(r);
            CrewExecRepository::event_tx(
                &mut tx,
                &i.id,
                "incident_identified",
                &serde_json::json!({"category": i.category, "eligibility": eligibility_name(i.eligibility), "retry_blocked": i.retry_blocked}),
                now(),
            )
            .await?;
            out.push(i);
        }
        tx.commit().await?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_uses_evidence_only() {
        assert_eq!(classify("RUNNER_LOST", None), "execution_interrupted");
        assert_eq!(
            classify("BRAIN_REQUEST_FAILED", Some("rate_limited")),
            "provider_rate_limit"
        );
        assert_eq!(
            classify("ATTEMPTS_EXHAUSTED", Some("timeout")),
            "provider_timeout"
        );
        assert_eq!(
            classify("BRAIN_REQUEST_FAILED", Some("authentication_failed")),
            "provider_authentication"
        );
        assert_eq!(classify("TOOL_NOT_AUTHORISED", None), "tool_authorization");
        assert_eq!(classify("SOMETHING_NEW", None), "other");
    }

    #[test]
    fn eligibility_is_conservative() {
        assert_eq!(
            eligibility("provider_timeout", "none").0,
            Eligibility::Recoverable
        );
        assert_eq!(
            eligibility("provider_timeout", "possible"),
            (Eligibility::OwnerAction, Some("RETRY_SIDE_EFFECTS"))
        );
        assert_eq!(
            eligibility("tool_authorization", "none").0,
            Eligibility::NotRecoverable
        );
        assert_eq!(
            eligibility("safe_continuation_unavailable", "none").0,
            Eligibility::Unavailable
        );
        assert_eq!(
            eligibility("budget_exceeded", "none"),
            (Eligibility::OwnerAction, None)
        );
        assert_eq!(
            eligibility("engine_unavailable", "none").0,
            Eligibility::Conditional
        );
        assert_eq!(eligibility("other", "none").0, Eligibility::OwnerAction);
    }
}
