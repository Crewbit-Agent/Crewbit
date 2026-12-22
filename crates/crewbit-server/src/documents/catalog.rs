//! Owner-managed, inert Markdown drafts and local project archive summaries.
use super::{
    Connection, Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path,
    RequestId, Response, Serialize, State, StatusCode, digest, err, now_ms, owner, safe_markdown,
};
use crewbit_store::StoreError;

#[derive(Serialize, sqlx::FromRow)]
struct Item {
    id: String,
    title: String,
    category: String,
    pinned: bool,
    version_no: i64,
    row_version: i64,
    updated_at: i64,
}
#[derive(Serialize, sqlx::FromRow)]
struct Snapshot {
    version_no: i64,
    title: String,
    markdown: String,
    created_at: i64,
    digest: String,
}
#[derive(Serialize, sqlx::FromRow)]
struct Archive {
    id: String,
    name: String,
    description: Option<String>,
    repo: Option<String>,
    archived: bool,
    updated_at: i64,
    total: i64,
    completed: i64,
    prd: i64,
    prototype: i64,
    roadmap: i64,
    revisions: i64,
    releases: i64,
    lessons: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    title: String,
    category: String,
    markdown: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    title: String,
    markdown: String,
    row_version: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Toggle {
    pinned: bool,
    row_version: i64,
}

const HISTORY:&str="WITH counts AS (
 SELECT project_id,count(*) total,sum(status='completed' AND lane='done') completed FROM roadmap_tasks GROUP BY project_id
)
SELECT p.id,p.name,p.description,c.repository_owner||'/'||c.repository_name repo,p.archived_at IS NOT NULL archived,
 coalesce(p.archived_at,p.updated_at) updated_at,coalesce(t.total,0) total,coalesce(t.completed,0) completed,
 (SELECT count(*) FROM prd_versions v JOIN prd_documents d ON v.document_id=d.id WHERE d.project_id=p.id) prd,
 (SELECT count(*) FROM prototype_versions v JOIN prototype_pages a ON v.page_id=a.id WHERE a.project_id=p.id) prototype,
 (SELECT count(*) FROM roadmap_publications WHERE project_id=p.id) roadmap,
 (SELECT count(*) FROM task_revisions r JOIN roadmap_tasks a ON r.task_id=a.id WHERE a.project_id=p.id) revisions,
 (SELECT count(*) FROM scm_delivery_observations o WHERE o.connection_id=c.id AND o.connection_revision=c.row_version AND o.repository_id=c.repository_id AND o.kind='release') releases,
 (SELECT count(*) FROM history_entries WHERE project_id=p.id AND kind='lesson') lessons
 FROM projects p LEFT JOIN counts t ON p.id=t.project_id LEFT JOIN scm_connections c ON p.id=c.project_id
 WHERE p.archived_at IS NOT NULL OR (t.total>0 AND t.total=t.completed)
 ORDER BY updated_at DESC,p.id DESC LIMIT 200";

enum Change {
    Create(Draft),
    Edit(String, Edit),
    Pin(String, Toggle),
}
async fn save(state: &DocumentRouteState, change: Change) -> Result<Item, StoreError> {
    let mut c = state.auth.pool().acquire().await?;
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    let now = now_ms();
    let (id, content) = match change {
        Change::Create(d) => {
            if !matches!(
                d.category.as_str(),
                "architecture" | "database" | "ci" | "code" | "security"
            ) {
                return Err(StoreError::Invalid("category".into()));
            }
            let id = uuid::Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO template_items(id,title,category,created_at,updated_at) VALUES(?,?,?,?,?)")
 .bind(&id).bind(d.title.trim()).bind(d.category).bind(now).bind(now).execute(&mut *tx).await?;
            (id, Some(d.markdown))
        }
        Change::Edit(id, d) => {
            let result=sqlx::query("UPDATE template_items SET title=?,version_no=version_no+1,row_version=row_version+1,updated_at=? WHERE id=? AND row_version=? AND scope_project_id IS NULL AND status='draft'")
 .bind(d.title.trim()).bind(now).bind(&id).bind(d.row_version).execute(&mut *tx).await?;
            if result.rows_affected() != 1 {
                return Err(StoreError::Conflict("template".into()));
            }
            (id, Some(d.markdown))
        }
        Change::Pin(id, d) => {
            let result=sqlx::query("UPDATE template_items SET pinned=?,row_version=row_version+1,updated_at=? WHERE id=? AND row_version=? AND scope_project_id IS NULL AND status='draft'")
 .bind(d.pinned).bind(now).bind(&id).bind(d.row_version).execute(&mut *tx).await?;
            if result.rows_affected() != 1 {
                return Err(StoreError::Conflict("template".into()));
            }
            (id, None)
        }
    };
    let item = sqlx::query_as::<_, Item>("SELECT id,title,category,pinned,version_no,row_version,updated_at FROM template_items WHERE scope_project_id IS NULL AND status='draft' AND id=?")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    if let Some(body) = content {
        if item.title.is_empty()
            || item.title.chars().count() > 120
            || body.trim().is_empty()
            || body.len() > 30000
            || !safe_markdown(&body)
            || body.contains(char::from(0))
            || item.title.chars().any(char::is_control)
        {
            return Err(StoreError::Invalid("template".into()));
        }
        let payload=serde_json::json!({"schema":1,"title":item.title,"category":item.category,"markdown":body}).to_string();
        sqlx::query(r#"INSERT INTO template_versions(id,template_id,version_no,payload_json,digest,provenance_json,created_at) VALUES(?,?,?,?,?,'{"source":"manual"}',?)"#)
 .bind(uuid::Uuid::new_v4().to_string()).bind(id).bind(item.version_no).bind(&payload).bind(digest(&payload)).bind(now).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(item)
}
pub(super) async fn list(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Item>("SELECT id,title,category,pinned,version_no,row_version,updated_at FROM template_items WHERE scope_project_id IS NULL AND status='draft' ORDER BY updated_at DESC,id DESC LIMIT 200")
    .fetch_all(state.auth.pool())
    .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}
pub(super) async fn history(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Archive>(HISTORY)
        .fetch_all(state.auth.pool())
        .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}
pub(super) async fn versions(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_,Snapshot>("SELECT v.version_no,json_extract(v.payload_json,'$.title') title,json_extract(v.payload_json,'$.markdown') markdown,v.created_at,v.digest FROM template_versions v JOIN template_items i ON i.id=v.template_id WHERE i.scope_project_id IS NULL AND i.status='draft' AND i.id=? ORDER BY v.version_no DESC LIMIT 50").bind(id).fetch_all(state.auth.pool()).await {
 Ok(rows)=>Json(rows).into_response(),
 Err(e)=>err(&e.into(),&req.0)
}
}
pub(super) async fn create(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Json(input): Json<Draft>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match save(&state, Change::Create(input)).await {
        Ok(item) => (StatusCode::CREATED, Json(item)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
pub(super) async fn edit(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Edit>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match save(&state, Change::Edit(id, input)).await {
        Ok(item) => (StatusCode::OK, Json(item)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
pub(super) async fn pin(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Toggle>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match save(&state, Change::Pin(id, input)).await {
        Ok(item) => (StatusCode::OK, Json(item)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}
