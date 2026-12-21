//! Authenticated visual prototype page and draft APIs.
#![allow(clippy::many_single_char_names)]
use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_store::{PrototypeRepository, StoreError};
use serde::Deserialize;
use std::sync::Arc;
#[derive(Clone)]
pub struct PrototypeRouteState {
    pub auth: Arc<AuthState>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageInput {
    pub title: String,
    pub slug: String,
    #[serde(default)]
    pub tree: serde_json::Value,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftInput {
    pub base_revision: i64,
    pub tree: serde_json::Value,
}
fn map_error(e: &StoreError, id: &str) -> Response {
    let c = match e {
        StoreError::NotFound(_) => ErrorCode::NotFound,
        StoreError::Conflict(_) => ErrorCode::Conflict,
        StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        _ => ErrorCode::InternalError,
    };
    problem_response(AuthProblem::new(c, id))
}
async fn guard(
    s: &PrototypeRouteState,
    h: &HeaderMap,
    id: &str,
    mutate: bool,
) -> Result<(), Response> {
    let Some(t) = session_cookie(h) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    let Ok(sess) = s.auth.authenticate(&t, id).await else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            id,
        )));
    };
    if mutate {
        let Some(csrf) = csrf_header(h) else {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        };
        if !AuthState::validate_csrf(&sess, &csrf) {
            return Err(problem_response(AuthProblem::new(
                ErrorCode::CsrfFailure,
                id,
            )));
        }
    }
    Ok(())
}
pub fn routes(state: PrototypeRouteState) -> Router {
    Router::new()
        .route(
            "/api/v1/projects/{project_id}/prototypes",
            axum::routing::get(list).post(create),
        )
        .route(
            "/api/v1/projects/{project_id}/prototypes/{page_id}/draft",
            axum::routing::get(draft).patch(update),
        )
        .route(
            "/api/v1/projects/{project_id}/prototypes/{page_id}/versions",
            axum::routing::get(versions).post(snapshot),
        )
        .route(
            "/api/v1/projects/{project_id}/prototypes/{page_id}/export",
            axum::routing::get(export),
        )
        .with_state(state)
}
async fn list(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository.list_pages(&mut c, &p).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
async fn create(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path(p): Path<String>,
    Json(b): Json<PageInput>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    let id = format!("page_{}", uuid::Uuid::new_v4().simple());
    match PrototypeRepository
        .create_page(&mut c, &id, &p, &b.title, &b.slug, &b.tree, now_ms())
        .await
    {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
async fn draft(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, page)): Path<(String, String)>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository.get_draft(&mut c, &p, &page).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
async fn update(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, page)): Path<(String, String)>,
    Json(b): Json<DraftInput>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository
        .update_draft(&mut c, &p, &page, b.base_revision, &b.tree, now_ms())
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
async fn versions(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, page)): Path<(String, String)>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository.versions(&mut c, &p, &page).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
async fn export(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, page)): Path<(String, String)>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, false).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository.get_draft(&mut c, &p, &page).await {
        Ok(v) => Json(serde_json::json!({"page":v.page,"revision":v.revision,"tree":v.tree}))
            .into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    base_revision: i64,
}
async fn snapshot(
    State(s): State<PrototypeRouteState>,
    Extension(r): Extension<RequestId>,
    h: HeaderMap,
    Path((p, page)): Path<(String, String)>,
    Json(input): Json<Revision>,
) -> Response {
    if let Err(x) = guard(&s, &h, &r.0, true).await {
        return x;
    }
    let Ok(mut c) = s.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &r.0));
    };
    match PrototypeRepository
        .save_revision(&mut c, &p, &page, Some(input.base_revision), now_ms())
        .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => map_error(&e, &r.0),
    }
}
