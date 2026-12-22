//! Manual authoring only. Drafts cannot confer capabilities or enter dispatch.
use super::{
    Connection, Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, Path,
    RequestId, Response, Router, Serialize, State, StatusCode, err, now_ms, owner, safe_markdown,
};
use crewbit_store::StoreError;

#[derive(Clone, Copy)]
struct Kind(&'static str);

pub(super) fn routes(kind: &'static str) -> Router<DocumentRouteState> {
    Router::new()
        .route("/", axum::routing::get(list).post(create))
        .route("/{id}", axum::routing::patch(edit))
        .route("/{id}/versions", axum::routing::get(versions))
        .layer(Extension(Kind(kind)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    name: String,
    category: String,
    content: String,
    row_version: Option<i64>,
}

impl Draft {
    fn valid(&self, kind: Kind) -> bool {
        let category = self.category.as_str();
        !self.name.trim().is_empty()
            && self.name.chars().count() <= 100
            && !self.name.chars().any(char::is_control)
            && !self.content.trim().is_empty()
            && self.content.len() <= 30000
            && !self.content.contains('\0')
            && safe_markdown(&self.content)
            && match kind.0 {
                "agents" => category == "custom",
                "skills" => matches!(
                    category,
                    "planning"
                        | "design"
                        | "engineering"
                        | "data"
                        | "quality"
                        | "security"
                        | "operations"
                        | "knowledge"
                        | "writing"
                ),
                "workflows" => {
                    matches!(
                        category,
                        "delivery"
                            | "planning"
                            | "quality"
                            | "recovery"
                            | "knowledge"
                            | "release"
                            | "maintenance"
                    ) && self.content.lines().count() <= 32
                        && self
                            .content
                            .lines()
                            .all(|s| !s.trim().is_empty() && s.chars().count() <= 200)
                }
                _ => false,
            }
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Summary {
    id: String,
    name: String,
    category: String,
    row_version: i64,
    updated_at: i64,
    steps: i64,
}
#[derive(Serialize, sqlx::FromRow)]
struct Snapshot {
    revision: i64,
    name: String,
    category: String,
    content: String,
    created_at: i64,
}

async fn list(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    Extension(kind): Extension<Kind>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let rows=sqlx::query_as::<_,Summary>("SELECT d.id,v.name,v.category,d.row_version,d.updated_at,
    CASE WHEN d.kind='workflows' THEN 1+length(rtrim(v.content,char(10)))-length(replace(v.content,char(10),'')) ELSE 0 END steps
    FROM automation_drafts d JOIN automation_revisions v ON d.id=v.draft_id AND d.row_version=v.revision
    WHERE d.kind=? ORDER BY d.updated_at DESC,d.id DESC LIMIT 200")
    .bind(kind.0).fetch_all(state.auth.pool()).await;
    match rows {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

async fn versions(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    Extension(kind): Extension<Kind>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let rows = sqlx::query_as::<_, Snapshot>(
        "SELECT v.revision,v.name,v.category,v.content,v.created_at
    FROM automation_revisions v JOIN automation_drafts d ON d.id=v.draft_id
    WHERE d.kind=? AND d.id=? ORDER BY v.revision DESC LIMIT 50",
    )
    .bind(kind.0)
    .bind(id)
    .fetch_all(state.auth.pool())
    .await;
    match rows {
        Ok(v) if v.is_empty() => err(&StoreError::NotFound("draft".into()), &req.0),
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

async fn create(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    Extension(kind): Extension<Kind>,
    headers: HeaderMap,
    Json(input): Json<Draft>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match save(&state, kind, None, input).await {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err(&e, &req.0),
    }
}

async fn edit(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    Extension(kind): Extension<Kind>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Draft>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    match save(&state, kind, Some(id), input).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e, &req.0),
    }
}

async fn save(
    state: &DocumentRouteState,
    kind: Kind,
    target: Option<String>,
    input: Draft,
) -> Result<Summary, StoreError> {
    if !input.valid(kind) || target.is_some() != input.row_version.is_some() {
        return Err(StoreError::Invalid("draft".into()));
    }
    let mut c = state.auth.pool().acquire().await?;
    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
    let now = now_ms();
    let (id, revision) = if let Some(id) = target {
        let revision = sqlx::query_scalar::<_, i64>(
            "UPDATE automation_drafts SET updated_at=?,row_version=row_version+1
        WHERE id=? AND kind=? AND row_version=? RETURNING row_version",
        )
        .bind(now)
        .bind(&id)
        .bind(kind.0)
        .bind(input.row_version)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::Conflict("draft".into()))?;
        (id, revision)
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO automation_drafts(id,kind,row_version,created_at,updated_at) VALUES(?,?,1,?,?)")
        .bind(&id).bind(kind.0).bind(now).bind(now).execute(&mut *tx).await?;
        (id, 1)
    };
    let name = input.name.trim().to_owned();
    let steps = if kind.0 == "workflows" {
        i64::try_from(input.content.lines().count()).unwrap_or_default()
    } else {
        0
    };
    sqlx::query("INSERT INTO automation_revisions(draft_id,revision,name,category,content,created_at) VALUES(?,?,?,?,?,?)")
    .bind(&id).bind(revision).bind(&name).bind(&input.category).bind(input.content).bind(now).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Summary {
        id,
        name,
        category: input.category,
        row_version: revision,
        updated_at: now,
        steps,
    })
}
