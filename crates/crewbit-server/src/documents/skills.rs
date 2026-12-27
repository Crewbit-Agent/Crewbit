//! Skill Registry API (#184): list/search, create, edit, enable, duplicate, export, remove and the two-step
//! import (preview → owner confirmation). Skills are untrusted text and grant nothing.
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::struct_field_names
)]
use super::skill_import::{self as imp, ImportError, SkillEnv};
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path, Query, RequestId, Response,
    Router, State, StatusCode, owner,
};
use crate::auth::routes::problem_response;
use crate::auth::service::AuthProblem;
use axum::extract::DefaultBodyLimit;
use axum::http::header;
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::skill_package::{self as pkg, CATEGORIES, Package};
use crewbit_store::{
    SkillCounts, SkillError, SkillFilter, SkillOutcome, SkillRepository, SkillSource,
};
use serde::{Deserialize, Serialize};

pub(super) fn routes() -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list).post(create))
        .route("/capabilities", axum::routing::get(capabilities))
        .route(
            "/imports/preview",
            axum::routing::post(preview).layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route("/imports/{token}/confirm", axum::routing::post(confirm))
        .route("/imports/{token}", axum::routing::delete(cancel))
        .route(
            "/{id}",
            axum::routing::get(detail).patch(edit).delete(remove),
        )
        .route("/{id}/enabled", axum::routing::post(enabled))
        .route("/{id}/duplicate", axum::routing::post(duplicate))
        .route("/{id}/export", axum::routing::get(export))
        .route("/{id}/files", axum::routing::get(file))
}

fn problem(code: ErrorCode, rid: &str, field: &str, reason: &str) -> Response {
    problem_response(
        AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
            field: field.into(),
            code: reason.into(),
            message: "This skill request cannot be completed.".into(),
        }]),
    )
}
fn skill_err(e: &SkillError, rid: &str) -> Response {
    let code = match e {
        SkillError::NotFound => ErrorCode::NotFound,
        SkillError::Protected
        | SkillError::ReadOnly
        | SkillError::RevisionConflict
        | SkillError::NameTaken
        | SkillError::NameReserved
        | SkillError::InUse => ErrorCode::Conflict,
        SkillError::Invalid(_) => ErrorCode::InvalidRequest,
        SkillError::Db(_) => {
            tracing::error!("skill registry database error");
            return problem_response(AuthProblem::new(ErrorCode::InternalError, rid));
        }
    };
    problem(code, rid, e.field(), e.code())
}
fn import_err(e: &ImportError, rid: &str) -> Response {
    let code = match e {
        ImportError::NotFound | ImportError::NoSkill(_) => ErrorCode::NotFound,
        ImportError::RateLimited => ErrorCode::TooManyRequests,
        _ => ErrorCode::InvalidRequest,
    };
    let mut p = AuthProblem::new(code, rid).with_field_errors(vec![FieldError {
        field: e.field().into(),
        code: e.code(),
        message: "This skill source cannot be imported.".into(),
    }]);
    if matches!(e, ImportError::RateLimited) {
        p = p.with_retry_after(60_000);
    }
    problem_response(p)
}
async fn guard(
    state: &DocumentRouteState,
    headers: &HeaderMap,
    rid: &RequestId,
    write: bool,
) -> Result<(), Response> {
    owner(state, headers, &rid.0, write).await
}

#[derive(Deserialize)]
struct ListQuery {
    q: Option<String>,
    origin: Option<String>,
    category: Option<String>,
    enabled: Option<bool>,
    limit: Option<i64>,
}
#[derive(Serialize)]
struct ListResponse {
    items: Vec<crewbit_store::SkillSummary>,
    counts: SkillCounts,
    categories: &'static [&'static str],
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
    if q.origin
        .as_deref()
        .is_some_and(|o| !matches!(o, "builtin" | "imported" | "custom"))
        || q.category
            .as_deref()
            .is_some_and(|c| !CATEGORIES.contains(&c))
    {
        return problem(
            ErrorCode::InvalidRequest,
            &rid.0,
            "filter",
            "FILTER_INVALID",
        );
    }
    let f = SkillFilter {
        q: q.q.map(|v| v.chars().take(100).collect()),
        origin: q.origin,
        category: q.category,
        enabled: q.enabled,
        limit: q.limit,
    };
    let pool = s.auth.pool();
    match (
        SkillRepository::list(pool, &f).await,
        SkillRepository::counts(pool).await,
    ) {
        (Ok(items), Ok(counts)) => Json(ListResponse {
            items,
            counts,
            categories: &CATEGORIES,
        })
        .into_response(),
        _ => problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
    }
}

