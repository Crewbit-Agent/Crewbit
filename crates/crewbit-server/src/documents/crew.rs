//! Crew Management API (#186, slice 1): Crew Members, organisation, Skill assignments and recorded activity.
//! Every write is an authenticated owner action with CSRF; Crew identities never reach these handlers.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, StatusCode, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::AuthProblem;
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::{CrewActor, CrewError, CrewFields, CrewFilter, CrewRepository};
use serde::Deserialize;

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list).post(create))
        .route("/compatibility", axum::routing::get(compatibility))
        .route(
            "/{id}",
            axum::routing::get(detail).patch(edit).delete(remove),
        )
        .route("/{id}/enabled", axum::routing::post(enabled))
        .route("/{id}/archived", axum::routing::post(archived))
        .route("/{id}/duplicate", axum::routing::post(duplicate))
        .route("/{id}/activity", axum::routing::get(activity))
        .route(
            "/{id}/skills/{skill_id}",
            axum::routing::put(assign).delete(unassign),
        )
}

fn crew_err(e: &CrewError, rid: &str) -> Response {
    let code = match e {
        CrewError::NotFound => ErrorCode::NotFound,
        CrewError::Conflict | CrewError::InUse => ErrorCode::Conflict,
        CrewError::Invalid { code, .. } if *code == "CREW_ACTOR_NOT_AUTHORISED" => {
            ErrorCode::Forbidden
        }
        CrewError::Invalid { .. } => ErrorCode::InvalidRequest,
        CrewError::Db(_) => {
            tracing::error!("crew database error");
            return problem_response(AuthProblem::new(ErrorCode::InternalError, rid));
        }
    };
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: e.field().into(),
            code: e.code().into(),
            message: "This Crew request cannot be completed.".into(),
        }]),
    )
}
async fn guard(
    s: &DocumentRouteState,
    h: &HeaderMap,
    rid: &RequestId,
    write: bool,
) -> Result<(), Response> {
    owner(s, h, &rid.0, write).await
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    role: Option<String>,
    engine_kind: Option<String>,
    enabled: Option<bool>,
    archived: Option<bool>,
}
async fn list(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    let f = CrewFilter {
        q: q.q.filter(|v| !v.trim().is_empty()),
        role: q.role.filter(|v| !v.trim().is_empty()),
        engine_kind: q.engine_kind.filter(|v| !v.trim().is_empty()),
        enabled: q.enabled,
        archived: q.archived.unwrap_or(false),
    };
    match CrewRepository::list(s.auth.pool(), &f).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn detail(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    match CrewRepository::get(s.auth.pool(), &id).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn create(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(f): Json<CrewFields>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::create(s.auth.pool(), CrewActor::OWNER, &f, "human", None).await {
        Ok(m) => (StatusCode::CREATED, Json(m)).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn edit(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(mut body): Json<serde_json::Value>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    // `row_version` is split off so the remaining object is parsed strictly: unknown fields are rejected, not ignored.
    let Some(row_version) = body
        .as_object_mut()
        .and_then(|o| o.remove("row_version"))
        .and_then(|v| v.as_i64())
    else {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &rid.0));
    };
    let Ok(fields) = serde_json::from_value::<CrewFields>(body) else {
        return problem_response(AuthProblem::new(ErrorCode::InvalidRequest, &rid.0));
    };
    match CrewRepository::update(s.auth.pool(), CrewActor::OWNER, &id, &fields, row_version).await {
        Ok(m) => Json(m).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn remove(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::remove(s.auth.pool(), CrewActor::OWNER, &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enabled {
    enabled: bool,
}
async fn enabled(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Enabled>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::set_enabled(s.auth.pool(), CrewActor::OWNER, &id, b.enabled).await {
        Ok(m) => Json(m).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archived {
    archived: bool,
}
async fn archived(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Archived>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::set_archived(s.auth.pool(), CrewActor::OWNER, &id, b.archived).await {
        Ok(m) => Json(m).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn duplicate(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::duplicate(s.auth.pool(), CrewActor::OWNER, &id).await {
        Ok(m) => (StatusCode::CREATED, Json(m)).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn activity(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    if let Err(e) = CrewRepository::get(s.auth.pool(), &id).await {
        return crew_err(&e, &rid.0);
    }
    match CrewRepository::activity(s.auth.pool(), &id, 100).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn assign(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, skill_id)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::assign_skill(s.auth.pool(), CrewActor::OWNER, &id, &skill_id).await {
        Ok(()) => match CrewRepository::get(s.auth.pool(), &id).await {
            Ok(v) => Json(v).into_response(),
            Err(e) => crew_err(&e, &rid.0),
        },
        Err(e) => crew_err(&e, &rid.0),
    }
}
async fn unassign(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, skill_id)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match CrewRepository::unassign_skill(s.auth.pool(), CrewActor::OWNER, &id, &skill_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}

async fn compatibility(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    match CrewRepository::compatibility_matrix(s.auth.pool()).await {
        Ok(items) => (StatusCode::OK, Json(serde_json::json!({ "items": items }))).into_response(),
        Err(e) => crew_err(&e, &rid.0),
    }
}
