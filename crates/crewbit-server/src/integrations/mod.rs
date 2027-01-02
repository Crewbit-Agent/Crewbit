//! Owner-only optional integration registry (T20).
//!
//! * Instances: several providers / MCP servers / webhooks of one kind may coexist; CLI runtimes, Hermes,
//!   GitHub and Obsidian are single-instance kinds.
//! * Credentials are write-only: encrypted by `crewbit_store::vault`, never returned, logged or audited.
//! * Disabled integrations are never probed; probes are bounded (timeout, size, concurrency), fenced by the
//!   row revision and rate-limited per instance with exponential backoff. Nothing polls in the background.
mod catalog;
pub(crate) mod delivery;
mod github;
pub(crate) mod github_ops;
pub(crate) mod infer;
mod mcp;
pub(crate) mod notifications;
mod notify;
mod probe;
pub(crate) mod report_channel;
mod vault;

use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use catalog::{CATALOG, Def, find};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::vault::{MasterKey, VaultRepository};
use crewbit_store::{
    EventsRepository, IntegrationRepository, IntegrationRow, StoreError, repo::OWNER_ID,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Semaphore;

const MAX_STREAMS: usize = 8;

/// Runtime knobs (tests inject their own).
pub struct IntegrationOptions {
    /// Directories searched for runtime CLIs (defaults to the process `PATH`).
    pub search_path: Option<OsString>,
    /// Master key file for the credential vault.
    pub key_file: PathBuf,
    /// Backoff base and cap in milliseconds.
    pub backoff_ms: (i64, i64),
    /// Owner-approved PEM bundle for a private certificate authority (`CREWBIT_EXTRA_CA_FILE`).
    pub extra_ca_file: Option<PathBuf>,
}
impl IntegrationOptions {
    #[must_use]
    pub fn new(key_file: PathBuf) -> Self {
        Self {
            search_path: std::env::var_os("PATH"),
            key_file,
            backoff_ms: (5_000, 300_000),
            extra_ca_file: std::env::var_os("CREWBIT_EXTRA_CA_FILE").map(PathBuf::from),
        }
    }
}
#[derive(Clone)]
pub struct IntegrationRouteState {
    pub auth: Arc<AuthState>,
    pub options: Arc<IntegrationOptions>,
    /// At most four probes run at once.
    pub gate: Arc<Semaphore>,
    /// Shared outbound client (one TLS configuration, no pool, no background tasks).
    pub net: Arc<crate::outbound::Client>,
    /// Wake-up for SSE subscribers after a committed change (no payload; the durable `events` table is the source).
    pub wake: tokio::sync::broadcast::Sender<()>,
    /// Concurrent SSE subscribers are bounded.
    pub streams: Arc<Semaphore>,
    /// Instance ids with an outbound verification in flight: a second one for the same instance is refused.
    pub in_flight: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
}

/// Releases an instance's in-flight claim when the operation ends, however it ends.
struct Claim {
    set: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    id: String,
}
impl Claim {
    fn take(state: &IntegrationRouteState, id: &str) -> Option<Self> {
        let mut g = state
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.insert(id.to_owned()).then(|| Self {
            set: state.in_flight.clone(),
            id: id.to_owned(),
        })
    }
}
impl Drop for Claim {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}
impl IntegrationRouteState {
    #[must_use]
    pub fn new(auth: Arc<AuthState>, options: IntegrationOptions) -> Self {
        let net = Arc::new(crate::outbound::Client::new(
            options.extra_ca_file.as_deref(),
        ));
        Self {
            auth,
            options: Arc::new(options),
            gate: Arc::new(Semaphore::new(4)),
            net,
            wake: tokio::sync::broadcast::channel(16).0,
            streams: Arc::new(Semaphore::new(MAX_STREAMS)),
            in_flight: Arc::default(),
        }
    }
}

#[derive(Serialize)]
#[allow(clippy::struct_excessive_bools)]
struct KindView {
    kind: &'static str,
    supported: bool,
    unsupported_reason: Option<&'static str>,
    multiple: bool,
    secret: bool,
    /// Owner-authorised smoke task available (`POST /{id}/verify-execution`).
    execution_check: bool,
    delivery_check: bool,
    /// Owner-authorised inference request available (`POST /{id}/verify-inference`).
    inference_check: bool,
}
#[derive(Serialize)]
pub struct IntegrationView {
    id: String,
    kind: String,
    name: String,
    enabled: bool,
    /// `disabled`, `unknown`, `detected` (local runtime found), `connected` (network/vault verified), `unavailable`.
    status: String,
    observed_version: Option<String>,
    error_code: Option<String>,
    last_probe_at: Option<i64>,
    config_revision: i64,
    capabilities: Vec<String>,
    config: Value,
    details: Value,
    has_secret: bool,
    secret_version: Option<i64>,
    retry_after_ms: Option<i64>,
}
/// Replaces the stored identifiers of an instance with the latest discovery (bounded by the probe).
async fn store_models(c: &mut sqlx::sqlite::SqliteConnection, id: &str, list: &[Value]) {
    use sqlx::Connection;
    let Ok(mut tx) = c.begin_with("BEGIN IMMEDIATE").await else {
        return;
    };
    let _ = sqlx::query("DELETE FROM integration_models WHERE integration_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    for (n, m) in list.iter().filter_map(Value::as_str).enumerate() {
        let n = i64::try_from(n).unwrap_or(i64::MAX);
        if sqlx::query(
            "INSERT INTO integration_models (integration_id, position, model_id) VALUES (?1,?2,?3)",
        )
        .bind(id)
        .bind(n)
        .bind(m)
        .execute(&mut *tx)
        .await
        .is_err()
        {
            return;
        }
    }
    let _ = tx.commit().await;
}

/// Models shown inline in list responses; the full (bounded) catalogue is served by the search endpoint.
const INLINE_MODELS: usize = 50;
fn light_details(json_text: &str) -> Value {
    let mut d: Value = serde_json::from_str(json_text).unwrap_or_else(|_| json!({}));
    if let Some(m) = d.get_mut("models").and_then(Value::as_array_mut) {
        m.truncate(INLINE_MODELS);
    }
    d
}
/// What a verification is bound to: the endpoint, protocol and credential version. Names, models and the
/// enabled switch are not part of it, so they never invalidate (or fake) a verification.
fn fingerprint(config: &Value, secret_version: Option<i64>) -> String {
    let text = |k: &str| {
        config
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .trim_end_matches('/')
            .to_owned()
    };
    let url = if config.get("base_url").is_some() {
        text("base_url")
    } else {
        text("url")
    };
    format!("{url}|{}|{}", text("protocol"), secret_version.unwrap_or(0))
}
fn view(row: &IntegrationRow, secret_version: Option<i64>, now: i64) -> IntegrationView {
    let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    let mut details = light_details(&row.details_json);
    // History is kept; whether it still verifies the CURRENT endpoint/credential is derived, never stored.
    if let Some(rec) = details.get_mut("inference").and_then(Value::as_object_mut) {
        let now_fp = fingerprint(&config, secret_version);
        let current = rec
            .get("fingerprint")
            .and_then(Value::as_str)
            .is_none_or(|f| f == now_fp);
        rec.insert("current".into(), json!(current));
    }
    IntegrationView {
        id: row.id.clone(),
        kind: row.kind.clone(),
        name: row.name.clone(),
        enabled: row.enabled == 1,
        status: row.status.clone(),
        observed_version: row.observed_version.clone(),
        error_code: row.error_code.clone(),
        last_probe_at: row.last_probe_at,
        config_revision: row.config_revision,
        capabilities: serde_json::from_str(&row.capabilities_json).unwrap_or_default(),
        config: catalog::public_config(&row.kind, &config),
        details,
        has_secret: row.secret_ref.is_some(),
        secret_version,
        retry_after_ms: row.next_retry_at.map(|t| t - now).filter(|d| *d > 0),
    }
}
#[derive(Serialize)]
struct List {
    kinds: Vec<KindView>,
    items: Vec<IntegrationView>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default = "empty_object")]
    config: Value,
    secret: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchInput {
    name: Option<String>,
    config: Option<Value>,
    config_revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretInput {
    secret: String,
    secret_version: Option<i64>,
}
fn empty_object() -> Value {
    json!({})
}

fn fail(code: ErrorCode, id: &str) -> Response {
    problem_response(AuthProblem::new(code, id))
}
fn rejected_with(code: ErrorCode, field: &str, reason: &str, id: &str) -> Response {
    problem_response(
        AuthProblem::new(code, id).with_field_errors(vec![FieldError {
            field: field.into(),
            code: reason.into(),
            message: "This integration request is not supported.".into(),
        }]),
    )
}
fn rejected(field: &str, reason: &str, id: &str) -> Response {
    rejected_with(ErrorCode::InvalidRequest, field, reason, id)
}
fn map_error(e: &StoreError, id: &str) -> Response {
    fail(
        match e {
            StoreError::NotFound(_) => ErrorCode::NotFound,
            StoreError::Conflict(_) => ErrorCode::Conflict,
            StoreError::Invalid(_) => ErrorCode::InvalidRequest,
            _ => ErrorCode::InternalError,
        },
        id,
    )
}
fn vault_unavailable(id: &str) -> Response {
    rejected_with(
        ErrorCode::Conflict,
        "secret",
        "SECRET_STORE_UNAVAILABLE",
        id,
    )
}
async fn guard(
    state: &IntegrationRouteState,
    headers: &HeaderMap,
    id: &str,
    mutate: bool,
) -> Result<(), Response> {
    let Some(token) = session_cookie(headers) else {
        return Err(fail(ErrorCode::Unauthenticated, id));
    };
    let Ok(session) = state.auth.authenticate(&token, id).await else {
        return Err(fail(ErrorCode::Unauthenticated, id));
    };
    if mutate && !csrf_header(headers).is_some_and(|c| AuthState::validate_csrf(&session, &c)) {
        return Err(fail(ErrorCode::CsrfFailure, id));
    }
    Ok(())
}

pub fn routes(state: IntegrationRouteState) -> Router {
    use axum::routing::{delete, get, post};
    Router::new()
        .route("/api/v1/integrations", get(list).post(create))
        .route(
            "/api/v1/integrations/{id}",
            get(show).patch(patch).delete(remove),
        )
        .route("/api/v1/integrations/{id}/models", get(models))
        .route("/api/v1/integrations/{id}/test", post(test))
        .route("/api/v1/integrations/{id}/connect", post(connect))
        .route("/api/v1/integrations/{id}/reconnect", post(reconnect))
        .route("/api/v1/integrations/{id}/disable", post(disable))
        .route(
            "/api/v1/integrations/{id}/verify-execution",
            post(verify_execution),
        )
        .route(
            "/api/v1/integrations/{id}/verify-inference",
            post(verify_inference),
        )
        .route("/api/v1/integrations/{id}/tools/call", post(call_tool))
        .route(
            "/api/v1/integrations/{id}/github/{resource}",
            get(github_read).post(github_write),
        )
        .route("/api/v1/alerts", get(notifications_list))
        .route("/api/v1/alerts/read", post(notifications_read))
        .route("/api/v1/integrations/{id}/vault/sync", post(vault_sync))
        .route("/api/v1/integrations/{id}/vault/notes", get(vault_search))
        .route(
            "/api/v1/integrations/{id}/vault/notes/{note_id}",
            get(vault_note),
        )
        .route("/api/v1/integrations/{id}/vault/write", post(vault_write))
        .route("/api/v1/integrations/{id}/send-test", post(send_test))
        .route(
            "/api/v1/integrations/{id}/rotate-secret",
            post(rotate_secret),
        )
        .route("/api/v1/integrations/{id}/secret", delete(remove_secret))
        .route("/api/v1/events", get(events))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            notify_after_commit,
        ))
        .with_state(state)
}

