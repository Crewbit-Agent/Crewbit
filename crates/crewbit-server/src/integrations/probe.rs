//! Bounded, owner-initiated probes. Each probe reports *tiers* (installed / authentication / connectivity /
//! capability) instead of one health bit, and `execution_ready` is never claimed: no probe runs an agent task
//! or an inference request.
use super::catalog::Class;
use crate::outbound::{self, OutError};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Outcome {
    pub status: &'static str,
    pub version: Option<String>,
    pub error: Option<&'static str>,
    pub caps: Vec<&'static str>,
    pub details: Value,
}
pub(super) fn tiers(installed: impl Into<Value>, auth: &str, conn: &str, cap: &str) -> Value {
    json!({"installed": installed.into(), "authentication": auth, "connectivity": conn, "capability": cap, "execution_ready": false})
}
pub(super) const fn failed(error: &'static str, details: Value) -> Outcome {
    Outcome {
        status: "unavailable",
        version: None,
        error: Some(error),
        caps: vec![],
        details,
    }
}
pub struct Input {
    pub net: Arc<outbound::Client>,
    pub kind: String,
    pub class: Class,
    pub config: Value,
    pub secret: Option<String>,
    pub search_path: Option<OsString>,
}

impl Input {
    /// Network policy for this instance: local only when the owner allowed it; an instance without a
    /// credential (owner-approved unauthenticated mode) may only reach private addresses.
    pub fn policy(&self) -> outbound::Policy {
        outbound::Policy {
            allow_local: self.config["allow_local"].as_bool().unwrap_or(false),
            private_only: self.secret.is_none(),
        }
    }
}

pub async fn run(i: Input) -> Outcome {
    match i.class {
        Class::Cli(bin) => {
            let path = i.search_path;
            tokio::task::spawn_blocking(move || cli(bin, path.as_deref()))
                .await
                .unwrap_or_else(|_| {
                    failed(
                        "PROBE_FAILED",
                        tiers(Value::Null, "unknown", "not_applicable", "unverified"),
                    )
                })
        }
        Class::Github => super::github::probe(&i).await,
        Class::Vault => tokio::task::spawn_blocking(move || vault(&i.config))
            .await
            .unwrap_or_else(|_| failed("PROBE_FAILED", json!({"execution_ready": false}))),
        Class::Provider => provider(&i).await,
        Class::Hermes => hermes(&i).await,
        Class::Mcp => mcp(&i).await,
        Class::HttpAdapter => adapter(&i).await,
        Class::Webhook => webhook(&i).await,
        Class::Telegram => super::notify::telegram(&i).await,
        Class::Discord => super::notify::discord(&i).await,
        Class::Email => super::notify::email(&i).await,
    }
}

