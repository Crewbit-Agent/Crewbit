//! Owner-only inbox and allowlisted appearance settings.
use super::{
    Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, RequestId, Response,
    Serialize, State, configuration, err, now_ms, owner,
};
use crate::integrations::delivery::{self, Preferences};
use crewbit_store::StoreError;

#[derive(Serialize, sqlx::FromRow)]
struct Notice {
    sequence: String,
    project_id: String,
    job_id: String,
    status: String,
    occurred_at: i64,
    is_read: bool,
    archived: bool,
}

pub(super) async fn inbox(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Notice>(
        "SELECT CAST(l.sequence AS TEXT) sequence,project_id,job_id,status,occurred_at,
    coalesce(s.is_read,0) is_read,coalesce(s.archived,0) archived
    FROM execution_logs l LEFT JOIN inbox_state s ON l.sequence=s.sequence
    WHERE status IN ('paused','failed') ORDER BY l.sequence DESC LIMIT 200",
    )
    .fetch_all(state.auth.pool())
    .await
    {
        Ok(rows) => Json(rows).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Read,
    Unread,
    Archive,
    Restore,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    sequence: String,
    action: Action,
}

pub(super) async fn change(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Json(body): Json<Change>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    let Ok(id) = body.sequence.parse::<i64>() else {
        return err(&StoreError::Invalid("sequence".into()), &req.0);
    };
    let (read, archive) = match body.action {
        Action::Read => (Some(true), None),
        Action::Unread => (Some(false), None),
        Action::Archive => (None, Some(true)),
        Action::Restore => (None, Some(false)),
    };
    match sqlx::query(
        "INSERT INTO inbox_state(sequence,is_read,archived)
 SELECT sequence,coalesce(?2,0),coalesce(?3,0) FROM execution_logs
 WHERE sequence=?1 AND status IN ('paused','failed')
 ON CONFLICT(sequence) DO UPDATE SET is_read=coalesce(?2,is_read),archived=coalesce(?3,archived)",
    )
    .bind(id)
    .bind(read)
    .bind(archive)
    .execute(state.auth.pool())
    .await
    {
        Ok(r) if r.rows_affected() == 1 => Json(true).into_response(),
        Ok(_) => err(&StoreError::NotFound("notice".into()), &req.0),
        Err(e) => err(&e.into(), &req.0),
    }
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
#[serde(deny_unknown_fields)]
pub(super) struct Appearance {
    theme: String,
    locale: String,
    revision: i64,
}

pub(super) async fn appearance(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    match sqlx::query_as::<_, Appearance>(
        "SELECT json_extract(json_value,'$.theme') theme,
 json_extract(json_value,'$.locale') locale,revision FROM settings WHERE key='ui.appearance'",
    )
    .fetch_optional(state.auth.pool())
    .await
    {
        Ok(row) => Json(row).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

pub(super) async fn save(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Json(body): Json<Appearance>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if !matches!(body.theme.as_str(), "light" | "dark")
        || !matches!(body.locale.as_str(), "en" | "id")
        || body.revision < 0
    {
        return err(&StoreError::Invalid("appearance".into()), &req.0);
    }
    match sqlx::query_scalar::<_, i64>(
        "INSERT INTO settings(key,json_value,revision,updated_at)
 SELECT 'ui.appearance',json_object('theme',?1,'locale',?2),1,?3
 WHERE ?4=0 OR EXISTS(SELECT 1 FROM settings WHERE key='ui.appearance' AND revision=?4)
 ON CONFLICT(key) DO UPDATE SET json_value=excluded.json_value,revision=settings.revision+1,
 updated_at=excluded.updated_at WHERE settings.revision=?4 RETURNING revision",
    )
    .bind(&body.theme)
    .bind(&body.locale)
    .bind(now_ms())
    .bind(body.revision)
    .fetch_optional(state.auth.pool())
    .await
    {
        Ok(Some(revision)) => Json(Appearance { revision, ..body }).into_response(),
        Ok(None) => err(&StoreError::Conflict("appearance".into()), &req.0),
        Err(e) => err(&e.into(), &req.0),
    }
}

pub(super) fn routes() -> super::Router<DocumentRouteState> {
    super::Router::new()
        .route(
            "/api/v1/notifications",
            axum::routing::get(inbox).patch(change),
        )
        .route(
            "/api/v1/settings/appearance",
            axum::routing::get(appearance).patch(save),
        )
        .route(
            "/api/v1/settings/configuration",
            axum::routing::get(configuration::export).put(configuration::apply),
        )
        .route(
            "/api/v1/settings/backup",
            axum::routing::get(configuration::backup).post(configuration::create_backup),
        )
        .route(
            "/api/v1/settings/notifications",
            axum::routing::get(notification_settings).put(save_notification_settings),
        )
}

// ---- Notification preferences (T21) ----

#[derive(Serialize)]
struct NotificationSettings {
    preferences: Preferences,
    revision: i64,
    /// External alerts waiting for quiet hours or a digest.
    held: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NotificationUpdate {
    preferences: Preferences,
    revision: i64,
}

async fn notification_view(state: &DocumentRouteState, rid: &str) -> Response {
    let mut c = match state.auth.pool().acquire().await {
        Ok(c) => c,
        Err(e) => return err(&e.into(), rid),
    };
    let (preferences, revision) = delivery::load(&mut c).await;
    match sqlx::query_scalar("SELECT COUNT(*) FROM notification_outbox WHERE state='pending'")
        .fetch_one(&mut *c)
        .await
    {
        Ok(held) => Json(NotificationSettings {
            preferences,
            revision,
            held,
        })
        .into_response(),
        Err(e) => err(&e.into(), rid),
    }
}

pub(super) async fn notification_settings(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    notification_view(&state, &req.0).await
}

pub(super) async fn save_notification_settings(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Json(body): Json<NotificationUpdate>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if let Err(field) = body.preferences.validate() {
        return err(&StoreError::Invalid(field.into()), &req.0);
    }
    match delivery::save(state.auth.pool(), &body.preferences, body.revision).await {
        Ok(Some(_)) => notification_view(&state, &req.0).await,
        Ok(None) => err(
            &StoreError::Conflict("notification preferences changed".into()),
            &req.0,
        ),
        Err(e) => err(&e.into(), &req.0),
    }
}
