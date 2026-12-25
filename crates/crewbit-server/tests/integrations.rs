//! T20 over the real router: auth/CSRF, capability deny, tiered probes against fake CLIs and mock HTTP
//! endpoints, encrypted credentials, backoff, fencing and persistence. No real credentials or networks.
use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_integration_options;
use crewbit_server::integrations::IntegrationOptions;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple 26";
const SECRET: &str = "sk-test-SECRET-123";
type Seen = Arc<Mutex<Vec<String>>>;

struct Harness {
    app: axum::Router,
    cookie: String,
    csrf: String,
    dir: std::path::PathBuf,
    pool: sqlx::SqlitePool,
    config: Config,
    _tmp: tempfile::TempDir,
}

async fn json_of(r: axum::response::Response) -> Value {
    let b = r.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&b).unwrap_or(Value::Null)
}
fn script(path: &std::path::Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}
fn build(config: &Config, pool: sqlx::SqlitePool, bin: &std::path::Path) -> axum::Router {
    let mut o = IntegrationOptions::new(config.master_key_file.clone());
    o.search_path = Some(bin.as_os_str().to_owned());
    o.backoff_ms = (150, 1200);
    build_app_with_integration_options(config, pool, o).layer(
        axum::extract::connect_info::MockConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            1234,
        ))),
    )
}
async fn harness() -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let bin = dir.join("bin");
    std::fs::create_dir(&bin).unwrap();
    script(
        &bin.join("codex"),
        &format!(
            "case \"$1\" in\n--version) echo run >> {}; echo 'codex-cli 9.9.9';;\nlogin) echo 'Logged in using ChatGPT';;\nexec) echo CREWBIT_SMOKE_OK;;\nesac",
            dir.join("runs.log").display()
        ),
    );
    script(
        &bin.join("gh"),
        "echo '{\"login\":\"octo-bot\",\"id\":42,\"type\":\"User\"}'",
    );
    let pool = crewbit_store::StoreOptions {
        database_path: dir.join("t.sqlite"),
        ..crewbit_store::StoreOptions::default()
    }
    .open()
    .await
    .unwrap();
    let mut config = Config::from_lookup(|_| None).unwrap();
    config.web_dir = dir.clone();
    config.data_dir = dir.clone();
    config.master_key_file = dir.join("master.key");
    config.bootstrap_enabled = true;
    let app = build(&config, pool.clone(), &bin);
    let req = |uri: &str| {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(json!({"password": PASSWORD}).to_string()))
            .unwrap()
    };
    app.clone()
        .oneshot(req("/api/v1/auth/setup"))
        .await
        .unwrap();
    let r = app
        .clone()
        .oneshot(req("/api/v1/auth/login"))
        .await
        .unwrap();
    let cookie = r.headers()[SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf = json_of(r).await["csrf_token"].as_str().unwrap().to_owned();
    Harness {
        app,
        cookie,
        csrf,
        dir,
        pool,
        config,
        _tmp: tmp,
    }
}
impl Harness {
    async fn call(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        csrf: bool,
        cookie: bool,
    ) -> (StatusCode, Value) {
        let mut b = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if cookie {
            b = b.header(COOKIE, &self.cookie);
        }
        if csrf {
            b = b.header("x-csrf-token", &self.csrf);
        }
        let r = self
            .app
            .clone()
            .oneshot(
                b.body(body.map_or_else(Body::empty, |v| Body::from(v.to_string())))
                    .unwrap(),
            )
            .await
            .unwrap();
        (r.status(), json_of(r).await)
    }
    async fn ok(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call(method, uri, body, true, true).await
    }
    async fn get(&self, uri: &str) -> Value {
        self.call("GET", uri, None, false, true).await.1
    }
    async fn get_one(&self, id: &str) -> (StatusCode, Value) {
        self.call(
            "GET",
            &format!("/api/v1/integrations/{id}"),
            None,
            false,
            true,
        )
        .await
    }
    fn runs(&self) -> usize {
        std::fs::read_to_string(self.dir.join("runs.log")).map_or(0, |s| s.lines().count())
    }
    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}
fn fail_code(v: &Value) -> Option<&str> {
    v["field_errors"][0]["code"].as_str()
}

