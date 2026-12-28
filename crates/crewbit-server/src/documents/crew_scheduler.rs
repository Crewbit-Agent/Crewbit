//! Scheduler control API (#207, Slice 2): global dispatch switch, per-Crew automatic-execution authorization, Heartbeat
//! history and task assignment.
//!
//! * Owner-only (session + CSRF for writes). The execution tool surface exposes none of these routes, so a Crew Member
//!   can never change its own mode, schedule, policy, budget, projects or tools, nor grant authority to another member.
//! * Bodies are `deny_unknown_fields`: nothing here can carry an Engine, Brain, Model, credential or grant.
//! * Saving, revoking, pausing and assigning only change records and ask the scheduler for one coalesced evaluation;
//!   dispatch itself always goes through the Execution Manager.
#![allow(clippy::too_many_lines)]
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::{AuthProblem, now_ms};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::repo::crew_schedule::CrewScheduleRepository;
use crewbit_store::repo::crew_scheduler::{
    AUTO_MAX_ACTIVE, CrewSchedulerRepository as Repo, PolicyInput,
};
use crewbit_store::{CrewRepository, StoreError};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(state))
        .route("/pause", axum::routing::post(pause))
        .route("/resume", axum::routing::post(resume))
        .route(
            "/policy/{crew}",
            axum::routing::get(policy_get).put(policy_put),
        )
        .route("/policy/{crew}/revoke", axum::routing::post(policy_revoke))
        .route("/heartbeat/{crew}", axum::routing::get(heartbeat))
        .route("/tasks", axum::routing::get(tasks))
        .route("/tasks/{id}/assignee", axum::routing::put(assign))
}

fn field(code: ErrorCode, f: &str, c: &str, rid: &str) -> Response {
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: f.into(),
            code: c.into(),
            message: "This change cannot be saved.".into(),
        }]),
    )
}
fn store_problem(e: &StoreError, rid: &str, f: &str) -> Response {
    match e {
        StoreError::Invalid(code) => field(ErrorCode::InvalidRequest, f, code, rid),
        StoreError::Conflict(c) => field(ErrorCode::Conflict, f, c, rid),
        StoreError::NotFound(_) => problem_response(AuthProblem::new(ErrorCode::NotFound, rid)),
        _ => problem_response(AuthProblem::new(ErrorCode::InternalError, rid)),
    }
}
fn internal(rid: &str) -> Response {
    problem_response(AuthProblem::new(ErrorCode::InternalError, rid))
}

async fn state(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    let counts: Result<(i64, i64, i64), _> = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM crew_schedules WHERE mode<>'manual' AND enabled=1),
                (SELECT COUNT(*) FROM crew_auto_policy WHERE authorized=1),
                (SELECT COUNT(*) FROM crew_dispatch_intents WHERE settled_at IS NULL)",
    )
    .fetch_one(pool)
    .await;
    let Ok((automatic, authorized, open)) = counts else {
        return internal(&rid.0);
    };
    Json(json!({
        "dispatch": s.scheduler.dispatch_state().await,
        "automatic_crew": automatic, "authorized_crew": authorized, "open_dispatches": open,
        "automatic_concurrency_limit": AUTO_MAX_ACTIVE, "observed_at": now_ms(),
    }))
    .into_response()
}

async fn global(
    s: DocumentRouteState,
    rid: RequestId,
    headers: HeaderMap,
    paused: bool,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    match Repo::set_global_paused(pool, paused, now_ms()).await {
        Ok(changed) => {
            if changed {
                super::crew_run::audit(
                    &s,
                    if paused {
                        "scheduler.pause"
                    } else {
                        "scheduler.resume"
                    },
                    "scheduler",
                    &json!({}),
                )
                .await;
                crate::crew_exec::notify_pool(
                    pool,
                    if paused { "crew.scheduler_paused" } else { "crew.scheduler_resumed" },
                    "info",
                    "scheduler:global",
                    if paused {
                        "Automatic dispatch is paused for the whole workspace. Running executions are not affected."
                    } else {
                        "Automatic dispatch resumed. Every Crew Member is revalidated before it receives work."
                    }
                    .to_owned(),
                )
                .await;
                if !paused {
                    s.scheduler.request(None, "dispatch_resumed");
                }
            }
            Json(json!({"dispatch": s.scheduler.dispatch_state().await, "changed": changed}))
                .into_response()
        }
        Err(_) => internal(&rid.0),
    }
}
async fn pause(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    global(s, rid, headers, true).await
}
async fn resume(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    global(s, rid, headers, false).await
}

