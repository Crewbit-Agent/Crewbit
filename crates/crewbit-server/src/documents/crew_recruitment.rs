//! Crew recruitment approval API (#216, Slice A).
//!
//! * Owner-only: a valid session, and CSRF for every write. No execution token reaches these routes and the Crew tool
//!   surface exposes none of them, so a Crew Member can never approve, edit, reject or cancel any request, its own
//!   or another's.
//! * Bodies are `deny_unknown_fields`: nothing here can carry a credential or an undeclared setting.
//! * Approval needs `confirm: true` and the request revision the owner reviewed; it creates the Crew Member in the
//!   same transaction that records the decision, and repeating it creates nothing more. Approving is not starting:
//!   the new member is Manual, holds only the grants the owner set, and nothing is executed.
#![allow(clippy::too_many_lines)]
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::{AuthProblem, now_ms};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::CrewError;
use crewbit_store::repo::recruitment::{Filter, RecError, RecruitmentRepository as Repo, UpdateIn};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list))
        .route("/{id}", axum::routing::get(detail).patch(update))
        .route("/{id}/history", axum::routing::get(history))
        .route("/{id}/approve", axum::routing::post(approve))
        .route("/{id}/reject", axum::routing::post(reject))
        .route("/{id}/cancel", axum::routing::post(cancel))
}

fn rec_err(e: &RecError, rid: &str) -> Response {
    let code = match e {
        RecError::NotFound(_) | RecError::Crew(CrewError::NotFound) => ErrorCode::NotFound,
        RecError::Conflict(_) | RecError::Crew(CrewError::Conflict | CrewError::InUse) => {
            ErrorCode::Conflict
        }
        RecError::Invalid { .. } | RecError::Crew(_) => ErrorCode::InvalidRequest,
        RecError::Db(_) => {
            tracing::error!("recruitment database error");
            return problem_response(AuthProblem::new(ErrorCode::InternalError, rid));
        }
    };
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: e.field().into(),
            code: e.code().into(),
            message: "This recruitment request cannot be completed.".into(),
        }]),
    )
}
fn bad(rid: &str, field: &str, code: &str) -> Response {
    problem_response(
        AuthProblem::new(ErrorCode::InvalidRequest, rid).with_field_errors(vec![FieldError {
            field: field.into(),
            code: code.into(),
            message: "This recruitment request cannot be completed.".into(),
        }]),
    )
}

#[derive(Deserialize)]
struct ListQuery {
    status: Option<String>,
    crew_id: Option<String>,
    task_id: Option<String>,
    limit: Option<i64>,
    /// `<created_at>:<id>` of the last item of the previous page.
    before: Option<String>,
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
    if let Some(st) = &q.status
        && !matches!(
            st.as_str(),
            "pending" | "approved" | "rejected" | "cancelled"
        )
    {
        return bad(&rid.0, "status", "STATUS_INVALID");
    }
    let before = match q.before.as_deref() {
        None | Some("") => None,
        Some(b) => match b.split_once(':') {
            Some((c, id)) if c.parse::<i64>().is_ok() && !id.is_empty() => {
                Some((c.parse().unwrap_or(0), id.to_owned()))
            }
            _ => return bad(&rid.0, "before", "CURSOR_INVALID"),
        },
    };
    let f = Filter {
        status: q.status,
        recruiter_crew_id: q.crew_id.filter(|v| !v.is_empty()),
        task_id: q.task_id.filter(|v| !v.is_empty()),
        before,
        limit: q.limit,
    };
    match Repo::list(s.auth.pool(), &f).await {
        Ok(items) => {
            let limit = f.limit.unwrap_or(25).clamp(1, 100);
            let next = if i64::try_from(items.len()).unwrap_or(0) == limit {
                items.last().map(|i| format!("{}:{}", i.created_at, i.id))
            } else {
                None
            };
            Json(json!({"items": items, "next_before": next})).into_response()
        }
        Err(e) => rec_err(&e, &rid.0),
    }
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
    let pool = s.auth.pool();
    let d = match Repo::get(pool, &id).await {
        Ok(d) => d,
        Err(e) => return rec_err(&e, &rid.0),
    };
    // What approval would do *right now* (a rolled-back dry run through the same code): the owner sees the actual
    // reason a request cannot be approved yet, never a guess.
    let readiness = if d.summary.status == "pending" {
        match Repo::check(pool, &id).await {
            Ok(()) => json!({"ready": true, "code": Value::Null, "field": Value::Null}),
            Err(e) => json!({"ready": false, "code": e.code(), "field": e.field()}),
        }
    } else {
        Value::Null
    };
    let events = Repo::events(pool, &id, 50).await.unwrap_or_default();
    Json(json!({"request": d, "readiness": readiness, "history": events})).into_response()
}

async fn history(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match Repo::events(s.auth.pool(), &id, 200).await {
        Ok(items) => Json(json!({"items": items})).into_response(),
        Err(e) => rec_err(&e, &rid.0),
    }
}

async fn update(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<UpdateIn>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    match Repo::update(s.auth.pool(), &id, &b).await {
        Ok(d) => Json(d).into_response(),
        Err(e) => rec_err(&e, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveBody {
    expected_revision: i64,
    /// Must be literally `true`: approval is an explicit act, never a default.
    confirm: bool,
    #[serde(default)]
    reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionBody {
    expected_revision: i64,
    #[serde(default)]
    reason: Option<String>,
}

/// After a decision: tell the recruiter's scheduler to look again (one coalesced evaluation, no inference) and
/// resolve the owner's pending notification. Reading or dismissing a notification never decides anything.
async fn after_decision(s: &DocumentRouteState, request_id: &str, recruiter: &str) {
    if let Ok(mut c) = s.auth.pool().acquire().await {
        let _ = sqlx::query(
            "UPDATE notifications SET resolved_at=?1 WHERE kind='crew.recruitment_requested' AND entity_id=?2 AND resolved_at IS NULL",
        )
        .bind(now_ms())
        .bind(format!("recruitment:{request_id}"))
        .execute(&mut *c)
        .await;
    }
    s.scheduler.request(Some(recruiter), "recruitment_decision");
}

async fn approve(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<ApproveBody>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    if !b.confirm {
        return bad(&rid.0, "confirm", "CONFIRMATION_REQUIRED");
    }
    match Repo::approve(
        s.auth.pool(),
        &id,
        b.expected_revision,
        "owner",
        b.reason.as_deref(),
    )
    .await
    {
        Ok(a) => {
            if !a.replayed {
                after_decision(&s, &id, &a.request.summary.recruiter_crew_id).await;
            }
            Json(a).into_response()
        }
        Err(e) => rec_err(&e, &rid.0),
    }
}

async fn reject(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<DecisionBody>,
) -> Response {
    decide(s, rid, headers, id, b, true).await
}
async fn cancel(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<DecisionBody>,
) -> Response {
    decide(s, rid, headers, id, b, false).await
}
async fn decide(
    s: DocumentRouteState,
    rid: RequestId,
    headers: HeaderMap,
    id: String,
    b: DecisionBody,
    reject: bool,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    let pool = s.auth.pool();
    let r = if reject {
        Repo::reject(pool, &id, b.expected_revision, "owner", b.reason.as_deref()).await
    } else {
        Repo::cancel(pool, &id, b.expected_revision, "owner", b.reason.as_deref()).await
    };
    match r {
        Ok(d) => {
            after_decision(&s, &id, &d.summary.recruiter_crew_id).await;
            Json(d).into_response()
        }
        Err(e) => rec_err(&e, &rid.0),
    }
}