#[derive(Serialize)]
struct Capabilities {
    import: ImportCaps,
    limits: Limits,
}
#[derive(Serialize)]
#[allow(clippy::struct_excessive_bools)]
struct ImportCaps {
    github: bool,
    url: bool,
    upload: bool,
    local: bool,
    /// Server-side folders the owner authorised (`CREWBIT_SKILL_IMPORT_DIRS`); these are on the Crewbit server,
    /// not on the browser's computer.
    local_roots: Vec<String>,
}
#[derive(Serialize)]
struct Limits {
    max_skill_md_bytes: usize,
    max_file_bytes: usize,
    max_files: usize,
    max_total_bytes: usize,
}
async fn capabilities(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    let env = &s.skills;
    Json(Capabilities {
        import: ImportCaps {
            github: true,
            url: true,
            upload: true,
            local: !env.local_roots.is_empty(),
            local_roots: env
                .local_roots
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        },
        limits: Limits {
            max_skill_md_bytes: pkg::MAX_SKILL_MD,
            max_file_bytes: pkg::MAX_FILE,
            max_files: pkg::MAX_FILES,
            max_total_bytes: pkg::MAX_TOTAL,
        },
    })
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    name: String,
    description: String,
    category: String,
    instructions: String,
    base_revision: Option<i64>,
}
async fn create(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(b): Json<Fields>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match SkillRepository::create_custom(
        s.auth.pool(),
        &b.name,
        &b.description,
        &b.category,
        &b.instructions,
    )
    .await
    {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => skill_err(&e, &rid.0),
    }
}
async fn edit(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Fields>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    let Some(base) = b.base_revision else {
        return problem(
            ErrorCode::InvalidRequest,
            &rid.0,
            "base_revision",
            "REVISION_REQUIRED",
        );
    };
    match SkillRepository::edit_custom(
        s.auth.pool(),
        &id,
        base,
        &b.name,
        &b.description,
        &b.category,
        &b.instructions,
    )
    .await
    {
        Ok(v) => Json(v).into_response(),
        Err(e) => skill_err(&e, &rid.0),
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
    match SkillRepository::get(s.auth.pool(), &id).await {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => skill_err(&SkillError::NotFound, &rid.0),
        Err(_) => problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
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
    match SkillRepository::remove(s.auth.pool(), &id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => skill_err(&e, &rid.0),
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
    match SkillRepository::set_enabled(s.auth.pool(), &id, b.enabled).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => skill_err(&e, &rid.0),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dup {
    name: Option<String>,
}
async fn duplicate(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<Dup>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    match SkillRepository::duplicate(s.auth.pool(), &id, b.name.as_deref()).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => skill_err(&e, &rid.0),
    }
}
async fn export(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    match SkillRepository::export(s.auth.pool(), &id).await {
        Ok((slug, entries)) => match pkg::zip_stored(&slug, &entries) {
            Some(bytes) => (
                [
                    (header::CONTENT_TYPE, "application/zip".to_owned()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{slug}.zip\""),
                    ),
                    (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
                    (header::CACHE_CONTROL, "no-store".to_owned()),
                ],
                bytes,
            )
                .into_response(),
            None => problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
        },
        Err(e) => skill_err(&e, &rid.0),
    }
}
#[derive(Deserialize)]
struct FileQuery {
    path: String,
    revision: Option<i64>,
}
#[derive(Serialize)]
struct FileView {
    path: String,
    size: usize,
    binary: bool,
    text: Option<String>,
}
async fn file(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<FileQuery>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, false).await {
        return r;
    }
    if pkg::clean_path(&q.path).is_err() {
        return problem(ErrorCode::InvalidRequest, &rid.0, "path", "UNSAFE_PATH");
    }
    match SkillRepository::file(s.auth.pool(), &id, q.revision, &q.path).await {
        Ok(Some(bytes)) => {
            let size = bytes.len();
            let text = String::from_utf8(bytes).ok();
            Json(FileView {
                path: q.path,
                size,
                binary: text.is_none(),
                text,
            })
            .into_response()
        }
        Ok(None) => skill_err(&SkillError::NotFound, &rid.0),
        Err(_) => problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum PreviewRequest {
    Github { url: String },
    Url { url: String },
    Upload { files: Vec<imp::UploadFile> },
    Local { path: String },
}
#[derive(Serialize)]
struct FileRow {
    path: String,
    size: usize,
    is_script: bool,
    binary: bool,
}
#[derive(Serialize)]
struct Existing {
    id: String,
    origin: String,
    same_content: bool,
}
#[derive(Serialize)]
struct Review {
    token: String,
    slug: String,
    name: String,
    description: String,
    category: String,
    source_kind: &'static str,
    source_ref: String,
    source_revision: Option<String>,
    digest: String,
    files: Vec<FileRow>,
    total_bytes: usize,
    has_scripts: bool,
    warnings: Vec<&'static str>,
    instructions_preview: String,
    existing: Option<Existing>,
}
fn suggested_category(f: &pkg::Frontmatter) -> String {
    f.entries
        .iter()
        .find(|e| e.key == "metadata")
        .and_then(|e| {
            e.lines.iter().find_map(|l| {
                l.trim()
                    .strip_prefix("category:")
                    .map(|v| v.trim().trim_matches(['"', '\'']).to_owned())
            })
        })
        .filter(|c| CATEGORIES.contains(&c.as_str()))
        .unwrap_or_else(|| "general".into())
}
async fn preview(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(b): Json<PreviewRequest>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    let env: &SkillEnv = &s.skills;
    let fetched = match b {
        PreviewRequest::Github { url } => imp::from_github(env, &url).await,
        PreviewRequest::Url { url } => imp::from_url(env, &url).await,
        PreviewRequest::Upload { files } => imp::from_upload(files),
        PreviewRequest::Local { path } => imp::from_local(env, &path).await,
    };
    let f = match fetched {
        Ok(f) => f,
        Err(ImportError::NoSkill(candidates)) => {
            let p = AuthProblem::new(ErrorCode::NotFound, &rid.0).with_field_errors(
                std::iter::once(FieldError {
                    field: "source".into(),
                    code: "SKILL_MD_MISSING".into(),
                    message: "No SKILL.md was found here.".into(),
                })
                .chain(candidates.into_iter().map(|c| FieldError {
                    field: "candidate".into(),
                    code: "SKILL_CANDIDATE".into(),
                    message: c,
                }))
                .collect(),
            );
            return problem_response(p);
        }
        Err(e) => return import_err(&e, &rid.0),
    };
    let p = &f.package;
    let mut warnings: Vec<&'static str> = Vec::new();
    if p.has_scripts() {
        warnings.push("contains_scripts");
    }
    if p.files
        .iter()
        .any(|x| std::str::from_utf8(&x.bytes).is_err())
    {
        warnings.push("contains_binary_files");
    }
    if p.front.entries.iter().any(|e| e.key == "allowed-tools") {
        warnings.push("declares_allowed_tools");
    }
    warnings.extend(f.notes.iter().copied());
    let existing = match SkillRepository::list(
        s.auth.pool(),
        &SkillFilter {
            q: Some(p.front.name.clone()),
            limit: Some(50),
            ..SkillFilter::default()
        },
    )
    .await
    {
        Ok(v) => v
            .into_iter()
            .find(|k| k.slug == p.front.name)
            .map(|k| Existing {
                same_content: k.digest == p.digest(),
                id: k.id,
                origin: k.origin,
            }),
        Err(_) => return problem_response(AuthProblem::new(ErrorCode::InternalError, &rid.0)),
    };
    let review = Review {
        token: String::new(),
        slug: p.front.name.clone(),
        name: pkg::title_from_slug(&p.front.name),
        description: p.front.description.clone(),
        category: suggested_category(&p.front),
        source_kind: f.kind,
        source_ref: f.reference.clone(),
        source_revision: f.revision.clone(),
        digest: p.digest(),
        files: p
            .files
            .iter()
            .map(|x| FileRow {
                path: x.path.clone(),
                size: x.bytes.len(),
                is_script: x.is_script,
                binary: std::str::from_utf8(&x.bytes).is_err(),
            })
            .collect(),
        total_bytes: p.total_bytes(),
        has_scripts: p.has_scripts(),
        warnings,
        instructions_preview: p.front.body.chars().take(6000).collect(),
        existing,
    };
    let token = imp::stage(f);
    Json(Review { token, ..review }).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirm {
    category: Option<String>,
    enabled: Option<bool>,
    #[serde(default)]
    replace: bool,
}
#[derive(Serialize)]
struct Installed {
    skill: crewbit_store::SkillSummary,
    outcome: SkillOutcome,
}
async fn confirm(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(token): Path<String>,
    Json(b): Json<Confirm>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    let Some(f) = imp::take(&token) else {
        return problem(ErrorCode::NotFound, &rid.0, "token", "IMPORT_EXPIRED");
    };
    let category = b
        .category
        .unwrap_or_else(|| suggested_category(&f.package.front));
    let enabled = b.enabled.unwrap_or_else(|| !f.package.has_scripts());
    let source = SkillSource {
        kind: f.kind,
        reference: f.reference.clone(),
        revision: f.revision.clone(),
    };
    let package: &Package = &f.package;
    match SkillRepository::install_imported(
        s.auth.pool(),
        package,
        &category,
        &source,
        enabled,
        b.replace,
    )
    .await
    {
        Ok((skill, outcome)) => {
            tracing::info!(skill = %skill.slug, "skill imported after owner review");
            (StatusCode::CREATED, Json(Installed { skill, outcome })).into_response()
        }
        Err(e) => skill_err(&e, &rid.0),
    }
}

async fn cancel(
    State(s): State<DocumentRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> Response {
    if let Err(r) = guard(&s, &headers, &rid, true).await {
        return r;
    }
    imp::discard(&token);
    StatusCode::NO_CONTENT.into_response()
}
