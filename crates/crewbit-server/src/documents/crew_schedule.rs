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

/// Scheduling availability (a dimension separate from configuration, availability and activity):
/// `on_duty` | `off_duty` | `paused` | `disabled` | `not_scheduled`. Off duty is a schedule fact, never a failure.
#[must_use]
pub fn scheduling(r: &ScheduleRow, crew_enabled: bool, now: i64) -> Value {
    let base = json!({
        "mode": r.mode, "persisted": r.row_version > 0, "enabled": r.enabled, "paused": r.paused,
        "paused_at": r.paused_at, "time_zone": r.time_zone, "all_day": r.all_day,
        "days": days_to_names(r.days), "start": format_hhmm(r.start_minute), "end": format_hhmm(r.end_minute),
        "overnight": !r.all_day && r.end_minute <= r.start_minute, "outside_behavior": r.outside_behavior,
        "heartbeat": {
            "enabled": r.heartbeat_enabled, "interval_s": r.heartbeat_interval_s,
            // recorded by the scheduler (Slice 2); until it exists nothing was evaluated, so nothing is claimed
            "last_at": null, "next_at": null, "last_outcome": null,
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
    json!({
        "schedule": base,
        "availability": {
            "state": state, "reason": reason, "crew_disabled": !crew_enabled,
            "window_start": duty.and_then(|d| d.window_start), "window_end": duty.and_then(|d| d.window_end),
            "next_change": duty.and_then(|d| d.next_change),
        },
        // honest runtime status: configuration is stored, no scheduler dispatches work yet
        "dispatch": {"active": false, "reason": "SCHEDULER_NOT_AVAILABLE"},
    })
}

fn item(c: &crewbit_store::CrewDetail, r: &ScheduleRow, now: i64) -> Value {
    let m = &c.member;
    let mut v = scheduling(r, m.enabled, now);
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
    let all: Vec<Value> = crew
        .iter()
        .map(|c| {
            let r = rows
                .get(&c.member.id)
                .cloned()
                .unwrap_or_else(|| ScheduleRow::manual_default(&c.member.id));
            item(c, &r, now)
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
        "dispatch": {"active": false, "reason": "SCHEDULER_NOT_AVAILABLE"},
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
    Json(json!({
        "item": item(&c, &r, now_ms()), "history": {"items": events, "total": total},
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
            let c = CrewRepository::get(pool, &id).await;
            c.map_or_else(
                |_| problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
                |c| Json(json!({"item": item(&c, &r, now_ms())})).into_response(),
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
            Json(json!({"item": item(&c, &r, now_ms())})).into_response()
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
