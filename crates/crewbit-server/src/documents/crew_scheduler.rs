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
use crewbit_store::repo::task_progress::{Progress, TaskProgressRepository};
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
        .route("/tasks/{id}/progress", axum::routing::get(progress_get))
        .route(
            "/tasks/{id}/progress/revisions",
            axum::routing::get(progress_revisions),
        )
        .route(
            "/tasks/{id}/progress/revisions/{revision}",
            axum::routing::get(progress_revision),
        )
        .route(
            "/tasks/{id}/progress/checkpoint",
            axum::routing::get(progress_checkpoint),
        )
        .route(
            "/tasks/{id}/progress/verify",
            axum::routing::post(progress_verify),
        )
        .route(
            "/tasks/{id}/progress/review",
            axum::routing::post(progress_review),
        )
        .route(
            "/tasks/{id}/continuation",
            axum::routing::get(continuation_get),
        )
        .route("/tasks/{id}/continue", axum::routing::post(continue_task))
        .route(
            "/tasks/{id}/budget",
            axum::routing::get(budget_get).put(budget_put),
        )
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

type AssignedRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
);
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
    // Assigned, unfinished work with its persisted continuation state. Without `crew_id` this is the bounded summary
    // for every Crew Member (one query, no per-Crew round trips); the progress itself is read lazily per Task.
    let assigned: Vec<AssignedRow> = sqlx::query_as(
        "SELECT t.id,t.project_id,t.title,t.lane,t.status,t.priority,t.assignee_crew_id,t.row_version,p.continuation,p.end_reason,t.claim_intent_id
         FROM roadmap_tasks t LEFT JOIN task_progress p ON p.task_id=t.id
         WHERE t.assignee_crew_id IS NOT NULL AND (?1 IS NULL OR t.assignee_crew_id=?1) AND t.lane<>'done'
         ORDER BY t.updated_at DESC LIMIT 200",
    )
    .bind(q.crew_id.as_deref())
    .fetch_all(pool)
    .await
    .unwrap_or_default();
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
        json!({"assigned": assigned.iter().map(|r| json!({"id": r.0, "project_id": r.1, "title": r.2, "lane": r.3, "status": r.4,
            "priority": r.5, "assignee_crew_id": r.6, "row_version": r.7, "continuation": r.8, "end_reason": r.9,
            "claimed": r.10.is_some()})).collect::<Vec<_>>(),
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

// ------------------------------------------------------------------------------------------ Task continuity (Slice 3b)
// Owner-only. The execution tool surface has no route to any of these: a Crew Member reports progress through its own
// execution-bound tools and can neither verify its own claims here, nor change ownership, nor start a continuation.

fn progress_view(p: &Progress, evidence: &Value) -> Value {
    json!({"progress": {
        "task_id": p.task_id, "project_id": p.project_id, "crew_id": p.crew_id, "revision": p.revision,
        "checkpoint_revision": p.checkpoint_revision, "continuation": p.continuation, "end_reason": p.end_reason,
        "steps": p.steps, "counts": p.counts(), "percent": p.percent(),
        "percent_basis": "verified steps / defined steps; absent when no steps are defined",
        "current_step": p.current_step, "last_completed_step": p.last_completed_step, "next_action": p.next_action,
        "blockers": p.blockers, "decisions": p.decisions, "artifacts": p.artifacts, "repo": p.repo,
        "executions": p.executions, "last_execution_id": p.last_execution_id, "created_at": p.created_at, "updated_at": p.updated_at,
        "native_engine_checkpoint": false,
    }, "evidence": evidence})
}

async fn progress_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    // Opening a Task must not create state: a Task nobody has worked on has no progress row yet and reads as `null`.
    // An existing row is still brought in line with the Task's current requirements (a no-op when nothing changed).
    match TaskProgressRepository::get(pool, &id).await {
        Ok(None) => {
            let known: Option<i64> = sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE id=?")
                .bind(&id)
                .fetch_optional(pool)
                .await
                .ok()
                .flatten();
            return if known.is_some() {
                Json(json!({"progress": null, "evidence": null})).into_response()
            } else {
                problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0))
            };
        }
        Err(e) => return store_problem(&e, &rid.0, "task"),
        Ok(Some(_)) => {}
    }
    match TaskProgressRepository::ensure(pool, &id, now_ms()).await {
        Ok(p) => {
            let evidence = crate::continuity::inspect(pool, s.hub.data_dir(), &p).await;
            Json(progress_view(&p, &evidence)).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "task"),
    }
}

#[derive(Deserialize)]
struct RevQuery {
    before: Option<i64>,
    limit: Option<i64>,
    execution_id: Option<String>,
}
async fn progress_revisions(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<RevQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    match TaskProgressRepository::revisions(
        s.auth.pool(),
        &id,
        q.before,
        limit,
        q.execution_id.as_deref(),
    )
    .await
    {
        Ok(items) => {
            let next = (i64::try_from(items.len()).unwrap_or(0) >= limit)
                .then(|| items.last().and_then(|x| x["revision"].as_i64()))
                .flatten();
            Json(json!({"items": items, "next_before": next})).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "task"),
    }
}

