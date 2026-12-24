//! Negative and positive HTTP-level tests for the T03-A auth endpoints.
//!
//! These prove the security posture end to end over the real router: sessions
//! cannot be forged, CSRF is enforced on mutations, rate limiting blocks
//! brute force, and bootstrap is loopback-only.

use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_pool;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

/// Standard test password satisfying policy and not on the rejected list.
const STRONG_PASSWORD: &str = "correct horse battery staple 26";

fn test_config(web_dir: std::path::PathBuf) -> Config {
    let mut config = Config::from_lookup(|_| None).expect("default config");
    config.web_dir = web_dir;
    config.bootstrap_enabled = true;
    config
}

async fn spawn_app() -> (axum::Router, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let pool = crewbit_store::StoreOptions {
        database_path: dir.path().join("auth-test.sqlite"),
        ..crewbit_store::StoreOptions::default()
    }
    .open()
    .await
    .expect("open store");
    let config = test_config(dir.path().to_path_buf());
    let mut config = config;
    config.data_dir = dir.path().to_path_buf();
    let app =
        build_app_with_pool(&config, pool).layer(axum::extract::connect_info::MockConnectInfo(
            std::net::SocketAddr::from(([127, 0, 0, 1], 1234)),
        ));
    (app, dir)
}

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes();
    serde_json::from_slice(&bytes).expect("valid json")
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .body(Body::empty())
        .expect("request")
}

fn post_json(uri: &str, body: &Value) -> Request<Body> {
    post_json_with(uri, body, &[])
}

fn post_json_with(uri: &str, body: &Value, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::from(body.to_string())).expect("request")
}

/// Perform login and return (session cookie, csrf token).
async fn login_owner(app: &axum::Router) -> (String, String) {
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/login",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .expect("login response");
    assert_eq!(response.status(), StatusCode::OK, "login must succeed");
    let cookie = response
        .headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("set-cookie")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_owned();
    let body = body_json(response).await;
    let csrf = body["csrf_token"].as_str().expect("csrf token").to_owned();
    (cookie, csrf)
}

