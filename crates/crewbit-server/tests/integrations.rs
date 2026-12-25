//! T20 integration registry over the real router: auth/CSRF, unsupported rejection, disabled
//! integrations are never probed, probes are fenced and audited, no credential is accepted.
use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_runtime_path;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple 26";

struct Harness {
    app: axum::Router,
    cookie: String,
    csrf: String,
    log: std::path::PathBuf,
    pool: sqlx::SqlitePool,
    _dir: tempfile::TempDir,
}

async fn json_of(r: axum::response::Response) -> Value {
    let b = r.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&b).unwrap_or(Value::Null)
}

/// A fake `codex` CLI on a private PATH that records every execution.
async fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let log = dir.path().join("runs.log");
    let script = bin.join("codex");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho run >> {}\necho 'codex-cli 9.9.9'\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pool = crewbit_store::StoreOptions {
        database_path: dir.path().join("t.sqlite"),
        ..crewbit_store::StoreOptions::default()
    }
    .open()
    .await
    .unwrap();
    let mut config = Config::from_lookup(|_| None).unwrap();
    config.web_dir = dir.path().to_path_buf();
    config.data_dir = dir.path().to_path_buf();
    config.bootstrap_enabled = true;
    let app = build_app_with_runtime_path(&config, pool.clone(), Some(bin.into_os_string())).layer(
        axum::extract::connect_info::MockConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            1234,
        ))),
    );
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
        log,
        pool,
        _dir: dir,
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
    fn runs(&self) -> usize {
        std::fs::read_to_string(&self.log).map_or(0, |s| s.lines().count())
    }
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
    let (s, _) = h
        .call(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
            false,
            true,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(
        h.call(
            "POST",
            "/api/v1/integrations/codex/connect",
            None,
            false,
            true
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(h.runs(), 0);
}

#[tokio::test]
async fn clean_start_lists_everything_unconfigured_and_rejects_unsupported_kinds() {
    let h = harness().await;
    let (s, v) = h
        .call("GET", "/api/v1/integrations", None, false, true)
        .await;
    assert_eq!(s, StatusCode::OK);
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 15);
    assert!(
        items
            .iter()
            .all(|i| i["status"] == "not_configured" && i["enabled"] == false)
    );
    assert_eq!(items.iter().filter(|i| i["supported"] == true).count(), 3);
    for (kind, code) in [
        ("github", "SECRET_STORE_REQUIRED"),
        ("hermes", "NOT_IMPLEMENTED"),
        ("nope", "UNKNOWN_INTEGRATION"),
    ] {
        let (s, v) = h
            .call(
                "POST",
                "/api/v1/integrations",
                Some(json!({"kind": kind})),
                true,
                true,
            )
            .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{kind}");
        assert_eq!(v["field_errors"][0]["code"], code);
    }
    let (s, v) = h
        .call(
            "POST",
            "/api/v1/integrations/github/connect",
            None,
            true,
            true,
        )
        .await;
    assert_eq!(
        (s, v["field_errors"][0]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("SECRET_STORE_REQUIRED"))
    );
    assert_eq!(
        h.call(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex","token":"x"})),
            true,
            true
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(h.runs(), 0);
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

#[tokio::test]
async fn responses_conform_to_the_openapi_contract() {
    let h = harness().await;
    conforms(
        "IntegrationList",
        &h.call("GET", "/api/v1/integrations", None, false, true)
            .await
            .1,
    );
    conforms(
        "Integration",
        &h.call(
            "POST",
            "/api/v1/integrations/codex/connect",
            None,
            true,
            true,
        )
        .await
        .1,
    );
    conforms(
        "Integration",
        &h.call(
            "POST",
            "/api/v1/integrations/open_code/connect",
            None,
            true,
            true,
        )
        .await
        .1,
    );
    conforms(
        "IntegrationList",
        &h.call("GET", "/api/v1/integrations", None, false, true)
            .await
            .1,
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn disabled_integrations_are_never_probed_and_lifecycle_is_audited() {
    let h = harness().await;
    let (s, v) = h
        .call(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
            true,
            true,
        )
        .await;
    assert_eq!(
        (s, v["status"].as_str(), v["enabled"].as_bool()),
        (StatusCode::CREATED, Some("disabled"), Some(false))
    );
    assert_eq!(
        h.call(
            "POST",
            "/api/v1/integrations",
            Some(json!({"kind":"codex"})),
            true,
            true
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    // disabled: test refuses and the runtime is not executed
    assert_eq!(
        h.call("POST", "/api/v1/integrations/codex/test", None, true, true)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(h.runs(), 0);
    // connect = enable + one probe
    let (s, v) = h
        .call(
            "POST",
            "/api/v1/integrations/codex/connect",
            None,
            true,
            true,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        (
            v["status"].as_str(),
            v["observed_version"].as_str(),
            v["enabled"].as_bool()
        ),
        (Some("connected"), Some("codex-cli 9.9.9"), Some(true))
    );
    assert_eq!(v["capabilities"], json!(["cli_available"]));
    assert_eq!(h.runs(), 1);
    assert_eq!(
        h.call("POST", "/api/v1/integrations/codex/test", None, true, true)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(h.runs(), 2);
    let (_, v) = h
        .call(
            "POST",
            "/api/v1/integrations/codex/reconnect",
            None,
            true,
            true,
        )
        .await;
    assert_eq!(v["config_revision"], 3);
    assert_eq!(h.runs(), 3);
    // disable stops probing again
    let (_, v) = h
        .call(
            "POST",
            "/api/v1/integrations/codex/disable",
            None,
            true,
            true,
        )
        .await;
    assert_eq!(
        (v["status"].as_str(), v["observed_version"].is_null()),
        (Some("disabled"), true)
    );
    assert_eq!(
        h.call("POST", "/api/v1/integrations/codex/test", None, true, true)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.call(
            "POST",
            "/api/v1/integrations/codex/reconnect",
            None,
            true,
            true
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(h.runs(), 4);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE scope='integrations'")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert!(audited >= 5);
    let leaked: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE safe_diff_json LIKE '%secret%' OR safe_diff_json LIKE '%token%'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(leaked, 0);
    assert_eq!(
        h.call("DELETE", "/api/v1/integrations/codex", None, true, true)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let (_, v) = h
        .call("GET", "/api/v1/integrations/codex", None, false, true)
        .await;
    assert_eq!(v["status"], "not_configured");
}

#[tokio::test]
async fn missing_runtime_is_reported_unavailable_and_credentials_are_refused() {
    let h = harness().await;
    let (s, v) = h
        .call(
            "POST",
            "/api/v1/integrations/open_code/connect",
            None,
            true,
            true,
        )
        .await;
    assert_eq!(
        (s, v["status"].as_str(), v["error_code"].as_str()),
        (
            StatusCode::OK,
            Some("unavailable"),
            Some("BINARY_NOT_FOUND")
        )
    );
    let (s, v) = h
        .call(
            "POST",
            "/api/v1/integrations/open_code/rotate-secret",
            Some(json!({"secret":"sk-should-never-be-read"})),
            true,
            true,
        )
        .await;
    assert_eq!(
        (s, v["field_errors"][0]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("SECRET_STORE_UNAVAILABLE"))
    );
    assert!(!v.to_string().contains("sk-should"));
    assert_eq!(
        h.call("POST", "/api/v1/integrations/ghost/test", None, true, true)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