async fn progress_revision(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, revision)): Path<(String, i64)>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match TaskProgressRepository::revision(s.auth.pool(), &id, revision).await {
        Ok(Some(v)) => Json(json!({"revision": v})).into_response(),
        Ok(None) => problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0)),
        Err(e) => store_problem(&e, &rid.0, "task"),
    }
}

async fn progress_checkpoint(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match TaskProgressRepository::checkpoint(s.auth.pool(), &id).await {
        Ok(Some(c)) => Json(json!({"checkpoint": c})).into_response(),
        Ok(None) => problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0)),
        Err(e) => store_problem(&e, &rid.0, "task"),
    }
}

async fn continuation_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    let now = now_ms();
    let (manual, auto) = match (
        TaskProgressRepository::eligibility(pool, &id, false, true, now).await,
        TaskProgressRepository::eligibility(pool, &id, true, false, now).await,
    ) {
        (Ok(m), Ok(a)) => (m, a),
        (Err(e), _) | (_, Err(e)) => return store_problem(&e, &rid.0, "task"),
    };
    let evidence = match TaskProgressRepository::get(pool, &id).await {
        Ok(Some(p)) => crate::continuity::inspect(pool, s.hub.data_dir(), &p).await,
        _ => Value::Null,
    };
    Json(json!({"manual": manual, "automatic": auto, "evidence": evidence,
        "note": "Continue Task starts a new Execution from the latest checkpoint. It is not Resume (native Engine sessions: RESUME_UNSUPPORTED) and not Retry (#205 Recovery)."}))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyBody {
    step_ids: Vec<String>,
    expected_revision: i64,
}
async fn progress_verify(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<VerifyBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    if b.step_ids.is_empty() || b.step_ids.len() > 40 {
        return field(
            ErrorCode::InvalidRequest,
            "step_ids",
            "STEP_UNKNOWN",
            &rid.0,
        );
    }
    let pool = s.auth.pool();
    match TaskProgressRepository::verify(
        pool,
        &id,
        &b.step_ids,
        &[],
        true,
        Some(b.expected_revision),
        "owner",
        None,
        now_ms(),
    )
    .await
    {
        Ok(p) => {
            super::crew_run::audit(
                &s,
                "crew.task.progress.verify",
                &id,
                &json!({"steps": b.step_ids, "revision": p.revision}),
            )
            .await;
            // an owner who verified the last open step completes the Task: it goes to review, never straight to done
            if p.continuation == "complete" {
                let _ = sqlx::query("UPDATE roadmap_tasks SET status='completed',lane='review',row_version=row_version+1,updated_at=?2 WHERE id=?1 AND claim_intent_id IS NULL AND status<>'completed'")
                    .bind(&id).bind(now_ms()).execute(pool).await;
                crate::crew_exec::notify_pool(
                    pool,
                    "crew.task_completed",
                    "info",
                    &format!("task:{id}:complete:{}", p.revision),
                    "A Task is complete: every step is verified.".to_owned(),
                )
                .await;
                // built here from the persisted verification: no Engine run and no scheduler is needed
                crate::crew_exec::reports::process(&s.hub).await;
            }
            Json(progress_view(&p, &Value::Null)).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "step_ids"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewBody {
    /// `continuable` (the owner reviewed it) or `blocked`.
    continuation: String,
    expected_revision: i64,
    /// Accept the repository as it is now as the new recorded baseline.
    accept_repository: Option<bool>,
}
async fn progress_review(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<ReviewBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    let now = now_ms();
    let mut rev = b.expected_revision;
    if b.accept_repository == Some(true) {
        let Ok(Some(p)) = TaskProgressRepository::get(pool, &id).await else {
            return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
        };
        let dir = match s.hub.data_dir() {
            Some(d) => crate::continuity::project_dir(pool, d, &p.project_id).await,
            None => None,
        };
        let Some(state) = dir.as_deref().and_then(crate::continuity::repo_state) else {
            return field(
                ErrorCode::Conflict,
                "accept_repository",
                "REPO_UNAVAILABLE",
                &rid.0,
            );
        };
        let mut repo = p.repo.clone();
        // the owner accepts the working tree as it is now: the recorded evidence is replaced by a fresh capture
        if let Ok(Some(w)) =
            crate::continuity::worktree(dir.as_deref().unwrap_or_else(|| std::path::Path::new(".")))
                .await
        {
            repo["worktree"] = w.to_json(now);
        }
        if let Some(br) = state.branch {
            repo["branch"] = json!(br);
        }
        if let Some(c) = state.commit {
            repo["last_commit"] = json!(c);
        }
        match TaskProgressRepository::set_repo(pool, &id, repo, rev, now).await {
            Ok(np) => rev = np.revision,
            Err(e) => return store_problem(&e, &rid.0, "expected_revision"),
        }
    }
    match TaskProgressRepository::owner_set(pool, &id, &b.continuation, rev, now).await {
        Ok(p) => {
            super::crew_run::audit(
                &s,
                "crew.task.progress.review",
                &id,
                &json!({"continuation": b.continuation, "revision": p.revision}),
            )
            .await;
            if let Some(c) = &p.crew_id {
                s.scheduler.request(Some(c), "task_reviewed");
            }
            Json(progress_view(&p, &Value::Null)).into_response()
        }
        Err(e) => store_problem(&e, &rid.0, "continuation"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContinueBody {
    crew_id: String,
    expected_revision: i64,
    /// The owner accepts that the previous failed execution may have had side effects (it was reviewed in Recovery).
    acknowledge_side_effects: Option<bool>,
    max_duration_s: Option<i64>,
    max_requests: Option<i64>,
    max_tokens: Option<i64>,
}
async fn continue_task(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<ContinueBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let req = crate::continuity::ContinueRequest {
        task_id: id.clone(),
        crew_id: b.crew_id.clone(),
        expected_revision: b.expected_revision,
        acknowledge_side_effects: b.acknowledge_side_effects == Some(true),
        max_duration_s: b.max_duration_s.unwrap_or(600),
        max_requests: b.max_requests.unwrap_or(30),
        max_tokens: b.max_tokens.unwrap_or(100_000),
    };
    match crate::continuity::continue_task(&s.hub, req, now_ms()).await {
        Ok(started) => {
            super::crew_run::audit(&s, "crew.task.continue", &id, &json!({"execution_id": started.execution_id, "crew_id": b.crew_id, "revision": started.revision})).await;
            s.scheduler.request(Some(&b.crew_id), "execution_started");
            (axum::http::StatusCode::ACCEPTED, Json(json!({"execution_id": started.execution_id, "task_id": id, "progress_revision": started.revision, "mode": "continue_task"}))).into_response()
        }
        Err("TASK_NOT_FOUND") => problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0)),
        Err("INTERNAL") => internal(&rid.0),
        Err(code) => field(ErrorCode::Conflict, "task", code, &rid.0),
    }
}

// ------------------------------------------------------------------------------- cumulative Task budget

async fn budget_view(pool: &sqlx::SqlitePool, id: &str) -> Option<Value> {
    use crewbit_store::repo::task_budget::TaskBudgetRepository as B;
    let ask = crate::continuity::ask_for(pool, id).await;
    let (b, u) = B::get(pool, id, &ask).await.ok()?;
    let mut c = pool.acquire().await.ok()?;
    let blocked = B::check_in(&mut c, id, &ask).await.ok()?;
    Some(json!({"budget": {
        "limits": b.limits, "explicit": b.explicit, "row_version": b.row_version, "set_by": b.set_by, "updated_at": b.updated_at,
        "default_rule": "Without an owner decision a Task may use 3 executions and 3x the per-execution limits in total; never unlimited.",
    }, "usage": u, "next_execution_would_exceed": blocked,
        "cost": {"tracked": false, "reason": "No reliable provider pricing exists; Crewbit never invents a cost."},
        "unknown_usage_rule": "Executions with unmeasured or partial usage are charged at their full limits."}))
}
async fn budget_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let known: Option<i64> = sqlx::query_scalar("SELECT 1 FROM roadmap_tasks WHERE id=?")
        .bind(&id)
        .fetch_optional(s.auth.pool())
        .await
        .ok()
        .flatten();
    match (known, budget_view(s.auth.pool(), &id).await) {
        (Some(_), Some(v)) => Json(v).into_response(),
        _ => problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetBody {
    max_executions: i64,
    max_requests: i64,
    max_tokens: i64,
    max_duration_s: i64,
    max_fallbacks: i64,
    row_version: i64,
}
async fn budget_put(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<BudgetBody>,
) -> Response {
    use crewbit_store::repo::task_budget::BudgetInput;
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let ok = (1..=1000).contains(&b.max_executions)
        && (1..=1_000_000).contains(&b.max_requests)
        && (1..=1_000_000_000).contains(&b.max_tokens)
        && (1..=8_640_000).contains(&b.max_duration_s)
        && (0..=1000).contains(&b.max_fallbacks)
        && b.row_version >= 0;
    if !ok {
        return field(
            ErrorCode::InvalidRequest,
            "budget",
            "TASK_BUDGET_INVALID",
            &rid.0,
        );
    }
    let pool = s.auth.pool();
    let now = now_ms();
    let input = BudgetInput {
        max_executions: b.max_executions,
        max_requests: b.max_requests,
        max_tokens: b.max_tokens,
        max_duration_s: b.max_duration_s,
        max_fallbacks: b.max_fallbacks,
    };
    let released =
        match crate::continuity::apply_budget(pool, &id, &input, b.row_version, now).await {
            Ok(r) => r,
            Err(e) => return store_problem(&e, &rid.0, "row_version"),
        };
    super::crew_run::audit(
        &s,
        "crew.task.budget.set",
        &id,
        &json!({"row_version": b.row_version + 1}),
    )
    .await;
    if released
        && let Ok(Some(p)) = TaskProgressRepository::get(pool, &id).await
        && let Some(c) = &p.crew_id
    {
        s.scheduler.request(Some(c), "task_budget_changed");
    }
    match budget_view(pool, &id).await {
        Some(v) => Json(v).into_response(),
        None => problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0)),
    }
}
