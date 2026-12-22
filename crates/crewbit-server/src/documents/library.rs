//! Owner-only native library. A missing project selects global notes exclusively.
use super::{
    Connection, Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json,
    KnowledgeRepository, Path, Query, RequestId, Response, Serialize, SourceKind, State,
    StatusCode, WikiCreateRequest, digest, err, now_ms, owner, safe_markdown,
};
use crewbit_store::{KnowledgeVersionRow, StoreError};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    project_id: Option<String>,
    q: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
struct Entry {
    id: String,
    title: String,
    status: String,
    current_version_id: Option<String>,
    updated_at: i64,
}

pub(super) async fn list(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Query(scope): Query<Scope>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let term = scope.q.as_deref().unwrap_or_default().trim();
    if term.len() > 200 || term.contains('\0') {
        return err(&StoreError::Invalid("query".into()), &req.0);
    }
    let phrase = (!term.is_empty()).then(|| format!("\"{}\"", term.replace('"', "\"\"")));
    let rows = sqlx::query_as::<_, Entry>(
        "SELECT n.id,n.title,n.status,n.current_version_id,n.updated_at
 FROM knowledge_notes n WHERE n.scope='library' AND n.project_id IS ?1
 AND (?2 IS NULL OR n.current_version_id IN
 (SELECT v.id FROM knowledge_versions v JOIN knowledge_fts f ON f.rowid=v.rowid
 WHERE knowledge_fts MATCH coalesce(?2,'unused') AND v.note_id=f.note_id))
 ORDER BY n.updated_at DESC,n.id DESC LIMIT 200",
    )
    .bind(scope.project_id)
    .bind(phrase)
    .fetch_all(state.auth.pool())
    .await;
    match rows {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

async fn check(
    c: &mut sqlx::SqliteConnection,
    id: &str,
    scope: &Scope,
) -> Result<Option<String>, StoreError> {
    let note = KnowledgeRepository.get_note_by_id(c, id).await?;
    if note.scope != "library" || note.project_id != scope.project_id {
        return Err(StoreError::NotFound("note".into()));
    }
    Ok(note.current_version_id)
}

pub(super) async fn versions(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(scope): Query<Scope>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let result = async {
        let mut c = state.auth.pool().acquire().await?;
        check(&mut c, &id, &scope).await?;
        KnowledgeRepository.list_versions(&mut c, &id).await
    }
    .await;
    match result {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    base_version_id: String,
    markdown: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restore {
    base_version_id: String,
    version_id: String,
}
enum Change {
    Create(WikiCreateRequest),
    Edit(String, Edit),
    Restore(String, Restore),
}

pub(super) async fn create(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Query(scope): Query<Scope>,
    Json(body): Json<WikiCreateRequest>,
) -> Response {
    write(state, req, headers, scope, Change::Create(body)).await
}
pub(super) async fn edit(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(scope): Query<Scope>,
    Json(body): Json<Edit>,
) -> Response {
    write(state, req, headers, scope, Change::Edit(id, body)).await
}
pub(super) async fn restore(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(scope): Query<Scope>,
    Json(body): Json<Restore>,
) -> Response {
    write(state, req, headers, scope, Change::Restore(id, body)).await
}
async fn write(
    state: DocumentRouteState,
    req: RequestId,
    headers: HeaderMap,
    scope: Scope,
    change: Change,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match append(&state, &scope, change).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
async fn append(
    state: &DocumentRouteState,
    scope: &Scope,
    change: Change,
) -> Result<KnowledgeVersionRow, StoreError> {
    let mut c = state.auth.pool().acquire().await?;
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(project) = &scope.project_id {
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=? AND status!='archived')",
        )
        .bind(project)
        .fetch_one(&mut *tx)
        .await?;
        if !ok {
            return Err(StoreError::NotFound("project".into()));
        }
    }
    let (id, base, markdown) = match change {
        Change::Create(body) => {
            if body.title.trim().is_empty() || body.title.len() > 300 {
                return Err(StoreError::Invalid("title".into()));
            }
            let id = format!("note_{}", uuid::Uuid::new_v4().simple());
            KnowledgeRepository
                .create_note(
                    &mut tx,
                    &id,
                    scope.project_id.as_deref(),
                    "library",
                    SourceKind::Native,
                    body.title.trim(),
                    "draft",
                    now_ms(),
                )
                .await?;
            (id, None, body.markdown)
        }
        Change::Edit(id, body) => (id, Some(body.base_version_id), body.markdown),
        Change::Restore(id, body) => {
            check(&mut tx, &id, scope).await?;
            let text: String = sqlx::query_scalar(
                "SELECT markdown FROM knowledge_versions WHERE note_id=? AND id=?",
            )
            .bind(&id)
            .bind(body.version_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| StoreError::NotFound("version".into()))?;
            (id, Some(body.base_version_id), text)
        }
    };
    if check(&mut tx, &id, scope).await? != base {
        return Err(StoreError::Conflict("stale note".into()));
    }
    if markdown.trim().is_empty() || !safe_markdown(&markdown) {
        return Err(StoreError::Invalid("markdown".into()));
    }
    let version = KnowledgeRepository
        .create_version(&mut tx, &id, &markdown, &digest(&markdown), None, now_ms())
        .await?;
    tx.commit().await?;
    Ok(version)
}
