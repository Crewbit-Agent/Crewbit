//! Owner-authenticated local project CRUD. External SCM is deliberately absent
//! here: local project creation is durable and usable before any integration.

use axum::extract::{Extension, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::ErrorCode;
use crewbit_store::repo::ProjectStatus;
use crewbit_store::{LocalStorageState, Project, ProjectRepository};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};

#[derive(Clone)]
pub struct ProjectRouteState {
    pub auth: Arc<AuthState>,
    pub data_dir: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProjectRequest {
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub output_locale: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveRequest {
    pub row_version: i64,
}

#[derive(Debug, Serialize)]
pub struct ProjectListResponse {
    pub items: Vec<Project>,
}

fn store_problem(error: &crewbit_store::StoreError, request_id: &str) -> AuthProblem {
    let code = match error {
        crewbit_store::StoreError::NotFound(_) => ErrorCode::NotFound,
        crewbit_store::StoreError::Conflict(_) => ErrorCode::Conflict,
        crewbit_store::StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        _ => ErrorCode::InternalError,
    };
    AuthProblem::new(code, request_id)
}

async fn require_owner(
    state: &ProjectRouteState,
    headers: &HeaderMap,
    request_id: &str,
) -> Result<(), Response> {
    let Some(token) = session_cookie(headers) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    };
    if state.auth.authenticate(&token, request_id).await.is_err() {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    }
    Ok(())
}

async fn require_mutation(
    state: &ProjectRouteState,
    headers: &HeaderMap,
    request_id: &str,
) -> Result<(), Response> {
    require_owner(state, headers, request_id).await?;
    let Some(token) = session_cookie(headers) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    };
    let Some(csrf) = csrf_header(headers) else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::CsrfFailure,
            request_id,
        )));
    };
    let Ok(session) = state.auth.authenticate(&token, request_id).await else {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::Unauthenticated,
            request_id,
        )));
    };
    if !AuthState::validate_csrf(&session, &csrf) {
        return Err(problem_response(AuthProblem::new(
            ErrorCode::CsrfFailure,
            request_id,
        )));
    }
    Ok(())
}

fn valid_slug(slug: &str) -> bool {
    (3..=64).contains(&slug.len())
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !slug.starts_with('-')
        && !slug.ends_with('-')
}

fn manifest_digest(id: &str, slug: &str, name: &str) -> (String, String) {
    let manifest = format!(
        "{}\n",
        serde_json::json!({"project_id": id, "slug": slug, "name": name, "schema": 1})
    );
    let mut hash = Sha256::new();
    hash.update(manifest.as_bytes());
    (manifest, format!("{:x}", hash.finalize()))
}

pub fn routes(state: ProjectRouteState) -> Router {
    Router::new()
        .route("/api/v1/projects", axum::routing::get(list).post(create))
        .route("/api/v1/projects/{id}", axum::routing::get(get))
        .route(
            "/api/v1/projects/{id}/archive",
            axum::routing::post(archive),
        )
        .with_state(state)
}

async fn list(
    State(state): State<ProjectRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = require_owner(&state, &headers, &request_id.0).await {
        return response;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ProjectRepository.list(&mut conn, false).await {
        Ok(items) => Json(ProjectListResponse { items }).into_response(),
        Err(error) => problem_response(store_problem(&error, &request_id.0)),
    }
}

async fn get(
    State(state): State<ProjectRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(response) = require_owner(&state, &headers, &request_id.0).await {
        return response;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ProjectRepository.get_by_id(&mut conn, &id).await {
        Ok(project) => Json(project).into_response(),
        Err(error) => problem_response(store_problem(&error, &request_id.0)),
    }
}

/// A local Project to create. Manual and Crew-assisted creation share this one path.
pub(crate) struct NewProject<'a> {
    pub name: &'a str,
    pub slug: &'a str,
    pub description: Option<&'a str>,
    pub output_locale: Option<&'a str>,
    pub template_origin: Option<&'a str>,
}

pub(crate) enum CreateError {
    Invalid,
    Store(crewbit_store::StoreError),
    Io(std::io::ErrorKind),
}

impl NewProject<'_> {
    pub(crate) fn is_valid(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty() && name.len() <= 200 && valid_slug(self.slug)
    }
}

