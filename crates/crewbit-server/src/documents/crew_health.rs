//! Crew Health & Recovery API (#205). Crew-Member-centric operational health derived from persisted state only, and
//! the Recovery incident surface over failed or interrupted Crew executions.
//!
//! * No probe is run here: health reads integration records, execution rows and incident reviews. Provider requests
//!   are never made to compute or display health.
//! * Three independent dimensions: configuration readiness, operational availability and execution activity.
//! * Recovery actions are owner-only (session + CSRF). Retry creates a **new** linked execution through the execution
//!   manager (which re-validates everything); Resume is never performed and fails closed.
#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity
)]
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, StatusCode, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::{AuthProblem, now_ms};
use crate::crew_exec::{StartRequest, sweep_incidents, tools};
use crewbit_core::agent::{cannot_execute, engine_caps};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::repo::crew_auto::CrewAuto;
use crewbit_store::repo::crew_exec::Limits;
use crewbit_store::repo::crew_recovery::{CrewRecoveryRepository, IncidentFilter};
use crewbit_store::{CrewDetail, CrewFilter, CrewRepository};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

const DAY_MS: i64 = 86_400_000;
/// Integration verification older than this is shown as historical, never as a current observation.
const STALE_MS: i64 = DAY_MS;

pub(super) fn health_routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list))
        .route("/{id}", axum::routing::get(detail))
}
pub(super) fn recovery_routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/incidents", axum::routing::get(incidents))
        .route("/incidents/{id}", axum::routing::get(incident))
        .route(
            "/incidents/{id}/acknowledge",
            axum::routing::post(acknowledge),
        )
        .route("/incidents/{id}/resolve", axum::routing::post(resolve))
        .route("/incidents/{id}/retry", axum::routing::post(retry))
        .route("/incidents/{id}/resume", axum::routing::post(resume))
}

fn problem(code: ErrorCode, field: &str, c: &str, rid: &str) -> Response {
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: field.into(),
            code: c.into(),
            message: "This recovery request cannot be completed.".into(),
        }]),
    )
}

// ---------------------------------------------------------------------------------------------- derivation rules

/// Configuration readiness: `ready` | `incomplete` | `disabled` | `incompatible`. Configuration only.
#[must_use]
pub fn config_state(readiness: &str, reasons: &[&str], enabled: bool) -> &'static str {
    if !enabled || readiness == "disabled" {
        "disabled"
    } else if reasons.contains(&"ENGINE_BRAIN_INCOMPATIBLE") {
        "incompatible"
    } else if matches!(readiness, "ready" | "unavailable") {
        "ready"
    } else {
        "incomplete"
    }
}

/// Operational availability from the last recorded integration state (never a live probe): `available` |
/// `unavailable` | `degraded` | `unknown`. A complete configuration alone is never `available`.
#[must_use]
pub fn availability(readiness: &str, fallback: &str) -> &'static str {
    match readiness {
        "unavailable" => "unavailable",
        "ready" if fallback == "unavailable" => "degraded",
        "ready" => "available",
        _ => "unknown",
    }
}

/// `idle` | `queued` | `working` | `cancelling`, only from an actual execution record.
#[must_use]
pub fn activity(active: Option<&str>, cancelling: bool) -> &'static str {
    match active {
        Some("running") if cancelling => "cancelling",
        Some("running") => "working",
        Some("queued") => "queued",
        _ => "idle",
    }
}

/// A Crew Member needs attention when it is enabled and its configuration is incomplete or incompatible, it is
/// unavailable or degraded, or it has unresolved incidents. A historical failure alone does not.
#[must_use]
pub fn needs_attention(enabled: bool, config: &str, avail: &str, unresolved: i64) -> bool {
    enabled
        && (matches!(config, "incomplete" | "incompatible")
            || matches!(avail, "unavailable" | "degraded")
            || unresolved > 0)
}

/// Success rate over finished executions that are not owner cancellations; `None` when there is nothing to measure.
#[must_use]
pub fn success_rate(completed: i64, failed: i64, interrupted: i64) -> Option<f64> {
    let denom = completed + failed + interrupted;
    #[allow(clippy::cast_precision_loss)]
    (denom > 0).then(|| completed as f64 / denom as f64)
}

// ---------------------------------------------------------------------------------------------- data gathering

#[derive(sqlx::FromRow)]
struct Integ {
    id: String,
    kind: String,
    enabled: bool,
    status: String,
    observed_version: Option<String>,
    error_code: Option<String>,
    last_probe_at: Option<i64>,
}