/// Run a fixed command with a cleared environment, no stdin, a time limit and capped stdout.
pub(super) fn exec(
    binary: &str,
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    extra_env: &[(&str, OsString)],
) -> Result<String, &'static str> {
    exec_in(binary, args, path, extra_env, Duration::from_secs(3), None)
}
fn exec_in(
    binary: &str,
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    extra_env: &[(&str, OsString)],
    limit: Duration,
    cwd: Option<&std::path::Path>,
) -> Result<String, &'static str> {
    run_cmd(
        binary,
        args,
        path,
        extra_env,
        limit,
        cwd,
        None,
        16 * 1024,
        false,
    )
}
/// `gh api` with the HTTP status of a refusal classified from its stderr (never returned or logged).
pub(super) fn exec_gh(
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    extra_env: &[(&str, OsString)],
    stdin: Option<Vec<u8>>,
) -> Result<String, &'static str> {
    run_cmd(
        "gh",
        args,
        path,
        extra_env,
        Duration::from_secs(30),
        None,
        stdin,
        1024 * 1024,
        true,
    )
}
/// Like `exec_in`, but classifies an expired/rejected CLI login from stderr (never returned or logged).
fn exec_in_auth(
    binary: &str,
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    extra_env: &[(&str, OsString)],
    limit: Duration,
    cwd: Option<&std::path::Path>,
) -> Result<String, &'static str> {
    run_cmd(
        binary,
        args,
        path,
        extra_env,
        limit,
        cwd,
        None,
        16 * 1024,
        true,
    )
}
/// Stderr phrases the supported CLIs print when the stored login was rejected or can no longer be refreshed.
fn looks_unauthenticated(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    [
        "could not be refreshed",
        "sign in again",
        "log in again",
        "unauthorized (401)",
        "401 unauthorized",
        "invalid api key",
        "not logged in",
        "please run /login",
        "authentication_error",
    ]
    .iter()
    .any(|m| s.contains(m))
}
/// `gh: <message> (HTTP 404)` is how the GitHub CLI reports an API refusal.
fn gh_http_status(stderr: &str) -> Option<&'static str> {
    [
        ("(HTTP 401)", "AUTH_FAILED"),
        ("(HTTP 403)", "FORBIDDEN"),
        ("(HTTP 404)", "NOT_FOUND"),
        ("(HTTP 422)", "VALIDATION_FAILED"),
        ("(HTTP 429)", "RATE_LIMITED"),
    ]
    .into_iter()
    .find_map(|(marker, code)| stderr.contains(marker).then_some(code))
}
#[allow(clippy::too_many_arguments)]
fn run_cmd(
    binary: &str,
    args: &[&str],
    path: Option<&std::ffi::OsStr>,
    extra_env: &[(&str, OsString)],
    limit: Duration,
    cwd: Option<&std::path::Path>,
    stdin: Option<Vec<u8>>,
    cap: u64,
    classify_auth: bool,
) -> Result<String, &'static str> {
    let mut cmd = Command::new(binary);
    cmd.args(args)
        .env_clear()
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(if classify_auth {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    if let Some(p) = path {
        cmd.env("PATH", p);
    }
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("BINARY_NOT_FOUND"),
        Err(_) => return Err("PROBE_FAILED"),
    };
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // Small, bounded request bodies only; the pipe is closed (dropped) right after writing.
        let _ = std::io::Write::write_all(&mut pipe, &data);
    }
    // Drain stdout on a thread so a chatty child can never block on a full pipe; the cap bounds memory.
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(s) = stdout.as_mut() {
            let mut buf = Vec::new();
            let _ = s.by_ref().take(cap).read_to_end(&mut buf);
            out = String::from_utf8_lossy(&buf).into_owned();
            let _ = std::io::copy(s, &mut std::io::sink());
        }
        out
    });
    let mut stderr = child.stderr.take();
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.by_ref().take(64 * 1024).read_to_end(&mut buf);
            let _ = std::io::copy(s, &mut std::io::sink());
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("PROBE_TIMEOUT");
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    let err_text = err_reader.join().unwrap_or_default();
    if !status.success() {
        if classify_auth
            && binary == "gh"
            && let Some(code) = gh_http_status(&err_text)
        {
            return Err(code);
        }
        if classify_auth && looks_unauthenticated(&err_text) {
            return Err("EXECUTION_AUTH_FAILED");
        }
        return Err("PROBE_FAILED");
    }
    Ok(out)
}
/// Directories the CLI itself needs to find the owner's existing session. Credentials are never forwarded.
pub(super) fn session_env() -> Vec<(&'static str, OsString)> {
    [
        "HOME",
        // macOS keychain-backed CLI logins (Claude Code) look the account up by user name.
        "USER",
        "LOGNAME",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
    ]
    .iter()
    .filter_map(|k| std::env::var_os(k).map(|v| (*k, v)))
    .collect()
}
pub(super) fn visible(s: &str, max: usize) -> String {
    s.lines()
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Installed = the binary answers `--version`. Authentication is verified only where the CLI documents a
/// status command (codex, claude); never inferred otherwise. Neither proves execution readiness.
fn cli(binary: &str, path: Option<&std::ffi::OsStr>) -> Outcome {
    let version = match exec(binary, &["--version"], path, &[]) {
        Ok(out) => visible(&out, 64),
        Err(e) => {
            return failed(
                e,
                tiers(
                    json!(e != "BINARY_NOT_FOUND"),
                    "unknown",
                    "not_applicable",
                    "unverified",
                ),
            );
        }
    };
    let env = session_env();
    let auth = match binary {
        "codex" => Some(exec("codex", &["login", "status"], path, &env).map(|_| true)),
        "claude" => Some(exec("claude", &["auth", "status"], path, &env).map(|out| {
            serde_json::from_str::<Value>(&out).map_or(true, |v| v["loggedIn"] != false)
        })),
        _ => None,
    };
    let version = Some(version).filter(|v| !v.is_empty());
    match auth {
        None => Outcome {
            status: "detected",
            version,
            error: None,
            caps: vec!["cli_detected"],
            details: tiers(json!(true), "unverified", "not_applicable", "unverified"),
        },
        Some(Ok(true)) => Outcome {
            status: "connected",
            version,
            error: None,
            caps: vec!["cli_detected", "authenticated"],
            details: tiers(json!(true), "verified", "not_applicable", "unverified"),
        },
        Some(Ok(false) | Err("PROBE_FAILED")) => Outcome {
            version,
            ..failed(
                "AUTH_REQUIRED",
                tiers(json!(true), "rejected", "not_applicable", "unverified"),
            )
        },
        // The status command itself could not run (timeout): installed, authentication unknown.
        Some(Err(_)) => Outcome {
            status: "detected",
            version,
            error: None,
            caps: vec!["cli_detected"],
            details: tiers(json!(true), "unknown", "not_applicable", "unverified"),
        },
    }
}

const SMOKE_PROMPT: &str = "Reply with exactly this text and nothing else: CREWBIT_SMOKE_OK";
const SMOKE_MARKER: &str = "CREWBIT_SMOKE_OK";

/// One owner-authorised smoke task in an empty temporary directory: fixed executable and structured
/// arguments, no configuration-supplied commands, 120 s limit, output capped. Read-only/plan modes only.
fn smoke_cli(binary: &str, path: Option<&std::ffi::OsStr>) -> Result<(), &'static str> {
    let dir = std::env::temp_dir().join(format!("crewbit-smoke-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir).map_err(|_| "EXECUTION_FAILED")?;
    let dir_s = dir.to_string_lossy().into_owned();
    let args: Vec<&str> = match binary {
        "codex" => vec![
            "exec",
            "--sandbox",
            "read-only",
            "--skip-git-repo-check",
            "--ephemeral",
            "-C",
            &dir_s,
            SMOKE_PROMPT,
        ],
        "claude" => vec![
            "-p",
            SMOKE_PROMPT,
            "--output-format",
            "json",
            "--no-session-persistence",
            "--permission-mode",
            "plan",
        ],
        "opencode" => vec!["run", SMOKE_PROMPT],
        _ => {
            let _ = std::fs::remove_dir(&dir);
            return Err("EXECUTION_UNSUPPORTED");
        }
    };
    let res = exec_in_auth(
        binary,
        &args,
        path,
        &session_env(),
        Duration::from_secs(120),
        Some(&dir),
    );
    let _ = std::fs::remove_dir_all(&dir);
    match res {
        Ok(out) if out.contains(SMOKE_MARKER) => Ok(()),
        Ok(_) | Err("PROBE_FAILED") => Err("EXECUTION_FAILED"),
        Err("PROBE_TIMEOUT") => Err("EXECUTION_TIMEOUT"),
        Err(e) => Err(e),
    }
}

/// Execution smoke for the Hermes API server: `POST /v1/runs`, poll `GET /v1/runs/{id}`, stop on timeout.
async fn smoke_run_api(i: &Input, prefix: &str) -> Result<(), &'static str> {
    let base = i.config["url"].as_str().unwrap_or("");
    let allow = i.policy();
    let mut h = vec![("Content-Type", "application/json".to_owned())];
    h.extend(bearer(i.secret.as_deref()));
    let body = json!({"input": SMOKE_PROMPT}).to_string();
    let created = i
        .net
        .request(
            "POST",
            &format!("{base}{prefix}/runs"),
            &refs(&h),
            Some(body.as_bytes()),
            allow,
        )
        .await
        .map_err(OutError::code)?;
    if created.status == 401 || created.status == 403 {
        return Err("AUTH_FAILED");
    }
    let id = serde_json::from_slice::<Value>(&created.body)
        .ok()
        .and_then(|v| v["run_id"].as_str().map(str::to_owned))
        .filter(|id| {
            created.status < 300
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .ok_or("EXECUTION_FAILED")?;
    let headers = refs(&h);
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let r = i
            .net
            .request(
                "GET",
                &format!("{base}{prefix}/runs/{id}"),
                &headers,
                None,
                allow,
            )
            .await
            .map_err(OutError::code)?;
        let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        match v["status"].as_str() {
            Some("completed") => {
                return if String::from_utf8_lossy(&r.body).contains(SMOKE_MARKER) {
                    Ok(())
                } else {
                    Err("EXECUTION_FAILED")
                };
            }
            Some("failed") if v["output"].as_str() == Some("runtime_auth_failed") => {
                return Err("EXECUTION_AUTH_FAILED");
            }
            Some("failed" | "cancelled" | "interrupted") => return Err("EXECUTION_FAILED"),
            _ => {}
        }
    }
    let _ = i
        .net
        .request(
            "POST",
            &format!("{base}{prefix}/runs/{id}/stop"),
            &headers,
            Some(b"{}"),
            allow,
        )
        .await;
    Err("EXECUTION_TIMEOUT")
}

/// Run the smoke task for a runtime that supports it.
pub async fn verify_execution(i: Input) -> Result<(), &'static str> {
    match i.class {
        Class::Cli(bin) => {
            let path = i.search_path;
            tokio::task::spawn_blocking(move || smoke_cli(bin, path.as_deref()))
                .await
                .unwrap_or(Err("EXECUTION_FAILED"))
        }
        Class::Hermes => smoke_run_api(&i, "/v1").await,
        Class::HttpAdapter => smoke_run_api(&i, "/crewbit/v1").await,
        _ => Err("EXECUTION_UNSUPPORTED"),
    }
}

fn vault(config: &Value) -> Outcome {
    let nope = |code| {
        failed(
            code,
            json!({"execution_ready": false, "authentication": "not_applicable", "connectivity": "not_applicable", "capability": "unverified"}),
        )
    };
    let Some(path) = config["path"].as_str() else {
        return nope("VAULT_NOT_CONFIGURED");
    };
    let Ok(real) = std::fs::canonicalize(path) else {
        return nope("VAULT_NOT_FOUND");
    };
    if !real.is_dir() {
        return nope("VAULT_NOT_FOUND");
    }
    if std::fs::read_dir(&real).is_err() {
        return nope("VAULT_ACCESS_DENIED");
    }
    let rw = config["access"] == "read_write";
    let writable = if rw {
        // Owner-consented write probe: one temporary file, always cleaned up.
        let probe = real.join(format!(".crewbit-probe-{}", uuid::Uuid::new_v4().simple()));
        let ok = std::fs::write(&probe, b"crewbit write probe").is_ok();
        let _ = std::fs::remove_file(&probe);
        if !ok {
            return nope("VAULT_WRITE_DENIED");
        }
        json!(true)
    } else {
        Value::Null
    };
    let mut d = tiers(json!(true), "not_applicable", "not_applicable", "verified");
    d["vault"] = json!({"name": real.file_name().map(|n| n.to_string_lossy().into_owned()), "access": config["access"], "writable": writable, "obsidian_marker": real.join(".obsidian").is_dir()});
    Outcome {
        status: "connected",
        version: None,
        error: None,
        caps: if rw {
            vec!["vault_read", "vault_write"]
        } else {
            vec!["vault_read"]
        },
        details: d,
    }
}

pub(super) fn out_err(e: OutError, auth: &str) -> Outcome {
    failed(e.code(), tiers(json!(true), auth, "failed", "unverified"))
}
pub(super) fn bearer(secret: Option<&str>) -> Vec<(&'static str, String)> {
    secret.map_or_else(Vec::new, |s| vec![("Authorization", format!("Bearer {s}"))])
}
pub(super) fn refs<'a>(h: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    h.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

#[allow(clippy::too_many_lines)]
/// Model-list path for a base URL: the version segment is never doubled (`…/v1` → `/models`, `…` → `/v1/models`).
/// The configured base has no trailing slash (normalised on save).
pub(super) fn models_path(base: &str) -> &'static str {
    if base.ends_with("/v1") {
        "/models"
    } else {
        "/v1/models"
    }
}

