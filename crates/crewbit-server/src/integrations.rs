//! Owner-only optional integration registry (T20).
//!
//! Routes: list, create, connect, test, reconnect, disable, delete. Disabled integrations are never probed; unsupported kinds are rejected; no credential
//! material is accepted or stored (protected secrets need the AEAD dependency CR, so
//! `rotate-secret` answers `SECRET_STORE_UNAVAILABLE`).
use crate::app::RequestId;
use crate::auth::routes::{csrf_header, problem_response, session_cookie};
use crate::auth::service::{AuthProblem, AuthState, now_ms};
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use crewbit_core::{ErrorCode, FieldError};
use crewbit_store::{
    EventsRepository, IntegrationRepository, IntegrationRow, StoreError, repo::OWNER_ID,
};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct IntegrationRouteState {
    pub auth: Arc<AuthState>,
    /// Directories searched for runtime CLIs (defaults to the process `PATH`).
    pub search_path: Option<OsString>,
}

#[derive(Clone, Copy)]
enum Support {
    /// Probed locally with `<binary> --version`; no credential involved.
    Cli(&'static str),
    Unsupported(&'static str),
}
const SECRET: &str = "SECRET_STORE_REQUIRED";
const LATER: &str = "NOT_IMPLEMENTED";
/// Every optional integration the Integrations page lists (native Markdown and in-app stay core).
const CATALOG: &[(&str, Support)] = &[
    ("hermes", Support::Unsupported(LATER)),
    ("open_code", Support::Cli("opencode")),
    ("codex", Support::Cli("codex")),
    ("claude_code", Support::Cli("claude")),
    ("adapter", Support::Unsupported(LATER)),
    ("anthropic", Support::Unsupported(SECRET)),
    ("openai", Support::Unsupported(SECRET)),
    ("custom-model", Support::Unsupported(SECRET)),
    ("mcp", Support::Unsupported(LATER)),
    ("github", Support::Unsupported(SECRET)),
    ("obsidian", Support::Unsupported(LATER)),
    ("email", Support::Unsupported(SECRET)),
    ("telegram", Support::Unsupported(SECRET)),
    ("discord", Support::Unsupported(SECRET)),
    ("webhooks", Support::Unsupported(SECRET)),
];
fn lookup(kind: &str) -> Option<Support> {
    CATALOG.iter().find(|(k, _)| *k == kind).map(|(_, s)| *s)
}

#[derive(Serialize)]
pub struct IntegrationView {
    kind: String,
    supported: bool,
    unsupported_reason: Option<&'static str>,
    enabled: bool,
    /// `not_configured` (no row), `disabled`, `unknown`, `connected` or `unavailable`.
    status: String,
    observed_version: Option<String>,
    error_code: Option<String>,
    last_probe_at: Option<i64>,
    config_revision: i64,
    capabilities: Vec<String>,
}
fn view(kind: &str, support: Support, row: Option<&IntegrationRow>) -> IntegrationView {
    let (supported, reason) = match support {
        Support::Cli(_) => (true, None),
        Support::Unsupported(r) => (false, Some(r)),
    };
    IntegrationView {
        kind: kind.into(),
        supported,
        unsupported_reason: reason,
        enabled: row.is_some_and(|r| r.enabled == 1),
        status: row.map_or("not_configured", |r| r.status.as_str()).into(),
        observed_version: row.and_then(|r| r.observed_version.clone()),
        error_code: row.and_then(|r| r.error_code.clone()),
        last_probe_at: row.and_then(|r| r.last_probe_at),
        config_revision: row.map_or(0, |r| r.config_revision),
        capabilities: row
            .and_then(|r| serde_json::from_str(&r.capabilities_json).ok())
            .unwrap_or_default(),
    }
}
#[derive(Serialize)]
struct List {
    items: Vec<IntegrationView>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateInput {
    kind: String,
}

fn fail(code: ErrorCode, id: &str) -> Response {
    problem_response(AuthProblem::new(code, id))
}
fn rejected(field: &str, code: &str, id: &str) -> Response {
    problem_response(
        AuthProblem::new(ErrorCode::InvalidRequest, id).with_field_errors(vec![FieldError {
            field: field.into(),
            code: code.into(),
            message: "This integration request is not supported.".into(),
        }]),
    )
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
    Router::new()
        .route(
            "/api/v1/integrations",
            axum::routing::get(list).post(create),
        )
        .route(
            "/api/v1/integrations/{kind}",
            axum::routing::get(show).delete(remove),
        )
        .route(
            "/api/v1/integrations/{kind}/test",
            axum::routing::post(test),
        )
        .route(
            "/api/v1/integrations/{kind}/connect",
            axum::routing::post(connect),
        )
        .route(
            "/api/v1/integrations/{kind}/reconnect",
            axum::routing::post(reconnect),
        )
        .route(
            "/api/v1/integrations/{kind}/disable",
            axum::routing::post(disable),
        )
        .route(
            "/api/v1/integrations/{kind}/rotate-secret",
            axum::routing::post(rotate_secret),
        )
        .with_state(state)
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
    match IntegrationRepository.list(&mut c).await {
        Ok(rows) => Json(List {
            items: CATALOG
                .iter()
                .map(|(k, s)| view(k, *s, rows.iter().find(|r| r.kind == *k)))
                .collect(),
        })
        .into_response(),
        Err(e) => map_error(&e, &rid.0),
    }
}
async fn show(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(kind): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, false).await {
        return r;
    }
    let Some(support) = lookup(&kind) else {
        return fail(ErrorCode::NotFound, &rid.0);
    };
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository.get(&mut c, &kind).await {
        Ok(row) => Json(view(&kind, support, Some(&row))).into_response(),
        Err(StoreError::NotFound(_)) => Json(view(&kind, support, None)).into_response(),
        Err(e) => map_error(&e, &rid.0),
    }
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
    let support = match lookup(&input.kind) {
        None => return rejected("kind", "UNKNOWN_INTEGRATION", &rid.0),
        Some(Support::Unsupported(reason)) => return rejected("kind", reason, &rid.0),
        Some(s) => s,
    };
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository
        .create(&mut c, &input.kind, now_ms())
        .await
    {
        Ok(row) => {
            audit(&mut c, "create", &row, &rid.0).await;
            (
                StatusCode::CREATED,
                Json(view(&input.kind, support, Some(&row))),
            )
                .into_response()
        }
        Err(e) => map_error(&e, &rid.0),
    }
}
async fn remove(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(kind): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository.delete(&mut c, &kind).await {
        Ok(()) => {
            let _ = EventsRepository
                .append_audit(
                    &mut c,
                    "owner",
                    &OWNER_ID.to_string(),
                    "integrations",
                    "integration.delete",
                    Some(&kind),
                    "ok",
                    None,
                    &rid.0,
                    now_ms(),
                )
                .await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => map_error(&e, &rid.0),
    }
}
async fn audit(
    c: &mut sqlx::sqlite::SqliteConnection,
    action: &str,
    row: &IntegrationRow,
    rid: &str,
) {
    let diff = serde_json::json!({"enabled": row.enabled == 1, "status": row.status, "revision": row.config_revision, "error_code": row.error_code});
    let _ = EventsRepository
        .append_audit(
            c,
            "owner",
            &OWNER_ID.to_string(),
            "integrations",
            &format!("integration.{action}"),
            Some(&row.kind),
            "ok",
            Some(&diff),
            rid,
            now_ms(),
        )
        .await;
}

/// Enable (when asked) and probe once. A disabled row is never probed.
async fn run(
    state: &IntegrationRouteState,
    rid: &str,
    kind: &str,
    action: &str,
    enable_first: bool,
) -> Response {
    let Some(Support::Cli(bin)) = lookup(kind) else {
        return match lookup(kind) {
            None => fail(ErrorCode::NotFound, rid),
            Some(Support::Unsupported(r)) => rejected("kind", r, rid),
            Some(Support::Cli(_)) => unreachable!(),
        };
    };
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, rid);
    };
    let repo = IntegrationRepository;
    let mut row = match repo.get(&mut c, kind).await {
        Ok(r) => r,
        Err(StoreError::NotFound(_)) if enable_first && action == "connect" => {
            match repo.create(&mut c, kind, now_ms()).await {
                Ok(r) => r,
                Err(e) => return map_error(&e, rid),
            }
        }
        Err(e) => return map_error(&e, rid),
    };
    if enable_first && (row.enabled == 0 || action == "reconnect") {
        row = match repo.set_enabled(&mut c, kind, true, now_ms()).await {
            Ok(r) => r,
            Err(e) => return map_error(&e, rid),
        };
    }
    if row.enabled == 0 {
        // disabled: refuse without touching the runtime
        return fail(ErrorCode::Conflict, rid);
    }
    let (revision, path) = (row.config_revision, state.search_path.clone());
    let probe = tokio::task::spawn_blocking(move || probe_cli(bin, path.as_deref())).await;
    let Ok(probe) = probe else {
        return fail(ErrorCode::InternalError, rid);
    };
    let caps = if probe.error.is_none() {
        "[\"cli_available\"]"
    } else {
        "[]"
    };
    match repo
        .record_probe(
            &mut c,
            kind,
            revision,
            if probe.error.is_none() {
                "connected"
            } else {
                "unavailable"
            },
            probe.version.as_deref(),
            probe.error,
            caps,
            now_ms(),
        )
        .await
    {
        Ok(row) => {
            audit(&mut c, action, &row, rid).await;
            Json(view(kind, Support::Cli(bin), Some(&row))).into_response()
        }
        Err(e) => map_error(&e, rid), // disabled/changed while probing: result discarded
    }
}
macro_rules! lifecycle {
    ($name:ident, $action:literal, $enable:literal) => {
        async fn $name(
            State(state): State<IntegrationRouteState>,
            Extension(rid): Extension<RequestId>,
            headers: HeaderMap,
            Path(kind): Path<String>,
        ) -> Response {
            if let Err(r) = guard(&state, &headers, &rid.0, true).await {
                return r;
            }
            run(&state, &rid.0, &kind, $action, $enable).await
        }
    };
}
lifecycle!(test, "test", false);
lifecycle!(connect, "connect", true);
lifecycle!(reconnect, "reconnect", true);

async fn disable(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(kind): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    let Some(support) = lookup(&kind) else {
        return fail(ErrorCode::NotFound, &rid.0);
    };
    let Ok(mut c) = state.auth.pool().acquire().await else {
        return fail(ErrorCode::InternalError, &rid.0);
    };
    match IntegrationRepository
        .set_enabled(&mut c, &kind, false, now_ms())
        .await
    {
        Ok(row) => {
            audit(&mut c, "disable", &row, &rid.0).await;
            Json(view(&kind, support, Some(&row))).into_response()
        }
        Err(e) => map_error(&e, &rid.0),
    }
}
/// Credentials are never accepted until the protected secret store exists; the body is not read.
async fn rotate_secret(
    State(state): State<IntegrationRouteState>,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    Path(kind): Path<String>,
) -> Response {
    if let Err(r) = guard(&state, &headers, &rid.0, true).await {
        return r;
    }
    if lookup(&kind).is_none() {
        return fail(ErrorCode::NotFound, &rid.0);
    }
    rejected("secret", "SECRET_STORE_UNAVAILABLE", &rid.0)
}

struct Probe {
    version: Option<String>,
    error: Option<&'static str>,
}
/// `<binary> --version` with a cleared environment (except `PATH`), no stdin, 3 s limit, output capped.
fn probe_cli(binary: &str, path: Option<&std::ffi::OsStr>) -> Probe {
    let fail = |error| Probe {
        version: None,
        error: Some(error),
    };
    let mut cmd = Command::new(binary);
    cmd.arg("--version")
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(p) = path {
        cmd.env("PATH", p);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return fail("BINARY_NOT_FOUND"),
        Err(_) => return fail("PROBE_FAILED"),
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return fail("PROBE_TIMEOUT");
            }
        }
    };
    if !status.success() {
        return fail("PROBE_FAILED");
    }
    let mut out = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.by_ref().take(4096).read_to_string(&mut out);
    }
    let version: String = out
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_graphic_or_space)
        .take(64)
        .collect();
    Probe {
        version: Some(version.trim().to_owned()).filter(|v| !v.is_empty()),
        error: None,
    }
}
trait AsciiVisible {
    fn is_ascii_graphic_or_space(&self) -> bool;
}
impl AsciiVisible for char {
    fn is_ascii_graphic_or_space(&self) -> bool {
        self.is_ascii_graphic() || *self == ' '
    }
}
