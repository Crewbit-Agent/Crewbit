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