/// Upper bound of identifiers kept per instance (the rest are counted, flagged and still searchable upstream).
const MAX_STORED_MODELS: usize = 5000;
/// Longest identifier kept verbatim; longer ones are counted in `models_skipped`, never truncated.
const MAX_MODEL_ID: usize = 200;

#[derive(serde::Deserialize)]
struct Catalogue {
    data: Option<Vec<CatalogueEntry>>,
}
#[derive(serde::Deserialize)]
struct CatalogueEntry {
    id: Option<Value>,
}
struct ModelCatalogue {
    ids: Vec<String>,
    total: usize,
    skipped: usize,
}
impl ModelCatalogue {
    fn from_entries(entries: Vec<CatalogueEntry>) -> Self {
        let (mut ids, mut total, mut skipped) = (Vec::new(), 0, 0);
        for e in entries {
            match e.id {
                Some(Value::String(id)) if !id.is_empty() && id.len() <= MAX_MODEL_ID => {
                    total += 1;
                    if ids.len() < MAX_STORED_MODELS {
                        ids.push(id);
                    }
                }
                _ => skipped += 1,
            }
        }
        Self {
            ids,
            total,
            skipped,
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn provider(i: &Input) -> Outcome {
    let base = i.config["base_url"].as_str().unwrap_or("");
    let allow = i.policy();
    let manual: Vec<String> = i.config["models"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|m| m.as_str().map(str::to_owned))
            .collect()
    });
    let protocol = match i.kind.as_str() {
        "anthropic" => "anthropic",
        "openai" => "openai",
        _ => i.config["protocol"].as_str().unwrap_or("openai"),
    };
    let (path, mut headers) = if protocol == "anthropic" {
        let mut h = vec![("anthropic-version", "2023-06-01".to_owned())];
        if let Some(s) = &i.secret {
            h.push(("x-api-key", s.clone()));
        }
        (models_path(base), h)
    } else {
        (models_path(base), bearer(i.secret.as_deref()))
    };
    headers.push(("Accept", "application/json".to_owned()));
    let has_key = i.secret.is_some();
    // Model discovery only: a GET of the model list, never an inference request.
    let res = i
        .net
        .request_limited(
            "GET",
            &format!("{base}{path}"),
            &refs(&headers),
            None,
            allow,
            outbound::Limits::DISCOVERY,
        )
        .await;
    let mut d = tiers(
        json!(true),
        if has_key { "unverified" } else { "none" },
        "verified",
        "unverified",
    );
    d["protocol"] = json!(protocol);
    d["inference_verified"] = json!(false);
    d["manual_models"] = json!(manual);
    match res {
        Err(e) => {
            let mut o = out_err(e, if has_key { "unverified" } else { "none" });
            if matches!(e, OutError::TooLarge) {
                // The endpoint answered; only the size bound was hit. Say which bound and which operation.
                o.details["connectivity"] = json!("verified");
                o.details["operation"] = json!("model_discovery");
                o.details["response_limit_bytes"] = json!(outbound::Limits::DISCOVERY.max_body);
                o.details["response_exceeded"] = json!(true);
            }
            o
        }
        Ok(r) if r.status == 401 || r.status == 403 => {
            d["authentication"] = json!("rejected");
            failed("AUTH_FAILED", d)
        }
        Ok(r) if r.status == 200 => {
            // Typed, bounded parse: only `data[].id` is read (everything else in a large catalogue is skipped,
            // never persisted). Identifiers are kept exactly; nothing is silently dropped.
            let Ok(Catalogue {
                data: Some(entries),
            }) = serde_json::from_slice::<Catalogue>(&r.body)
            else {
                d["operation"] = json!("model_discovery");
                return failed("BAD_RESPONSE", d);
            };
            let catalogue = ModelCatalogue::from_entries(entries);
            d["models_total"] = json!(catalogue.total);
            if catalogue.skipped > 0 {
                d["models_skipped"] = json!(catalogue.skipped);
            }
            if catalogue.total > catalogue.ids.len() {
                d["models_truncated"] = json!(true);
            }
            let ids = catalogue.ids;
            if has_key {
                d["authentication"] = json!("verified");
            }
            d["capability"] = json!("discovery_only");
            d["models_discovered"] = json!(ids.len());
            d["models"] = json!(ids.iter().take(50).collect::<Vec<_>>());
            d["models_source"] = json!("discovered");
            // Transient: the caller moves the full list into `integration_models` before `details_json` is stored.
            d["models_all"] = json!(ids);
            Outcome {
                status: "connected",
                version: None,
                error: None,
                caps: vec!["model_discovery"],
                details: d,
            }
        }
        Ok(r) if r.status == 404 || r.status == 405 => {
            if manual.is_empty() {
                failed("DISCOVERY_UNSUPPORTED", d)
            } else {
                d["capability"] = json!("manual_models");
                d["discovery"] = json!("unsupported");
                d["models_source"] = json!("manual");
                d["models"] = json!(manual.iter().take(50).collect::<Vec<_>>());
                d["models_total"] = json!(manual.len());
                Outcome {
                    status: "connected",
                    version: None,
                    error: None,
                    caps: vec!["manual_models"],
                    details: d,
                }
            }
        }
        Ok(_) => failed("HTTP_ERROR", d),
    }
}

pub(super) fn rpc(id: u64, method: &str, params: &Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        .to_string()
        .into_bytes()
}
/// A JSON-RPC reply arrives as plain JSON or as a single SSE `data:` event.
pub(super) fn rpc_result(body: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(body).ok()?;
    let json = if text.trim_start().starts_with('{') {
        text.to_owned()
    } else {
        text.lines()
            .find_map(|l| l.strip_prefix("data:").map(|d| d.trim().to_owned()))?
    };
    let v: Value = serde_json::from_str(&json).ok()?;
    v.get("result").cloned()
}
#[allow(clippy::too_many_lines)]
async fn mcp(i: &Input) -> Outcome {
    let url = i.config["url"].as_str().unwrap_or("");
    let allow = i.policy();
    let has_key = i.secret.is_some();
    let base = |session: Option<&str>| {
        let mut h = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Accept", "application/json, text/event-stream".to_owned()),
        ];
        h.extend(bearer(i.secret.as_deref()));
        if let Some(s) = session {
            h.push(("Mcp-Session-Id", s.to_owned()));
        }
        h
    };
    let auth = if has_key { "unverified" } else { "none" };
    let init = rpc(
        1,
        "initialize",
        &json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "crewbit", "version": "0.1"}}),
    );
    let first = match i
        .net
        .request("POST", url, &refs(&base(None)), Some(&init), allow)
        .await
    {
        Ok(r) if r.status == 401 || r.status == 403 => {
            return failed(
                "AUTH_FAILED",
                tiers(json!(true), "rejected", "verified", "unverified"),
            );
        }
        Ok(r) if r.status == 200 => r,
        Ok(_) => {
            return failed(
                "HTTP_ERROR",
                tiers(json!(true), auth, "verified", "unverified"),
            );
        }
        Err(e) => return out_err(e, auth),
    };
    let Some(info) = rpc_result(&first.body) else {
        return failed(
            "BAD_RESPONSE",
            tiers(json!(true), auth, "verified", "unverified"),
        );
    };
    let session = first.session_id;
    let _ = i
        .net
        .request(
            "POST",
            url,
            &refs(&base(session.as_deref())),
            Some(
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
                    .to_string()
                    .as_bytes(),
            ),
            allow,
        )
        .await;
    let listed = i
        .net
        .request(
            "POST",
            url,
            &refs(&base(session.as_deref())),
            Some(&rpc(2, "tools/list", &json!({}))),
            allow,
        )
        .await;
    let tools: Vec<String> = listed
        .ok()
        .filter(|r| r.status == 200)
        .and_then(|r| rpc_result(&r.body))
        .and_then(|v| v["tools"].as_array().cloned())
        .map_or_else(Vec::new, |a| {
            a.iter()
                .filter_map(|t| {
                    t["name"]
                        .as_str()
                        .filter(|n| n.len() <= 80)
                        .map(str::to_owned)
                })
                .take(100)
                .collect()
        });
    let mut d = tiers(
        json!(true),
        if has_key { "verified" } else { "none" },
        "verified",
        if tools.is_empty() {
            "unverified"
        } else {
            "tools_listed"
        },
    );
    d["server"] = json!({"name": info["serverInfo"]["name"].as_str().map(|s| visible(s, 64)), "protocol": info["protocolVersion"].as_str().map(|s| visible(s, 16)),
        "capabilities": info["capabilities"].as_object().map_or_else(Vec::new, |o| o.keys().take(16).map(|k| visible(k, 32)).collect::<Vec<_>>())});
    d["tools"] = json!(tools);
    Outcome {
        status: "connected",
        version: info["serverInfo"]["version"]
            .as_str()
            .map(|s| visible(s, 32)),
        error: None,
        caps: if tools.is_empty() {
            vec!["mcp_initialize"]
        } else {
            vec!["mcp_initialize", "tools"]
        },
        details: d,
    }
}