async fn secret_version(
    c: &mut sqlx::sqlite::SqliteConnection,
    row: &IntegrationRow,
) -> Option<i64> {
    match &row.secret_ref {
        Some(r) => VaultRepository.version(c, r).await.ok(),
        None => None,
    }
}
async fn respond(
    c: &mut sqlx::sqlite::SqliteConnection,
    row: &IntegrationRow,
    status: StatusCode,
) -> Response {
    let v = secret_version(c, row).await;
    (status, Json(view(row, v, now_ms()))).into_response()
}
/// Durable status event (no secrets, no config) plus an audit record.
async fn record(
    c: &mut sqlx::sqlite::SqliteConnection,
    action: &str,
    row: &IntegrationRow,
    rid: &str,
) {
    let payload = json!({"kind": row.kind, "enabled": row.enabled == 1, "status": row.status, "error_code": row.error_code, "revision": row.config_revision});
    let _ = EventsRepository
        .append(c, "integration.state", None, &row.id, &payload, now_ms())
        .await;
    let _ = EventsRepository
        .append_audit(
            c,
            "owner",
            &OWNER_ID.to_string(),
            "integrations",
            &format!("integration.{action}"),
            Some(&row.id),
            "ok",
            Some(&payload),
            rid,
            now_ms(),
        )
        .await;
}

async fn list(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let rows = match IntegrationRepository.list(&mut c).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    let now = now_ms();
    let mut items = Vec::with_capacity(rows.len());
    for r in &rows {
        let v = secret_version(&mut c, r).await;
        items.push(view(r, v, now));
    }
    let kinds = CATALOG
        .iter()
        .map(|d| KindView {
            kind: d.kind,
            supported: true,
            unsupported_reason: None,
            multiple: d.multiple,
            secret: d.secret,
            execution_check: catalog::can_verify_execution(d),
            inference_check: catalog::can_infer(d),
            delivery_check: catalog::can_deliver_test(d),
        })
        .collect();
    Json(List { kinds, items }).into_response()
}
async fn show(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository.get(&mut c, &id).await {
        Ok(row) => respond(&mut c, &row, StatusCode::OK).await,
        Err(e) => map_error(&e, &rid.0),
    }
}

#[derive(Deserialize)]
struct ModelsQuery {
    q: Option<String>,
    limit: Option<usize>,
}
/// Searchable view of the discovered model identifiers (case-insensitive substring, from `integration_models`),
/// at most 100 per page.
async fn models(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<ModelsQuery>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let needle = q.q.unwrap_or_default().trim().to_lowercase();
    if needle.len() > 120 {
        return rejected("q", "INVALID_VALUE", &rid.0);
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository.get(&mut c, &id).await {
        Ok(row) => {
            let d: Value = serde_json::from_str(&row.details_json).unwrap_or(Value::Null);
            let limit = i64::try_from(q.limit.unwrap_or(50).clamp(1, 100)).unwrap_or(50);
            let like = needle
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let hits: Result<Vec<String>, _> = sqlx::query_scalar(
                "SELECT model_id FROM integration_models WHERE integration_id = ?1
                 AND lower(model_id) LIKE '%' || ?2 || '%' ESCAPE '\\' ORDER BY position LIMIT ?3",
            )
            .bind(&row.id)
            .bind(&like)
            .bind(limit)
            .fetch_all(&mut *c)
            .await;
            let matches: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM integration_models WHERE integration_id = ?1
                 AND lower(model_id) LIKE '%' || ?2 || '%' ESCAPE '\\'",
            )
            .bind(&row.id)
            .bind(&like)
            .fetch_one(&mut *c)
            .await
            .unwrap_or(0);
            let Ok(hits) = hits else {
                return fail(ErrorCode::InternalError, &rid.0);
            };
            // An explicitly configured model is part of the catalog even when discovery did not list it.
            let mut hits = hits;
            let cfg: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
            for key in ["model", "default_model"] {
                if let Some(m) = cfg[key].as_str()
                    && m.to_lowercase().contains(&needle)
                    && !hits.iter().any(|h| h == m)
                {
                    hits.insert(0, m.to_owned());
                }
            }
            (
                StatusCode::OK,
                Json(json!({
                    "models": hits,
                    "matches": matches,
                    "total": d["models_total"].as_u64().unwrap_or(0),
                    "truncated": d["models_truncated"].as_bool().unwrap_or(false),
                })),
            )
                .into_response()
        }
        Err(e) => map_error(&e, &rid.0),
    }
}