/// Mock HTTP endpoint: records each raw request and answers via `reply(request_text) -> raw response`.
async fn mock(reply: fn(&str) -> String) -> (u16, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: Seen = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16384];
                let mut n = 0;
                loop {
                    let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                    n += k;
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let done = text.split_once("\r\n\r\n").is_some_and(|(h, b)| {
                        h.lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .is_none_or(|len| b.len() >= len)
                    });
                    if k == 0 || done {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let out = reply(&text);
                log.lock().unwrap().push(text);
                let _ = s.write_all(out.as_bytes()).await;
            });
        }
    });
    (port, seen)
}
fn http(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
fn models_ok(_: &str) -> String {
    http("200 OK", r#"{"data":[{"id":"gpt-x"},{"id":"gpt-y"}]}"#)
}
fn conforms(schema: &str, value: &Value) {
    let mut doc: Value =
        serde_json::from_str(include_str!("../../../contracts/openapi.json")).unwrap();
    doc["$ref"] = json!(format!("#/components/schemas/{schema}"));
    jsonschema::validator_for(&doc)
        .unwrap()
        .validate(value)
        .unwrap_or_else(|e| panic!("{schema}: {e}"));
}
fn openai(port: u16, allow: bool) -> Value {
    json!({"kind":"openai","name":"Local gateway","config":{"base_url":format!("http://127.0.0.1:{port}/v1"),"allow_local":allow},"secret":SECRET})
}

#[tokio::test]
async fn owner_session_and_csrf_are_required() {
    let h = harness().await;
    assert_eq!(
        h.call("GET", "/api/v1/integrations", None, false, false)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    for (m, u, b) in [
        (
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
        ),
        ("POST", "/api/v1/integrations/codex/connect", None),
        (
            "POST",
            "/api/v1/integrations/codex/rotate-secret",
            Some(json!({"secret":"x"})),
        ),
        ("DELETE", "/api/v1/integrations/codex/secret", None),
        (
            "PATCH",
            "/api/v1/integrations/codex",
            Some(json!({"config_revision":1})),
        ),
    ] {
        assert_eq!(
            h.call(m, u, b, false, true).await.0,
            StatusCode::FORBIDDEN,
            "{m} {u}"
        );
    }
    assert_eq!(h.runs(), 0);
}

#[tokio::test]
async fn catalog_denies_unsupported_and_invalid_requests() {
    let h = harness().await;
    let v = h.get("/api/v1/integrations").await;
    conforms("IntegrationList", &v);
    assert_eq!(v["kinds"].as_array().unwrap().len(), 15);
    assert!(
        v["items"].as_array().unwrap().is_empty(),
        "clean start has no integrations"
    );
    for (body, code) in [
        (json!({"kind":"telegram"}), "REQUIRED"),
        (json!({"kind":"email"}), "REQUIRED"),
        (json!({"kind":"nope"}), "UNKNOWN_INTEGRATION"),
        (
            json!({"kind":"github","config":{"mode":"own_app"}}),
            "REQUIRED",
        ),
        (json!({"kind":"codex","secret":"x"}), "SECRET_NOT_SUPPORTED"),
        (
            json!({"kind":"codex","config":{"cmd":"rm -rf /"}}),
            "UNKNOWN_FIELD",
        ),
        (
            json!({"kind":"openai","config":{"base_url":"http://u:p@h/"}}),
            "INVALID_URL",
        ),
        (
            json!({"kind":"openai","config":{"base_url":"http://h/?token=abc"}}),
            "INVALID_URL",
        ),
        (
            json!({"kind":"custom-model","config":{"base_url":"http://h","protocol":"openai"}}),
            "REQUIRED",
        ),
        (
            json!({"kind":"obsidian","config":{"path":"relative/vault","access":"read_only"}}),
            "INVALID_PATH",
        ),
        (
            json!({"kind":"obsidian","config":{"path":"/tmp/../etc","access":"read_only"}}),
            "INVALID_PATH",
        ),
    ] {
        let (s, v) = h
            .ok("POST", "/api/v1/integrations", Some(body.clone()))
            .await;
        assert_eq!(
            (s, fail_code(&v)),
            (StatusCode::BAD_REQUEST, Some(code)),
            "{body}"
        );
    }
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex","token":"x"}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(h.count("SELECT count(*) FROM integrations").await, 0);
    assert_eq!(h.count("SELECT count(*) FROM secret_refs").await, 0);
    assert!(
        !h.config.master_key_file.exists(),
        "rejected requests never create a key"
    );
}

#[tokio::test]
async fn runtime_cli_is_never_execution_ready_from_a_probe_and_disabled_is_never_probed() {
    let h = harness().await;
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
        )
        .await;
    assert_eq!(
        (s, v["status"].as_str(), v["id"].as_str()),
        (StatusCode::CREATED, Some("disabled"), Some("codex"))
    );
    conforms("Integration", &v);
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"}))
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "CLI kinds are single instance"
    );
    assert_eq!(
        h.ok("POST", "/api/v1/integrations/codex/test", None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(h.runs(), 0);
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/codex/connect", None)
        .await;
    conforms("Integration", &v);
    // Installed and the CLI's own session verified, but never execution-ready from a probe.
    assert_eq!(
        (v["status"].as_str(), v["observed_version"].as_str()),
        (Some("connected"), Some("codex-cli 9.9.9"))
    );
    assert_eq!(v["details"]["execution_ready"], false);
    assert_eq!(
        (
            v["details"]["authentication"].as_str(),
            v["details"]["capability"].as_str(),
            v["details"]["installed"].as_bool()
        ),
        (Some("verified"), Some("unverified"), Some(true))
    );
    assert_eq!(h.runs(), 1);
    h.ok("POST", "/api/v1/integrations/codex/test", None).await;
    assert_eq!(h.runs(), 2);
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/codex/disable", None)
        .await;
    assert_eq!(v["status"], "disabled");
    assert_eq!(
        h.ok("POST", "/api/v1/integrations/codex/test", None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(h.runs(), 2);
    // missing runtime: not installed
    h.ok(
        "POST",
        "/api/v1/integrations",
        Some(json!({"kind":"open_code"})),
    )
    .await;
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/open_code/connect", None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["error_code"].as_str(),
            v["details"]["installed"].as_bool()
        ),
        (Some("unavailable"), Some("BINARY_NOT_FOUND"), Some(false))
    );
    assert_eq!(
        h.ok("DELETE", "/api/v1/integrations/codex", None).await.0,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn provider_discovery_is_get_only_credentials_are_encrypted_and_never_leak() {
    let h = harness().await;
    let (port, seen) = mock(models_ok).await;
    let (s, v) = h
        .ok("POST", "/api/v1/integrations", Some(openai(port, true)))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    conforms("Integration", &v);
    let id = v["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("int_"));
    assert_eq!(
        (v["has_secret"].as_bool(), v["secret_version"].as_i64()),
        (Some(true), Some(1))
    );
    assert!(!v.to_string().contains(SECRET));
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["authentication"].as_str(),
            v["details"]["models_discovered"].as_i64()
        ),
        (Some("connected"), Some("verified"), Some(2))
    );
    assert_eq!(
        (
            v["details"]["capability"].as_str(),
            v["details"]["inference_verified"].as_bool(),
            v["details"]["execution_ready"].as_bool()
        ),
        (Some("discovery_only"), Some(false), Some(false))
    );
    {
        let reqs = seen.lock().unwrap().clone();
        assert_eq!(reqs.len(), 1);
        assert!(
            reqs[0].starts_with("GET /v1/models "),
            "discovery only, never inference: {}",
            reqs[0]
        );
        assert!(reqs[0].contains(&format!("Bearer {SECRET}")));
    }
    // plaintext never reaches the database, events, audit or any response
    let blob: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM secret_refs")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert!(!blob.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
    for sql in [
        "SELECT group_concat(redacted_payload_json) FROM events",
        "SELECT group_concat(safe_diff_json) FROM audit_events",
        "SELECT group_concat(config_json||details_json) FROM integrations",
    ] {
        let text: Option<String> = sqlx::query_scalar(sql).fetch_one(&h.pool).await.unwrap();
        assert!(!text.unwrap_or_default().contains("SECRET"), "{sql}");
    }
    assert!(
        !h.get("/api/v1/integrations")
            .await
            .to_string()
            .contains("SECRET")
    );
    assert!(
        h.count("SELECT count(*) FROM events WHERE topic='integration.state'")
            .await
            >= 2
    );
    assert_eq!(
        std::fs::metadata(&h.config.master_key_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );

    // rotation: stale version loses, correct version wins, ciphertext changes
    let nonce1: Vec<u8> = sqlx::query_scalar("SELECT nonce FROM secret_refs")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(
        h.ok(
            "POST",
            &format!("/api/v1/integrations/{id}/rotate-secret"),
            Some(json!({"secret":"sk-new","secret_version":7}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.ok(
            "POST",
            &format!("/api/v1/integrations/{id}/rotate-secret"),
            Some(json!({"secret":"sk-new"}))
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "replacement must quote the version it saw"
    );
    let (s, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{id}/rotate-secret"),
            Some(json!({"secret":"sk-new","secret_version":1})),
        )
        .await;
    assert_eq!(
        (s, v["secret_version"].as_i64(), v["status"].as_str()),
        (StatusCode::OK, Some(2), Some("unknown"))
    );
    let nonce2: Vec<u8> = sqlx::query_scalar("SELECT nonce FROM secret_refs")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_ne!(nonce1, nonce2);
    h.ok("POST", &format!("/api/v1/integrations/{id}/test"), None)
        .await;
    assert!(
        seen.lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("Bearer sk-new")
    );
    // second instance of the same kind is allowed for providers
    let (s, v2) = h
        .ok("POST", "/api/v1/integrations", Some(openai(port, true)))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_ne!(v2["id"], id.as_str());
    // delete the credential, then the instance
    let (_, v) = h
        .ok("DELETE", &format!("/api/v1/integrations/{id}/secret"), None)
        .await;
    assert_eq!(v["has_secret"], false);
    assert_eq!(h.count("SELECT count(*) FROM secret_refs").await, 1);
    assert_eq!(
        h.ok(
            "DELETE",
            &format!("/api/v1/integrations/{}", v2["id"].as_str().unwrap()),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(h.count("SELECT count(*) FROM secret_refs").await, 0);
}

#[tokio::test]
async fn endpoint_policy_auth_failures_manual_models_and_anthropic_headers() {
    let h = harness().await;
    let (port, _) = mock(models_ok).await;
    let probe = |body: Value| async {
        h.ok("POST", "/api/v1/integrations", Some(body)).await.1["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // loopback needs the explicit allow_local opt-in
    let id = probe(openai(port, false)).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (v["status"].as_str(), v["error_code"].as_str()),
        (Some("unavailable"), Some("LOCAL_ENDPOINT_NOT_ALLOWED"))
    );
    // cloud metadata is blocked even with allow_local; https to a closed port is unreachable (never touches the network)
    for (url, code) in [
        ("http://169.254.169.254/v1", "ENDPOINT_BLOCKED"),
        ("https://127.0.0.1:1/v1", "ENDPOINT_UNREACHABLE"),
        ("http://8.8.8.8/v1", "CLEARTEXT_PUBLIC_ENDPOINT"),
    ] {
        let id = probe(
            json!({"kind":"openai","config":{"base_url":url,"allow_local":true},"secret":SECRET}),
        )
        .await;
        let (_, v) = h
            .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
            .await;
        assert_eq!(v["error_code"].as_str(), Some(code), "{url}");
    }
    // rejected key
    let (p401, _) = mock(|_| http("401 Unauthorized", "{}")).await;
    let id = probe(openai(p401, true)).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (
            v["error_code"].as_str(),
            v["details"]["authentication"].as_str()
        ),
        (Some("AUTH_FAILED"), Some("rejected"))
    );
    // discovery unsupported + manual models (custom provider) is connectivity-verified only
    let (p404, _) = mock(|_| http("404 Not Found", "{}")).await;
    let id = probe(json!({"kind":"custom-model","name":"Manual","config":{"base_url":format!("http://127.0.0.1:{p404}"),"protocol":"openai","allow_local":true,"models":["my-model"]},"secret":SECRET})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["capability"].as_str(),
            v["details"]["discovery"].as_str()
        ),
        (
            Some("connected"),
            Some("manual_models"),
            Some("unsupported")
        )
    );
    // anthropic-compatible headers
    let (pa, seen) = mock(models_ok).await;
    let id = probe(json!({"kind":"anthropic","config":{"base_url":format!("http://127.0.0.1:{pa}"),"allow_local":true},"secret":"ak-1"})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(v["status"], "connected");
    let r = seen.lock().unwrap()[0].clone();
    assert!(
        r.starts_with("GET /v1/models ")
            && r.contains("x-api-key: ak-1")
            && r.contains("anthropic-version: 2023-06-01"),
        "{r}"
    );
}

#[tokio::test]
async fn missing_key_fails_closed_and_is_never_regenerated() {
    let h = harness().await;
    let (port, _) = mock(models_ok).await;
    let (_, v) = h
        .ok("POST", "/api/v1/integrations", Some(openai(port, true)))
        .await;
    let id = v["id"].as_str().unwrap();
    std::fs::remove_file(&h.config.master_key_file).unwrap();
    let (s, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::CONFLICT, Some("SECRET_STORE_UNAVAILABLE"))
    );
    let (s, v) = h
        .ok("POST", "/api/v1/integrations", Some(openai(port, true)))
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::CONFLICT, Some("SECRET_STORE_UNAVAILABLE"))
    );
    assert!(
        !h.config.master_key_file.exists(),
        "no silent replacement key"
    );
    assert_eq!(h.count("SELECT count(*) FROM secret_refs").await, 1);
    // a group-readable key file is refused too
    std::fs::write(&h.config.master_key_file, "00".repeat(32)).unwrap();
    std::fs::set_permissions(
        &h.config.master_key_file,
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert_eq!(
        h.ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    // wrong (but well-formed, private) key cannot decrypt
    std::fs::set_permissions(
        &h.config.master_key_file,
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    assert_eq!(
        h.ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
            .await
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn failures_back_off_and_stale_config_cannot_overwrite() {
    let h = harness().await;
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"webhooks","config":{"url":"http://127.0.0.1:1/hook","allow_local":true},"secret":SECRET}))).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(v["error_code"], "ENDPOINT_UNREACHABLE");
    assert!(v["retry_after_ms"].as_i64().unwrap() > 0);
    // immediate retries (test or reconnect) are refused until the window passes
    for a in ["test", "reconnect"] {
        let (s, v) = h
            .ok("POST", &format!("/api/v1/integrations/{id}/{a}"), None)
            .await;
        assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "{a}");
        assert!(v["retry_after_ms"].as_u64().unwrap() > 0);
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let (s, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{id}/reconnect"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        v["retry_after_ms"].as_i64().unwrap() > 150,
        "second failure waits longer (exponential)"
    );
    // config edit: stale revision loses, fresh one resets state
    let rev = v["config_revision"].as_i64().unwrap();
    let body = |r: i64| json!({"name":"Hook","config":{"url":"http://127.0.0.1:2/hook","allow_local":true},"config_revision":r});
    assert_eq!(
        h.ok(
            "PATCH",
            &format!("/api/v1/integrations/{id}"),
            Some(body(rev - 1))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (s, v) = h
        .ok(
            "PATCH",
            &format!("/api/v1/integrations/{id}"),
            Some(body(rev)),
        )
        .await;
    assert_eq!(
        (s, v["status"].as_str(), v["config_revision"].as_i64()),
        (StatusCode::OK, Some("unknown"), Some(rev + 1))
    );
    assert!(v["retry_after_ms"].is_null());
}

#[tokio::test]
#[allow(clippy::too_many_lines, clippy::items_after_statements)]
async fn mcp_webhook_github_and_vault_report_verified_tiers_only() {
    let h = harness().await;
    // MCP: initialize + tools/list, no tool is ever called
    fn mcp_reply(req: &str) -> String {
        if req.contains("\"method\":\"initialize\"") {
            format!(
                "HTTP/1.1 200 OK\r\nMcp-Session-Id: sess1\r\nContent-Type: application/json\r\nContent-Length: {0}\r\nConnection: close\r\n\r\n{1}",
                97,
                r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","serverInfo":{"name":"mock","version":"1.2"}}}"#
            )
        } else if req.contains("tools/list") {
            let body = r#"data: {"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"search"},{"name":"read"}]}}"#;
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        } else {
            http("202 Accepted", "")
        }
    }
    let (pm, seen) = mock(mcp_reply).await;
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"mcp","name":"Docs","config":{"url":format!("http://127.0.0.1:{pm}/mcp"),"allow_local":true},"secret":SECRET}))).await;
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{}/connect", v["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["observed_version"].as_str(),
            v["details"]["capability"].as_str()
        ),
        (Some("connected"), Some("1.2"), Some("tools_listed"))
    );
    assert_eq!(v["details"]["tools"], json!(["search", "read"]));
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("tools/call"))
    );
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("Mcp-Session-Id: sess1") || r.contains("mcp-session-id: sess1"))
    );
    // webhook: exactly one labelled test event
    let (pw, seen) = mock(|_| http("200 OK", "{}")).await;
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"webhooks","config":{"url":format!("http://127.0.0.1:{pw}/h"),"allow_local":true},"secret":SECRET}))).await;
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{}/connect", v["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(
        (v["status"].as_str(), v["details"]["capability"].as_str()),
        (Some("connected"), Some("delivery_tested"))
    );
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert!(seen.lock().unwrap()[0].contains("crewbit.test"));
    // GitHub supervised: actor from the owner's CLI session, attribution stays pending
    let (_, created) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"github"})),
        )
        .await;
    let gh = created["id"].as_str().unwrap().to_owned();
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{gh}/connect"), None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["actor"]["login"].as_str(),
            v["details"]["actor"]["id"].as_i64()
        ),
        (Some("connected"), Some("octo-bot"), Some(42))
    );
    assert_eq!(
        (
            v["details"]["attribution"]["state"].as_str(),
            v["details"]["capability"].as_str(),
            v["details"]["execution_ready"].as_bool()
        ),
        (Some("pending"), Some("unverified"), Some(false))
    );
    // Obsidian vault: the server path is never returned; write probe cleans up
    let vault = h.dir.join("MyVault");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"obsidian","config":{"path":vault.to_str().unwrap(),"access":"read_write"}}))).await;
    assert_eq!(
        (
            v["config"]["vault_name"].as_str(),
            v["config"]["path"].is_null()
        ),
        (Some("MyVault"), true)
    );
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/obsidian/connect", None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["vault"]["writable"].as_bool(),
            v["details"]["vault"]["obsidian_marker"].as_bool()
        ),
        (Some("connected"), Some(true), Some(true))
    );
    assert!(!v.to_string().contains(vault.to_str().unwrap()));
    assert_eq!(
        std::fs::read_dir(&vault)
            .unwrap()
            .filter(|e| e
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".crewbit-probe"))
            .count(),
        0
    );
    std::fs::remove_dir_all(&vault).unwrap();
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/obsidian/test", None)
        .await;
    assert_eq!(
        (v["status"].as_str(), v["error_code"].as_str()),
        (Some("unavailable"), Some("VAULT_NOT_FOUND"))
    );
    // core still works with everything unavailable; listing conforms to the contract
    conforms("IntegrationList", &h.get("/api/v1/integrations").await);
}