/// Hermes Agent API server (documented surface only): `GET /health` (liveness, no auth), then an authenticated
/// `GET /v1/models` (proves the key) and `GET /v1/capabilities` (reported, not interpreted). It is an `OpenAI`-
/// compatible API *and* a run API; whether `/v1/runs` really executes work is only established by the smoke task.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
async fn hermes(i: &Input) -> Outcome {
    let base = i.config["url"].as_str().unwrap_or("");
    let allow = i.policy();
    let health = i
        .net
        .request(
            "GET",
            &format!("{base}/health"),
            &[("Accept", "application/json")],
            None,
            allow,
        )
        .await;
    let auth_state = if i.secret.is_some() {
        "unverified"
    } else {
        "none"
    };
    match health {
        Err(e) => return out_err(e, auth_state),
        Ok(r) if r.status != 200 => {
            return failed(
                "BAD_RESPONSE",
                tiers(json!(true), auth_state, "failed", "unverified"),
            );
        }
        Ok(_) => {}
    }
    let mut d = tiers(json!(true), auth_state, "verified", "unverified");
    d["api"] = json!({"health": true, "interface": "hermes_api_server", "runs": "unverified"});
    let Some(key) = i.secret.as_deref() else {
        // Explicitly authorised unauthenticated access: connected, but the security state says so.
        d["security"] = json!("unauthenticated_by_owner_choice");
        return Outcome {
            status: "connected",
            version: None,
            error: None,
            caps: vec!["hermes_api_server"],
            details: d,
        };
    };
    let h = bearer(Some(key));
    let models = i
        .net
        .request("GET", &format!("{base}/v1/models"), &refs(&h), None, allow)
        .await;
    match models {
        Err(e) => out_err(e, "unverified"),
        Ok(r) if r.status == 401 || r.status == 403 => {
            d["authentication"] = json!("rejected");
            failed("AUTH_FAILED", d)
        }
        Ok(r) if r.status == 200 => {
            d["authentication"] = json!("verified");
            let mut caps = vec!["hermes_api_server", "model_discovery"];
            let c = i
                .net
                .request(
                    "GET",
                    &format!("{base}/v1/capabilities"),
                    &refs(&h),
                    None,
                    allow,
                )
                .await;
            if c.is_ok_and(|c| c.status == 200) {
                caps.push("capabilities_endpoint");
                d["api"]["capabilities_endpoint"] = json!(true);
            }
            Outcome {
                status: "connected",
                version: None,
                error: None,
                caps,
                details: d,
            }
        }
        Ok(_) => failed("BAD_RESPONSE", d),
    }
}