fn integ_json(i: Option<&Integ>, now: i64) -> Value {
    i.map_or(Value::Null, |i| {
        json!({
            "id": i.id, "kind": i.kind, "enabled": i.enabled, "status": i.status,
            "version": i.observed_version, "error_code": i.error_code,
            "verified_at": i.last_probe_at,
            // a stored verification result, not a live check
            "verification": match (i.status.as_str(), i.last_probe_at) {
                (_, None) => "never",
                ("unavailable", _) => "failed",
                ("disabled" | "unknown", _) => "unknown",
                _ => "passed",
            },
            "stale": i.last_probe_at.is_none_or(|t| now - t > STALE_MS),
        })
    })
}

#[derive(Default, Clone)]
struct Stats {
    total: i64,
    completed: i64,
    failed: i64,
    cancelled: i64,
    interrupted: i64,
    requests: i64,
    input: i64,
    output: i64,
    measured: i64,
    partial: i64,
    unavailable: i64,
}

struct Data {
    now: i64,
    integ: HashMap<String, Integ>,
    active: HashMap<String, (String, String, String, Option<String>, Option<i64>, i64)>,
    latest: HashMap<String, (String, String, Option<String>, i64)>,
    stats: HashMap<String, Stats>,
    unresolved: HashMap<String, (i64, Option<i64>)>,
    schedules: HashMap<String, crewbit_store::repo::crew_schedule::ScheduleRow>,
    runtime: super::crew_schedule::Runtime,
    /// Unfinished assigned Task counts per Crew Member, by persisted continuation state (a fifth, independent dimension).
    work: HashMap<String, Work>,
    /// Project Discovery (#226): active planning turns, period usage and per-session attribution. Discovery turns have
    /// no Project or Task; usage is attributed to the discovery session only.
    discovery_active: HashMap<String, (String, String, String, Option<i64>, i64)>,
    discovery_stats: HashMap<String, Stats>,
    discovery_sessions: HashMap<String, Vec<DiscSession>>,
}

/// Discovery usage attributed to one draft session (no Project exists during discovery).
#[derive(Default, Clone)]
struct DiscSession {
    session_id: String,
    title: String,
    turns: i64,
    completed: i64,
    failed: i64,
    cancelled: i64,
    interrupted: i64,
    active: i64,
    requests: i64,
    input: i64,
    output: i64,
    measured: i64,
    partial: i64,
    unavailable: i64,
    last_at: i64,
}

const fn usage_basis_of(measured: i64, partial: i64, total: i64) -> &'static str {
    if total == 0 {
        "none"
    } else if measured == total {
        "measured"
    } else if measured + partial == 0 {
        "unavailable"
    } else {
        "partial"
    }
}

fn fold_stats(st: &mut Stats, state: &str, basis: &str, n: i64, req: i64, i: i64, o: i64) {
    st.total += n;
    match state {
        "completed" => st.completed += n,
        "failed" => st.failed += n,
        "cancelled" => st.cancelled += n,
        "interrupted" => st.interrupted += n,
        _ => {}
    }
    st.requests += req;
    st.input += i;
    st.output += o;
    match basis {
        "measured" => st.measured += n,
        "partial" => st.partial += n,
        _ => st.unavailable += n,
    }
}

#[derive(Default, Clone)]
struct Work {
    unfinished: i64,
    blocked: i64,
    review_required: i64,
    recovery_required: i64,
    awaiting_verification: i64,
    budget_exhausted: i64,
    repository_changed: i64,
    evidence_changed: i64,
}

