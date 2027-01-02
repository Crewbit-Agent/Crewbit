//! Configuration export, import and backup (#23).
//!
//! A configuration document holds appearance and notification preferences only. It has no field for credentials,
//! integrations, vault paths or autonomy policy, and unknown fields are rejected, so importing one cannot enable
//! any of them. Data backup (database and project files) is the owner CLI: `crewbit admin backup`.

use super::{
    Deserialize, DocumentRouteState, Extension, HeaderMap, IntoResponse, Json, RequestId, Response,
    Serialize, State, err, now_ms, owner,
};
use crate::integrations::delivery::{self, Preferences};
use crewbit_store::StoreError;
use sqlx::{Connection, SqliteConnection};

const FORMAT: &str = "crewbit.configuration";
const VERSION: i64 = 1;
const BACKUP_KEY: &str = "configuration.backup";
const APPEARANCE_KEY: &str = "ui.appearance";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Theme {
    theme: String,
    locale: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sections {
    /// Absent when no appearance was ever saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    appearance: Option<Theme>,
    notifications: Preferences,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    format: String,
    version: i64,
    at: i64,
    settings: Sections,
}

impl Document {
    fn validate(&self) -> Result<(), &'static str> {
        if self.format != FORMAT || self.version != VERSION {
            return Err("format");
        }
        if let Some(a) = &self.settings.appearance
            && (!matches!(a.theme.as_str(), "light" | "dark")
                || !matches!(a.locale.as_str(), "en" | "id"))
        {
            return Err("appearance");
        }
        self.settings.notifications.validate()
    }
}

#[derive(Serialize)]
struct Backup {
    backup: Option<Document>,
    /// Size of the live database.
    database_bytes: i64,
}

async fn current(c: &mut SqliteConnection) -> sqlx::Result<Document> {
    let appearance: Option<(String, String)> = sqlx::query_as(
        "SELECT json_extract(json_value,'$.theme'),json_extract(json_value,'$.locale') FROM settings WHERE key=?1",
    )
    .bind(APPEARANCE_KEY)
    .fetch_optional(&mut *c)
    .await?;
    let (notifications, _) = delivery::load(c).await;
    Ok(Document {
        format: FORMAT.to_owned(),
        version: VERSION,
        at: now_ms(),
        settings: Sections {
            appearance: appearance.map(|(theme, locale)| Theme { theme, locale }),
            notifications,
        },
    })
}

async fn put(
    c: &mut SqliteConnection,
    key: &str,
    value: &(impl Serialize + Sync),
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO settings(key,json_value,revision,updated_at) VALUES(?1,?2,1,?3)
         ON CONFLICT(key) DO UPDATE SET json_value=excluded.json_value,revision=settings.revision+1,
         updated_at=excluded.updated_at",
    )
    .bind(key)
    .bind(serde_json::to_string(value).unwrap_or_default())
    .bind(now_ms())
    .execute(c)
    .await?;
    Ok(())
}

pub(super) async fn export(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    let read = async {
        let mut c = state.auth.pool().acquire().await?;
        current(&mut c).await
    };
    match read.await {
        Ok(document) => Json(document).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

/// Applies a document as a whole: either every section is stored or none is.
pub(super) async fn apply(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
    Json(body): Json<Document>,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    if let Err(field) = body.validate() {
        return err(&StoreError::Invalid(field.into()), &req.0);
    }
    let write = async {
        let mut c = state.auth.pool().acquire().await?;
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(appearance) = &body.settings.appearance {
            put(&mut tx, APPEARANCE_KEY, appearance).await?;
        }
        put(
            &mut tx,
            delivery::SETTINGS_KEY,
            &body.settings.notifications,
        )
        .await?;
        delivery::release(&mut tx).await?;
        tx.commit().await?;
        delivery::wake();
        current(&mut c).await
    };
    match write.await {
        Ok(document) => Json(document).into_response(),
        Err(e) => err(&e.into(), &req.0),
    }
}

async fn view(state: &DocumentRouteState, rid: &str) -> Response {
    let read = async {
        let mut c = state.auth.pool().acquire().await?;
        let stored: Option<String> =
            sqlx::query_scalar("SELECT json_value FROM settings WHERE key=?1")
                .bind(BACKUP_KEY)
                .fetch_optional(&mut *c)
                .await?;
        let database_bytes = sqlx::query_scalar(
            "SELECT page_count*page_size FROM pragma_page_count(), pragma_page_size()",
        )
        .fetch_one(&mut *c)
        .await?;
        Ok::<_, sqlx::Error>(Backup {
            backup: stored.and_then(|json| serde_json::from_str(&json).ok()),
            database_bytes,
        })
    };
    match read.await {
        Ok(backup) => Json(backup).into_response(),
        Err(e) => err(&e.into(), rid),
    }
}

pub(super) async fn backup(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, false).await {
        return r;
    }
    view(&state, &req.0).await
}

pub(super) async fn create_backup(
    State(state): State<DocumentRouteState>,
    Extension(req): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = owner(&state, &headers, &req.0, true).await {
        return r;
    }
    let write = async {
        let mut c = state.auth.pool().acquire().await?;
        let document = current(&mut c).await?;
        put(&mut c, BACKUP_KEY, &document).await
    };
    match write.await {
        Ok(()) => view(&state, &req.0).await,
        Err(e) => err(&e.into(), &req.0),
    }
}