/// Crewbit HTTP Agent Adapter contract v1 (owned by Crewbit): an authenticated
/// `GET {url}/crewbit/v1/capabilities` answering `{"protocol":"crewbit-agent-adapter/1","capabilities":[...]}`.
/// Only the known capability names are kept; the probe never dispatches work.
#[allow(clippy::many_single_char_names)]
async fn adapter(i: &Input) -> Outcome {
    const KNOWN: [&str; 6] = [
        "dispatch",
        "cancel",
        "status",
        "events",
        "checkpoint",
        "usage",
    ];
    let url = i.config["url"].as_str().unwrap_or("");
    let allow = i.policy();
    let auth = if i.secret.is_some() {
        "unverified"
    } else {
        "none"
    };
    let mut h = vec![("Accept", "application/json".to_owned())];
    h.extend(bearer(i.secret.as_deref()));
    match i
        .net
        .request(
            "GET",
            &format!("{url}/crewbit/v1/capabilities"),
            &refs(&h),
            None,
            allow,
        )
        .await
    {
        Ok(r) if r.status == 401 || r.status == 403 => failed(
            "AUTH_FAILED",
            tiers(json!(true), "rejected", "verified", "unverified"),
        ),
        Ok(r) if r.status == 200 => {
            let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
            if v["protocol"] != "crewbit-agent-adapter/1" {
                return failed(
                    "PROTOCOL_MISMATCH",
                    tiers(json!(true), auth, "verified", "unverified"),
                );
            }
            let caps: Vec<&'static str> = KNOWN
                .iter()
                .copied()
                .filter(|k| {
                    v["capabilities"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == k))
                })
                .collect();
            let mut d = tiers(
                json!(true),
                if i.secret.is_some() {
                    "verified"
                } else {
                    "none"
                },
                "verified",
                "verified",
            );
            d["protocol"] = json!("crewbit-agent-adapter/1");
            Outcome {
                status: "connected",
                version: None,
                error: None,
                caps,
                details: d,
            }
        }
        Ok(r) if r.status == 404 => failed(
            "PROTOCOL_MISMATCH",
            tiers(json!(true), auth, "verified", "unverified"),
        ),
        Ok(_) => failed(
            "HTTP_ERROR",
            tiers(json!(true), auth, "verified", "unverified"),
        ),
        Err(e) => out_err(e, auth),
    }
}

