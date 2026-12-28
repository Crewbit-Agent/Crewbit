//! Crew working schedule API (#207, Slice 1): configuration, derived duty state and the owner's schedule history.
//!
//! * Owner-only (session + CSRF for writes). A Crew Member can never reach these routes: the execution tool surface does
//!   not expose them, so a Crew Member cannot change its own schedule, mode or limits.
//! * The body is `deny_unknown_fields`: the editor cannot carry an Engine, Brain, Model, grant or budget.
//! * **Nothing here dispatches work.** The derived `dispatch` object says so explicitly; the scheduler arrives in
//!   Slice 2 and until then every mode behaves exactly like Manual at runtime.
#![allow(clippy::too_many_lines)]
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::{AuthProblem, now_ms};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::repo::crew_schedule::{CrewScheduleRepository, ScheduleInput, ScheduleRow};
use crewbit_store::repo::crew_scheduler::{CrewSchedulerRepository, HeartbeatState, PolicyRow};
use crewbit_store::schedule::{HEARTBEAT_DEFAULT_S, HEARTBEAT_PRESETS, format_hhmm, parse_hhmm};
use crewbit_store::{CrewFilter, CrewRepository, StoreError};
use serde::Deserialize;
use serde_json::{Value, json};

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list))
        .route("/{id}", axum::routing::get(detail).put(save))
        .route("/{id}/pause", axum::routing::post(pause))
        .route("/{id}/resume", axum::routing::post(resume))
}

fn field(code: ErrorCode, f: &str, c: &str, rid: &str) -> Response {
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: f.into(),
            code: c.into(),
            message: "This schedule cannot be saved.".into(),
        }]),
    )
}

fn days_to_names(mask: u8) -> Vec<&'static str> {
    DAYS.iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, d)| *d)
        .collect()
}
fn names_to_mask(names: &[String]) -> Option<u8> {
    names.iter().try_fold(0_u8, |m, n| {
        DAYS.iter()
            .position(|d| d == &n.to_ascii_lowercase())
            .map(|i| m | (1 << i))
    })
}

/// Runtime facts the scheduler recorded about one Crew Member (all optional: a member never evaluated has none).
pub struct SchedExt<'a> {
    /// Workspace dispatch state from [`crate::scheduler::Scheduler::dispatch_state`].
    pub dispatch: &'a Value,
    pub hb: Option<&'a HeartbeatState>,
    pub policy: Option<&'a PolicyRow>,
}

/// First reason this member cannot be dispatched to right now, in the order an owner can act on them.
fn dispatch_reason(
    r: &ScheduleRow,
    crew_enabled: bool,
    state: &str,
    x: &SchedExt<'_>,
    now: i64,
) -> Option<String> {
    if !r.is_automatic() {
        return Some("MANUAL_MODE".into());
    }
    if x.dispatch["active"] != true {
        return x.dispatch["reason"].as_str().map(str::to_owned);
    }
    if !crew_enabled {
        return Some("CREW_DISABLED".into());
    }
    match state {
        "disabled" => return Some("SCHEDULE_DISABLED".into()),
        "paused" => return Some("SCHEDULE_PAUSED".into()),
        "off_duty" => return Some("OUTSIDE_WORKING_HOURS".into()),
        _ => {}
    }
    if !x.policy.is_some_and(|p| p.authorized) {
        return Some("AUTHORIZATION_REQUIRED".into());
    }
    if let Some(c) = x.hb.and_then(|h| h.blocked_code.as_deref()) {
        return Some(format!("BLOCKED:{c}"));
    }
    if x.hb.and_then(|h| h.backoff_until).is_some_and(|b| b > now) {
        return Some("BACKOFF_ACTIVE".into());
    }
    None
}