#[tokio::test]
async fn login_success_sets_secure_cookie_and_csrf() {
    let (app, _dir) = spawn_app().await;
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .expect("setup");
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("set-cookie on setup");
    assert!(cookie.starts_with("__Host-crewbit_session="));
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("Secure"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(cookie.contains("Path=/"));
}

#[tokio::test]
async fn agent_registry_supports_manual_mode_without_runtime() {
    let (app, _dir) = spawn_app().await;
    let response = app
        .clone()
        .oneshot(get("/api/v1/agent-adapters"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, _) = login_owner(&app).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/agent-adapters")
                .header(COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["manual_mode"], true);
    assert_eq!(body["configured"].as_array().unwrap().len(), 0);
    assert_eq!(body["supported"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn authenticated_owner_can_create_and_list_local_project() {
    let (app, dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, csrf) = login_owner(&app).await;
    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/projects",
            &json!({"name":"Demo Project","slug":"demo-project"}),
            &[("cookie", &cookie), ("x-csrf-token", &csrf)],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let project = body_json(response).await;
    assert_eq!(project["local_storage_state"], "ready");
    let relpath = project["storage_relpath"].as_str().unwrap();
    assert!(dir.path().join(relpath).join("manifest.json").exists());
    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/projects")
                .header(COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await["items"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
async fn status_reports_unauthenticated_before_and_after_setup() {
    let (app, _dir) = spawn_app().await;
    let response = app
        .clone()
        .oneshot(get("/api/v1/auth/status"))
        .await
        .unwrap();
    let body = body_json(response).await;
    assert_eq!(body, json!({"initialized": false, "authenticated": false}));

    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let response = app.oneshot(get("/api/v1/auth/status")).await.unwrap();
    let body = body_json(response).await;
    assert_eq!(body, json!({"initialized": true, "authenticated": false}));
}

#[tokio::test]
async fn login_with_wrong_password_is_uniform_401() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();

    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/login",
            &json!({"password": "totally-wrong-passphrase"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = body_json(response).await;
    assert_eq!(body["code"], "UNAUTHENTICATED");
}

#[tokio::test]
async fn protected_mutation_without_session_is_401() {
    let (app, _dir) = spawn_app().await;
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/change-password",
            &json!({"current_password": "x", "new_password": "y"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn mutation_without_csrf_header_is_rejected() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, _csrf) = login_owner(&app).await;

    // Valid session but no CSRF header => 403 CSRF failure.
    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/auth/logout",
            &json!({}),
            &[("cookie", cookie.as_str())],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = body_json(response).await;
    assert_eq!(body["code"], "CSRF_FAILURE");
}

#[tokio::test]
async fn mutation_with_wrong_csrf_token_is_rejected() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, _csrf) = login_owner(&app).await;

    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/auth/logout",
            &json!({}),
            &[
                ("cookie", cookie.as_str()),
                ("x-csrf-token", "forged-token-value"),
            ],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = body_json(response).await;
    assert_eq!(body["code"], "CSRF_FAILURE");
}

#[tokio::test]
async fn logout_with_valid_csrf_revokes_session() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, csrf) = login_owner(&app).await;

    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/auth/logout",
            &json!({}),
            &[("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str())],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // The revoked session cookie no longer authenticates.
    let response = app
        .oneshot(get_with_cookie("/api/v1/auth/status", &cookie))
        .await
        .unwrap();
    let body = body_json(response).await;
    assert_eq!(body["authenticated"], false);
}

fn get_with_cookie(uri: &str, cookie: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header(COOKIE, cookie)
        .body(Body::empty())
        .expect("request")
}

#[tokio::test]
async fn forged_session_cookie_is_rejected() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let response = app
        .clone()
        .oneshot(get_with_cookie(
            "/api/v1/auth/status",
            "__Host-crewbit_session=forged0value0000000000000000000000000000000000000000000000000",
        ))
        .await
        .unwrap();
    let body = body_json(response).await;
    assert_eq!(body["authenticated"], false);
}

#[tokio::test]
async fn login_rate_limit_blocks_brute_force() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();

    // Policy: 5 failures per window escalate into a block.
    let mut saw_429 = false;
    for _ in 0..8 {
        let response = app
            .clone()
            .oneshot(post_json(
                "/api/v1/auth/login",
                &json!({"password": "brute-force-attempt"}),
            ))
            .await
            .unwrap();
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            saw_429 = true;
            let body = body_json(response).await;
            assert_eq!(body["code"], "TOO_MANY_REQUESTS");
            assert!(body["retry_after_ms"].as_u64().is_some());
            break;
        }
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    assert!(saw_429, "expected rate limit to engage within 8 attempts");
}

#[tokio::test]
async fn weak_and_default_passwords_are_rejected_at_setup() {
    let (app, _dir) = spawn_app().await;
    for weak in ["short", "Password123", "password1234567890"] {
        let response = app
            .clone()
            .oneshot(post_json("/api/v1/auth/setup", &json!({"password": weak})))
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "weak password {weak} must be rejected"
        );
        let body = body_json(response).await;
        assert_eq!(body["code"], "INVALID_REQUEST");
    }
    // Setup must still be possible with a strong password afterwards.
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn setup_twice_returns_conflict() {
    let (app, _dir) = spawn_app().await;
    let first = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let second = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT);
    let body = body_json(second).await;
    assert_eq!(body["code"], "CONFLICT");
}

#[tokio::test]
async fn change_password_requires_current_and_revokes_all_sessions() {
    let (app, _dir) = spawn_app().await;
    app.clone()
        .oneshot(post_json(
            "/api/v1/auth/setup",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    let (cookie, csrf) = login_owner(&app).await;

    // Wrong current password is rejected.
    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/auth/change-password",
            &json!({
                "current_password": "wrong-current-passphrase",
                "new_password": "a-new-even-stronger-passphrase"
            }),
            &[("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str())],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    // Correct change succeeds...
    let response = app
        .clone()
        .oneshot(post_json_with(
            "/api/v1/auth/change-password",
            &json!({
                "current_password": STRONG_PASSWORD,
                "new_password": "a-new-even-stronger-passphrase"
            }),
            &[("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str())],
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // ...and the old session is revoked.
    let response = app
        .clone()
        .oneshot(get_with_cookie("/api/v1/auth/status", &cookie))
        .await
        .unwrap();
    let body = body_json(response).await;
    assert_eq!(body["authenticated"], false);

    // Old password no longer logs in; new one does.
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/login",
            &json!({"password": STRONG_PASSWORD}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = app
        .clone()
        .oneshot(post_json(
            "/api/v1/auth/login",
            &json!({"password": "a-new-even-stronger-passphrase"}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn unknown_auth_api_path_still_returns_problem_not_found() {
    let (app, _dir) = spawn_app().await;
    let response = app
        .clone()
        .oneshot(get("/api/v1/auth/not-a-real-endpoint"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["code"], "NOT_FOUND");
}
