//! Owner-only projection. Never load payloads, raw errors, lease owners or checkpoints.
use super::{
    DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, RequestId, Response, Serialize,
    State, err, now_ms, owner,
};

#[derive(Serialize, sqlx::FromRow)]
struct Signal {
    id: String,
    status: String,
    attempts: i64,
    max_attempts: i64,
    updated_at: i64,
    lease_expires_at: Option<i64>,
}

pub(super) async fn incidents(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let rows = sqlx::query_as::<_, Signal>(
        "SELECT id, CASE WHEN status='running' THEN 'lease_expired' ELSE status END status,
         attempts, max_attempts, updated_at, lease_expires_at
         FROM execution_jobs WHERE status IN ('failed','paused')
         OR (status='running' AND lease_expires_at <= ?)
         ORDER BY updated_at DESC, id DESC LIMIT 200",
    )
    .bind(now_ms())
    .fetch_all(state.auth.pool())
    .await;
    match rows {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Log {
    sequence: String,
    job_id: String,
    status: String,
    attempts: i64,
    occurred_at: i64,
    crew_id: Option<String>,
    crew_name: Option<String>,
}

pub(super) async fn logs(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    super::Path(project): super::Path<String>,
    super::Query(q): super::Query<super::usage::CrewFilter>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Log>(
        "SELECT CAST(l.sequence AS TEXT) sequence,l.job_id,l.status,l.attempts,l.occurred_at,c.crew_id,c.crew_name
         FROM execution_logs l LEFT JOIN crew_executions c ON c.job_id=l.job_id
         WHERE l.project_id=?1 AND (?2 IS NULL OR c.crew_id=?2) ORDER BY l.sequence DESC LIMIT 200",
    )
    .bind(project)
    .bind(q.crew)
    .fetch_all(state.auth.pool())
    .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct Resources {
    database_bytes: i64,
    queued: i64,
    running: i64,
    paused: i64,
    sampled_at: i64,
}

pub(super) async fn resources(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Resources>(
        "SELECT (SELECT page_count * page_size FROM pragma_page_count, pragma_page_size) database_bytes,
         count(*) FILTER (WHERE status='queued') queued,
         count(*) FILTER (WHERE status='running') running,
         count(*) FILTER (WHERE status='paused') paused, ? sampled_at
         FROM execution_jobs WHERE status IN ('queued','running','paused')",
    ).bind(now_ms()).fetch_one(state.auth.pool()).await {
        Ok(row)=>Json(row).into_response(),
        Err(e)=>err(&e.into(),&req.0),
    }
}