/// Scheduling availability (a dimension separate from configuration, availability and activity):
/// `on_duty` | `off_duty` | `paused` | `disabled` | `not_scheduled`. Off duty is a schedule fact, never a failure.
#[must_use]
pub fn scheduling(r: &ScheduleRow, crew_enabled: bool, now: i64, x: &SchedExt<'_>) -> Value {
    let base = json!({
        "mode": r.mode, "persisted": r.row_version > 0, "enabled": r.enabled, "paused": r.paused,
        "paused_at": r.paused_at, "time_zone": r.time_zone, "all_day": r.all_day,
        "days": days_to_names(r.days), "start": format_hhmm(r.start_minute), "end": format_hhmm(r.end_minute),
        "overnight": !r.all_day && r.end_minute <= r.start_minute, "outside_behavior": r.outside_behavior,
        "heartbeat": {
            "enabled": r.heartbeat_enabled, "interval_s": r.heartbeat_interval_s,
            // only what the scheduler really recorded: a member never evaluated shows nulls, never an invented countdown
            "last_at": x.hb.and_then(|h| h.last_at), "next_at": null, "last_outcome": x.hb.and_then(|h| h.last_outcome.clone()),
            "last_signal": x.hb.and_then(|h| h.last_signal.clone()), "evaluations": x.hb.map_or(0, |h| h.evaluations),
            "consecutive_failures": x.hb.map_or(0, |h| h.consecutive_failures),
            "backoff_until": x.hb.and_then(|h| h.backoff_until).filter(|b| *b > now),
            "blocked_code": x.hb.and_then(|h| h.blocked_code.clone()),
            "last_execution_id": x.hb.and_then(|h| h.last_execution_id.clone()),
        },
        "row_version": r.row_version, "updated_at": r.updated_at,
    });
    let (state, reason, duty) = if !r.is_automatic() {
        ("not_scheduled", None, None)
    } else if !r.enabled {
        ("disabled", Some("SCHEDULE_DISABLED"), None)
    } else if r.paused {
        ("paused", Some("SCHEDULE_PAUSED"), None)
    } else {
        match r.schedule().duty_at(now) {
            Ok(d) if d.on_duty => ("on_duty", None, Some(d)),
            Ok(d) => ("off_duty", Some("OUTSIDE_WORKING_HOURS"), Some(d)),
            // an unusable schedule is never treated as available
            Err(_) => ("off_duty", Some("SCHEDULE_INVALID"), None),
        }
    };
    let reason_code = dispatch_reason(r, crew_enabled, state, x, now);
    let mut base = base;
    // next Heartbeat: the recorded due time, never earlier than the next window opening or the end of a backoff
    if r.is_automatic()
        && r.enabled
        && !r.paused
        && r.heartbeat_enabled
        && x.dispatch["global_paused"] != true
    {
        let due = x.hb.and_then(|h| h.next_due_at);
        let floor = [
            duty.and_then(|d| {
                if state == "off_duty" {
                    d.next_change
                } else {
                    None
                }
            }),
            x.hb.and_then(|h| h.backoff_until),
        ]
        .into_iter()
        .flatten()
        .max();
        base["heartbeat"]["next_at"] = json!(due.map(|d| d.max(floor.unwrap_or(0))));
    }
    json!({
        "schedule": base,
        "authorization": {
            "authorized": x.policy.is_some_and(|p| p.authorized), "configured": x.policy.is_some(),
            "revision": x.policy.map(|p| p.revision), "revoked_at": x.policy.and_then(|p| p.revoked_at),
        },
        "availability": {
            "state": state, "reason": reason, "crew_disabled": !crew_enabled,
            "window_start": duty.and_then(|d| d.window_start), "window_end": duty.and_then(|d| d.window_end),
            "next_change": duty.and_then(|d| d.next_change),
        },
        // honest runtime status for THIS member: active only while the shared scheduler runs and nothing blocks it
        "dispatch": {"active": reason_code.is_none(), "reason": reason_code, "global_paused": x.dispatch["global_paused"]},
    })
}

/// One consistent snapshot of what the scheduler recorded, loaded once per request.
pub struct Runtime {
    pub dispatch: Value,
    pub hb: std::collections::HashMap<String, HeartbeatState>,
    pub policies: std::collections::HashMap<String, PolicyRow>,
}
impl Runtime {
    pub async fn load(s: &DocumentRouteState) -> Self {
        let pool = s.auth.pool();
        Self {
            dispatch: s.scheduler.dispatch_state().await,
            hb: CrewSchedulerRepository::heartbeats(pool)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|h| (h.crew_id.clone(), h))
                .collect(),
            policies: CrewSchedulerRepository::policies(pool)
                .await
                .unwrap_or_default(),
        }
    }
    #[must_use]
    pub fn ext(&self, id: &str) -> SchedExt<'_> {
        SchedExt {
            dispatch: &self.dispatch,
            hb: self.hb.get(id),
            policy: self.policies.get(id),
        }
    }
}

