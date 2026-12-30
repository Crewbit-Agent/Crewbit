//! T20 over the real router. No mock servers, fake CLIs or dummy services (owner directive): everything here
//! exercises Crewbit's own behaviour — auth/CSRF, validation, the encrypted credential store, honest failure
//! states against real (absent or closed) targets, SSE, persistence. Success against external services is
//! never asserted here; it is verified live (see `LIVE_VERIFICATION.md` and `scripts/live_probe.py`).
use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_integration_options;
use crewbit_server::integrations::IntegrationOptions;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple 26";
/// Only ever stored and never sent anywhere that could accept it: used to test the credential store.
const SECRET: &str = "credential-store-test-value-0001";
/// A real loopback port nothing listens on: connections are refused for real.
const CLOSED: &str = "127.0.0.1:1";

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
fn build(config: &Config, pool: sqlx::SqlitePool, bin: &std::path::Path) -> axum::Router {
    build_with_backoff(config, pool, bin, (150, 1200))
}
fn build_with_backoff(
    config: &Config,
    pool: sqlx::SqlitePool,
    bin: &std::path::Path,
    backoff_ms: (i64, i64),
) -> axum::Router {
    let mut o = IntegrationOptions::new(config.master_key_file.clone());
    // An empty directory: no runtime CLI is found, exactly like a host without them.
    o.search_path = Some(bin.as_os_str().to_owned());
    o.backoff_ms = backoff_ms;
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
    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
}
fn fail_code(v: &Value) -> Option<&str> {
    v["field_errors"][0]["code"].as_str()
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
async fn make(h: &Harness, body: Value) -> String {
    let (s, v) = h.ok("POST", "/api/v1/integrations", Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}
async fn connect(h: &Harness, id: &str) -> Value {
    h.ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await
        .1
}
fn gateway(url: &str, secret: Option<&str>) -> Value {
    let mut v =
        json!({"kind":"openai","name":"Gateway","config":{"base_url":url,"allow_local":true}});
    if let Some(s) = secret {
        v["secret"] = json!(s);
    }
    v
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
async fn absent_runtimes_and_gh_are_reported_honestly_and_disabled_is_never_probed() {
    let h = harness().await;
    for kind in ["codex", "claude_code", "open_code", "github"] {
        let id = make(&h, json!({"kind":kind})).await;
        let v = connect(&h, &id).await;
        conforms("Integration", &v);
        assert_eq!(
            (
                v["status"].as_str(),
                v["error_code"].as_str(),
                v["details"]["installed"].as_bool(),
                v["details"]["execution_ready"].as_bool()
            ),
            (
                Some("unavailable"),
                Some("BINARY_NOT_FOUND"),
                Some(false),
                Some(false)
            ),
            "{kind}: a runtime that is not installed is never connected"
        );
        // the owner-confirmed execution check refuses a runtime that was never verified
        let (s, v) = h
            .ok(
                "POST",
                &format!("/api/v1/integrations/{id}/verify-execution"),
                Some(json!({"confirm":true})),
            )
            .await;
        assert!(s != StatusCode::OK, "{kind}: {v}");
        let (s, _) = h
            .ok("POST", &format!("/api/v1/integrations/{id}/disable"), None)
            .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            h.ok("POST", &format!("/api/v1/integrations/{id}/test"), None)
                .await
                .0,
            StatusCode::CONFLICT,
            "disabled: refuse without touching the host"
        );
    }
}

#[tokio::test]
async fn credentials_are_encrypted_versioned_rotated_and_never_leak() {
    let h = harness().await;
    let id = make(&h, gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))).await;
    let v = h.get(&format!("/api/v1/integrations/{id}")).await;
    conforms("Integration", &v);
    assert_eq!(
        (v["has_secret"].as_bool(), v["secret_version"].as_i64()),
        (Some(true), Some(1))
    );
    let cipher: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM secret_refs")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&cipher).contains(SECRET),
        "stored encrypted"
    );
    let nonce1: Vec<u8> = sqlx::query_scalar("SELECT nonce FROM secret_refs")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    // a real refused connection is an honest failure and never "connected"
    let v = connect(&h, &id).await;
    assert_eq!(
        (v["status"].as_str(), v["error_code"].as_str()),
        (Some("unavailable"), Some("ENDPOINT_UNREACHABLE"))
    );
    // rotation must quote the version it saw
    let url = format!("/api/v1/integrations/{id}/rotate-secret");
    assert_eq!(
        h.ok("POST", &url, Some(json!({"secret":"x-new"}))).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.ok(
            "POST",
            &url,
            Some(json!({"secret":"x-new","secret_version":7}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (s, v) = h
        .ok(
            "POST",
            &url,
            Some(json!({"secret":"credential-store-test-value-0002","secret_version":1})),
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
    assert_ne!(nonce1, nonce2, "a fresh nonce for every encryption");
    for secret in [SECRET, "credential-store-test-value-0002"] {
        for sql in [
            "SELECT group_concat(config_json||details_json||coalesce(error_code,'')) FROM integrations",
            "SELECT group_concat(redacted_payload_json) FROM events",
            "SELECT group_concat(coalesce(safe_diff_json,'')) FROM audit_events",
        ] {
            let text: Option<String> = sqlx::query_scalar(sql).fetch_one(&h.pool).await.unwrap();
            assert!(!text.unwrap_or_default().contains(secret), "{sql}");
        }
        assert!(
            !h.get("/api/v1/integrations")
                .await
                .to_string()
                .contains(secret)
        );
    }
    // a required credential cannot be removed from a connectable instance
    let (s, v) = h
        .ok("DELETE", &format!("/api/v1/integrations/{id}/secret"), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["has_secret"].as_bool(), Some(false));
    let (s, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (StatusCode::BAD_REQUEST, Some("REQUIRED")),
        "never connects without its credential"
    );
}

#[tokio::test]
async fn endpoint_policy_blocks_unsafe_targets_before_any_connection() {
    let h = harness().await;
    for (url, allow, code) in [
        ("http://169.254.169.254/v1", true, "ENDPOINT_BLOCKED"),
        ("http://8.8.8.8/v1", true, "CLEARTEXT_PUBLIC_ENDPOINT"),
        ("http://127.0.0.1:1/v1", false, "LOCAL_ENDPOINT_NOT_ALLOWED"),
        ("http://127.0.0.1:1/v1", true, "ENDPOINT_UNREACHABLE"),
        ("https://127.0.0.1:1/v1", true, "ENDPOINT_UNREACHABLE"),
    ] {
        let mut b = gateway(url, Some(SECRET));
        b["config"]["allow_local"] = json!(allow);
        let id = make(&h, b).await;
        let v = connect(&h, &id).await;
        assert_eq!(v["error_code"].as_str(), Some(code), "{url} local={allow}");
        assert_ne!(v["status"].as_str(), Some("connected"));
    }
}

#[tokio::test]
async fn missing_key_fails_closed_and_is_never_regenerated() {
    let h = harness().await;
    let id = make(&h, gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))).await;
    assert!(h.config.master_key_file.exists());
    std::fs::remove_file(&h.config.master_key_file).unwrap();
    let (s, v) = h
        .ok("POST", &format!("/api/v1/integrations/{id}/connect"), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert!(
        !h.config.master_key_file.exists(),
        "a lost key is never silently regenerated"
    );
    let (s, _) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::CONFLICT,
        "no new credential is stored without the key"
    );
}

#[tokio::test]
async fn failures_back_off_and_stale_config_cannot_overwrite() {
    let mut h = harness().await;
    // A window that cannot lapse by itself: a slow machine must not turn "still backing off" into "expired" (#214). The
    // test expires it explicitly instead of sleeping.
    h.app = build_with_backoff(
        &h.config,
        h.pool.clone(),
        &h.dir.join("bin"),
        (60_000, 600_000),
    );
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
    assert_eq!(
        sqlx::query("UPDATE integrations SET next_retry_at = 0 WHERE id = ?1")
            .bind(&id)
            .execute(&h.pool)
            .await
            .unwrap()
            .rows_affected(),
        1
    );
    let (s, v) = h
        .ok(
            "POST",
            &format!("/api/v1/integrations/{id}/reconnect"),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        v["retry_after_ms"].as_i64().unwrap() > 60_000,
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
async fn integrations_and_credentials_persist_across_restart() {
    let h = harness().await;
    let id = make(&h, gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))).await;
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
    let req = |uri: String, m: &str| {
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
            .oneshot(req(format!("/api/v1/integrations/{id}"), "GET"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        (r["has_secret"].as_bool(), r["name"].as_str()),
        (Some(true), Some("Gateway"))
    );
    // the stored credential decrypts after the restart: the attempt reaches the (closed) network instead of failing in the vault
    let r = json_of(
        app2.oneshot(req(format!("/api/v1/integrations/{id}/connect"), "POST"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        r["error_code"].as_str(),
        Some("ENDPOINT_UNREACHABLE"),
        "{r}"
    );
}

#[tokio::test]
async fn remote_credentials_are_mandatory_unless_the_owner_explicitly_opts_out_for_a_private_endpoint()
 {
    let h = harness().await;
    for (kind, cfg) in [
        (
            "hermes",
            json!({"url":format!("http://{CLOSED}"),"allow_local":true}),
        ),
        (
            "mcp",
            json!({"url":format!("http://{CLOSED}/mcp"),"allow_local":true}),
        ),
        (
            "adapter",
            json!({"url":format!("http://{CLOSED}"),"allow_local":true}),
        ),
        (
            "openai",
            json!({"base_url":format!("http://{CLOSED}/v1"),"allow_local":true}),
        ),
        (
            "anthropic",
            json!({"base_url":format!("http://{CLOSED}"),"allow_local":true}),
        ),
        (
            "webhooks",
            json!({"url":format!("http://{CLOSED}/h"),"allow_local":true}),
        ),
    ] {
        for secret in [None, Some("   ")] {
            let mut b = json!({"kind":kind,"name":"x","config":cfg});
            if let Some(s) = secret {
                b["secret"] = json!(s);
            }
            let (s, v) = h.ok("POST", "/api/v1/integrations", Some(b)).await;
            assert_eq!(
                (s, fail_code(&v)),
                (StatusCode::BAD_REQUEST, Some("REQUIRED")),
                "{kind} {secret:?}"
            );
        }
    }
    assert_eq!(h.count("SELECT count(*) FROM integrations").await, 0);
    // opt-out is explicit, needs the private-endpoint approval, and is never reported as authenticated
    let mut b = gateway(&format!("http://{CLOSED}/v1"), None);
    b["config"]["allow_unauthenticated"] = json!(true);
    let id = make(&h, b).await;
    let v = connect(&h, &id).await;
    assert_eq!(
        (v["has_secret"].as_bool(), v["status"].as_str()),
        (Some(false), Some("unavailable"))
    );
    assert_ne!(v["details"]["authentication"].as_str(), Some("verified"));
}

#[tokio::test]
async fn runtimes_and_providers_are_independent_and_nothing_is_required_at_startup() {
    let h = harness().await;
    let v = h.get("/api/v1/integrations").await;
    conforms("IntegrationList", &v);
    assert!(
        v["items"].as_array().unwrap().is_empty(),
        "a clean start has no integrations and needs none"
    );
    let hermes = make(&h, json!({"kind":"hermes","config":{"url":format!("http://{CLOSED}"),"allow_local":true},"secret":SECRET})).await;
    let codex = make(&h, json!({"kind":"codex"})).await;
    let two = make(&h, gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))).await;
    let three = make(&h, gateway(&format!("http://{CLOSED}/v1"), Some(SECRET))).await;
    assert_ne!(
        two, three,
        "several independent provider instances are allowed"
    );
    assert_eq!(
        connect(&h, &hermes).await["error_code"].as_str(),
        Some("ENDPOINT_UNREACHABLE")
    );
    // Hermes failing changes nothing about the other integrations
    assert_eq!(
        h.get(&format!("/api/v1/integrations/{codex}")).await["status"].as_str(),
        Some("disabled")
    );
    assert_eq!(
        connect(&h, &codex).await["error_code"].as_str(),
        Some("BINARY_NOT_FOUND")
    );
    h.ok(
        "POST",
        &format!("/api/v1/integrations/{hermes}/disable"),
        None,
    )
    .await;
    assert_eq!(
        h.get(&format!("/api/v1/integrations/{two}")).await["status"].as_str(),
        Some("disabled")
    );
    assert_eq!(
        h.ok("GET", "/api/v1/projects", None).await.0,
        StatusCode::OK,
        "core keeps working"
    );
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

/// Real directory, real files, real SQLite/FTS5: connect an Obsidian vault, sync incrementally, search,
/// detect removal, and write with conflict detection. The vault is a throw-away temp directory.
#[tokio::test]
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
async fn obsidian_vault_syncs_searches_and_writes_with_conflict_detection() {
    let h = harness().await;
    let vault = h.dir.join("vault");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
    std::fs::create_dir_all(vault.join("proj")).unwrap();
    std::fs::write(
        vault.join("alpha.md"),
        "---\ntitle: Alpha plan\ntags: [plan]\n---\nZebrafish rollout notes [[beta]]",
    )
    .unwrap();
    std::fs::write(vault.join("proj/beta.md"), "# Beta\nsecond note").unwrap();
    std::fs::write(vault.join(".obsidian/ignored.md"), "never indexed").unwrap();

    // Read-only vault: sync and search work, writes are refused.
    let id = make(
        &h,
        json!({"kind": "obsidian", "config": {"path": vault, "access": "read_only"}}),
    )
    .await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let base = format!("/api/v1/integrations/{id}/vault");
    assert_eq!(
        h.ok(
            "POST",
            &format!("{base}/sync"),
            Some(json!({"confirm": false}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (st, r) = h
        .ok(
            "POST",
            &format!("{base}/sync"),
            Some(json!({"confirm": true})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(
        (r["scanned"].as_i64(), r["added"].as_i64()),
        (Some(2), Some(2))
    );
    // Second sync is incremental: nothing changed, nothing re-versioned.
    let (_, r) = h
        .ok(
            "POST",
            &format!("{base}/sync"),
            Some(json!({"confirm": true})),
        )
        .await;
    assert_eq!(
        (
            r["added"].as_i64(),
            r["updated"].as_i64(),
            r["unchanged"].as_i64()
        ),
        (Some(0), Some(0), Some(2))
    );
    let hits = h.get(&format!("{base}/notes?q=zebrafish")).await;
    assert_eq!(hits["notes"].as_array().unwrap().len(), 1);
    assert_eq!(hits["notes"][0]["path"], "alpha.md");
    assert_eq!(
        h.get(&format!("{base}/notes?q=never")).await["notes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    // User input is never FTS syntax.
    assert_eq!(
        h.call(
            "GET",
            &format!("{base}/notes?q=%22%20OR%20*"),
            None,
            false,
            true
        )
        .await
        .0,
        StatusCode::OK
    );
    let (st, w) = h
        .ok(
            "POST",
            &format!("{base}/write"),
            Some(json!({"confirm": true, "path": "x.md", "markdown": "x"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{w}");
    assert!(!vault.join("x.md").exists());

    // Changed + removed files are detected; removed notes are marked, not deleted.
    std::fs::write(vault.join("alpha.md"), "Zebrafish and quokka").unwrap();
    std::fs::remove_file(vault.join("proj/beta.md")).unwrap();
    let (_, r) = h
        .ok(
            "POST",
            &format!("{base}/sync"),
            Some(json!({"confirm": true})),
        )
        .await;
    assert_eq!(
        (r["updated"].as_i64(), r["removed"].as_i64()),
        (Some(1), Some(1))
    );
    assert_eq!(
        h.get(&format!("{base}/notes?q=quokka")).await["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM knowledge_notes WHERE status = 'removed'")
            .await,
        1
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM knowledge_versions v JOIN knowledge_notes n ON n.id=v.note_id WHERE n.relative_path='alpha.md'").await, 2);

    // Read-write vault: create, update with the right hash, conflict with a stale one.
    let rev = h.get(&format!("/api/v1/integrations/{id}")).await["config_revision"]
        .as_i64()
        .unwrap();
    let (st, v) = h
        .ok(
            "PATCH",
            &format!("/api/v1/integrations/{id}"),
            Some(
                json!({"config_revision": rev, "config": {"path": vault, "access": "read_write"}}),
            ),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let put = |path: &str, md: &str, hash: Option<&str>| {
        let mut b = json!({"confirm": true, "path": path, "markdown": md});
        if let Some(x) = hash {
            b["expected_hash"] = json!(x);
        }
        b
    };
    let (st, c) = h
        .ok(
            "POST",
            &format!("{base}/write"),
            Some(put("new/n.md", "# Fresh note\nokapi", None)),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{c}");
    let h1 = c["hash"].as_str().unwrap().to_owned();
    assert_eq!(
        std::fs::read_to_string(vault.join("new/n.md")).unwrap(),
        "# Fresh note\nokapi"
    );
    assert_eq!(
        h.get(&format!("{base}/notes?q=okapi")).await["notes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        h.ok(
            "POST",
            &format!("{base}/write"),
            Some(put("new/n.md", "x", None))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (st, c2) = h
        .ok(
            "POST",
            &format!("{base}/write"),
            Some(put("new/n.md", "# Fresh note\nokapi v2", Some(&h1))),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{c2}");
    assert_eq!(
        h.ok(
            "POST",
            &format!("{base}/write"),
            Some(put("new/n.md", "stale", Some(&h1)))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        std::fs::read_to_string(vault.join("new/n.md")).unwrap(),
        "# Fresh note\nokapi v2"
    );
    for bad in ["../escape.md", ".obsidian/x.md", "/abs.md", "note.txt"] {
        assert_eq!(
            h.ok("POST", &format!("{base}/write"), Some(put(bad, "x", None)))
                .await
                .0,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    assert!(!h.dir.join("escape.md").exists());
    // The write also re-indexed only that file: the earlier removal marker is untouched.
    assert_eq!(
        h.count("SELECT COUNT(*) FROM knowledge_notes WHERE status = 'removed'")
            .await,
        1
    );
    // A vault that disappears pauses vault access with a stable code; native knowledge is unaffected.
    std::fs::remove_dir_all(&vault).unwrap();
    let (st, e) = h
        .ok(
            "POST",
            &format!("{base}/sync"),
            Some(json!({"confirm": true})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT, "{e}");
    assert_eq!(fail_code(&e), Some("VAULT_NOT_FOUND"));
}

/// In-app notification centre on the real DB, driven by a real state change: a vault directory that exists,
/// disappears and returns. No credentials involved; alert routing is opt-in per channel and validated.
#[tokio::test]
#[allow(clippy::many_single_char_names, clippy::too_many_lines)]
async fn in_app_notifications_follow_real_state_changes_with_read_state() {
    let h = harness().await;
    assert_eq!(
        h.call("GET", "/api/v1/alerts", None, false, false).await.0,
        StatusCode::UNAUTHORIZED
    );
    let empty = h.get("/api/v1/alerts").await;
    assert_eq!(
        (
            empty["notifications"].as_array().unwrap().len(),
            empty["unread"].as_i64()
        ),
        (0, Some(0))
    );

    let vault = h.dir.join("v");
    std::fs::create_dir_all(&vault).unwrap();
    let id = make(
        &h,
        json!({"kind": "obsidian", "config": {"path": vault, "access": "read_only"}}),
    )
    .await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    // First connection of a new instance is not an alert.
    assert_eq!(h.get("/api/v1/alerts").await["unread"], 0);
    std::fs::remove_dir_all(&vault).unwrap();
    let t = h
        .ok("POST", &format!("/api/v1/integrations/{id}/test"), None)
        .await
        .1;
    assert_eq!(t["status"], "unavailable");
    let n = h.get("/api/v1/alerts").await;
    assert_eq!(n["unread"], 1);
    assert_eq!(n["notifications"][0]["kind"], "integration.unavailable");
    assert_eq!(n["notifications"][0]["severity"], "error");
    assert_eq!(n["notifications"][0]["entity_id"], id);
    assert!(
        !n.to_string().contains(vault.to_str().unwrap()),
        "no filesystem path in notifications"
    );

    std::fs::create_dir_all(&vault).unwrap();
    // The failed probe backs off; wait out the (test-sized) gate, then reconnect for real.
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let n = h.get("/api/v1/alerts").await;
    // Recovery resolves the failure alert: only the recovery notice is unread.
    assert_eq!(n["unread"], 1);
    assert_eq!(n["notifications"][0]["kind"], "integration.recovered");
    let failed = n["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "integration.unavailable")
        .unwrap();
    assert_eq!(
        (failed["resolved"].as_bool(), failed["occurrences"].as_i64()),
        (Some(true), Some(1))
    );

    // Read state: by id, back to unread, all; invalid bodies are rejected.
    let nid = n["notifications"][0]["id"].as_str().unwrap().to_owned();
    let (s, r) = h
        .ok("POST", "/api/v1/alerts/read", Some(json!({"ids": [nid]})))
        .await;
    assert_eq!((s, r["unread"].as_i64()), (StatusCode::OK, Some(0)));
    assert_eq!(
        h.get("/api/v1/alerts?unread=true").await["notifications"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let (_, r) = h
        .ok(
            "POST",
            "/api/v1/alerts/read",
            Some(json!({"ids": [nid], "read": false})),
        )
        .await;
    assert_eq!(r["unread"], 1);
    let (_, r) = h
        .ok("POST", "/api/v1/alerts/read", Some(json!({"all": true})))
        .await;
    assert_eq!(r["unread"], 0);
    for bad in [
        json!({}),
        json!({"all": true, "ids": ["a"]}),
        json!({"ids": []}),
        json!({"x": 1}),
    ] {
        let status = h.ok("POST", "/api/v1/alerts/read", Some(bad)).await.0;
        assert!(
            [StatusCode::BAD_REQUEST, StatusCode::UNPROCESSABLE_ENTITY].contains(&status),
            "{status}"
        );
    }
    assert_eq!(
        h.call(
            "POST",
            "/api/v1/alerts/read",
            Some(json!({"all": true})),
            false,
            true
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Alert routing is an explicit per-channel opt-in, and only channels accept it.
    let tg = |extra: Value| {
        let mut c = json!({"chat_id": "123", "allow_local": true});
        c.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"kind": "telegram", "config": c, "secret": "1234567:channel-token-for-validation-only"})
    };
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations",
            Some(tg(json!({"notify_alerts": true})))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        h.ok(
            "POST",
            "/api/v1/integrations",
            Some(tg(json!({"notify_alerts": "yes"})))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.ok("POST", "/api/v1/integrations", Some(json!({"kind": "obsidian", "config": {"path": vault, "access": "read_only", "notify_alerts": true}}))).await.0,
        StatusCode::BAD_REQUEST
    );
}

// Regression: GitHub write bodies carry free-form fields next to `confirm`; the request must reach the domain
// checks (here: the instance is not connected) instead of failing JSON deserialization.
#[tokio::test]
async fn github_write_body_reaches_domain_checks_and_supervised_accepts_a_repository() {
    let h = harness().await;
    let id = make(
        &h,
        json!({"kind":"github","config":{"mode":"supervised","repository":"owner/verification"}}),
    )
    .await;
    for (resource, body) in [
        ("issues", json!({"confirm":true,"title":"t"})),
        ("branches", json!({"confirm":true,"name":"issue/1-x"})),
        (
            "files",
            json!({"confirm":true,"path":"a.md","branch":"b","content":"c","message":"m"}),
        ),
    ] {
        let (s, v) = h
            .ok(
                "POST",
                &format!("/api/v1/integrations/{id}/github/{resource}"),
                Some(body),
            )
            .await;
        assert_eq!(
            (s, fail_code(&v)),
            (StatusCode::BAD_REQUEST, Some("OPERATION_UNAVAILABLE")),
            "{resource}"
        );
    }
}

// Regression (Router Thokcer): an endpoint cannot be marked unauthenticated while a credential is stored.
#[tokio::test]
async fn unauthenticated_flag_and_credential_are_mutually_exclusive() {
    let h = harness().await;
    let cfg =
        json!({"base_url":"http://127.0.0.1:1","allow_local":true,"allow_unauthenticated":true});
    let (s, v) = h
        .ok(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"openai","name":"R","config":cfg,"secret":"sk-test-not-real"})),
        )
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (
            StatusCode::BAD_REQUEST,
            Some("UNAUTHENTICATED_WITH_CREDENTIAL")
        )
    );
    // a stored credential blocks switching the flag on later
    let id = make(
        &h,
        json!({"kind":"openai","name":"R2","config":{"base_url":"http://127.0.0.1:1","allow_local":true},"secret":"sk-test-not-real"}),
    )
    .await;
    let row = h.get(&format!("/api/v1/integrations/{id}")).await;
    let (s, v) = h
        .ok(
            "PATCH",
            &format!("/api/v1/integrations/{id}"),
            Some(json!({"config_revision":row["config_revision"],"config":cfg})),
        )
        .await;
    assert_eq!(
        (s, fail_code(&v)),
        (
            StatusCode::BAD_REQUEST,
            Some("UNAUTHENTICATED_WITH_CREDENTIAL")
        )
    );
}

/// A real loopback HTTP server that answers every request with `reply` (a complete HTTP/1.1 response).
async fn serve_forever(reply: Vec<u8>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let reply = reply.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(&reply).await;
                let _ = s.shutdown().await;
            });
        }
    });
    format!("http://127.0.0.1:{port}/v1")
}

#[tokio::test]
async fn large_model_catalogues_are_discovered_searchable_and_bounded() {
    let h = harness().await;
    // 6000 models with the extra metadata routers attach: ~1 MiB, far over the old 256 KiB response limit.
    let data: Vec<Value> = (0..6000)
        .map(|n| json!({"id": format!("provider{}/model-{n}", n % 40), "object": "model", "owned_by": "router",
            "meta": {"description": "x".repeat(120), "tags": ["chat", "tools"]}}))
        .collect();
    let body = serde_json::to_vec(&json!({"object": "list", "data": data})).unwrap();
    assert!(body.len() > 900_000);
    let reply = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes(),
        body,
    ]
    .concat();
    let url = serve_forever(reply).await;
    let id = make(&h, gateway(&url, Some(SECRET))).await;
    let v = connect(&h, &id).await;
    assert_eq!(v["status"], "connected", "{v}");
    assert_eq!(v["details"]["models_total"], 6000);
    assert_eq!(v["details"]["models_truncated"], true);
    assert_eq!(v["details"]["authentication"], "verified");
    // list responses stay light; the full bounded catalogue is searchable
    let listed = h.get(&format!("/api/v1/integrations/{id}")).await;
    assert_eq!(listed["details"]["models"].as_array().unwrap().len(), 50);
    let r = h
        .get(&format!(
            "/api/v1/integrations/{id}/models?q=PROVIDER7/model-4&limit=5"
        ))
        .await;
    let names: Vec<&str> = r["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        names.contains(&"provider7/model-47") && names.contains(&"provider7/model-407"),
        "{r}"
    );
    assert!(names.len() <= 5);
    assert_eq!(r["total"], 6000);
    assert!(!r.to_string().contains(SECRET));
}

#[tokio::test]
async fn an_oversized_discovery_reply_is_bounded_and_not_reported_as_a_connection_failure() {
    let h = harness().await;
    // Declared length 64 MiB: refused from the head, nothing is buffered.
    let url = serve_forever(b"HTTP/1.1 200 OK\r\nContent-Length: 67108864\r\n\r\n{".to_vec()).await;
    let id = make(&h, gateway(&url, Some(SECRET))).await;
    let v = connect(&h, &id).await;
    assert_eq!(v["status"], "unavailable");
    assert_eq!(v["error_code"], "RESPONSE_TOO_LARGE");
    let d = &v["details"];
    assert_eq!(d["connectivity"], "verified", "{d}");
    assert_eq!(d["operation"], "model_discovery");
    assert_eq!(d["response_limit_bytes"], 8 * 1024 * 1024);
    assert_eq!(d["response_exceeded"], true);
}

/// Real loopback provider: `GET` answers a model list, each `POST` pops the next scripted reply and records the
/// request body so the exact wire request can be asserted.
async fn scripted_provider(
    replies: Vec<String>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let queue = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(
        replies,
    )));
    let (s2, q2) = (seen.clone(), queue);
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let (seen, queue) = (s2.clone(), q2.clone());
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let mut req = String::from_utf8_lossy(&buf[..n]).into_owned();
                while req.starts_with("POST") && !req.contains("\r\n\r\n{")
                    || (req.starts_with("POST") && !req.trim_end().ends_with('}'))
                {
                    let more = s.read(&mut buf).await.unwrap_or(0);
                    if more == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..more]));
                }
                let reply = if req.starts_with("GET") {
                    r#"{"object":"list","data":[{"id":"reasoner-1"},{"id":"plain-1"}]}"#.to_owned()
                } else {
                    seen.lock()
                        .unwrap()
                        .push(req.split("\r\n\r\n").nth(1).unwrap_or("").to_owned());
                    queue
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or_else(|| "{}".into())
                };
                let (status, body) = reply
                    .strip_prefix("400:")
                    .map_or(("200 OK", reply.as_str()), |b| ("400 Bad Request", b));
                let out = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(out.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), seen)
}

async fn infer(h: &Harness, id: &str, model: &str) -> Value {
    h.ok(
        "POST",
        &format!("/api/v1/integrations/{id}/verify-inference"),
        Some(json!({"confirm": true, "model": model})),
    )
    .await
    .1
}

#[tokio::test]
async fn reasoning_models_get_a_real_budget_and_empty_replies_are_classified_not_connection_failures()
 {
    let h = harness().await;
    let exhausted = r#"{"model":"reasoner-1","choices":[{"message":{"content":null,"reasoning_content":"private thoughts"},"finish_reason":"length"}],"usage":{"prompt_tokens":9,"completion_tokens":512,"completion_tokens_details":{"reasoning_tokens":512}}}"#;
    let ok = r#"{"model":"reasoner-1","choices":[{"message":{"content":"OK"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":40,"completion_tokens_details":{"reasoning_tokens":38}}}"#;
    let (url, seen) = scripted_provider(vec![exhausted.into(), "400:{\"error\":{\"message\":\"Unsupported parameter: 'max_tokens' is not supported, use 'max_completion_tokens'\"}}".into(), ok.into()]).await;
    let id = make(&h, gateway(&url, Some(SECRET))).await;
    assert_eq!(connect(&h, &id).await["status"], "connected");

    // 1) the budget is exhausted by reasoning: honest, specific, connection state untouched, nothing leaked
    let v = infer(&h, &id, "reasoner-1").await;
    assert_eq!(v["status"], "connected", "{v}");
    assert_eq!(v["error_code"], "INFERENCE_OUTPUT_LIMIT_REACHED");
    assert_eq!(v["details"]["authentication"], "verified");
    assert_eq!(v["details"]["inference_ready"], false);
    let a = &v["details"]["inference_attempt"];
    assert_eq!(a["model"], "reasoner-1");
    assert_eq!(a["diagnostics"]["finish_reason"], "length");
    assert_eq!(a["diagnostics"]["reasoning_present"], true);
    assert_eq!(a["diagnostics"]["content_present"], false);
    assert_eq!(a["diagnostics"]["reasoning_tokens"], 512);
    assert!(!v.to_string().contains("private thoughts") && !v.to_string().contains(SECRET));
    let sent: Value = serde_json::from_str(&seen.lock().unwrap()[0]).unwrap();
    assert_eq!(sent["max_tokens"], 512);
    assert_eq!(sent["messages"][0]["content"], "Reply with exactly OK.");
    assert_eq!(sent["model"], "reasoner-1");

    // wait out the backend cooldown (test-sized), then the provider asks for max_completion_tokens: one corrected
    // resend (a 400 is never billed), and a real answer verifies exactly that model
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let v = infer(&h, &id, "reasoner-1").await;
    assert_eq!(v["error_code"], Value::Null, "{v}");
    assert_eq!(v["details"]["inference_ready"], true);
    let i = &v["details"]["inference"];
    assert_eq!(
        (
            i["verified"].clone(),
            i["model"].clone(),
            i["response"].clone()
        ),
        (json!(true), json!("reasoner-1"), json!("OK"))
    );
    assert_eq!(i["diagnostics"]["token_parameter"], "max_completion_tokens");
    assert_eq!(i["config_revision"], v["config_revision"]);
    let bodies = seen.lock().unwrap().clone();
    assert_eq!(bodies.len(), 3);
    let third: Value = serde_json::from_str(&bodies[2]).unwrap();
    assert!(third.get("max_tokens").is_none() && third["max_completion_tokens"] == 512);
}

#[tokio::test]
async fn invalid_and_provider_error_replies_have_their_own_codes_and_never_verify() {
    let h = harness().await;
    let (url, _) = scripted_provider(vec![
        r#"{"error":{"message":"quota"}}"#.into(),
        "data: {\"choices\":[]}\n\ndata: [DONE]\n\n".into(),
        r#"{"choices":[{"message":{"content":""},"finish_reason":"stop"}]}"#.into(),
    ])
    .await;
    let id = make(&h, gateway(&url, Some(SECRET))).await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    for (n, want) in [
        "INFERENCE_PROVIDER_ERROR",
        "INFERENCE_UNEXPECTED_STREAM",
        "INFERENCE_EMPTY_CONTENT",
    ]
    .into_iter()
    .enumerate()
    {
        if n > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(
                1500 * u64::try_from(n).unwrap(),
            ))
            .await;
        }
        let v = infer(&h, &id, "plain-1").await;
        assert_eq!(v["error_code"], want, "{v}");
        assert_eq!(v["status"], "connected");
        assert_eq!(v["details"]["inference_ready"], false);
    }
}

/// Real loopback Anthropic-style provider: records every request head, answers `GET /v1/models` and
/// `POST /v1/messages` (content blocks), and 404s anything else.
async fn anthropic_provider() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let (port, seen, _) = anthropic_provider_handle().await;
    (port, seen)
}
type Seen = std::sync::Arc<std::sync::Mutex<Vec<String>>>;
async fn anthropic_provider_handle() -> (u16, Seen, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 65536];
                let mut req = String::new();
                loop {
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if req.starts_with("GET") || req.trim_end().ends_with('}') {
                        break;
                    }
                }
                log.lock().unwrap().push(req.clone());
                let line = req.lines().next().unwrap_or("");
                let (status, body) = if line.starts_with("GET /v1/models ") {
                    (
                        "200 OK",
                        r#"{"data":[{"type":"model","id":"claude-x"},{"type":"model","id":"claude-y"}],"has_more":false}"#,
                    )
                } else if line.starts_with("POST /v1/messages ") {
                    (
                        "200 OK",
                        r#"{"id":"m","type":"message","role":"assistant","model":"claude-x","content":[{"type":"thinking","thinking":"..."},{"type":"text","text":"OK"}],"stop_reason":"end_turn","usage":{"input_tokens":11,"output_tokens":7}}"#,
                    )
                } else {
                    ("404 Not Found", r#"{"error":"not found"}"#)
                };
                let out = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(out.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (port, seen, handle)
}

#[tokio::test]
async fn anthropic_brain_saves_without_models_normalizes_urls_and_speaks_the_messages_protocol() {
    let h = harness().await;
    let (port, seen) = anthropic_provider().await;
    for (n, base) in [
        format!("http://127.0.0.1:{port}"),
        format!("http://127.0.0.1:{port}/v1/"),
    ]
    .into_iter()
    .enumerate()
    {
        // no manual models, no default model: both are optional
        let id = make(
            &h,
            json!({"kind":"anthropic","name":format!("Anthropic {n}"),"config":{"base_url":base,"allow_local":true,"models":[]},"secret":SECRET}),
        )
        .await;
        let v = connect(&h, &id).await;
        assert_eq!(v["status"], "connected", "{base}: {v}");
        assert_eq!(v["details"]["protocol"], "anthropic");
        assert_eq!(v["details"]["models_source"], "discovered");
        assert_eq!(v["details"]["models_total"], 2);
        // no model chosen and no default: nothing is sent, nothing is guessed
        let before = seen.lock().unwrap().len();
        let v = infer_raw(&h, &id, None).await;
        assert_eq!(v["error_code"], "NO_MODEL_SELECTED", "{v}");
        assert_eq!(
            seen.lock().unwrap().len(),
            before,
            "no request without an explicit model"
        );
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let v = infer_raw(&h, &id, Some("claude-x")).await;
        assert_eq!(v["error_code"], Value::Null, "{v}");
        assert_eq!(v["details"]["inference"]["response"], "OK");
        assert_eq!(v["details"]["inference"]["model"], "claude-x");
        assert_eq!(v["details"]["inference"]["input_tokens"], 11);
        assert_eq!(
            v["details"]["inference"]["diagnostics"]["reasoning_present"],
            true
        );
    }
    let reqs = seen.lock().unwrap().clone();
    assert!(
        reqs.iter().all(|r| !r.contains("/v1/v1")),
        "no duplicated version path"
    );
    let msg = reqs
        .iter()
        .find(|r| r.starts_with("POST /v1/messages"))
        .unwrap()
        .to_ascii_lowercase();
    assert!(
        msg.contains(&format!("x-api-key: {}", SECRET.to_ascii_lowercase()))
            && msg.contains("anthropic-version: 2023-06-01")
    );
    assert!(
        !msg.contains("authorization:"),
        "Anthropic requests never use a Bearer header"
    );
    assert!(msg.contains("\"max_tokens\":512") && msg.contains("reply with exactly ok."));
}

async fn infer_raw(h: &Harness, id: &str, model: Option<&str>) -> Value {
    let mut b = json!({"confirm": true});
    if let Some(m) = model {
        b["model"] = json!(m);
    }
    h.ok(
        "POST",
        &format!("/api/v1/integrations/{id}/verify-inference"),
        Some(b),
    )
    .await
    .1
}

#[tokio::test]
async fn providers_without_model_discovery_accept_manual_models_and_say_so() {
    let h = harness().await;
    // a real server that has no /v1/models at all
    let (port, _) = anthropic_provider().await;
    let id = make(
        &h,
        json!({"kind":"custom-model","name":"Manual","config":{"base_url":format!("http://127.0.0.1:{port}/nowhere"),"allow_local":true,"protocol":"anthropic","models":["claude-x"]},"secret":SECRET}),
    )
    .await;
    let v = connect(&h, &id).await;
    assert_eq!(v["status"], "connected", "{v}");
    assert_eq!(v["details"]["capability"], "manual_models");
    assert_eq!(v["details"]["models_source"], "manual");
    assert_eq!(v["details"]["models"], json!(["claude-x"]));
    assert_ne!(
        v["details"]["inference_ready"],
        json!(true),
        "manual models are never verified without inference"
    );
}

/// A real loopback provider that answers `GET /v1/models` after a delay and counts every request it receives.
async fn slow_provider(delay_ms: u64) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = l.accept().await else {
                return;
            };
            let n = n.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let _ = s.read(&mut buf).await;
                n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                let body = r#"{"data":[{"id":"m1"}]}"#;
                let out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(out.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (port, hits)
}

#[tokio::test]
async fn testing_one_instance_contacts_only_that_instances_provider_and_never_runs_twice_at_once() {
    use std::sync::atomic::Ordering::SeqCst;
    let h = harness().await;
    let (pa, hits_a) = slow_provider(700).await;
    let (pb, hits_b) = slow_provider(0).await;
    let mk = |name: &str, kind: &str, port: u16| json!({"kind":kind,"name":name,"config":{"base_url":format!("http://127.0.0.1:{port}/v1"),"allow_local":true},"secret":SECRET});
    let a = make(&h, mk("A", "openai", pa)).await;
    let b = make(&h, mk("B", "openai", pb)).await;
    let c = make(&h, mk("C", "anthropic", pb)).await;
    assert_eq!(connect(&h, &a).await["status"], "connected");
    assert_eq!(connect(&h, &b).await["status"], "connected");
    let (a0, b0) = (hits_a.load(SeqCst), hits_b.load(SeqCst));
    let before_b = h.get(&format!("/api/v1/integrations/{b}")).await;
    let before_c = h.get(&format!("/api/v1/integrations/{c}")).await;

    // listing and showing never reach any provider
    h.get("/api/v1/integrations").await;
    h.get(&format!("/api/v1/integrations/{a}")).await;
    assert_eq!(
        (hits_a.load(SeqCst), hits_b.load(SeqCst)),
        (a0, b0),
        "reads are local-only"
    );

    // two concurrent Tests of A: one runs, the other is refused without any outbound request
    let uri = format!("/api/v1/integrations/{a}/test");
    let (r1, r2) = tokio::join!(h.ok("POST", &uri, None), async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        h.ok("POST", &uri, None).await
    });
    let mut statuses = [r1.0.as_u16(), r2.0.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses[0], 200, "{r1:?} {r2:?}");
    assert_eq!(statuses[1], 400, "{r1:?} {r2:?}");
    let refused = if r1.0 == StatusCode::OK { &r2.1 } else { &r1.1 };
    assert_eq!(fail_code(refused), Some("OPERATION_IN_PROGRESS"));
    assert!(
        hits_a.load(SeqCst) - a0 <= 1,
        "model discovery for A ran once"
    );
    assert_eq!(
        hits_b.load(SeqCst),
        b0,
        "B's provider was never contacted by A's Test"
    );

    // unrelated instances are byte-for-byte unchanged, and A's claim is released afterwards
    assert_eq!(h.get(&format!("/api/v1/integrations/{b}")).await, before_b);
    assert_eq!(h.get(&format!("/api/v1/integrations/{c}")).await, before_c);
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert_eq!(h.ok("POST", &uri, None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_later_test_keeps_the_verified_inference_of_the_same_configuration() {
    let h = harness().await;
    let (port, _) = anthropic_provider().await;
    let id = make(
        &h,
        json!({"kind":"anthropic","name":"Keep","config":{"base_url":format!("http://127.0.0.1:{port}"),"allow_local":true},"secret":SECRET}),
    )
    .await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let v = infer_raw(&h, &id, Some("claude-x")).await;
    assert_eq!(v["details"]["inference"]["verified"], true, "{v}");
    let t = h
        .ok("POST", &format!("/api/v1/integrations/{id}/test"), None)
        .await
        .1;
    assert_eq!(t["status"], "connected", "{t}");
    assert_eq!(t["details"]["inference"]["verified"], true, "{t}");
    assert_eq!(t["details"]["inference"]["model"], "claude-x");
    assert_eq!(t["details"]["inference_ready"], true);
    let shown = h.get(&format!("/api/v1/integrations/{id}")).await;
    assert_eq!(shown["details"]["inference"]["response"], "OK");
}

#[tokio::test]
async fn verification_history_survives_failed_tests_rename_disable_enable_and_is_never_current_for_another_endpoint()
 {
    let h = harness().await;
    let (port, _, provider) = anthropic_provider_handle().await;
    let (other, _) = anthropic_provider().await;
    let id = make(
        &h,
        json!({"kind":"anthropic","name":"Hist","config":{"base_url":format!("http://127.0.0.1:{port}"),"allow_local":true},"secret":SECRET}),
    )
    .await;
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let v = infer_raw(&h, &id, Some("claude-x")).await;
    assert_eq!(v["details"]["inference"]["current"], true, "{v}");
    let at = v["details"]["inference"]["at"].clone();

    // the provider goes away: a failed Test must not erase the history
    provider.abort();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let t = h
        .ok("POST", &format!("/api/v1/integrations/{id}/test"), None)
        .await
        .1;
    assert_ne!(t["status"], "connected", "{t}");
    assert_eq!(t["details"]["inference"]["at"], at, "{t}");
    assert_ne!(
        t["details"]["inference_ready"],
        json!(true),
        "no readiness while unreachable"
    );

    // rename + disable + enable keep the history and it still verifies the same endpoint
    let rev = fetch(&h, &id).await["config_revision"].as_i64().unwrap();
    let v = h
        .ok("PATCH", &format!("/api/v1/integrations/{id}"), Some(json!({"name":"Renamed","config":{"base_url":format!("http://127.0.0.1:{port}"),"allow_local":true},"config_revision":rev})))
        .await
        .1;
    assert_eq!(v["details"]["inference"]["at"], at, "rename: {v}");
    assert_eq!(v["details"]["inference"]["current"], true);
    let v = h
        .ok("POST", &format!("/api/v1/integrations/{id}/disable"), None)
        .await
        .1;
    assert_eq!(v["enabled"], false);
    assert_eq!(v["details"]["inference"]["at"], at, "disable: {v}");
    assert_eq!(
        v["details"]["inference_ready"],
        Value::Null,
        "a disabled instance is not ready"
    );

    // a different endpoint: the old record is history only and is flagged as not current
    let rev = fetch(&h, &id).await["config_revision"].as_i64().unwrap();
    let v = h
        .ok("PATCH", &format!("/api/v1/integrations/{id}"), Some(json!({"name":"Renamed","config":{"base_url":format!("http://127.0.0.1:{other}"),"allow_local":true},"config_revision":rev})))
        .await
        .1;
    assert_eq!(v["details"]["inference"]["current"], false, "{v}");
    assert_eq!(connect(&h, &id).await["status"], "connected");
    let v = fetch(&h, &id).await;
    assert_eq!(v["details"]["inference"]["current"], false);
    assert_ne!(
        v["details"]["inference_ready"],
        json!(true),
        "old evidence must not verify the new endpoint"
    );
    assert!(
        !v["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "inference_verified")
    );
}

async fn fetch(h: &Harness, id: &str) -> Value {
    h.get(&format!("/api/v1/integrations/{id}")).await
}

/// #219: credential rotation and configuration edits read before they write. A deferred SQLite transaction that reads and
/// then upgrades to a write fails at once (`SQLITE_BUSY_SNAPSHOT`, the busy timeout does not apply) when any other writer
/// committed in between, which surfaced as a spurious 500. Owner writes must wait for the writer lock instead.
#[tokio::test]
async fn owner_credential_and_config_writes_never_fail_when_another_writer_commits_concurrently() {
    let h = harness().await;
    let id = make(&h, gateway("http://127.0.0.1:1/v1", Some(SECRET))).await;
    sqlx::query("CREATE TABLE zz_background_writer (n INTEGER)")
        .execute(&h.pool)
        .await
        .unwrap();
    let pool = h.pool.clone();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = stop.clone();
    let writer = tokio::spawn(async move {
        let mut n = 0_i64;
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            n += 1;
            let _ = sqlx::query("INSERT INTO zz_background_writer (n) VALUES (?1)")
                .bind(n)
                .execute(&pool)
                .await;
            tokio::task::yield_now().await;
        }
    });
    let mut statuses = Vec::new();
    for round in 0..60 {
        let cur = h.get(&format!("/api/v1/integrations/{id}")).await;
        let version = cur["secret_version"].as_i64().unwrap();
        let revision = cur["config_revision"].as_i64().unwrap();
        let (s, _) = h
            .ok(
                "POST",
                &format!("/api/v1/integrations/{id}/rotate-secret"),
                Some(json!({"secret": format!("credential-store-test-value-{round:04}"), "secret_version": version})),
            )
            .await;
        statuses.push(s);
        let (s, _) = h
            .ok(
                "PATCH",
                &format!("/api/v1/integrations/{id}"),
                Some(json!({"name": format!("Gateway {round}"), "config_revision": revision})),
            )
            .await;
        statuses.push(s);
        // verification actions too (429 is the documented retry cooldown after a refused connection, not an error)
        for action in ["connect", "test", "disable"] {
            let (s, _) = h
                .ok("POST", &format!("/api/v1/integrations/{id}/{action}"), None)
                .await;
            statuses.push(s);
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    writer.await.unwrap();
    let bad: Vec<_> = statuses
        .iter()
        .filter(|s| {
            ![
                StatusCode::OK,
                StatusCode::CONFLICT,
                StatusCode::TOO_MANY_REQUESTS,
            ]
            .contains(*s)
        })
        .collect();
    assert!(bad.is_empty(), "unexpected statuses: {bad:?}");
}