async fn gather(s: &DocumentRouteState, days: i64) -> Result<Data, crewbit_store::StoreError> {
    let pool = s.auth.pool();
    let now = now_ms();
    let integ: Vec<Integ> = sqlx::query_as(
        "SELECT id,kind,enabled,status,observed_version,error_code,last_probe_at FROM integrations",
    )
    .fetch_all(pool)
    .await?;
    let active: Vec<(String, String, String, String, Option<String>, Option<i64>, i64)> = sqlx::query_as(
        "SELECT crew_id,id,state,project_id,task_ref,started_at,created_at FROM crew_executions WHERE state IN ('queued','running') ORDER BY created_at",
    )
    .fetch_all(pool)
    .await?;
    let latest: Vec<(String, String, String, Option<String>, i64)> = sqlx::query_as(
        "SELECT crew_id,id,state,outcome_code,t FROM (SELECT crew_id,id,state,outcome_code,
            COALESCE(finished_at,started_at,created_at) t,
            ROW_NUMBER() OVER (PARTITION BY crew_id ORDER BY created_at DESC,id DESC) rn FROM crew_executions) WHERE rn=1",
    )
    .fetch_all(pool)
    .await?;
    let rows: Vec<(String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT crew_id,state,usage_basis,COUNT(*),SUM(provider_requests),SUM(input_tokens),SUM(output_tokens)
         FROM crew_executions WHERE created_at>=? GROUP BY crew_id,state,usage_basis",
    )
    .bind(now - days * DAY_MS)
    .fetch_all(pool)
    .await?;
    let mut stats: HashMap<String, Stats> = HashMap::new();
    for (crew, state, basis, n, req, i, o) in rows {
        fold_stats(stats.entry(crew).or_default(), &state, &basis, n, req, i, o);
    }
    // Project Discovery (#226): planning turns are not Project executions. They have their own lease rows and usage
    // columns, so they are read separately and attributed to the Crew Member and the discovery session only.
    let dactive: Vec<(String, String, String, String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT crew_id,id,session_id,state,started_at,created_at FROM discovery_turns WHERE state IN ('queued','running') ORDER BY created_at",
    )
    .fetch_all(pool)
    .await?;
    let drows: Vec<(String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT crew_id,state,usage_basis,COUNT(*),SUM(provider_requests),SUM(input_tokens),SUM(output_tokens)
         FROM discovery_turns WHERE created_at>=? GROUP BY crew_id,state,usage_basis",
    )
    .bind(now - days * DAY_MS)
    .fetch_all(pool)
    .await?;
    let mut discovery_stats: HashMap<String, Stats> = HashMap::new();
    for (crew, state, basis, n, req, i, o) in drows {
        fold_stats(
            discovery_stats.entry(crew).or_default(),
            &state,
            &basis,
            n,
            req,
            i,
            o,
        );
    }
    let dsessions: Vec<(
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
        i64,
        i64,
        i64,
    )> = sqlx::query_as(
        "SELECT t.crew_id,t.session_id,COALESCE(s.title,''),t.state,t.usage_basis,COUNT(*),
                SUM(t.provider_requests),SUM(t.input_tokens),SUM(t.output_tokens),MAX(t.created_at)
             FROM discovery_turns t LEFT JOIN discovery_sessions s ON s.id=t.session_id
             WHERE t.created_at>=?
             GROUP BY t.crew_id,t.session_id,t.state,t.usage_basis
             ORDER BY MAX(t.created_at) DESC LIMIT 500",
    )
    .bind(now - days * DAY_MS)
    .fetch_all(pool)
    .await?;
    let mut grouped: HashMap<(String, String), DiscSession> = HashMap::new();
    for (crew, sid, title, state, basis, n, req, i, o, last) in dsessions {
        let entry = grouped
            .entry((crew, sid.clone()))
            .or_insert_with(|| DiscSession {
                session_id: sid,
                title: String::new(),
                ..DiscSession::default()
            });
        if entry.title.is_empty() && !title.is_empty() {
            entry.title = title;
        }
        entry.turns += n;
        match state.as_str() {
            "completed" => entry.completed += n,
            "failed" => entry.failed += n,
            "cancelled" => entry.cancelled += n,
            "interrupted" => entry.interrupted += n,
            "queued" | "running" => entry.active += n,
            _ => {}
        }
        entry.requests += req;
        entry.input += i;
        entry.output += o;
        entry.last_at = entry.last_at.max(last);
        match basis.as_str() {
            "measured" => entry.measured += n,
            "partial" => entry.partial += n,
            _ => entry.unavailable += n,
        }
    }
    let mut discovery_sessions: HashMap<String, Vec<DiscSession>> = HashMap::new();
    for ((crew, _), s) in grouped {
        discovery_sessions.entry(crew).or_default().push(s);
    }
    for list in discovery_sessions.values_mut() {
        list.sort_by(|a, b| {
            b.last_at
                .cmp(&a.last_at)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        list.truncate(20);
    }
    // One grouped read of unfinished assigned work; a Task with no progress row yet is simply unfinished.
    let wrows: Vec<(String, Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT t.assignee_crew_id,p.continuation,p.end_reason,COUNT(*) FROM roadmap_tasks t
         LEFT JOIN task_progress p ON p.task_id=t.id
         WHERE t.assignee_crew_id IS NOT NULL AND t.lane<>'done' GROUP BY 1,2,3",
    )
    .fetch_all(pool)
    .await?;
    let mut work: HashMap<String, Work> = HashMap::new();
    for (crew, cont, why, n) in wrows {
        let w = work.entry(crew).or_default();
        w.unfinished += n;
        match cont.as_deref() {
            Some("blocked") => w.blocked += n,
            Some("review_required") => w.review_required += n,
            Some("recovery_required") => w.recovery_required += n,
            Some("awaiting_verification") => w.awaiting_verification += n,
            _ => {}
        }
        match why.as_deref() {
            Some("TASK_BUDGET_EXHAUSTED") => w.budget_exhausted += n,
            Some(c) if c.starts_with("REPO_") || c.starts_with("WORKTREE_") => {
                w.repository_changed += n;
            }
            Some(c) if c.starts_with("ARTIFACT_") || c == "CONTINUATION_EVIDENCE_UNVERIFIABLE" => {
                w.evidence_changed += n;
            }
            _ => {}
        }
    }
    Ok(Data {
        work,
        discovery_active: dactive
            .into_iter()
            .map(|(c, id, sid, st, started, created)| (c, (id, sid, st, started, created)))
            .collect(),
        discovery_stats,
        discovery_sessions,
        now,
        integ: integ.into_iter().map(|i| (i.id.clone(), i)).collect(),
        active: active
            .into_iter()
            .map(|(c, id, st, p, t, started, created)| (c, (id, st, p, t, started, created)))
            .collect(),
        latest: latest
            .into_iter()
            .map(|(c, id, st, code, t)| (c, (id, st, code, t)))
            .collect(),
        stats,
        schedules: crewbit_store::repo::crew_schedule::CrewScheduleRepository::all(pool).await?,
        runtime: super::crew_schedule::Runtime::load(s).await,
        unresolved: CrewRecoveryRepository::unresolved_by_crew(pool)
            .await?
            .into_iter()
            .map(|(c, n, t)| (c, (n, t)))
            .collect(),
    })
}

fn item(s: &DocumentRouteState, d: &Data, c: &CrewDetail) -> Value {
    let m = &c.member;
    let reasons: Vec<&str> = c.readiness.reasons.iter().map(|r| r.code).collect();
    let cfg = config_state(c.readiness.state, &reasons, m.enabled);
    let avail = availability(c.readiness.state, c.fallback.state);
    let act = d.active.get(&m.id);
    let disc = d.discovery_active.get(&m.id);
    let (activity_state, activity_kind) = if act.is_some() {
        (
            activity(
                act.map(|a| a.1.as_str()),
                act.is_some_and(|a| s.hub.is_cancelling(&a.0)),
            ),
            "execution",
        )
    } else if let Some(da) = disc {
        (activity(Some(da.2.as_str()), false), "discovery")
    } else {
        ("idle", "none")
    };
    let dst = d.discovery_stats.get(&m.id).cloned().unwrap_or_default();
    let dbasis = usage_basis_of(dst.measured, dst.partial, dst.total);
    let dsessions: Vec<Value> = d
        .discovery_sessions
        .get(&m.id)
        .map_or_else(Vec::new, |list| {
            list.iter()
                .map(|x| {
                    let basis = usage_basis_of(x.measured, x.partial, x.turns);
                    json!({
                        "session_id": x.session_id, "title": x.title, "turns": x.turns,
                        "completed": x.completed, "failed": x.failed, "cancelled": x.cancelled,
                        "interrupted": x.interrupted, "active": x.active, "last_at": x.last_at,
                        "attribution": "discovery_session",
                        "usage": {
                            "basis": basis,
                            "provider_requests": (x.turns > 0).then_some(x.requests),
                            "input_tokens": (x.turns > 0 && basis != "unavailable").then_some(x.input),
                            "output_tokens": (x.turns > 0 && basis != "unavailable").then_some(x.output),
                            "cost": {"state": "unavailable"},
                        },
                    })
                })
                .collect()
        });
    let (unresolved, latest_incident) = d.unresolved.get(&m.id).copied().unwrap_or((0, None));
    let st = d.stats.get(&m.id).cloned().unwrap_or_default();
    let engine = m
        .engine_integration_id
        .as_ref()
        .and_then(|i| d.integ.get(i));
    let brain = m.brain_integration_id.as_ref().and_then(|i| d.integ.get(i));
    let usage_basis = if st.total == 0 {
        "none"
    } else if st.measured == st.total {
        "measured"
    } else if st.measured + st.partial == 0 {
        "unavailable"
    } else {
        "partial"
    };
    let sched =
        d.schedules.get(&m.id).cloned().unwrap_or_else(|| {
            crewbit_store::repo::crew_schedule::ScheduleRow::manual_default(&m.id)
        });
    let scheduling =
        super::crew_schedule::scheduling(&sched, m.enabled, d.now, &d.runtime.ext(&m.id));
    json!({
        // a fourth, independent dimension: Off duty / Paused are schedule facts, never failures or attention
        "scheduling": scheduling,
        "id": m.id, "name": m.name, "role": m.role, "avatar": m.avatar, "description": m.description,
        "responsibilities": m.responsibilities, "enabled": m.enabled, "manager_id": m.manager_id,
        "engine": integ_json(engine, d.now), "brain": integ_json(brain, d.now), "model": m.brain_model,
        "fallback": {"enabled": m.fallback_enabled, "state": c.fallback.state, "code": c.fallback.code,
            "brain_integration_id": m.fallback_brain_integration_id, "model": m.fallback_model},
        "compatibility": c.compatibility,
        "configuration": {"state": cfg, "readiness": c.readiness.state,
            "reasons": c.readiness.reasons.iter().map(|r| json!({"code": r.code, "fix": r.fix})).collect::<Vec<_>>()},
        "availability": {"state": avail,
            // an integration record is a stored verification, never a live probe
            "basis": "stored_verification"},
        "activity": {"state": activity_state, "kind": activity_kind,
            "execution": act.map(|a| json!({"id": a.0, "state": a.1, "project_id": a.2, "task_ref": a.3,
                "started_at": a.4, "created_at": a.5, "elapsed_ms": a.4.map(|t| (d.now - t).max(0))})),
            // Project Discovery (#226): an in-progress planning turn keeps the Crew Member out of Idle, with no
            // fabricated Project or Task. Usage is attributed to the discovery session.
            "discovery": disc.map(|a| json!({"turn_id": a.0, "session_id": a.1, "state": a.2,
                "started_at": a.3, "created_at": a.4, "elapsed_ms": a.3.map(|t| (d.now - t).max(0))}))},
        "discovery": {"active": d.discovery_active.contains_key(&m.id),
            "attribution": "discovery_session",
            "history": {"total": dst.total, "completed": dst.completed, "failed": dst.failed,
                "cancelled": dst.cancelled, "interrupted": dst.interrupted},
            "usage": {"basis": dbasis,
                "provider_requests": (dst.total > 0).then_some(dst.requests),
                "input_tokens": (dst.total > 0 && dbasis != "unavailable").then_some(dst.input),
                "output_tokens": (dst.total > 0 && dbasis != "unavailable").then_some(dst.output),
                "cost": {"state": "unavailable"}},
            "sessions": dsessions},
        "latest_execution": d.latest.get(&m.id).map(|l| json!({"id": l.0, "state": l.1, "outcome_code": l.2, "at": l.3})),
        "incidents": {"unresolved": unresolved, "latest_at": latest_incident},
        // Task state is its own dimension: it never changes `attention` (configuration/availability/incidents), and a Crew
        // Member with no Task at all is simply idle, not unhealthy.
        "work": d.work.get(&m.id).map_or_else(
            || json!({"unfinished": 0, "needs_owner": false}),
            |w| json!({"unfinished": w.unfinished, "blocked": w.blocked, "review_required": w.review_required,
                "recovery_required": w.recovery_required, "awaiting_verification": w.awaiting_verification,
                "budget_exhausted": w.budget_exhausted, "repository_changed": w.repository_changed,
                "evidence_changed": w.evidence_changed,
                "needs_owner": w.blocked + w.review_required + w.recovery_required + w.awaiting_verification > 0})),
        "attention": needs_attention(m.enabled, cfg, avail, unresolved),
        "history": {"total": st.total, "completed": st.completed, "failed": st.failed, "cancelled": st.cancelled,
            "interrupted": st.interrupted, "success_rate": success_rate(st.completed, st.failed, st.interrupted)},
        "usage": {"basis": usage_basis,
            "provider_requests": (st.total > 0).then_some(st.requests),
            "input_tokens": (st.total > 0 && usage_basis != "unavailable").then_some(st.input),
            "output_tokens": (st.total > 0 && usage_basis != "unavailable").then_some(st.output),
            // pricing is not recorded anywhere: never presented as zero
            "cost": {"state": "unavailable"}},
    })
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    config: Option<String>,
    availability: Option<String>,
    activity: Option<String>,
    scheduling: Option<String>,
    attention: Option<bool>,
    days: Option<i64>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn list(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    super::crew_run::reap(&s).await;
    let days = q.days.unwrap_or(30).clamp(1, 365);
    let (Ok(crew), Ok(d)) = (
        CrewRepository::list(s.auth.pool(), &CrewFilter::default()).await,
        gather(&s, days).await,
    ) else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0));
    };
    let all: Vec<Value> = crew.iter().map(|c| item(&s, &d, c)).collect();
    // Aggregation rules (documented in ARCHITECTURE): every counter is computed over all non-archived Crew Members,
    // independent of the search and filters below, so the overview never disagrees with the Crew records.
    let count = |f: &dyn Fn(&Value) -> bool| all.iter().filter(|v| f(v)).count();
    let overview = json!({
        "total": all.len(),
        "ready": count(&|v| v["configuration"]["state"] == "ready"),
        "working": count(&|v| matches!(v["activity"]["state"].as_str(), Some("working" | "cancelling"))),
        "idle": count(&|v| v["activity"]["state"] == "idle" && v["enabled"] == true),
        "attention": count(&|v| v["attention"] == true),
        "unresolved_incidents": all.iter().map(|v| v["incidents"]["unresolved"].as_i64().unwrap_or(0)).sum::<i64>(),
    });
    let needle =
        q.q.as_deref()
            .map(str::to_lowercase)
            .filter(|v| !v.is_empty());
    let f = |v: &Value| {
        let eq = |f: &Option<String>, got: &Value| {
            f.as_deref()
                .is_none_or(|w| w.is_empty() || got.as_str() == Some(w))
        };
        eq(&q.config, &v["configuration"]["state"])
            && eq(&q.availability, &v["availability"]["state"])
            && eq(&q.activity, &v["activity"]["state"])
            && eq(&q.scheduling, &v["scheduling"]["availability"]["state"])
            && (q.attention != Some(true) || v["attention"] == true)
            && needle.as_deref().is_none_or(|n| {
                ["name", "role", "description", "responsibilities"]
                    .iter()
                    .any(|k| v[*k].as_str().is_some_and(|t| t.to_lowercase().contains(n)))
            })
    };
    let filtered: Vec<&Value> = all.iter().filter(|v| f(v)).collect();
    let total = filtered.len();
    let items: Vec<&Value> = filtered
        .into_iter()
        .skip(q.offset.unwrap_or(0).min(10_000))
        .take(q.limit.unwrap_or(50).clamp(1, 100))
        .collect();
    Json(json!({"overview": overview, "items": items, "total": total, "period_days": days, "observed_at": d.now}))
        .into_response()
}