fn policy_json(p: &crewbit_store::repo::crew_scheduler::PolicyRow) -> Value {
    json!({
        "authorized": p.authorized, "projects": p.project_ids(), "priorities": p.priority_list(),
        "allow_unassigned": p.allow_unassigned, "allow_events": p.allow_events,
        "per_execution": {"max_duration_s": p.max_duration_s, "max_requests": p.max_requests,
            "max_tokens": p.max_tokens, "max_fallbacks": p.max_fallbacks},
        "per_period": {"executions": p.period_executions, "requests": p.period_requests,
            "tokens": p.period_tokens, "fallbacks": p.period_fallbacks},
        "revision": p.revision, "row_version": p.row_version, "revoked_at": p.revoked_at, "updated_at": p.updated_at,
    })
}

async fn policy_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(crew): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    let (Ok(sched), Ok(p)) = (
        CrewScheduleRepository::get(pool, &crew).await,
        Repo::policy(pool, &crew).await,
    ) else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    let now = now_ms();
    let period = sched.schedule().period_at(now).ok().flatten();
    let usage = match period {
        Some(pe) => Repo::period_usage(pool, &crew, pe.start).await.ok(),
        None => None,
    };
    Json(json!({
        "policy": p.as_ref().map(policy_json),
        "defaults": {"max_duration_s": 600, "max_requests": 30, "max_tokens": 100_000, "max_fallbacks": 0,
            "period": {"executions": 3, "requests": 90, "tokens": 300_000, "fallbacks": 0}},
        "period": period.map(|pe| json!({"start": pe.start, "end": pe.end})),
        "usage": usage,
        "limits_note": "Monetary budgets are not enforceable (provider cost is not reliably known); request, token and execution budgets are.",
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_field_names)]
struct Per {
    max_duration_s: i64,
    max_requests: i64,
    max_tokens: i64,
    max_fallbacks: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
    executions: i64,
    requests: i64,
    tokens: i64,
    fallbacks: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyBody {
    authorized: bool,
    projects: Vec<String>,
    priorities: Vec<String>,
    allow_unassigned: bool,
    allow_events: bool,
    per_execution: Per,
    per_period: Period,
    /// `0` creates the policy; otherwise the `row_version` the editor loaded.
    row_version: i64,
}

async fn policy_put(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(crew): Path<String>,
    Json(b): Json<PolicyBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    let input = PolicyInput {
        authorized: b.authorized,
        projects: b.projects,
        priorities: b.priorities,
        allow_unassigned: b.allow_unassigned,
        allow_events: b.allow_events,
        max_duration_s: b.per_execution.max_duration_s,
        max_requests: b.per_execution.max_requests,
        max_tokens: b.per_execution.max_tokens,
        max_fallbacks: b.per_execution.max_fallbacks,
        period_executions: b.per_period.executions,
        period_requests: b.per_period.requests,
        period_tokens: b.per_period.tokens,
        period_fallbacks: b.per_period.fallbacks,
    };
    let was = Repo::policy(pool, &crew).await.ok().flatten();
    match Repo::save_policy(pool, &crew, &input, b.row_version, now_ms()).await {
        Ok(p) => {
            super::crew_run::audit(
                &s,
                "crew.scheduler.policy",
                &crew,
                &json!({"authorized": p.authorized, "revision": p.revision, "projects": p.project_ids().len(),
                        "was_authorized": was.as_ref().is_some_and(|w| w.authorized)}),
            )
            .await;
            if was.as_ref().is_some_and(|w| w.authorized) && !p.authorized {
                s.scheduler.revoke_effects(&crew).await;
            }
            let _ = Repo::clear_block(pool, &crew, now_ms()).await;
            s.scheduler.request(Some(&crew), "policy_changed");
            Json(json!({"policy": policy_json(&p)})).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "policy"),
    }
}

async fn policy_revoke(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(crew): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    match Repo::revoke_policy(pool, &crew, now_ms()).await {
        Ok(changed) => {
            // authority is gone at once: unresolved dispatches are released and automatic executions are cancelled
            s.scheduler.revoke_effects(&crew).await;
            if changed {
                super::crew_run::audit(&s, "crew.scheduler.revoke", &crew, &json!({})).await;
            }
            let p = Repo::policy(pool, &crew).await.ok().flatten();
            Json(json!({"revoked": changed, "policy": p.as_ref().map(policy_json)})).into_response()
        }
        Err(_) => internal(&rid.0),
    }
}

#[derive(Deserialize)]
struct HbQuery {
    before: Option<i64>,
    limit: Option<i64>,
}
async fn heartbeat(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(crew): Path<String>,
    Query(q): Query<HbQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    if CrewRepository::get(pool, &crew).await.is_err() {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    }
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    let (Ok(state), Ok(items)) = (
        Repo::heartbeat(pool, &crew).await,
        Repo::history(pool, &crew, q.before, limit + 1).await,
    ) else {
        return internal(&rid.0);
    };
    let more = i64::try_from(items.len()).unwrap_or(0) > limit;
    let items: Vec<Value> = items
        .into_iter()
        .take(usize::try_from(limit).unwrap_or(25))
        .map(|e| {
            let detail: Value = serde_json::from_str(&e.detail).unwrap_or_default();
            json!({"id": e.id, "eval_id": e.eval_id, "trigger": e.trigger, "outcome": e.outcome,
                "task_id": e.task_id, "execution_id": e.execution_id, "detail": detail, "occurred_at": e.occurred_at})
        })
        .collect();
    let next_before = items.last().and_then(|v| v["id"].as_i64()).filter(|_| more);
    Json(json!({"state": state, "items": items, "next_before": next_before})).into_response()
}

type Row = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
);

#[derive(Deserialize)]
struct TasksQuery {
    crew_id: Option<String>,
}
async fn tasks(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<TasksQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    let assigned: Vec<Row> = match q.crew_id.as_deref() {
        Some(c) => sqlx::query_as(
            "SELECT t.id,t.project_id,t.title,t.lane,t.status,t.priority,t.assignee_crew_id,t.row_version FROM roadmap_tasks t
             WHERE t.assignee_crew_id=? AND t.lane<>'done' ORDER BY t.updated_at DESC LIMIT 50",
        )
        .bind(c)
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let assignable: Vec<Row> = sqlx::query_as(
        "SELECT t.id,t.project_id,t.title,t.lane,t.status,t.priority,t.assignee_crew_id,t.row_version FROM roadmap_tasks t
         WHERE t.assignee_crew_id IS NULL AND t.claim_intent_id IS NULL AND t.status IN ('draft','ready') AND t.lane IN ('backlog','planned')
         ORDER BY t.updated_at DESC LIMIT 50",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let map = |r: &Row| {
        json!({"id": r.0, "project_id": r.1, "title": r.2, "lane": r.3, "status": r.4, "priority": r.5,
            "assignee_crew_id": r.6, "row_version": r.7})
    };
    Json(
        json!({"assigned": assigned.iter().map(map).collect::<Vec<_>>(),
        "assignable": assignable.iter().map(map).collect::<Vec<_>>()}),
    )
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignBody {
    crew_id: Option<String>,
    /// `true` approves the task for automatic start (draft → ready); `false` returns it to draft.
    ready: Option<bool>,
    row_version: i64,
}
async fn assign(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<AssignBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    match Repo::assign_task(
        pool,
        &id,
        b.crew_id.as_deref(),
        b.ready,
        b.row_version,
        now_ms(),
    )
    .await
    {
        Ok(()) => {
            super::crew_run::audit(
                &s,
                "crew.task.assign",
                &id,
                &json!({"crew_id": b.crew_id, "ready": b.ready}),
            )
            .await;
            if let Some(c) = &b.crew_id {
                s.scheduler.request(Some(c), "task_assigned");
            }
            Json(json!({"ok": true})).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "assignee"),
    }
}