/// Sends exactly one clearly labelled test event; only an explicit owner `test`/`connect` triggers it.
async fn webhook(i: &Input) -> Outcome {
    let url = i.config["url"].as_str().unwrap_or("");
    let allow = i.policy();
    let mut h = vec![("Content-Type", "application/json".to_owned())];
    h.extend(bearer(i.secret.as_deref()));
    let body =
        json!({"type": "crewbit.test", "note": "Connectivity test sent by the workspace owner."})
            .to_string();
    match i
        .net
        .request("POST", url, &refs(&h), Some(body.as_bytes()), allow)
        .await
    {
        Ok(r) if (200..300).contains(&r.status) => Outcome {
            status: "connected",
            version: None,
            error: None,
            caps: vec!["test_event_delivered"],
            details: tiers(json!(true), "none", "verified", "delivery_tested"),
        },
        Ok(r) if r.status == 401 || r.status == 403 => failed(
            "AUTH_FAILED",
            tiers(json!(true), "rejected", "verified", "unverified"),
        ),
        Ok(_) => failed(
            "HTTP_ERROR",
            tiers(json!(true), "none", "verified", "unverified"),
        ),
        Err(e) => out_err(e, "none"),
    }
}

#[cfg(test)]
mod models_path_tests {
    use super::models_path;

    #[test]
    fn the_version_segment_is_never_doubled() {
        assert_eq!(
            format!(
                "{}{}",
                "https://router.example/v1",
                models_path("https://router.example/v1")
            ),
            "https://router.example/v1/models"
        );
        assert_eq!(
            format!(
                "{}{}",
                "https://router.example",
                models_path("https://router.example")
            ),
            "https://router.example/v1/models"
        );
    }

    #[test]
    fn model_discovery_path_never_doubles_v1_for_equivalent_base_urls() {
        for base in ["https://r.example", "https://r.example/v1"] {
            // the saved base has no trailing slash (normalised on save)
            assert_eq!(
                format!("{base}{}", models_path(base)),
                "https://r.example/v1/models"
            );
        }
        assert_eq!(
            format!(
                "https://r.example/anthropic{}",
                models_path("https://r.example/anthropic")
            ),
            "https://r.example/anthropic/v1/models"
        );
    }
}