async fn detail(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    super::crew_run::reap(&s).await;
    let pool = s.auth.pool();
    let Ok(c) = CrewRepository::get(pool, &id).await else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    let Ok(d) = gather(&s, 30).await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0));
    };
    let engine_kind = c
        .member
        .engine_integration_id
        .as_ref()
        .and_then(|i| d.integ.get(i))
        .map(|i| i.kind.clone());
    let runner = engine_kind.as_deref().map(|k| {
        let caps = engine_caps(k, s.hub.has_runner(k));
        json!({"kind": k, "can_execute": cannot_execute(&caps).is_none(), "blocked_by": cannot_execute(&caps),
            "checkpoint": caps.checkpoint, "resume": caps.resume, "session_continuation": caps.session_continuation,
            "streaming": caps.streaming,
            "planning_boundary": caps.planning_boundary,
            "planning_boundary_enforced": s.hub.planning_boundary_enforced(k),
            "discovery_blocked_by": crewbit_core::agent::cannot_plan(&caps)})
    });
    let grants = CrewAuto::grants(pool, &id).await.unwrap_or_default();
    let tool_names = match &engine_kind {
        Some(k) => tools::planned(pool, &id, k).await,
        None => vec![],
    };
    let incidents = CrewRecoveryRepository::list(
        pool,
        &IncidentFilter {
            crew_id: Some(id.clone()),
            review: Some("unresolved".into()),
            ..IncidentFilter::default()
        },
        0,
        5,
    )
    .await
    .ok();
    Json(json!({
        "item": item(&s, &d, &c),
        "skills": c.skills,
        "tools": tool_names,
        "grants": {"recruit": grants.recruit, "knowledge_write": grants.knowledge_write, "skill_write": grants.skill_write, "report": grants.report},
        "runner": runner,
        "recent_incidents": incidents.map(|p| p.items),
        "observed_at": d.now,
    }))
    .into_response()
}

