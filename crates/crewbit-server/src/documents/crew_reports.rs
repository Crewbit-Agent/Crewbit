//! Crew report API (#216, Slice C). Owner-only: a valid session, and CSRF for the two writes. Reports are created by
//! the backend (and, as claims, by a running Crew Member through its tool); nothing here creates or edits one.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, now_ms, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::AuthProblem;
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::StoreError;
use crewbit_store::repo::crew_reports::{CrewReportRepository as Repo, ReportFilter, ReportPolicy};
use serde::Deserialize;
use serde_json::json;

const TYPES: [&str; 5] = [
    "progress",
    "completion",
    "shift_end",
    "blocker",
    "approval_request",
];
const DAY_MS: i64 = 86_400_000;

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list))
        .route("/consolidated", axum::routing::get(consolidated))
        .route("/{id}", axum::routing::get(detail))
        .route("/{id}/acknowledge", axum::routing::post(acknowledge))
}
pub(super) fn policy_route() -> axum::routing::MethodRouter<DocumentRouteState> {
    axum::routing::get(policy_get).put(policy_put)
}

fn refuse(code: ErrorCode, field: &str, detail: &str, rid: &str) -> Response {
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: field.into(),
            code: detail.into(),
            message: "This report request cannot be completed.".into(),
        }]),
    )
}
fn store_err(e: &StoreError, rid: &str) -> Response {
    match e {
        StoreError::NotFound(_) => refuse(ErrorCode::NotFound, "report", "NOT_FOUND", rid),
        StoreError::Conflict(_) => {
            refuse(ErrorCode::Conflict, "row_version", "STALE_REVISION", rid)
        }
        StoreError::Invalid(_) => refuse(ErrorCode::InvalidRequest, "report", "INVALID", rid),
        _ => {
            tracing::error!("crew report database error");
            problem_response(AuthProblem::new(ErrorCode::InternalError, rid))
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    author: Option<String>,
    recipient: Option<String>,
    project_id: Option<String>,
    task_id: Option<String>,
    execution_id: Option<String>,
    #[serde(rename = "type")]
    report_type: Option<String>,
    escalated: Option<bool>,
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
    let report_type = q.report_type.filter(|t| !t.is_empty());
    if report_type.as_deref().is_some_and(|t| !TYPES.contains(&t)) {
        return refuse(ErrorCode::InvalidRequest, "type", "TYPE_INVALID", &rid.0);
    }
    let before = match q.before.as_deref() {
        None | Some("") => None,
        Some(b) => match b.split_once(':') {
            Some((c, id)) if c.parse::<i64>().is_ok() && !id.is_empty() => {
                Some((c.parse().unwrap_or(0), id.to_owned()))
            }
            _ => {
                return refuse(
                    ErrorCode::InvalidRequest,
                    "before",
                    "CURSOR_INVALID",
                    &rid.0,
                );
            }
        },
    };
    let some = |v: Option<String>| v.filter(|v| !v.is_empty());
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    let f = ReportFilter {
        author: some(q.author),
        recipient: some(q.recipient),
        project: some(q.project_id),
        task: some(q.task_id),
        execution: some(q.execution_id),
        report_type,
        escalated: q.escalated.unwrap_or(false),
        before,
        limit,
    };
    match Repo::list(s.auth.pool(), &f).await {
        Ok(rows) => {
            let next = if i64::try_from(rows.len()).unwrap_or(0) == limit {
                rows.last().map(|r| format!("{}:{}", r.created_at, r.id))
            } else {
                None
            };
            // lists stay small: the body is read per report
            Json(json!({"items": rows, "next_before": next})).into_response()
        }
        Err(e) => store_err(&e, &rid.0),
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
    match (
        Repo::get(pool, &id).await,
        Repo::deliveries(pool, &id).await,
    ) {
        (Ok(r), Ok(d)) => {
            let mut v = r.to_json();
            v["deliveries"] = json!(d);
            Json(v).into_response()
        }
        (Err(e), _) | (_, Err(e)) => store_err(&e, &rid.0),
    }
}

async fn acknowledge(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    match Repo::acknowledge(s.auth.pool(), &id, "owner", now_ms()).await {
        Ok(r) => Json(r.to_json()).into_response(),
        Err(e) => store_err(&e, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsolidatedQuery {
    /// A manager's view; absent = the executive report.
    manager: Option<String>,
    project_id: Option<String>,
    days: Option<i64>,
}

async fn consolidated(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<ConsolidatedQuery>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    let days = q.days.unwrap_or(7);
    if !(1..=90).contains(&days) {
        return refuse(ErrorCode::InvalidRequest, "days", "DAYS_INVALID", &rid.0);
    }
    let manager = q.manager.filter(|v| !v.is_empty());
    let project = q.project_id.filter(|v| !v.is_empty());
    match Repo::consolidated(
        s.auth.pool(),
        manager.as_deref(),
        project.as_deref(),
        now_ms() - days * DAY_MS,
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => store_err(&e, &rid.0),
    }
}

async fn policy_get(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, false).await {
        return r;
    }
    match Repo::policy(s.auth.pool(), &id).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => store_err(&e, &rid.0),
    }
}

async fn policy_put(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<ReportPolicy>,
) -> Response {
    if let Err(r) = owner(&s, &headers, &rid.0, true).await {
        return r;
    }
    match Repo::set_policy(s.auth.pool(), &id, &b, "owner", now_ms()).await {
        Ok(p) => {
            super::crew_run::audit(&s, "crew_report_policy.updated", &id, &json!(p)).await;
            Json(p).into_response()
        }
        Err(e) => store_err(&e, &rid.0),
    }
}