#[tokio::test]
async fn integrations_and_credentials_persist_across_restart() {
    let h = harness().await;
    let (port, _) = mock(models_ok).await;
    let (_, v) = h
        .ok("POST", "/api/v1/integrations", Some(openai(port, true)))
        .await;
    let id = v["id"].as_str().unwrap().to_owned();
    h.ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    // a second router over the same database and key file (server restart)
    let app2 = build(&h.config, h.pool.clone(), &h.dir.join("bin"));
    let login = app2
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header("content-type", "application/json")
                .body(Body::from(json!({"password": PASSWORD}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()[SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf = json_of(login).await["csrf_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let get = |uri: String, m: &str| {
        Request::builder()
            .method(m)
            .uri(uri)
            .header(COOKIE, &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap()
    };
    let r = json_of(
        app2.clone()
            .oneshot(get(format!("/api/v1/integrations/{id}"), "GET"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        (r["status"].as_str(), r["has_secret"].as_bool()),
        (Some("connected"), Some(true))
    );
    let r = json_of(
        app2.oneshot(get(format!("/api/v1/integrations/{id}/test"), "POST"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        r["details"]["authentication"], "verified",
        "the stored credential still decrypts after restart"
    );
}

fn hermes_reply(req: &str) -> String {
    let line = req.lines().next().unwrap_or("");
    let authed = req.contains(&format!("Bearer {SECRET}"));
    if line.starts_with("GET /health ") {
        http("200 OK", r#"{"status":"ok"}"#)
    } else if !authed {
        http("401 Unauthorized", "{}")
    } else if line.starts_with("GET /v1/models ") {
        http("200 OK", r#"{"data":[{"id":"hermes-agent"}]}"#)
    } else if line.starts_with("GET /v1/capabilities ") {
        http("200 OK", r#"{"features":["runs"]}"#)
    } else if line.starts_with("POST /v1/runs ") {
        http("202 Accepted", r#"{"run_id":"run_1","status":"started"}"#)
    } else if line.starts_with("GET /v1/runs/run_1 ") {
        http(
            "200 OK",
            r#"{"object":"hermes.run","status":"completed","output":"CREWBIT_SMOKE_OK"}"#,
        )
    } else {
        http("404 Not Found", "{}")
    }
}

#[tokio::test]
async fn remote_credentials_are_mandatory_unless_the_owner_explicitly_opts_out() {
    let h = harness().await;
    let (port, seen) = mock(|_| http("200 OK", "{}")).await;
    let url = format!("http://127.0.0.1:{port}");
    for (kind, key) in [
        ("openai", "base_url"),
        ("anthropic", "base_url"),
        ("hermes", "url"),
        ("mcp", "url"),
        ("adapter", "url"),
        ("webhooks", "url"),
    ] {
        let cfg = json!({key: url, "allow_local": true});
        let (s, v) = h
            .ok(
                "POST",
                "/api/v1/integrations",
                Some(json!({"kind":kind,"config":cfg})),
            )
            .await;
        assert_eq!(
            (s, fail_code(&v)),
            (StatusCode::BAD_REQUEST, Some("REQUIRED")),
            "{kind}: missing credential"
        );
        for blank in ["", "   ", "\n\t"] {
            let (s, v) = h
                .ok(
                    "POST",
                    "/api/v1/integrations",
                    Some(json!({"kind":kind,"config":cfg,"secret":blank})),
                )
                .await;
            assert_eq!(
                (s, fail_code(&v)),
                (StatusCode::BAD_REQUEST, Some("REQUIRED")),
                "{kind}: blank credential"
            );
        }
    }
    assert!(
        seen.lock().unwrap().is_empty(),
        "nothing was contacted for rejected configurations"
    );
    // local CLIs and filesystem kinds never ask for an API key
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"}))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    // explicit, accurately reported unauthenticated access
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"hermes","config":{"url":url,"allow_local":true,"allow_unauthenticated":true}})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["has_secret"], false);
    // turning the opt-out off without a credential blocks connecting and never touches the endpoint
    let (_, p) = h
        .ok(
            "PATCH",
            "/api/v1/integrations/hermes",
            Some(json!({"config":{"url":url,"allow_local":true},"config_revision":v["config_revision"]})),
        )
        .await;
    assert_eq!(p["config"]["allow_unauthenticated"], false);
    let (s, v) = h
        .ok("POST", "/api/v1/integrations/hermes/connect", None)
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::BAD_REQUEST, Some("REQUIRED"))
    );
    assert!(seen.lock().unwrap().is_empty());
    // blank rotation is refused; a real one is stored and then verified
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations/hermes/rotate-secret",
            Some(json!({"secret":"   "})),
        )
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::BAD_REQUEST, Some("REQUIRED"))
    );
    assert!(!v.to_string().contains(SECRET));
}

#[tokio::test]
async fn hermes_uses_its_documented_api_and_execution_needs_an_explicit_smoke_task() {
    let h = harness().await;
    let (port, seen) = mock(hermes_reply).await;
    let url = format!("http://127.0.0.1:{port}");
    // /v1 is part of the API paths, never guessed or silently stripped
    let (s, v) = h
        .ok("POST", "/api/v1/integrations", Some(json!({"kind":"hermes","config":{"url":format!("{url}/v1"),"allow_local":true},"secret":SECRET})))
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::BAD_REQUEST, Some("BASE_URL_WITHOUT_V1"))
    );
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"hermes","config":{"url":url,"allow_local":true},"secret":SECRET})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    conforms("Integration", &v);
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/hermes/connect", None)
        .await;
    conforms("Integration", &v);
    assert_eq!(v["status"], "connected");
    assert_eq!(v["details"]["authentication"], "verified");
    assert_eq!(
        v["details"]["execution_ready"], false,
        "a healthy API is not an executing runtime"
    );
    let caps: Vec<&str> = v["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(caps.contains(&"hermes_api_server") && caps.contains(&"model_discovery"));
    assert!(
        !seen.lock().unwrap().iter().any(|r| r.starts_with("POST ")),
        "a probe never creates a run"
    );
    // the smoke task needs explicit confirmation
    let (s, _) = h
        .ok(
            "POST",
            "/api/v1/integrations/hermes/verify-execution",
            Some(json!({"confirm":false})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(!seen.lock().unwrap().iter().any(|r| r.starts_with("POST ")));
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations/hermes/verify-execution",
            Some(json!({"confirm":true})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        (
            v["details"]["execution_ready"].clone(),
            v["error_code"].clone()
        ),
        (json!(true), Value::Null)
    );
    assert!(v["capabilities"].to_string().contains("execution_verified"));
    // a routine re-test keeps the verified smoke result while the runtime still verifies
    let (_, v) = h.ok("POST", "/api/v1/integrations/hermes/test", None).await;
    assert_eq!(v["details"]["execution_ready"], true);
    // any configuration change invalidates it
    let (_, p) = h
        .ok(
            "PATCH",
            "/api/v1/integrations/hermes",
            Some(json!({"name":"Renamed","config_revision":v["config_revision"]})),
        )
        .await;
    assert!(!p["details"]["execution_ready"].as_bool().unwrap_or(false));
    // rotating to a wrong key is rejected by the server and never reported as connected
    h.ok(
        "POST",
        "/api/v1/integrations/hermes/rotate-secret",
        Some(json!({"secret":"wrong-key","secret_version":1})),
    )
    .await;
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/hermes/connect", None)
        .await;
    assert_eq!(
        (v["status"].as_str(), v["error_code"].as_str()),
        (Some("unavailable"), Some("AUTH_FAILED"))
    );
    assert!(!v.to_string().contains("wrong-key"));
}

#[tokio::test]
async fn runtimes_work_without_hermes_and_hermes_failure_affects_nothing_else() {
    let h = harness().await;
    // zero integrations: the registry is simply empty
    let list = h.get("/api/v1/integrations").await;
    assert_eq!(list["items"].as_array().unwrap().len(), 0);
    let bin = h.dir.join("bin");
    script(
        &bin.join("opencode"),
        "case \"$1\" in --version) echo 'opencode 1.2.3';; run) echo CREWBIT_SMOKE_OK;; esac",
    );
    script(
        &bin.join("claude"),
        "case \"$1\" in --version) echo '2.0.0 (Claude Code)';; auth) echo '{\"loggedIn\":false}'; exit 1;; esac",
    );
    // an unreachable Hermes
    let (s, _) = h
        .ok("POST", "/api/v1/integrations", Some(json!({"kind":"hermes","config":{"url":"http://127.0.0.1:1","allow_local":true},"secret":SECRET})))
        .await;
    assert_eq!(s, StatusCode::CREATED);
    for kind in ["codex", "open_code", "claude_code"] {
        h.ok("POST", "/api/v1/integrations", Some(json!({"kind":kind})))
            .await;
    }
    let (_, hv) = h
        .ok("POST", "/api/v1/integrations/hermes/connect", None)
        .await;
    assert_eq!(
        (hv["status"].as_str(), hv["error_code"].as_str()),
        (Some("unavailable"), Some("ENDPOINT_UNREACHABLE"))
    );
    let mut ready = vec![];
    for id in ["codex", "open_code", "claude_code"] {
        let (_, v) = h
            .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
            .await;
        let (s2, v2) = h
            .ok(
                "POST",
                &format!("/api/v1/integrations/{id}/verify-execution"),
                Some(json!({"confirm":true})),
            )
            .await;
        ready.push((
            id,
            v["status"].as_str().unwrap().to_owned(),
            s2,
            v2["details"]["execution_ready"].clone(),
        ));
    }
    assert_eq!(
        ready[0],
        ("codex", "connected".into(), StatusCode::OK, json!(true))
    );
    // OpenCode has no documented auth status command: installed and detected, execution proven only by the smoke task
    assert_eq!(
        ready[1],
        ("open_code", "detected".into(), StatusCode::OK, json!(true))
    );
    // Claude Code reports a signed-out session: not usable, and no smoke task is attempted
    assert_eq!(ready[2].1, "unavailable");
    assert_ne!(
        ready[2].2,
        StatusCode::OK,
        "no smoke task for a signed-out runtime"
    );
    let (_, v) = h.get_one("claude_code").await;
    assert_eq!(v["error_code"], "AUTH_REQUIRED");
    // disabling or deleting Hermes changes nothing else; a disabled runtime is never probed or run
    h.ok("POST", "/api/v1/integrations/hermes/disable", None)
        .await;
    let before = h.runs();
    let (s, v) = h.ok("POST", "/api/v1/integrations/codex/test", None).await;
    assert_eq!(
        (s, v["details"]["execution_ready"].clone()),
        (StatusCode::OK, json!(true))
    );
    assert_eq!(h.runs(), before + 1);
    assert_eq!(
        h.ok("POST", "/api/v1/integrations/hermes/test", None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations/hermes/verify-execution",
            Some(json!({"confirm":true}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "a disabled runtime never runs a smoke task"
    );
    assert_eq!(
        h.ok("DELETE", "/api/v1/integrations/hermes", None).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, v) = h.get_one("codex").await;
    assert_eq!(v["status"], "connected");
}

#[tokio::test]
#[allow(clippy::many_single_char_names)]
async fn http_agent_adapter_contract_is_verified_and_capabilities_are_not_invented() {
    let h = harness().await;
    let (port, _) = mock(|req| {
        if req.starts_with("GET /crewbit/v1/capabilities ") && req.contains(&format!("Bearer {SECRET}")) {
            http("200 OK", r#"{"protocol":"crewbit-agent-adapter/1","capabilities":["dispatch","cancel","telepathy"]}"#)
        } else {
            http("401 Unauthorized", "{}")
        }
    })
    .await;
    let mk = |url: String, secret: &str| json!({"kind":"adapter","name":"Remote","config":{"url":url,"allow_local":true},"secret":secret});
    let (_, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(mk(format!("http://127.0.0.1:{port}"), SECRET)),
        )
        .await;
    let id = v["id"].as_str().unwrap().to_owned();
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(v["status"], "connected");
    assert_eq!(
        v["capabilities"],
        json!(["dispatch", "cancel"]),
        "unknown capability names are dropped"
    );
    assert_eq!(v["details"]["execution_ready"], false);
    // no execution smoke exists for an adapter whose dispatch contract belongs to a later task
    let (s, _) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{id}/verify-execution"),
            Some(json!({"confirm":true})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // a wrong key is rejected, and a server that does not speak the contract is not "connected"
    let (_, w) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(mk(format!("http://127.0.0.1:{port}"), "nope")),
        )
        .await;
    let wid = w["id"].as_str().unwrap().to_owned();
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{wid}/connect"), None)
        .await;
    assert_eq!(v["error_code"], "AUTH_FAILED");
    let (other, _) = mock(|_| http("404 Not Found", "{}")).await;
    let (_, o) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(mk(format!("http://127.0.0.1:{other}"), SECRET)),
        )
        .await;
    let oid = o["id"].as_str().unwrap().to_owned();
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{oid}/connect"), None)
        .await;
    assert_eq!(
        (v["status"].as_str(), v["error_code"].as_str()),
        (Some("unavailable"), Some("PROTOCOL_MISMATCH"))
    );
}

fn first_line(req: &str) -> &str {
    req.lines().next().unwrap_or("")
}
fn channel_reply(req: &str) -> String {
    let l = first_line(req);
    if l.contains("/getMe") {
        if l.contains("bad") {
            return http("401 Unauthorized", r#"{"ok":false}"#);
        }
        http(
            "200 OK",
            r#"{"ok":true,"result":{"username":"crewbit_test_bot"}}"#,
        )
    } else if l.contains("/getChat") {
        http("200 OK", r#"{"ok":true,"result":{"id":123}}"#)
    } else if l.contains("/sendMessage") {
        http("200 OK", r#"{"ok":true}"#)
    } else if l.starts_with("GET /api/webhooks/777/missing") {
        http("404 Not Found", "{}")
    } else if l.starts_with("GET /api/webhooks/") {
        http("200 OK", r#"{"id":"777"}"#)
    } else if l.starts_with("POST /api/webhooks/") {
        http("204 No Content", "")
    } else {
        http("404 Not Found", "{}")
    }
}
async fn make(h: &Harness, body: Value) -> String {
    let (s, v) = h.ok("POST", "/api/v1/integrations", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn telegram_and_discord_verify_without_sending_and_deliver_only_when_confirmed() {
    let h = harness().await;
    let (port, seen) = mock(channel_reply).await;
    let token = "123456:TELEGRAM-SECRET-TOKEN";
    let tg = make(&h, json!({"kind":"telegram","name":"Ops","config":{"api_base":format!("http://127.0.0.1:{port}"),"chat_id":"123","allow_local":true},"secret":token})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{tg}/connect"), None)
        .await;
    conforms("Integration", &v);
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["authentication"].as_str(),
            v["details"]["chat_reachable"].as_bool()
        ),
        (Some("connected"), Some("verified"), Some(true))
    );
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("sendMessage")),
        "probes never send messages"
    );
    assert!(!v.to_string().contains("TELEGRAM-SECRET"));
    // sending needs explicit confirmation
    let url = format!("/api/v1/integrations/{tg}/send-test");
    assert_eq!(
        h.ok("POST", &url, Some(json!({"confirm":false}))).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        seen.lock()
            .unwrap()
            .iter()
            .filter(|r| r.contains("sendMessage"))
            .count(),
        0
    );
    let (st, v) = h.ok("POST", &url, Some(json!({"confirm":true}))).await;
    assert_eq!(
        (
            st,
            v["details"]["last_delivery"]["ok"].as_bool(),
            v["status"].as_str()
        ),
        (StatusCode::OK, Some(true), Some("connected"))
    );
    let sent: Vec<String> = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.contains("sendMessage"))
        .cloned()
        .collect();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].contains("Crewbit test notification"));
    // a rejected token is an authentication failure, not a connection
    let bad = make(&h, json!({"kind":"telegram","config":{"api_base":format!("http://127.0.0.1:{port}"),"chat_id":"1","allow_local":true},"secret":"bad:TOKEN"})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{bad}/connect"), None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["error_code"].as_str(),
            v["details"]["authentication"].as_str()
        ),
        (Some("unavailable"), Some("AUTH_FAILED"), Some("rejected"))
    );
    assert_ne!(
        h.ok(
            "POST",
            &format!("/api/v1/integrations/{bad}/send-test"),
            Some(json!({"confirm":true}))
        )
        .await
        .0,
        StatusCode::OK,
        "delivery needs a connected channel"
    );
    // Discord: the webhook URL is the credential; verification is a GET, delivery a POST
    let hook = format!("http://127.0.0.1:{port}/api/webhooks/777/tokenSECRET");
    let dc = make(
        &h,
        json!({"kind":"discord","name":"Alerts","config":{"allow_local":true},"secret":hook}),
    )
    .await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{dc}/connect"), None)
        .await;
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["authentication"].as_str()
        ),
        (Some("connected"), Some("verified"))
    );
    assert!(!v.to_string().contains("tokenSECRET"));
    let before = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.starts_with("POST /api/webhooks"))
        .count();
    assert_eq!(before, 0);
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{dc}/send-test"),
            Some(json!({"confirm":true})),
        )
        .await;
    assert_eq!(v["details"]["last_delivery"]["ok"].as_bool(), Some(true));
    let posted = seen
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r.starts_with("POST /api/webhooks"))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(posted.len(), 1);
    assert!(posted[0].contains(r#""allowed_mentions":{"parse":[]}"#));
    let missing = make(&h, json!({"kind":"discord","config":{"allow_local":true},"secret":format!("http://127.0.0.1:{port}/api/webhooks/777/missing")})).await;
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{missing}/connect"),
            None,
        )
        .await;
    assert_eq!(v["error_code"].as_str(), Some("WEBHOOK_NOT_FOUND"));
    // webhook URLs must look like Discord webhooks; plain http only for owner-approved local targets
    for bad in [
        "https://example.com/other",
        "http://discord.com/api/webhooks/1/x",
    ] {
        let (s, v) = h
            .ok(
                "POST",
                "/api/v1/integrations",
                Some(json!({"kind":"discord","config":{},"secret":bad})),
            )
            .await;
        assert_eq!(
            (s, fail_code(&v)),
            (StatusCode::BAD_REQUEST, Some("INVALID_WEBHOOK_URL")),
            "{bad}"
        );
    }
    // none of the credentials is stored in clear text
    for sql in [
        "SELECT group_concat(config_json||details_json) FROM integrations",
        "SELECT group_concat(safe_diff_json) FROM audit_events",
        "SELECT group_concat(redacted_payload_json) FROM events",
    ] {
        let text: Option<String> = sqlx::query_scalar(sql).fetch_one(&h.pool).await.unwrap();
        let text = text.unwrap_or_default();
        assert!(
            !text.contains("TELEGRAM-SECRET") && !text.contains("tokenSECRET"),
            "{sql}"
        );
    }
}

fn github_reply(req: &str) -> String {
    let l = first_line(req);
    if !req.contains("X-GitHub-Api-Version: 2022-11-28") {
        return http("400 Bad Request", "{}");
    }
    if req.contains("Bearer revoked") {
        return http("401 Unauthorized", "{}");
    }
    if l.starts_with("GET /user ") {
        http("200 OK", r#"{"login":"octo-bot","id":42,"type":"User"}"#)
    } else if l.starts_with("GET /repos/octo/write ") {
        http(
            "200 OK",
            r#"{"full_name":"octo/write","private":true,"default_branch":"development","permissions":{"pull":true,"push":true,"admin":false}}"#,
        )
    } else if l.starts_with("GET /repos/octo/readonly ") {
        http(
            "200 OK",
            r#"{"full_name":"octo/readonly","permissions":{"pull":true,"push":false,"admin":false}}"#,
        )
    } else {
        http("404 Not Found", "{}")
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn github_scoped_token_verifies_actor_and_repository_permission_but_never_the_official_identity()
 {
    let h = harness().await;
    let (port, seen) = mock(github_reply).await;
    let base = format!("http://127.0.0.1:{port}");
    let cfg = |repo: &str, opt: bool| json!({"mode":"scoped_token","repository":repo,"api_base":base,"allow_local":true,"coauthor_opt_in":opt});
    let ok = make(&h, json!({"kind":"github","name":"Worker","config":cfg("octo/write", true),"secret":"ghp_FAKE_TOKEN_VALUE"})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{ok}/connect"), None)
        .await;
    conforms("Integration", &v);
    assert_eq!(
        (
            v["status"].as_str(),
            v["details"]["actor"]["login"].as_str(),
            v["details"]["repository"]["permissions"]["push"].as_bool()
        ),
        (Some("connected"), Some("octo-bot"), Some(true))
    );
    // opt-in is recorded, identity stays pending: nothing fabricates an official Crewbit identity
    assert_eq!(
        (
            v["details"]["attribution"]["state"].as_str(),
            v["details"]["attribution"]["opted_in"].as_bool(),
            v["details"]["attribution"]["reason"].as_str()
        ),
        (Some("pending"), Some(true), Some("MANIFEST_UNAVAILABLE"))
    );
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|r| r.contains("Bearer ghp_FAKE_TOKEN_VALUE"))
    );
    assert!(!v.to_string().contains("ghp_FAKE"));
    let ro = make(&h, json!({"kind":"github","config":cfg("octo/readonly", false),"secret":"ghp_FAKE_TOKEN_VALUE"})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{ro}/connect"), None)
        .await;
    assert_eq!(v["error_code"].as_str(), Some("INSUFFICIENT_PERMISSIONS"));
    let gone = make(
        &h,
        json!({"kind":"github","config":cfg("octo/none", false),"secret":"ghp_FAKE_TOKEN_VALUE"}),
    )
    .await;
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{gone}/connect"),
            None,
        )
        .await;
    assert_eq!(v["error_code"].as_str(), Some("REPO_NOT_ACCESSIBLE"));
    let rev = make(
        &h,
        json!({"kind":"github","config":cfg("octo/write", false),"secret":"revoked"}),
    )
    .await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{rev}/connect"), None)
        .await;
    assert_eq!(
        (
            v["error_code"].as_str(),
            v["details"]["authentication"].as_str()
        ),
        (Some("AUTH_FAILED"), Some("rejected"))
    );
    // credential rotation: a fixed token works again without recreating the instance
    let (s, _) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{rev}/rotate-secret"),
            Some(json!({"secret":"ghp_NEW","secret_version":1})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{rev}/reconnect"),
            None,
        )
        .await;
    assert_eq!(v["status"].as_str(), Some("connected"), "{v}");
    // supervised mode must not carry a token endpoint or repository; missing token for a scoped mode is refused
    for (body, code) in [
        (
            json!({"kind":"github","config":{"mode":"supervised","repository":"a/b"}}),
            "SUPERVISED_USES_GH_SESSION",
        ),
        (
            json!({"kind":"github","config":{"mode":"scoped_token"}}),
            "REQUIRED",
        ),
        (
            json!({"kind":"github","config":{"mode":"own_app","app_id":"1","installation_id":"2"},"secret":"not a key"}),
            "INVALID_PRIVATE_KEY",
        ),
    ] {
        let (s, v) = h
            .ok("POST", "/api/v1/integrations", Some(body.clone()))
            .await;
        assert_eq!(
            (s, fail_code(&v)),
            (StatusCode::BAD_REQUEST, Some(code)),
            "{body}"
        );
    }
}

fn app_reply(req: &str) -> String {
    let l = first_line(req);
    let auth = req
        .lines()
        .find_map(|x| x.strip_prefix("Authorization: Bearer "))
        .unwrap_or("");
    if l.starts_with("GET /app ") && auth.split('.').count() == 3 {
        http(
            "200 OK",
            r#"{"id":4242,"slug":"my-crewbit-app","permissions":{"contents":"write"}}"#,
        )
    } else if l.starts_with("GET /app/installations/7 ") {
        http(
            "200 OK",
            r#"{"account":{"login":"octo"},"repository_selection":"selected","permissions":{"contents":"write"}}"#,
        )
    } else if l.starts_with("POST /app/installations/7/access_tokens")
        && req.contains(r#""repositories":["write"]"#)
    {
        http("201 Created", r#"{"token":"ghs_INSTALLATION_TOKEN"}"#)
    } else if l.starts_with("GET /repos/octo/write ") && auth == "ghs_INSTALLATION_TOKEN" {
        http(
            "200 OK",
            r#"{"full_name":"octo/write","permissions":{"pull":true,"push":true}}"#,
        )
    } else if l.starts_with("DELETE /installation/token") && auth == "ghs_INSTALLATION_TOKEN" {
        http("204 No Content", "")
    } else {
        http("404 Not Found", "{}")
    }
}

#[tokio::test]
async fn github_own_app_signs_a_jwt_verifies_installation_and_revokes_its_probe_token() {
    // The RSA test key is generated at run time (never committed); skip when openssl is unavailable.
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("app.pem");
    let made = std::process::Command::new("openssl")
        .args(["genrsa", "-traditional", "-out"])
        .arg(&key)
        .arg("2048")
        .output();
    if !made.is_ok_and(|o| o.status.success()) {
        eprintln!("openssl unavailable: GitHub App JWT test skipped (reported as untested)");
        return;
    }
    let pem = std::fs::read_to_string(&key).unwrap();
    let h = harness().await;
    let (port, seen) = mock(app_reply).await;
    let cfg = json!({"mode":"own_app","app_id":"4242","installation_id":"7","repository":"octo/write","api_base":format!("http://127.0.0.1:{port}"),"allow_local":true});
    let id = make(&h, json!({"kind":"github","config":cfg,"secret":pem})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(v["status"].as_str(), Some("connected"), "{v}");
    assert_eq!(
        (
            v["details"]["app"]["slug"].as_str(),
            v["details"]["installation"]["account"].as_str(),
            v["details"]["repository"]["permissions"]["push"].as_bool()
        ),
        (Some("my-crewbit-app"), Some("octo"), Some(true))
    );
    let requests = seen.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|r| r.starts_with("DELETE /installation/token")),
        "installation token is revoked right after the check"
    );
    assert!(
        !v.to_string().contains("INSTALLATION_TOKEN") && !v.to_string().contains("PRIVATE KEY")
    );
    let jwt = requests[0]
        .lines()
        .find_map(|x| x.strip_prefix("Authorization: Bearer "))
        .unwrap();
    assert!(
        jwt.starts_with("eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9."),
        "RS256 header"
    );
    // wrong app id is an authentication failure
    let wrong = make(&h, json!({"kind":"github","config":{"mode":"own_app","app_id":"1","installation_id":"7","api_base":format!("http://127.0.0.1:{port}"),"allow_local":true},"secret":pem})).await;
    let (_, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{wrong}/connect"),
            None,
        )
        .await;
    assert_eq!(v["error_code"].as_str(), Some("APP_ID_MISMATCH"));
}

#[tokio::test]
async fn unauthenticated_mode_is_never_a_universal_bypass() {
    let h = harness().await;
    // not available for kinds whose protocol needs credentials
    for kind in [
        "telegram", "discord", "email", "webhooks", "github", "codex", "obsidian",
    ] {
        let (s, v) = h
            .ok(
                "POST",
                "/api/v1/integrations",
                Some(json!({"kind":kind,"config":{"allow_unauthenticated":true}})),
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{kind}: {v}");
    }
    // eligible kinds still need the owner to also approve a private endpoint
    let (s, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"openai","config":{"base_url":"http://10.0.0.5:1/v1","allow_unauthenticated":true}}))).await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::BAD_REQUEST, Some("NOT_PERMITTED"))
    );
    // an approved unauthenticated instance may only ever reach private addresses, even over https
    let id = make(&h, json!({"kind":"openai","config":{"base_url":"https://8.8.8.8/v1","allow_local":true,"allow_unauthenticated":true}})).await;
    let (_, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        v["error_code"].as_str(),
        Some("UNAUTHENTICATED_PUBLIC_ENDPOINT")
    );
    assert_ne!(
        v["details"]["authentication"].as_str(),
        Some("verified"),
        "unauthenticated is never reported as authenticated"
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn integration_status_changes_stream_over_sse_with_replay_and_without_secrets() {
    let h = harness().await;
    let get = |extra: Option<(&str, &str)>, cookie: bool| {
        let mut b = Request::builder()
            .method("GET")
            .uri("/api/v1/events?topics=integration.state");
        if cookie {
            b = b.header(COOKIE, &h.cookie);
        }
        if let Some((k, v)) = extra {
            b = b.header(k, v);
        }
        b.body(Body::empty()).unwrap()
    };
    assert_eq!(
        h.app
            .clone()
            .oneshot(get(None, false))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.app
            .clone()
            .oneshot(get(Some(("origin", "http://evil.example")), true))
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let bad = Request::builder()
        .uri("/api/v1/events?topics=other.topic")
        .header(COOKIE, &h.cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        h.app.clone().oneshot(bad).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    let res = h.app.clone().oneshot(get(None, true)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "text/event-stream");
    let mut body = res.into_body();
    // a committed change pushes an event without any polling
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), body.frame())
        .await
        .expect("event within 5 s")
        .unwrap()
        .unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(
        text.contains("event: integration.state") && text.contains("id: "),
        "{text}"
    );
    let data: Value =
        serde_json::from_str(text.lines().find_map(|l| l.strip_prefix("data: ")).unwrap()).unwrap();
    assert_eq!(
        (
            data["v"].as_i64(),
            data["entity_id"].as_str(),
            data["payload"]["kind"].as_str()
        ),
        (Some(1), v["id"].as_str(), Some("codex"))
    );
    assert!(data["payload"].get("config").is_none());
    // an event is delivered exactly once: nothing else arrives while nothing changes (no busy replay loop)
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(400), body.frame())
            .await
            .is_err(),
        "no duplicate frames"
    );
    // Last-Event-ID replays what a reconnecting client missed
    let seq = data["seq"].as_i64().unwrap();
    h.ok(
        "POST",
        &format!("/api/v1/integrations/{}/disable", v["id"].as_str().unwrap()),
        None,
    )
    .await;
    let res = h
        .app
        .clone()
        .oneshot(get(Some(("last-event-id", &(seq - 1).to_string())), true))
        .await
        .unwrap();
    let mut body = res.into_body();
    let mut seen = String::new();
    while !seen.contains("\"enabled\":false") {
        let f = tokio::time::timeout(std::time::Duration::from_secs(5), body.frame())
            .await
            .expect("replay")
            .unwrap()
            .unwrap();
        seen.push_str(&String::from_utf8_lossy(&f.into_data().unwrap()));
    }
    assert!(seen.contains(&format!("id: {seq}")));
}