fn clean_name(name: &str) -> Option<String> {
    let n = name.trim();
    (n.len() <= 80 && !n.chars().any(char::is_control)).then(|| n.to_owned())
}
async fn create(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(input): Json<CreateInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Some(def) = find(&input.kind) else {
        return rejected("kind", "UNKNOWN_INTEGRATION", &rid.0);
    };
    let Ok(config) = catalog::validate(def, &input.config) else {
        let (field, code) = catalog::validate(def, &input.config).unwrap_err();
        return rejected(field, code, &rid.0);
    };
    let Some(name) = clean_name(&input.name) else {
        return rejected("name", "INVALID_VALUE", &rid.0);
    };
    if input.secret.is_some() && !catalog::accepts_secret(def, &config) {
        return rejected("secret", "SECRET_NOT_SUPPORTED", &rid.0);
    }
    // Credentials are trimmed; empty or whitespace-only values never count as a credential.
    let secret_value = input
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if input.secret.is_some() && secret_value.is_none() {
        return rejected("secret", "REQUIRED", &rid.0);
    }
    if let Some(v) = &secret_value
        && let Err(code) = catalog::check_secret(def, &config, v)
    {
        return rejected("secret", code, &rid.0);
    }
    if secret_value.is_none() && catalog::requires_secret(def, &config) {
        return rejected("secret", "REQUIRED", &rid.0);
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let repo = IntegrationRepository;
    if !def.multiple && repo.count_kind(&mut c, def.kind).await.unwrap_or(1) > 0 {
        return fail(ErrorCode::Conflict, &rid.0);
    }
    let id = if def.multiple {
        format!("int_{}", uuid::Uuid::new_v4().simple())
    } else {
        def.kind.to_owned()
    };
    let secret_id = secret_value
        .as_ref()
        .map(|_| format!("sec_{}", uuid::Uuid::new_v4().simple()));
    let Ok(mut tx) = sqlx::Connection::begin_with(&mut *c, "BEGIN IMMEDIATE").await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    if let (Some(secret), Some(sid)) = (&secret_value, &secret_id) {
        let vault = VaultRepository;
        let Ok(key) = vault.key(&mut tx, &state.options.key_file).await else {
            return vault_unavailable(&rid.0);
        };
        match vault
            .put(&mut tx, &key, sid, def.kind, secret, now_ms())
            .await
        {
            Ok(()) => {}
            Err(StoreError::Invalid(_)) => return rejected("secret", "INVALID_VALUE", &rid.0),
            Err(_) => return vault_unavailable(&rid.0),
        }
    }
    let row = match repo
        .create(
            &mut tx,
            &id,
            def.kind,
            &name,
            &config.to_string(),
            secret_id.as_deref(),
            now_ms(),
        )
        .await
    {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    record(&mut tx, "create", &row, &rid.0).await;
    if tx.commit().await.is_err() {
        return fail(ErrorCode::InternalError, &rid.0);
    }
    respond(&mut c, &row, StatusCode::CREATED).await
}

async fn patch(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<PatchInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let row = match IntegrationRepository.get(&mut c, &id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    let Some(def) = find(&row.kind) else {
        return fail(ErrorCode::NotFound, &rid.0);
    };
    let config = match &input.config {
        Some(v) => match catalog::validate(def, v) {
            Ok(c) => c.to_string(),
            Err((field, code)) => return rejected(field, code, &rid.0),
        },
        None => row.config_json.clone(),
    };
    if row.secret_ref.is_some()
        && catalog::may_be_unauthenticated(def.class)
        && serde_json::from_str::<Value>(&config).is_ok_and(|v| v["allow_unauthenticated"] == true)
    {
        return rejected(
            "allow_unauthenticated",
            "UNAUTHENTICATED_WITH_CREDENTIAL",
            &rid.0,
        );
    }
    let name = match input.name.as_deref().map(clean_name) {
        Some(None) => return rejected("name", "INVALID_VALUE", &rid.0),
        Some(Some(n)) => n,
        None => row.name.clone(),
    };
    match IntegrationRepository
        .update_config(&mut c, &id, input.config_revision, &name, &config, now_ms())
        .await
    {
        Ok(row) => {
            record(&mut c, "update", &row, &rid.0).await;
            respond(&mut c, &row, StatusCode::OK).await
        }
        Err(e) => map_error(&e, &rid.0),
    }
}
async fn remove(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let Ok(mut tx) = sqlx::Connection::begin_with(&mut *c, "BEGIN IMMEDIATE").await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let row = match IntegrationRepository.get(&mut tx, &id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    match IntegrationRepository.delete(&mut tx, &id).await {
        Ok(secret) => {
            if let Some(s) = secret {
                let _ = VaultRepository.delete(&mut tx, &s).await;
            }
            let gone = IntegrationRow {
                status: "removed".into(),
                enabled: 0,
                ..row
            };
            record(&mut tx, "delete", &gone, &rid.0).await;
            notifications::resolve_open(&mut tx, &id, now_ms()).await;
            if tx.commit().await.is_err() {
                return fail(ErrorCode::InternalError, &rid.0);
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => map_error(&e, &rid.0),
    }
}

/// Create, replace or rotate the credential. A replacement must quote the version it saw (stale writers get 409).
async fn rotate_secret(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<SecretInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let Ok(mut tx) = sqlx::Connection::begin_with(&mut *c, "BEGIN IMMEDIATE").await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let repo = IntegrationRepository;
    let row = match repo.get(&mut tx, &id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    if !find(&row.kind).is_some_and(|d| d.secret) {
        return rejected("secret", "SECRET_NOT_SUPPORTED", &rid.0);
    }
    let input = SecretInput {
        secret: input.secret.trim().to_owned(),
        ..input
    };
    if input.secret.is_empty() {
        return rejected("secret", "REQUIRED", &rid.0);
    }
    if let Some(def) = find(&row.kind) {
        let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
        if !catalog::accepts_secret(def, &config) {
            return rejected("secret", "SECRET_NOT_SUPPORTED", &rid.0);
        }
        if let Err(code) = catalog::check_secret(def, &config, &input.secret) {
            return rejected("secret", code, &rid.0);
        }
    }
    let vault = VaultRepository;
    let Ok(key) = vault.key(&mut tx, &state.options.key_file).await else {
        return vault_unavailable(&rid.0);
    };
    #[allow(clippy::single_match_else)]
    let updated = match &row.secret_ref {
        Some(sid) => {
            let current = match vault.version(&mut tx, sid).await {
                Ok(v) => v,
                Err(e) => return map_error(&e, &rid.0),
            };
            if input.secret_version != Some(current) {
                return fail(ErrorCode::Conflict, &rid.0);
            }
            match vault
                .replace(&mut tx, &key, sid, current, &input.secret, now_ms())
                .await
            {
                Ok(_) => repo.set_secret_ref(&mut tx, &id, Some(sid), now_ms()).await,
                Err(StoreError::Invalid(_)) => return rejected("secret", "INVALID_VALUE", &rid.0),
                Err(e) => return map_error(&e, &rid.0),
            }
        }
        None => {
            if input.secret_version.is_some() {
                return fail(ErrorCode::Conflict, &rid.0);
            }
            let sid = format!("sec_{}", uuid::Uuid::new_v4().simple());
            match vault
                .put(&mut tx, &key, &sid, &row.kind, &input.secret, now_ms())
                .await
            {
                Ok(()) => {
                    repo.set_secret_ref(&mut tx, &id, Some(&sid), now_ms())
                        .await
                }
                Err(StoreError::Invalid(_)) => return rejected("secret", "INVALID_VALUE", &rid.0),
                Err(e) => return map_error(&e, &rid.0),
            }
        }
    };
    match updated {
        Ok(row) => {
            record(&mut tx, "rotate_secret", &row, &rid.0).await;
            if tx.commit().await.is_err() {
                return fail(ErrorCode::InternalError, &rid.0);
            }
            respond(&mut c, &row, StatusCode::OK).await
        }
        Err(e) => map_error(&e, &rid.0),
    }
}
async fn remove_secret(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let Ok(mut tx) = sqlx::Connection::begin_with(&mut *c, "BEGIN IMMEDIATE").await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let row = match IntegrationRepository.get(&mut tx, &id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    let Some(sid) = row.secret_ref else {
        return fail(ErrorCode::NotFound, &rid.0);
    };
    let updated = IntegrationRepository
        .set_secret_ref(&mut tx, &id, None, now_ms())
        .await;
    let _ = VaultRepository.delete(&mut tx, &sid).await;
    match updated {
        Ok(row) => {
            record(&mut tx, "delete_secret", &row, &rid.0).await;
            if tx.commit().await.is_err() {
                return fail(ErrorCode::InternalError, &rid.0);
            }
            respond(&mut c, &row, StatusCode::OK).await
        }
        Err(e) => map_error(&e, &rid.0),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Test,
    Connect,
    Reconnect,
    /// Owner-authorised smoke task (not a probe).
    Verify,
    /// Owner-authorised test notification (Telegram / Discord / e-mail).
    Deliver,
    /// Owner-authorised (billable) inference request against a model provider.
    Infer,
}
impl Action {
    const fn name(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Connect => "connect",
            Self::Reconnect => "reconnect",
            Self::Verify => "verify_execution",
            Self::Deliver => "send_test",
            Self::Infer => "verify_inference",
        }
    }
}
/// Enable / restart as the action requires, then probe once. A disabled instance is never probed.
async fn run(state: &IntegrationRouteState, rid: &str, id: &str, action: Action) -> Response {
    run_with(state, rid, id, action, None).await
}
/// Options of one owner-confirmed inference request.
struct InferOpts {
    model: Option<String>,
    stream: bool,
}
#[allow(clippy::too_many_lines)]
async fn run_with(
    state: &IntegrationRouteState,
    rid: &str,
    id: &str,
    action: Action,
    infer_opts: Option<InferOpts>,
) -> Response {
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, rid);
    };
    let repo = IntegrationRepository;
    let mut row = match repo.get(&mut c, id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, rid),
    };
    let Some(def): Option<&Def> = find(&row.kind) else {
        return fail(ErrorCode::NotFound, rid);
    };
    // One outbound operation per instance at a time; other instances are unaffected.
    let Some(_claim) = Claim::take(state, &row.id) else {
        return rejected("id", "OPERATION_IN_PROGRESS", rid);
    };
    let now = now_ms();
    if row.enabled == 1
        && let Some(wait) = row.next_retry_at.map(|t| t - now).filter(|w| *w > 0)
    {
        {
            return problem_response(
                AuthProblem::new(ErrorCode::TooManyRequests, rid)
                    .with_retry_after(u64::try_from(wait).unwrap_or(0)),
            );
        }
    }
    let config_now: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    if catalog::requires_secret(def, &config_now) && row.secret_ref.is_none() {
        // Required credential missing: never connect, never contact the endpoint.
        return rejected("secret", "REQUIRED", rid);
    }
    if action == Action::Deliver
        && (row.enabled == 0 || !catalog::can_deliver_test(def) || row.status != "connected")
    {
        return rejected("kind", "DELIVERY_CHECK_UNAVAILABLE", rid);
    }
    if action == Action::Infer
        && (row.enabled == 0 || !catalog::can_infer(def) || row.status != "connected")
    {
        return rejected("kind", "INFERENCE_CHECK_UNAVAILABLE", rid);
    }
    if action == Action::Verify
        && (row.enabled == 0
            || !catalog::can_verify_execution(def)
            || !["connected", "detected"].contains(&row.status.as_str()))
    {
        return rejected("kind", "EXECUTION_CHECK_UNAVAILABLE", rid);
    }
    let status_before = row.status.clone();
    row = match (action, row.enabled) {
        (Action::Test | Action::Verify | Action::Deliver | Action::Infer, 0) => {
            return fail(ErrorCode::Conflict, rid);
        } // disabled: refuse without touching the runtime
        (Action::Test | Action::Verify | Action::Deliver | Action::Infer, _) => row,
        (_, 0) => match repo.set_enabled(&mut c, id, true, now).await {
            Ok(r) => r,
            Err(e) => return map_error(&e, rid),
        },
        (_, _) => match repo.restart(&mut c, id, now).await {
            Ok(r) => r,
            Err(e) => return map_error(&e, rid),
        },
    };
    let secret = match &row.secret_ref {
        None => None,
        Some(sid) => {
            let Ok(key) = MasterKey::load(&state.options.key_file) else {
                return vault_unavailable(rid);
            };
            match VaultRepository.open(&mut c, &key, sid).await {
                Ok(s) => Some(s),
                Err(_) => return vault_unavailable(rid),
            }
        }
    };
    let input = probe::Input {
        net: state.net.clone(),
        kind: row.kind.clone(),
        class: def.class,
        config: serde_json::from_str(&row.config_json).unwrap_or(Value::Null),
        secret,
        search_path: state.options.search_path.clone(),
    };
    let revision = row.config_revision;
    let Ok(permit) = state.gate.acquire().await else {
        return fail(ErrorCode::InternalError, rid);
    };
    let previous: Value = serde_json::from_str(&row.details_json).unwrap_or(Value::Null);
    let fp = fingerprint(&config_now, secret_version(&mut c, &row).await);
    let mut outcome = if action == Action::Deliver {
        let result = notify::deliver(&input).await;
        drop(permit);
        delivery_outcome(&row, &previous, result)
    } else if action == Action::Infer {
        let opts = infer_opts.unwrap_or(InferOpts {
            model: None,
            stream: false,
        });
        let model_used = infer::pick_model(&input, opts.model.as_deref()).unwrap_or_default();
        let result = if model_used.is_empty() {
            Err(("NO_MODEL_SELECTED", None, None))
        } else {
            infer::complete(
                &input,
                &model_used,
                infer::VERIFY_PROMPT,
                infer::VERIFY_MAX_TOKENS,
                opts.stream,
            )
            .await
        };
        drop(permit);
        inference_outcome(&row, &previous, &result, &model_used, &fp)
    } else if action == Action::Verify {
        let result = probe::verify_execution(input).await;
        drop(permit);
        smoke_outcome(&row, &previous, result)
    } else {
        let mut o = probe::run(input).await;
        drop(permit);
        // A smoke result stays valid until the configuration changes; it is only trusted while the runtime still verifies.
        if let Some(prev) = previous.get("execution").filter(|e| e["verified"] == true)
            && matches!(o.status, "connected" | "detected")
        {
            o.details["execution"] = prev.clone();
            o.details["execution_ready"] = json!(true);
            o.caps.push("execution_verified");
        }
        // Verification history survives every probe, failed ones included; only readiness is conditional:
        // the instance must be connected and the evidence must belong to the current endpoint and credential.
        if let Some(prev) = previous.get("inference").filter(|e| e["verified"] == true) {
            o.details["inference"] = prev.clone();
            let same = prev["fingerprint"].as_str().is_none_or(|f| f == fp);
            if o.status == "connected" && same {
                o.details["inference_ready"] = json!(true);
                o.caps.push("inference_verified");
            }
        }
        o
    };
    let caps = serde_json::to_string(&outcome.caps).unwrap_or_else(|_| "[]".into());
    let all_models = outcome
        .details
        .as_object_mut()
        .and_then(|m| m.remove("models_all"));
    let details = outcome.details.to_string();
    match repo
        .record_probe(
            &mut c,
            id,
            revision,
            outcome.status,
            outcome.version.as_deref(),
            outcome.error,
            &caps,
            &details,
            state.options.backoff_ms,
            now_ms(),
        )
        .await
    {
        Ok(row_after) => {
            record(&mut c, action.name(), &row_after, rid).await;
            if let Some(Value::Array(list)) = all_models {
                store_models(&mut c, &row_after.id, &list).await;
            }
            if matches!(action, Action::Test | Action::Connect | Action::Reconnect)
                && let Some(alert) = notifications::transition(
                    &row_after.name,
                    &row_after.id,
                    &status_before,
                    &row_after.status,
                    row_after.error_code.as_deref(),
                )
                && notifications::raise(&mut c, &alert, now_ms())
                    .await
                    .is_some()
            {
                notifications::route(state, &mut c, &alert).await;
            }
            respond(&mut c, &row_after, StatusCode::OK).await
        }
        Err(e) => map_error(&e, rid), // disabled or reconfigured while probing: the result is discarded
    }
}
/// Fold a test-notification result into the instance: connection status is unchanged, `last_delivery` records it.
fn delivery_outcome(
    row: &IntegrationRow,
    previous: &Value,
    result: Result<(), &'static str>,
) -> probe::Outcome {
    let mut details = if previous.is_object() {
        previous.clone()
    } else {
        json!({})
    };
    details["last_delivery"] = json!({"ok": result.is_ok(), "at": now_ms(), "error": result.err()});
    let caps: Vec<String> = serde_json::from_str(&row.capabilities_json).unwrap_or_default();
    probe::Outcome {
        status: "connected",
        version: row.observed_version.clone(),
        error: result.err(),
        caps: caps.iter().filter_map(|c| intern_cap(c)).collect(),
        details,
    }
}
/// Capability names a smoke-capable runtime (local CLI or Hermes) can carry; anything else is dropped.
fn intern_cap(c: &str) -> Option<&'static str> {
    [
        "cli_detected",
        "authenticated",
        "hermes_api_server",
        "model_discovery",
        "capabilities_endpoint",
        "execution_verified",
        "inference_verified",
        "bot_verified",
        "chat_reachable",
        "smtp_authenticated",
        "webhook_verified",
        "test_event_delivered",
        "actor_verified",
        "app_verified",
        "installation_verified",
        "repository_access",
    ]
    .into_iter()
    .find(|k| *k == c)
}
/// Fold an inference result into the instance: status and tiers stay as probed, `inference_ready` follows the
/// result, and only observed facts (model, token usage, latency) are recorded; never the prompt, answer or key.
fn inference_outcome(
    row: &IntegrationRow,
    previous: &Value,
    result: &Result<infer::Reply, infer::Failure>,
    model_used: &str,
    fp: &str,
) -> probe::Outcome {
    let mut details = if previous.is_object() {
        previous.clone()
    } else {
        json!({})
    };
    let mut caps: Vec<String> = serde_json::from_str(&row.capabilities_json).unwrap_or_default();
    let (ok, error) = match result {
        Ok(_) => (true, None),
        Err((code, ..)) => (false, Some(*code)),
    };
    // Readiness belongs to the verified model: a failed attempt (any model) never erases an earlier success, it is
    // kept apart as the last attempt; a success replaces the verified record.
    match result {
        Ok(r) => {
            details["inference_ready"] = json!(true);
            details["inference"] = json!({"verified": true, "at": now_ms(), "model": r.model, "streamed": r.streamed,
                "input_tokens": r.input_tokens, "output_tokens": r.output_tokens,
                "stop_reason": r.stop_reason, "latency_ms": r.latency_ms, "error": null,
                "config_revision": row.config_revision, "fingerprint": fp,
                "response": r.text.trim().chars().take(200).collect::<String>(),
                "diagnostics": r.diag.to_json(&r.model)});
            if let Some(o) = details.as_object_mut() {
                o.remove("inference_attempt");
            }
        }
        Err((code, retry, diag)) => {
            details["inference_attempt"] = json!({"verified": false, "at": now_ms(), "error": code,
                "retry_after": retry, "model": model_used,
                "diagnostics": diag.as_ref().map(|d| d.to_json(model_used))});
            if details.get("inference_ready").is_none() {
                details["inference_ready"] = json!(false);
            }
        }
    }
    if ok {
        caps.retain(|c| c != "inference_verified");
        caps.push("inference_verified".into());
    }
    probe::Outcome {
        status: "connected",
        version: row.observed_version.clone(),
        error,
        caps: caps.iter().filter_map(|c| intern_cap(c)).collect(),
        details,
    }
}
/// Fold a smoke-task result into the instance: status and tiers stay as probed, `execution_ready` follows the result.
fn smoke_outcome(
    row: &IntegrationRow,
    previous: &Value,
    result: Result<(), &'static str>,
) -> probe::Outcome {
    let mut details = if previous.is_object() {
        previous.clone()
    } else {
        json!({})
    };
    let mut caps: Vec<String> = serde_json::from_str(&row.capabilities_json).unwrap_or_default();
    caps.retain(|c| c != "execution_verified");
    let ok = result.is_ok();
    details["execution_ready"] = json!(ok);
    details["execution"] = json!({"verified": ok, "at": now_ms(), "error": result.err()});
    if ok {
        caps.push("execution_verified".into());
    }
    // A rejected sign-in overrides the (presence-only) CLI login check until the next probe says otherwise.
    if result == Err("EXECUTION_AUTH_FAILED") {
        details["authentication"] = json!("rejected");
    }
    probe::Outcome {
        status: if row.status == "connected" {
            "connected"
        } else {
            "detected"
        },
        version: row.observed_version.clone(),
        error: result.err(),
        caps: caps.iter().filter_map(|c| intern_cap(c)).collect(),
        details,
    }
}
macro_rules! lifecycle {
    ($name:ident, $action:expr) => {
        async fn $name(
            State(state): State<IntegrationRouteState>,
            Extension(rid): Extension<RequestId>,
            headers: HeaderMap,
            Path(id): Path<String>,
        ) -> Response {
            if let Err(r) = guard(&state, &headers, &rid.0, true).await {
                return r;
            }
            run(&state, &rid.0, &id, $action).await
        }
    };
}
lifecycle!(test, Action::Test);
lifecycle!(connect, Action::Connect);
lifecycle!(reconnect, Action::Reconnect);

/// Owner-authorised test notification: one fixed message through the channel. Never part of a routine probe.
async fn send_test(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<VerifyInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    run(&state, &rid.0, &id, Action::Deliver).await
}

async fn disable(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository
        .set_enabled(&mut c, &id, false, now_ms())
        .await
    {
        Ok(row) => {
            record(&mut c, "disable", &row, &rid.0).await;
            notifications::resolve_open(&mut c, &id, now_ms()).await;
            respond(&mut c, &row, StatusCode::OK).await
        }
        Err(e) => map_error(&e, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VerifyInput {
    confirm: bool,
}
/// Owner-authorised smoke task: sends one fixed prompt to the runtime. Never part of a routine probe.
async fn verify_execution(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<VerifyInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    run(&state, &rid.0, &id, Action::Verify).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InferInput {
    confirm: bool,
    model: Option<String>,
    #[serde(default)]
    stream: bool,
}
/// Owner-authorised inference: one tiny real request (billable) to the provider. Never part of a routine probe.
async fn verify_inference(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<InferInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    if input
        .model
        .as_deref()
        .is_some_and(|m| m.trim().is_empty() || m.len() > 120 || m.chars().any(char::is_control))
    {
        return rejected("model", "INVALID_VALUE", &rid.0);
    }
    let opts = InferOpts {
        model: input.model,
        stream: input.stream,
    };
    run_with(&state, &rid.0, &id, Action::Infer, Some(opts)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolCallInput {
    confirm: bool,
    tool: String,
    #[serde(default)]
    arguments: Value,
}
/// Owner-authorised MCP tool call: only tools the owner allow-listed on this connected instance, bounded in size.
async fn call_tool(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<ToolCallInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    if input.tool.is_empty() || input.tool.len() > 80 {
        return rejected("tool", "INVALID_VALUE", &rid.0);
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let row = match IntegrationRepository.get(&mut c, &id).await {
        Ok(r) => r,
        Err(e) => return map_error(&e, &rid.0),
    };
    let Some(def) = find(&row.kind).filter(|d| d.class == catalog::Class::Mcp) else {
        return rejected("kind", "TOOL_CALL_UNAVAILABLE", &rid.0);
    };
    if row.enabled == 0 || row.status != "connected" {
        return rejected("kind", "TOOL_CALL_UNAVAILABLE", &rid.0);
    }
    let secret = match &row.secret_ref {
        None if catalog::requires_secret(
            def,
            &serde_json::from_str(&row.config_json).unwrap_or(Value::Null),
        ) =>
        {
            return rejected("secret", "REQUIRED", &rid.0);
        }
        None => None,
        Some(sid) => {
            let Ok(key) = MasterKey::load(&state.options.key_file) else {
                return vault_unavailable(&rid.0);
            };
            match VaultRepository.open(&mut c, &key, sid).await {
                Ok(s) => Some(s),
                Err(_) => return vault_unavailable(&rid.0),
            }
        }
    };
    let probe_input = probe::Input {
        net: state.net.clone(),
        kind: row.kind.clone(),
        class: def.class,
        config: serde_json::from_str(&row.config_json).unwrap_or(Value::Null),
        secret,
        search_path: None,
    };
    drop(c);
    let Ok(permit) = state.gate.acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let result = mcp::call(&probe_input, &input.tool, &input.arguments).await;
    drop(permit);
    match result {
        Ok(v) => (
            StatusCode::OK,
            Json(json!({"tool": input.tool, "result": v})),
        )
            .into_response(),
        Err(code) => rejected_with(
            if code == "TOOL_NOT_ALLOWED"
                || code == "TOOL_NOT_ADVERTISED"
                || code == "INVALID_ARGUMENTS"
            {
                ErrorCode::InvalidRequest
            } else {
                ErrorCode::Conflict
            },
            "tool",
            code,
            &rid.0,
        ),
    }
}

/// Connected instance of `kind` with its decrypted credential, or the response to return.
pub(crate) async fn live_input(
    state: &IntegrationRouteState,
    rid: &str,
    id: &str,
    kind: &str,
) -> Result<probe::Input, Response> {
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return Err(fail(ErrorCode::InternalError, rid));
    };
    let row = IntegrationRepository
        .get(&mut c, id)
        .await
        .map_err(|e| map_error(&e, rid))?;
    let Some(def) = find(&row.kind).filter(|d| d.kind == kind) else {
        return Err(rejected("kind", "OPERATION_UNAVAILABLE", rid));
    };
    if row.enabled == 0 || row.status != "connected" {
        return Err(rejected("kind", "OPERATION_UNAVAILABLE", rid));
    }
    let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    let secret = match &row.secret_ref {
        None if catalog::requires_secret(def, &config) => {
            return Err(rejected("secret", "REQUIRED", rid));
        }
        None => None,
        Some(sid) => {
            let Ok(key) = MasterKey::load(&state.options.key_file) else {
                return Err(vault_unavailable(rid));
            };
            match VaultRepository.open(&mut c, &key, sid).await {
                Ok(s) => Some(s),
                Err(_) => return Err(vault_unavailable(rid)),
            }
        }
    };
    Ok(probe::Input {
        net: state.net.clone(),
        kind: row.kind.clone(),
        class: def.class,
        config,
        secret,
        search_path: state.options.search_path.clone(),
    })
}

fn ops_error(code: &'static str, rid: &str) -> Response {
    let class = match code {
        "NOT_FOUND" => ErrorCode::NotFound,
        "RATE_LIMITED" => ErrorCode::TooManyRequests,
        "UNKNOWN_RESOURCE"
        | "INVALID_INPUT"
        | "REPOSITORY_NOT_CONFIGURED"
        | "UNSUPPORTED_FOR_APP"
        | "VALIDATION_FAILED" => ErrorCode::InvalidRequest,
        _ => ErrorCode::Conflict,
    };
    rejected_with(class, "github", code, rid)
}

/// Read-only GitHub resource listing (whitelisted) as the instance's authenticated actor.
async fn github_read(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, resource)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let input = match live_input(&state, &rid.0, &id, "github").await {
        Ok(i) => i,
        Err(r) => return r,
    };
    let Ok(permit) = state.gate.acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let out = github_ops::read(&input, &resource).await;
    drop(permit);
    out.map_or_else(
        |c| ops_error(c, &rid.0),
        |v| (StatusCode::OK, Json(v)).into_response(),
    )
}

// No `deny_unknown_fields`: serde cannot combine it with `flatten`; every field is validated by name in `github_ops::write`.
#[derive(Deserialize)]
struct GithubWrite {
    confirm: bool,
    #[serde(flatten)]
    fields: serde_json::Map<String, Value>,
}
/// Owner-confirmed GitHub write (create issue / branch / pull request) in the configured repository.
async fn github_write(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, resource)): Path<(String, String)>,
    Json(input): Json<GithubWrite>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    let live = match live_input(&state, &rid.0, &id, "github").await {
        Ok(i) => i,
        Err(r) => return r,
    };
    let Ok(permit) = state.gate.acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let out = github_ops::write(&live, &resource, &Value::Object(input.fields)).await;
    drop(permit);
    // Every repository write is audited (actor mode, action, repository); contents are not.
    if out.is_ok()
        && let Ok(mut c) = state.auth.pool().acquire().await
    {
        let _ = EventsRepository
            .append_audit(
                &mut c,
                "owner",
                &OWNER_ID.to_string(),
                "integrations",
                &format!("github.{resource}.create"),
                Some(&id),
                "ok",
                Some(
                    &json!({"repository": live.config["repository"], "mode": live.config["mode"]}),
                ),
                &rid.0,
                now_ms(),
            )
            .await;
    }
    out.map_or_else(
        |c| ops_error(c, &rid.0),
        |v| (StatusCode::CREATED, Json(v)).into_response(),
    )
}

type NoteRow = (
    String,
    String,
    String,
    Option<String>,
    String,
    i64,
    Option<i64>,
    i64,
    Option<i64>,
    Option<i64>,
);
#[derive(Deserialize)]
struct NotificationsQuery {
    unread: Option<bool>,
    /// Only already-read records (the Notification modal's Read tab). Combine with `offset` for bounded pages.
    read: Option<bool>,
    offset: Option<i64>,
    limit: Option<i64>,
}
/// Owner-scoped in-app notification centre: newest first, with the unread count.
async fn notifications_list(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<NotificationsQuery>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let rows: Result<Vec<NoteRow>, _> = sqlx::query_as(
        "SELECT id, kind, severity, entity_id, summary, created_at, read_at, occurrences, last_at, resolved_at FROM notifications
         WHERE (?1 = 0 OR read_at IS NULL) AND (?3 = 0 OR read_at IS NOT NULL)
         ORDER BY COALESCE(last_at, created_at) DESC, id DESC LIMIT ?2 OFFSET ?4",
    )
    .bind(i64::from(q.unread.unwrap_or(false)))
    .bind(q.limit.unwrap_or(50).clamp(1, 100))
    .bind(i64::from(q.read.unwrap_or(false)))
    .bind(q.offset.unwrap_or(0).clamp(0, 10_000))
    .fetch_all(&mut *c)
    .await;
    let unread: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE read_at IS NULL")
            .fetch_one(&mut *c)
            .await
            .unwrap_or(0);
    match rows {
        Ok(r) => (
            StatusCode::OK,
            Json(json!({"notifications": r.into_iter().map(|r| notifications::view(&r)).collect::<Vec<_>>(), "unread": unread})),
        )
            .into_response(),
        Err(_) => fail(ErrorCode::InternalError, &rid.0),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadInput {
    ids: Option<Vec<String>>,
    #[serde(default)]
    all: bool,
    /// `false` marks them unread again.
    #[serde(default = "yes")]
    read: bool,
}
const fn yes() -> bool {
    true
}
async fn notifications_read(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Json(input): Json<ReadInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let ids = input.ids.unwrap_or_default();
    if (input.all != ids.is_empty()) || ids.len() > 100 || ids.iter().any(|i| i.len() > 64) {
        return rejected("ids", "INVALID_VALUE", &rid.0);
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let at = input.read.then(now_ms);
    let changed = if input.all {
        sqlx::query("UPDATE notifications SET read_at = ?1")
            .bind(at)
            .execute(&mut *c)
            .await
            .map_or(0, |r| r.rows_affected())
    } else {
        let mut n = 0;
        for id in &ids {
            n += sqlx::query("UPDATE notifications SET read_at = ?2 WHERE id = ?1")
                .bind(id)
                .bind(at)
                .execute(&mut *c)
                .await
                .map_or(0, |r| r.rows_affected());
        }
        n
    };
    let unread: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM notifications WHERE read_at IS NULL")
            .fetch_one(&mut *c)
            .await
            .unwrap_or(0);
    (
        StatusCode::OK,
        Json(json!({"changed": changed, "unread": unread})),
    )
        .into_response()
}

/// Loads a connected Obsidian instance and its canonical vault root, or the response to return.
async fn vault_ctx(
    state: &IntegrationRouteState,
    rid: &str,
    id: &str,
) -> Result<(Value, std::path::PathBuf), Response> {
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return Err(fail(ErrorCode::InternalError, rid));
    };
    let row = IntegrationRepository
        .get(&mut c, id)
        .await
        .map_err(|e| map_error(&e, rid))?;
    if row.kind != "obsidian" {
        return Err(rejected("kind", "VAULT_UNAVAILABLE", rid));
    }
    if row.enabled == 0 || row.status != "connected" {
        // Disabled or unverified vault: external sync is paused; native knowledge keeps working.
        return Err(rejected("kind", "VAULT_UNAVAILABLE", rid));
    }
    let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    match vault::root(&config) {
        Ok(root) => Ok((config, root)),
        Err(code) => Err(rejected_with(ErrorCode::Conflict, "vault", code, rid)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncInput {
    confirm: bool,
}
/// Incremental, read-only sync: new/changed files become immutable versions, vanished files are marked
/// `removed` (never deleted), unchanged files are skipped by content hash. The vault is not modified.
async fn vault_sync(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<SyncInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    let (_, root) = match vault_ctx(&state, &rid.0, &id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Ok(scan) = tokio::task::spawn_blocking(move || vault::scan(&root)).await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match vault_apply(&mut c, &scan, now_ms()).await {
        Ok(report) => (StatusCode::OK, Json(report)).into_response(),
        Err(_) => fail(ErrorCode::InternalError, &rid.0),
    }
}

async fn vault_apply(
    c: &mut sqlx::sqlite::SqliteConnection,
    scan: &vault::Scan,
    now: i64,
) -> Result<Value, sqlx::Error> {
    use crewbit_store::repo::knowledge::{KnowledgeRepository, SourceKind};
    let repo = KnowledgeRepository;
    let existing: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT id, relative_path, last_synced_hash, status FROM knowledge_notes
         WHERE source_kind = 'obsidian' AND scope = 'obsidian' AND relative_path IS NOT NULL",
    )
    .fetch_all(&mut *c)
    .await?;
    let known: std::collections::HashMap<&str, &(String, String, Option<String>, String)> =
        existing.iter().map(|e| (e.1.as_str(), e)).collect();
    let (mut added, mut updated, mut unchanged) = (0, 0, 0);
    let mut tx = sqlx::Connection::begin_with(&mut *c, "BEGIN IMMEDIATE").await?;
    for f in &scan.files {
        match known.get(f.rel.as_str()) {
            Some((_, _, Some(h), status)) if *h == f.hash && status == "active" => unchanged += 1,
            other => {
                let note_id = if let Some((nid, ..)) = other {
                    updated += 1;
                    nid.clone()
                } else {
                    added += 1;
                    let nid = uuid::Uuid::new_v4().to_string();
                    repo.create_note(
                        &mut tx,
                        &nid,
                        None,
                        "obsidian",
                        SourceKind::Obsidian,
                        &f.title,
                        "active",
                        now,
                    )
                    .await
                    .map_err(|_| sqlx::Error::RowNotFound)?;
                    nid
                };
                repo.create_version(
                    &mut tx,
                    &note_id,
                    &f.markdown,
                    &f.hash,
                    Some(&vault::provenance(f)),
                    now,
                )
                .await
                .map_err(|_| sqlx::Error::RowNotFound)?;
                sqlx::query(
                    "UPDATE knowledge_notes SET relative_path = ?2, last_synced_hash = ?3, title = ?4,
                     status = 'active', conflict_state = NULL, updated_at = ?5 WHERE id = ?1",
                )
                .bind(&note_id)
                .bind(&f.rel)
                .bind(&f.hash)
                .bind(&f.title)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    let present: std::collections::HashSet<&str> =
        scan.files.iter().map(|f| f.rel.as_str()).collect();
    let mut removed = 0;
    // A truncated scan cannot prove absence, so nothing is marked removed then.
    if !scan.truncated {
        for (nid, rel, _, status) in &existing {
            if status == "active" && !present.contains(rel.as_str()) {
                sqlx::query(
                    "UPDATE knowledge_notes SET status = 'removed', updated_at = ?2 WHERE id = ?1",
                )
                .bind(nid)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                removed += 1;
            }
        }
    }
    tx.commit().await?;
    Ok(
        json!({"scanned": scan.files.len(), "added": added, "updated": updated, "unchanged": unchanged,
        "removed": removed, "skipped_large": scan.skipped_large, "skipped_unreadable": scan.skipped_unreadable,
        "truncated": scan.truncated, "at": now}),
    )
}

#[derive(Deserialize)]
struct VaultQuery {
    q: Option<String>,
    limit: Option<i64>,
}
/// Full-text search (FTS5) over synced vault notes; without `q`, the most recently changed notes.
async fn vault_search(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<VaultQuery>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    if let Err(e) = IntegrationRepository.get(&mut c, &id).await {
        return map_error(&e, &rid.0);
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 50);
    let rows: Result<Vec<(String, String, String, i64)>, _> =
        match q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(term) if term.len() <= 200 => {
                // Quote every term so user input can never be interpreted as FTS5 syntax.
                let m = term
                    .split_whitespace()
                    .map(|w| format!("\"{}\"", w.replace('"', "")))
                    .collect::<Vec<_>>()
                    .join(" ");
                sqlx::query_as(
                    "SELECT n.id, n.title, n.relative_path, n.updated_at FROM knowledge_notes n
                 JOIN knowledge_versions v ON v.id = n.current_version_id
                 JOIN knowledge_fts f ON f.note_id = n.id AND f.version_no = v.version_no
                 WHERE n.scope = 'obsidian' AND n.status = 'active' AND knowledge_fts MATCH ?1
                 ORDER BY rank LIMIT ?2",
                )
                .bind(m)
                .bind(limit)
                .fetch_all(&mut *c)
                .await
            }
            Some(_) => return rejected("q", "INVALID_VALUE", &rid.0),
            None => {
                sqlx::query_as(
                    "SELECT id, title, relative_path, updated_at FROM knowledge_notes
                 WHERE scope = 'obsidian' AND status = 'active' ORDER BY updated_at DESC LIMIT ?1",
                )
                .bind(limit)
                .fetch_all(&mut *c)
                .await
            }
        };
    match rows {
        Ok(r) => {
            let notes: Vec<Value> = r
                .into_iter()
                .map(|(id, title, path, at)| json!({"id": id, "title": title, "path": path, "updated_at": at}))
                .collect();
            (StatusCode::OK, Json(json!({"notes": notes}))).into_response()
        }
        Err(_) => rejected("q", "INVALID_VALUE", &rid.0),
    }
}

/// One synced note: current Markdown plus its content hash (the `expected_hash` a later write must present).
async fn vault_note(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path((id, note_id)): Path<(String, String)>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    if let Err(e) = IntegrationRepository.get(&mut c, &id).await {
        return map_error(&e, &rid.0);
    }
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT n.id, n.title, n.relative_path, v.markdown, v.digest FROM knowledge_notes n
         JOIN knowledge_versions v ON v.id = n.current_version_id
         WHERE n.id = ?1 AND n.scope = 'obsidian' AND n.status = 'active'",
    )
    .bind(&note_id)
    .fetch_optional(&mut *c)
    .await
    .unwrap_or(None);
    row.map_or_else(
        || fail(ErrorCode::NotFound, &rid.0),
        |(nid, title, path, markdown, hash)| {
            (StatusCode::OK, Json(json!({"id": nid, "title": title, "path": path, "markdown": markdown, "hash": hash}))).into_response()
        },
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultWriteInput {
    confirm: bool,
    path: String,
    markdown: String,
    expected_hash: Option<String>,
}
/// Owner-authorised write into a vault the owner opened as `read_write`. Create needs no `expected_hash`
/// (and refuses to overwrite); update needs the hash the owner last saw (409 on mismatch). The written file is
/// re-indexed so Crewbit's knowledge store matches the disk.
async fn vault_write(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<VaultWriteInput>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if !input.confirm {
        return rejected("confirm", "REQUIRED", &rid.0);
    }
    let (config, root) = match vault_ctx(&state, &rid.0, &id).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    if config["access"] != "read_write" {
        return rejected("access", "VAULT_READ_ONLY", &rid.0);
    }
    let (path, markdown, expected) = (
        input.path.clone(),
        input.markdown.clone(),
        input.expected_hash.clone(),
    );
    let root2 = root.clone();
    let written = tokio::task::spawn_blocking(move || {
        vault::write(&root2, &path, &markdown, expected.as_deref())
    })
    .await;
    let hash = match written {
        Ok(Ok(h)) => h,
        Ok(Err("CONFLICT")) => {
            return rejected_with(ErrorCode::Conflict, "expected_hash", "CONFLICT", &rid.0);
        }
        Ok(Err(code)) => return rejected("path", code, &rid.0),
        Err(_) => return fail(ErrorCode::InternalError, &rid.0),
    };
    // Re-index just this file (the scan is bounded; a single-file scan is simplest and exact).
    let rel = input.path.clone();
    let scan = tokio::task::spawn_blocking(move || {
        let mut s = vault::scan(&root);
        s.files.retain(|f| f.rel == rel);
        s.truncated = true; // a partial view must never mark other notes removed
        s
    })
    .await
    .unwrap_or_default();
    if let Ok(mut c) = state.auth.pool().acquire().await {
        let _ = vault_apply(&mut c, &scan, now_ms()).await;
    }
    (
        StatusCode::OK,
        Json(json!({"path": input.path, "hash": hash})),
    )
        .into_response()
}

/// After any successful mutating request the handler's transaction is committed; wake SSE subscribers.
async fn notify_after_commit(
    State(state): State<IntegrationRouteState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mutating = req.method() != axum::http::Method::GET;
    let res = next.run(req).await;
    if mutating && res.status().is_success() {
        let _ = state.wake.send(());
    }
    res
}

#[derive(Deserialize)]
struct EventsQuery {
    topics: Option<String>,
}
const SSE_TOPIC: &str = "integration.state";

/// `GET /api/v1/events`: server-sent integration status changes. Authenticated, same-origin only, replays from
/// `Last-Event-ID` out of the durable events table, driven by a wake-up channel (no polling), at most
/// `MAX_STREAMS` concurrent subscribers, 15 s heartbeat. Payloads carry no secrets or configuration.
async fn events(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<EventsQuery>,
) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    // Browsers attach Origin to cross-origin EventSource requests; refuse any that is not this host.
    if let Some(origin) = headers.get("origin").and_then(|v| v.to_str().ok()) {
        let host = headers
            .get("host")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if origin.split_once("://").map(|(_, h)| h) != Some(host) {
            return fail(ErrorCode::Forbidden, &rid.0);
        }
    }
    if q.topics
        .as_deref()
        .is_some_and(|t| !t.split(',').any(|x| x.trim() == SSE_TOPIC))
    {
        return rejected("topics", "UNSUPPORTED_TOPIC", &rid.0);
    }
    let Ok(permit) = state.streams.clone().try_acquire_owned() else {
        return problem_response(
            AuthProblem::new(ErrorCode::TooManyRequests, &rid.0).with_retry_after(5),
        );
    };
    let pool = state.auth.pool().clone();
    let last = match headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
    {
        Some(n) => n.max(0),
        None => match pool.acquire().await {
            Ok(mut c) => EventsRepository.latest_sequence(&mut c).await.unwrap_or(0),
            Err(_) => return fail(ErrorCode::InternalError, &rid.0),
        },
    };
    let wake = state.wake.subscribe();
    let stream = futures_util::stream::unfold(
        (permit, std::collections::VecDeque::new(), wake, last),
        move |(permit, mut pending, mut wake, mut last): (
            _,
            std::collections::VecDeque<Event>,
            _,
            i64,
        )| {
            let pool = pool.clone();
            async move {
                loop {
                    if let Some(ev) = pending.pop_front() {
                        return Some((
                            Ok::<_, std::convert::Infallible>(ev),
                            (permit, pending, wake, last),
                        ));
                    }
                    if let Ok(mut c) = pool.acquire().await
                        && let Ok(rows) = EventsRepository
                            .replay(&mut c, last, Some(SSE_TOPIC), 100)
                            .await
                    {
                        for e in rows {
                            last = last.max(e.sequence);
                            let body = json!({"v": 1, "seq": e.sequence, "ts": e.occurred_at, "entity_id": e.entity_id,
                                "project_id": e.project_id, "payload": e.redacted_payload});
                            if let Ok(ev) = Event::default()
                                .id(e.sequence.to_string())
                                .event(e.topic)
                                .json_data(body)
                            {
                                pending.push_back(ev);
                            }
                        }
                    }
                    if !pending.is_empty() {
                        continue;
                    }
                    // Nothing new: sleep until a committed change wakes us (`KeepAlive` sends the heartbeat comments).
                    if matches!(
                        wake.recv().await,
                        Err(tokio::sync::broadcast::error::RecvError::Closed)
                    ) {
                        return None;
                    }
                }
            }
        },
    );
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(std::time::Duration::from_secs(15))
                .text("hb"),
        )
        .into_response()
}
