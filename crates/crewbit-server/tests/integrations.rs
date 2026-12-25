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
            "echo run >> {}\necho 'codex-cli 9.9.9'",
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
        (json!({"kind":"telegram"}), "TLS_CLIENT_REQUIRED"),
        (json!({"kind":"email"}), "SMTP_CLIENT_REQUIRED"),
        (json!({"kind":"nope"}), "UNKNOWN_INTEGRATION"),
        (
            json!({"kind":"github","config":{"mode":"own_app"}}),
            "GITHUB_MODE_UNAVAILABLE",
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
async fn runtime_cli_is_detected_not_healthy_and_disabled_is_never_probed() {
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
    assert_eq!(
        (v["status"].as_str(), v["observed_version"].as_str()),
        (Some("detected"), Some("codex-cli 9.9.9"))
    );
    assert_eq!(v["details"]["execution_ready"], false);
    assert_eq!(
        (
            v["details"]["authentication"].as_str(),
            v["details"]["capability"].as_str(),
            v["details"]["installed"].as_bool()
        ),
        (Some("unknown"), Some("unverified"), Some(true))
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
        h.count("SELECT count(*) FROM events WHERE topic='integration.updated'")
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
    // cloud metadata is blocked even with allow_local; https is honestly unavailable
    for (url, code) in [
        ("http://169.254.169.254/v1", "ENDPOINT_BLOCKED"),
        ("https://api.example.com/v1", "TLS_UNAVAILABLE"),
        ("http://8.8.8.8/v1", "CLEARTEXT_PUBLIC_ENDPOINT"),
    ] {
        let id = probe(json!({"kind":"openai","config":{"base_url":url,"allow_local":true}})).await;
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
    let id = probe(json!({"kind":"custom-model","name":"Manual","config":{"base_url":format!("http://127.0.0.1:{p404}"),"protocol":"openai","allow_local":true,"models":["my-model"]}})).await;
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
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"webhooks","config":{"url":"http://127.0.0.1:1/hook","allow_local":true}}))).await;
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
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"mcp","name":"Docs","config":{"url":format!("http://127.0.0.1:{pm}/mcp"),"allow_local":true}}))).await;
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
    let (_, v) = h.ok("POST", "/api/v1/integrations", Some(json!({"kind":"webhooks","config":{"url":format!("http://127.0.0.1:{pw}/h"),"allow_local":true}}))).await;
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
    h.ok(
        "POST",
        "/api/v1/integrations",
        Some(json!({"kind":"github"})),
    )
    .await;
    let (_, v) = h
        .ok("POST", "/api/v1/integrations/github/connect", None)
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