#[allow(clippy::many_single_char_names)]
fn item(c: &crewbit_store::CrewDetail, r: &ScheduleRow, now: i64, x: &SchedExt<'_>) -> Value {
    let m = &c.member;
    let mut v = scheduling(r, m.enabled, now, x);
    v["crew"] = json!({"id": m.id, "name": m.name, "role": m.role, "avatar": m.avatar, "enabled": m.enabled});
    v
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    mode: Option<String>,
    state: Option<String>,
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
    let pool = s.auth.pool();
    let (Ok(crew), Ok(rows)) = (
        CrewRepository::list(pool, &CrewFilter::default()).await,
        CrewScheduleRepository::all(pool).await,
    ) else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0));
    };
    let now = now_ms();
    let rt = Runtime::load(&s).await;
    let all: Vec<Value> = crew
        .iter()
        .map(|c| {
            let r = rows
                .get(&c.member.id)
                .cloned()
                .unwrap_or_else(|| ScheduleRow::manual_default(&c.member.id));
            item(c, &r, now, &rt.ext(&c.member.id))
        })
        .collect();
    let count = |f: &dyn Fn(&Value) -> bool| all.iter().filter(|v| f(v)).count();
    let state = |v: &Value| v["availability"]["state"].as_str().unwrap_or("").to_owned();
    // Aggregation rules (ARCHITECTURE.md): counters cover every Crew Member regardless of search and filters.
    let next = all
        .iter()
        .filter_map(|v| {
            v["availability"]["next_change"].as_i64().map(|t| {
                (
                    t,
                    v["crew"]["id"].clone(),
                    v["crew"]["name"].clone(),
                    state(v),
                )
            })
        })
        .min_by_key(|e| e.0);
    let overview = json!({
        "total": all.len(),
        "scheduled": count(&|v| v["schedule"]["mode"] != "manual"),
        "autonomous": count(&|v| v["schedule"]["mode"] == "autonomous"),
        "on_duty": count(&|v| state(v) == "on_duty"),
        "off_duty": count(&|v| state(v) == "off_duty"),
        "paused": count(&|v| state(v) == "paused"),
        "next_event": next.map(|(t, id, name, st)| json!({"at": t, "crew_id": id, "crew_name": name,
            "kind": if st == "on_duty" { "shift_end" } else { "shift_start" }})),
        "dispatch": rt.dispatch,
    });
    let needle =
        q.q.as_deref()
            .map(str::to_lowercase)
            .filter(|v| !v.is_empty());
    let want =
        |f: &Option<String>, got: &str| f.as_deref().is_none_or(|w| w.is_empty() || w == got);
    let filtered: Vec<&Value> = all
        .iter()
        .filter(|v| {
            want(&q.mode, v["schedule"]["mode"].as_str().unwrap_or(""))
                && want(&q.state, &state(v))
                && needle.as_deref().is_none_or(|n| {
                    ["name", "role"].iter().any(|k| {
                        v["crew"][*k]
                            .as_str()
                            .is_some_and(|t| t.to_lowercase().contains(n))
                    })
                })
        })
        .collect();
    let total = filtered.len();
    let items: Vec<&Value> = filtered
        .into_iter()
        .skip(q.offset.unwrap_or(0).min(10_000))
        .take(q.limit.unwrap_or(50).clamp(1, 100))
        .collect();
    Json(
        json!({"overview": overview, "items": items, "total": total, "observed_at": now,
        "heartbeat_presets": HEARTBEAT_PRESETS, "heartbeat_default_s": HEARTBEAT_DEFAULT_S}),
    )
    .into_response()
}

#[derive(Deserialize)]
struct HistoryQuery {
    offset: Option<i64>,
    limit: Option<i64>,
}