// ---------------------------------------------------------------------------------------------- recovery

#[derive(Deserialize)]
struct IncQuery {
    q: Option<String>,
    crew_id: Option<String>,
    project_id: Option<String>,
    category: Option<String>,
    eligibility: Option<String>,
    review: Option<String>,
    range: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn incidents(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<IncQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    super::crew_run::reap(&s).await;
    let since = match q.range.as_deref() {
        Some("24h") => Some(now_ms() - DAY_MS),
        Some("7d") => Some(now_ms() - 7 * DAY_MS),
        Some("30d") => Some(now_ms() - 30 * DAY_MS),
        _ => None,
    };
    let f = IncidentFilter {
        q: q.q,
        crew_id: q.crew_id.filter(|v| !v.is_empty()),
        project_id: q.project_id.filter(|v| !v.is_empty()),
        category: q.category,
        eligibility: q.eligibility,
        review: q.review,
        since,
    };
    match CrewRecoveryRepository::list(
        s.auth.pool(),
        &f,
        q.offset.unwrap_or(0),
        q.limit.unwrap_or(25),
    )
    .await
    {
        Ok(p) => Json(p).into_response(),
        Err(e) => super::err(&e, &rid.0),
    }
}

fn with_resume(
    s: &DocumentRouteState,
    mut d: crewbit_store::repo::crew_recovery::IncidentDetail,
) -> Value {
    let caps = engine_caps(
        &d.incident.engine_kind,
        s.hub.has_runner(&d.incident.engine_kind),
    );
    d.resume.reason = if !caps.checkpoint.usable() {
        "ENGINE_CHECKPOINT_UNSUPPORTED"
    } else if !d.checkpoint_present {
        "NO_CHECKPOINT"
    } else {
        "RESUME_NOT_IMPLEMENTED"
    };
    d.resume.available = false;
    serde_json::to_value(d).unwrap_or(Value::Null)
}

async fn incident(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match CrewRecoveryRepository::get(s.auth.pool(), &id).await {
        Ok(d) => Json(with_resume(&s, d)).into_response(),
        Err(e) => super::err(&e, &rid.0),
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ReviewBody {
    reason: Option<String>,
}

async fn review(
    s: DocumentRouteState,
    rid: RequestId,
    headers: HeaderMap,
    id: String,
    resolve: bool,
    body: Option<Json<ReviewBody>>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let reason = body.and_then(|b| b.0.reason);
    match CrewRecoveryRepository::review(s.auth.pool(), &id, resolve, "owner", reason.as_deref())
        .await
    {
        Ok(d) => {
            super::crew_run::audit(
                &s,
                if resolve {
                    "crew.incident.resolve"
                } else {
                    "crew.incident.acknowledge"
                },
                &id,
                &json!({}),
            )
            .await;
            Json(with_resume(&s, d)).into_response()
        }
        Err(e) => super::err(&e, &rid.0),
    }
}
async fn acknowledge(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    review(s, rid, headers, id, false, None).await
}
async fn resolve(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<ReviewBody>>,
) -> Response {
    review(s, rid, headers, id, true, body).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RetryBody {
    /// The task text is never stored with an execution, so the owner supplies it again; nothing is replayed.
    task: String,
    /// The owner confirms that the retry may use the provider (and therefore may cost money).
    confirm_cost: bool,
    max_duration_s: Option<i64>,
    max_requests: Option<i64>,
    max_tokens: Option<i64>,
    max_fallbacks: Option<i64>,
}

async fn retry(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<RetryBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    super::crew_run::reap(&s).await;
    let pool = s.auth.pool();
    let Ok(d) = CrewRecoveryRepository::get(pool, &id).await else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    let i = &d.incident;
    // The decision is evaluated and recorded before anything starts, so a rejection is auditable.
    let note = |kind: &'static str, detail: Value| {
        let (pool, id) = (pool.clone(), id.clone());
        async move {
            let _ = crewbit_store::repo::crew_exec::CrewExecRepository::event(
                &pool, &id, kind, &detail,
            )
            .await;
        }
    };
    note("recovery_requested", json!({"action": "retry"})).await;
    let reject = |code: &'static str, status: ErrorCode| {
        let r = problem(status, "retry", code, &rid.0);
        async move {
            note(
                "recovery_rejected",
                json!({"action": "retry", "code": code}),
            )
            .await;
            r
        }
    };
    if !b.confirm_cost {
        return reject("COST_CONFIRMATION_REQUIRED", ErrorCode::InvalidRequest).await;
    }
    if let Some(code) = i.retry_blocked {
        return reject(code, ErrorCode::Conflict).await;
    }
    if i.review_state == "resolved" {
        return reject("INCIDENT_RESOLVED", ErrorCode::Conflict).await;
    }
    // categories that need the owner (credentials, limits, unclassified failures) require a prior acknowledgement
    if matches!(
        i.eligibility,
        crewbit_store::repo::crew_recovery::Eligibility::OwnerAction
    ) && i.review_state == "unacknowledged"
    {
        return reject("ACKNOWLEDGEMENT_REQUIRED", ErrorCode::Conflict).await;
    }
    let dl = crate::crew_exec::DEFAULT_LIMITS;
    let limits = Limits {
        max_duration_s: b.max_duration_s.unwrap_or(dl.max_duration_s),
        max_requests: b.max_requests.unwrap_or(dl.max_requests),
        max_tokens: b.max_tokens.unwrap_or(dl.max_tokens),
        max_fallbacks: b.max_fallbacks.unwrap_or(dl.max_fallbacks),
    };
    // a budget failure is only retried with an explicit, larger owner-approved limit
    if i.category == "budget_exceeded"
        && b.max_requests.is_none()
        && b.max_tokens.is_none()
        && b.max_duration_s.is_none()
    {
        return reject("NEW_LIMITS_REQUIRED", ErrorCode::InvalidRequest).await;
    }
    if super::crew_run::task_claimed(&s, i.task_ref.as_deref()).await {
        return reject("TASK_CLAIMED", ErrorCode::Conflict).await;
    }
    note(
        "recovery_authorized",
        json!({"action": "retry", "by": "owner"}),
    )
    .await;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 100)
        .map(|v| format!("crew-retry-key:{id}:{v}"));
    match s
        .hub
        .retry(
            &id,
            StartRequest {
                crew_id: i.crew_id.clone(),
                project_id: i.project_id.clone(),
                task: b.task,
                task_ref: i.task_ref.clone(),
                limits,
                requested_by: "owner".into(),
                idempotency_key: key,
            },
        )
        .await
    {
        Ok(e) => {
            super::crew_run::audit(&s, "crew.incident.retry", &id, &json!({})).await;
            sweep_incidents(pool).await;
            (StatusCode::ACCEPTED, Json(e)).into_response()
        }
        Err(r) => {
            let status = match r.0 {
                "NOT_FOUND" | "CREW_NOT_FOUND" | "PROJECT_NOT_FOUND" => ErrorCode::NotFound,
                "TASK_INVALID" | "LIMIT_INVALID" => ErrorCode::InvalidRequest,
                "INTERNAL" | "VAULT_UNAVAILABLE" => ErrorCode::InternalError,
                _ => ErrorCode::Conflict,
            };
            reject(r.0, status).await
        }
    }
}

/// Resume would continue an execution from a persisted checkpoint or Engine session. No production runner writes a
/// checkpoint or can continue a session, so this always refuses (fail closed) and says why.
async fn resume(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    if CrewRecoveryRepository::get(s.auth.pool(), &id)
        .await
        .is_err()
    {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    }
    let _ = crewbit_store::repo::crew_exec::CrewExecRepository::event(
        s.auth.pool(),
        &id,
        "recovery_rejected",
        &json!({"action": "resume", "code": "RESUME_UNSUPPORTED"}),
    )
    .await;
    problem(ErrorCode::Conflict, "resume", "RESUME_UNSUPPORTED", &rid.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_availability_and_activity_are_independent() {
        // complete configuration is not availability
        assert_eq!(config_state("ready", &[], true), "ready");
        assert_eq!(config_state("unavailable", &[], true), "ready");
        assert_eq!(availability("unavailable", "off"), "unavailable");
        assert_eq!(availability("incomplete", "off"), "unknown");
        assert_eq!(availability("ready", "off"), "available");
        assert_eq!(availability("ready", "unavailable"), "degraded");
        assert_eq!(
            config_state("incomplete", &["ENGINE_BRAIN_INCOMPATIBLE"], true),
            "incompatible"
        );
        assert_eq!(config_state("incomplete", &[], true), "incomplete");
        assert_eq!(config_state("ready", &[], false), "disabled");
        // working only with an actual active execution
        assert_eq!(activity(None, false), "idle");
        assert_eq!(activity(Some("queued"), false), "queued");
        assert_eq!(activity(Some("running"), false), "working");
        assert_eq!(activity(Some("running"), true), "cancelling");
        assert_eq!(activity(Some("completed"), false), "idle");
    }

    #[test]
    fn history_and_attention_rules() {
        assert_eq!(success_rate(0, 0, 0), None, "nothing to measure is not 0%");
        assert_eq!(success_rate(0, 0, 0).unwrap_or(-1.0), -1.0);
        assert!((success_rate(3, 1, 0).unwrap() - 0.75).abs() < f64::EPSILON);
        // a historical failure alone (no unresolved incident) is not attention
        assert!(!needs_attention(true, "ready", "available", 0));
        assert!(needs_attention(true, "ready", "available", 1));
        assert!(needs_attention(true, "incomplete", "unknown", 0));
        assert!(needs_attention(true, "ready", "unavailable", 0));
        assert!(
            !needs_attention(false, "incomplete", "unknown", 3),
            "disabled Crew is not flagged"
        );
    }
}