/// Insert the row and write the storage manifest inside the caller's transaction. Returns the Project and its
/// directory: the caller removes the directory if its commit fails.
pub(crate) async fn create_local(
    tx: &mut SqliteConnection,
    data_dir: &FsPath,
    new: &NewProject<'_>,
) -> Result<(Project, PathBuf), CreateError> {
    if !new.is_valid() {
        return Err(CreateError::Invalid);
    }
    let name = new.name.trim();
    let id = format!("proj_{}", uuid::Uuid::new_v4().simple());
    let relpath = format!("projects/{id}");
    let absolute = data_dir.join(&relpath);
    let (manifest, digest) = manifest_digest(&id, new.slug, name);
    let project = ProjectRepository
        .create(
            tx,
            &id,
            new.slug,
            name,
            new.description,
            ProjectStatus::Active,
            new.output_locale,
            new.template_origin,
            &relpath,
            now_ms(),
        )
        .await
        .map_err(CreateError::Store)?;
    tokio::fs::create_dir_all(&absolute)
        .await
        .map_err(|e| CreateError::Io(e.kind()))?;
    let written = async {
        tokio::fs::write(absolute.join("manifest.json"), manifest)
            .await
            .map_err(|e| CreateError::Io(e.kind()))?;
        ProjectRepository
            .set_local_storage(
                tx,
                &id,
                LocalStorageState::Ready,
                Some(&digest),
                project.row_version,
                now_ms(),
            )
            .await
            .map_err(CreateError::Store)
    }
    .await;
    match written {
        Ok(ready) => Ok((ready, absolute)),
        Err(error) => {
            let _ = tokio::fs::remove_dir_all(&absolute).await;
            Err(error)
        }
    }
}

async fn create(
    State(state): State<ProjectRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Json(payload): Json<CreateProjectRequest>,
) -> Response {
    if let Err(response) = require_mutation(&state, &headers, &request_id.0).await {
        return response;
    }
    let internal = || problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return internal();
    };
    let Ok(mut tx) = sqlx::Acquire::begin(&mut conn).await else {
        return internal();
    };
    let new = NewProject {
        name: &payload.name,
        slug: &payload.slug,
        description: payload.description.as_deref(),
        output_locale: payload.output_locale.as_deref(),
        template_origin: None,
    };
    let (ready, absolute) = match create_local(&mut tx, &state.data_dir, &new).await {
        Ok(created) => created,
        Err(error) => {
            let _ = tx.rollback().await;
            return problem_response(match error {
                CreateError::Invalid => AuthProblem::new(ErrorCode::InvalidRequest, &request_id.0),
                CreateError::Store(e) => store_problem(&e, &request_id.0),
                CreateError::Io(std::io::ErrorKind::PermissionDenied) => {
                    AuthProblem::new(ErrorCode::Forbidden, &request_id.0)
                }
                CreateError::Io(_) => AuthProblem::new(ErrorCode::InternalError, &request_id.0),
            });
        }
    };
    if tx.commit().await.is_err() {
        let _ = tokio::fs::remove_dir_all(&absolute).await;
        return internal();
    }
    (axum::http::StatusCode::CREATED, Json(ready)).into_response()
}

async fn archive(
    State(state): State<ProjectRouteState>,
    Extension(request_id): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<ArchiveRequest>,
) -> Response {
    if let Err(response) = require_mutation(&state, &headers, &request_id.0).await {
        return response;
    }
    let Ok(mut conn) = state.auth.pool().acquire().await else {
        return problem_response(AuthProblem::new(ErrorCode::InternalError, &request_id.0));
    };
    match ProjectRepository
        .archive(&mut conn, &id, payload.row_version, now_ms())
        .await
    {
        Ok(project) => Json(project).into_response(),
        Err(error) => problem_response(store_problem(&error, &request_id.0)),
    }
}