async fn detail(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(h): Query<HistoryQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let pool = s.auth.pool();
    let (Ok(c), Ok(r)) = (
        CrewRepository::get(pool, &id).await,
        CrewScheduleRepository::get(pool, &id).await,
    ) else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    let Ok((events, total)) =
        CrewScheduleRepository::events(pool, &id, h.offset.unwrap_or(0), h.limit.unwrap_or(25))
            .await
    else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0));
    };
    let rt = Runtime::load(&s).await;
    Json(json!({
        "item": item(&c, &r, now_ms(), &rt.ext(&id)), "history": {"items": events, "total": total},
        "heartbeat_presets": HEARTBEAT_PRESETS, "heartbeat_default_s": HEARTBEAT_DEFAULT_S,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeartbeatBody {
    enabled: bool,
    interval_s: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveBody {
    mode: String,
    enabled: Option<bool>,
    time_zone: Option<String>,
    all_day: Option<bool>,
    days: Option<Vec<String>>,
    start: Option<String>,
    end: Option<String>,
    heartbeat: Option<HeartbeatBody>,
    /// `0` creates the schedule; otherwise the `row_version` the editor loaded.
    row_version: i64,
    /// Explicit owner confirmation required to enter Autonomous mode.
    confirm_autonomous: Option<bool>,
}

fn store_problem(e: &StoreError, rid: &str) -> Response {
    match e {
        StoreError::Invalid(code) => field(ErrorCode::InvalidRequest, "schedule", code, rid),
        StoreError::Conflict(_) => field(ErrorCode::Conflict, "row_version", "SCHEDULE_STALE", rid),
        StoreError::NotFound(_) => problem_response(AuthProblem::new(ErrorCode::NotFound, rid)),
        _ => problem_response(AuthProblem::new(ErrorCode::InternalError, rid)),
    }
}

async fn save(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SaveBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    let Ok(current) = CrewScheduleRepository::get(pool, &id).await else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    let bad = |f: &str, c: &str| field(ErrorCode::InvalidRequest, f, c, &rid.0);
    // omitted fields keep the stored value (or the Manual default), so the Manual editor never has to send a schedule
    let days = match &b.days {
        Some(d) => match names_to_mask(d) {
            Some(m) => m,
            None => return bad("days", "SCHEDULE_DAYS_INVALID"),
        },
        None => current.days,
    };
    let parse = |v: &Option<String>, keep: u16, f: &str| -> Result<u16, Response> {
        v.as_deref().map_or(Ok(keep), |t| {
            parse_hhmm(t).ok_or_else(|| bad(f, "SCHEDULE_TIME_INVALID"))
        })
    };
    let (start, end) = match (
        parse(&b.start, current.start_minute, "start"),
        parse(&b.end, current.end_minute, "end"),
    ) {
        (Ok(a), Ok(z)) => (a, z),
        (Err(r), _) | (_, Err(r)) => return r,
    };
    if b.mode == "autonomous" && current.mode != "autonomous" && b.confirm_autonomous != Some(true)
    {
        return bad("mode", "AUTONOMOUS_CONFIRMATION_REQUIRED");
    }
    let hb = b.heartbeat.as_ref();
    let input = ScheduleInput {
        mode: b.mode.clone(),
        enabled: b.enabled.unwrap_or(current.enabled),
        time_zone: b
            .time_zone
            .clone()
            .unwrap_or_else(|| current.time_zone.clone()),
        all_day: b.all_day.unwrap_or(current.all_day),
        days,
        start_minute: start,
        end_minute: end,
        heartbeat_enabled: hb.is_some_and(|h| h.enabled),
        heartbeat_interval_s: hb
            .and_then(|h| h.interval_s)
            .unwrap_or(if current.row_version > 0 {
                current.heartbeat_interval_s
            } else {
                HEARTBEAT_DEFAULT_S
            }),
    };
    match CrewScheduleRepository::save(pool, &id, &input, b.row_version, now_ms()).await {
        Ok(r) => {
            super::crew_run::audit(
                &s,
                "crew.schedule.configure",
                &id,
                &json!({"from_mode": current.mode, "mode": r.mode, "enabled": r.enabled, "heartbeat": r.heartbeat_enabled}),
            )
            .await;
            // an owner configuration change lifts a block/backoff and asks for one coalesced re-evaluation
            let _ = CrewSchedulerRepository::clear_block(pool, &id, now_ms()).await;
            s.scheduler.request(Some(&id), "schedule_changed");
            let rt = Runtime::load(&s).await;
            let c = CrewRepository::get(pool, &id).await;
            c.map_or_else(
                |_| problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
                |c| Json(json!({"item": item(&c, &r, now_ms(), &rt.ext(&id))})).into_response(),
            )
        }
        Err(e) => store_problem(&e, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionBody {
    row_version: i64,
}

async fn toggle(
    s: DocumentRouteState,
    rid: RequestId,
    headers: HeaderMap,
    id: String,
    body: VersionBody,
    paused: bool,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    let Ok(c) = CrewRepository::get(pool, &id).await else {
        return problem_response(AuthProblem::new(ErrorCode::NotFound, &rid.0));
    };
    match CrewScheduleRepository::set_paused(pool, &id, paused, body.row_version, now_ms()).await {
        Ok(r) => {
            super::crew_run::audit(
                &s,
                if paused {
                    "crew.schedule.pause"
                } else {
                    "crew.schedule.resume"
                },
                &id,
                &json!({"mode": r.mode}),
            )
            .await;
            if !paused {
                // revalidate on resume: nothing is assumed from before the pause
                let _ = CrewSchedulerRepository::clear_block(pool, &id, now_ms()).await;
                s.scheduler.request(Some(&id), "schedule_resumed");
            }
            let rt = Runtime::load(&s).await;
            Json(json!({"item": item(&c, &r, now_ms(), &rt.ext(&id))})).into_response()
        }
        Err(e) => store_problem(&e, &rid.0),
    }
}
async fn pause(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<VersionBody>,
) -> Response {
    toggle(s, rid, headers, id, b, true).await
}
async fn resume(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<VersionBody>,
) -> Response {
    toggle(s, rid, headers, id, b, false).await
}
