//! Crew-assisted Project provisioning (#226 Slice C): review digest, idempotency, PRD mapping, starting points,
//! repository step and recovery, over the real router.
//!
//! DETERMINISTIC FIXTURE TESTS. "GitHub" is a loopback server owned by this file, reached through a scoped-token
//! integration with a fixture token. Nothing here creates or reads a real repository: none of this is live acceptance.
#![allow(
    clippy::too_many_lines,
    clippy::significant_drop_tightening,
    clippy::many_single_char_names,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::assert_is_empty
)]
use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_integration_options;
use crewbit_server::integrations::IntegrationOptions;
use crewbit_store::repo::provisioning::ProvisioningRepository;
use crewbit_store::{CrewActor, CrewFields, CrewRepository};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple";
const NOW: i64 = 1_700_000_000_000;

/// How the fixture answers the next repository creation.
#[derive(Clone, Copy, Default, PartialEq)]
enum Create {
    #[default]
    Ok,
    Refuse,
    /// The repository is created but the answer is lost.
    LoseAnswer,
    /// A server error with nothing created.
    Fail,
}

#[derive(Default)]
struct Fake {
    repos: HashSet<String>,
    create: Create,
    /// `METHOD path` of every request, in order.
    log: Vec<String>,
    bodies: Vec<Value>,
}
impl Fake {
    fn writes(&self) -> usize {
        self.log.iter().filter(|l| !l.starts_with("GET")).count()
    }
}

fn repo_json(full: &str) -> Value {
    json!({"id": 42, "full_name": full, "private": true, "default_branch": "main", "permissions": {"push": true}})
}

async fn fake_github() -> (u16, Arc<Mutex<Fake>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(Fake::default()));
    let shared = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = l.accept().await else {
                return;
            };
            let state = shared.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let (head, body) = loop {
                    let k = c.read(&mut tmp).await.unwrap_or(0);
                    if k == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..k]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).into_owned();
                        let want = head
                            .to_lowercase()
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        while buf.len() < i + 4 + want {
                            let k = c.read(&mut tmp).await.unwrap_or(0);
                            if k == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp[..k]);
                        }
                        break (head, buf[i + 4..].to_vec());
                    }
                };
                let mut first = head.split_whitespace();
                let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
                let (status, out) = {
                    let mut f = state.lock().unwrap();
                    f.log.push(format!("{method} {path}"));
                    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    if method == "GET" && path == "/user" {
                        (200, json!({"login": "me", "id": 7, "type": "User"}))
                    } else if method == "GET" && path.starts_with("/repos/") {
                        let full = path.trim_start_matches("/repos/");
                        if f.repos.contains(full) {
                            (200, repo_json(full))
                        } else {
                            (404, json!({"message": "Not Found"}))
                        }
                    } else if method == "POST" && path == "/user/repos" {
                        let full = format!("me/{}", body["name"].as_str().unwrap_or(""));
                        f.bodies.push(body);
                        match f.create {
                            Create::Refuse => (422, json!({"message": "name already exists"})),
                            Create::Fail => (500, json!({})),
                            Create::Ok => {
                                f.repos.insert(full.clone());
                                (201, repo_json(&full))
                            }
                            Create::LoseAnswer => {
                                f.repos.insert(full);
                                (502, json!({}))
                            }
                        }
                    } else {
                        (404, json!({"message": "Not Found"}))
                    }
                };
                let out = out.to_string();
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
                    out.len()
                );
                let _ = c.write_all(resp.as_bytes()).await;
            });
        }
    });
    (port, state)
}

struct H {
    app: axum::Router,
    cookie: String,
    csrf: String,
    pool: sqlx::SqlitePool,
    crew: String,
    dir: std::path::PathBuf,
    _tmp: tempfile::TempDir,
}

async fn json_of(r: axum::response::Response) -> Value {
    let b = r.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&b).unwrap_or(Value::Null)
}

async fn harness() -> H {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let pool = crewbit_store::StoreOptions {
        database_path: dir.join("t.sqlite"),
        ..crewbit_store::StoreOptions::default()
    }
    .open()
    .await
    .unwrap();
    let mut config = Config::from_lookup(|_| None).unwrap();
    config.web_dir.clone_from(&dir);
    config.data_dir.clone_from(&dir);
    config.master_key_file = dir.join("master.key");
    config.bootstrap_enabled = true;
    let mut options = IntegrationOptions::new(config.master_key_file.clone());
    // no CLI and no Engine on this host: provisioning must not need either
    options.search_path = Some(dir.join("bin").into_os_string());
    let app = build_app_with_integration_options(&config, pool.clone(), options).layer(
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
    let fields = CrewFields {
        name: Some("Mira".into()),
        responsibilities: Some("Plan products.".into()),
        ..CrewFields::default()
    };
    let crew = CrewRepository::create(&pool, CrewActor::OWNER, &fields, "human", None)
        .await
        .unwrap()
        .id;
    H {
        app,
        cookie,
        csrf,
        pool,
        crew,
        dir,
        _tmp: tmp,
    }
}

impl H {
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
            .uri(format!("/api/v1{uri}"))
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
    async fn send(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(method, uri, Some(body), true, true).await
    }
    async fn get(&self, uri: &str) -> Value {
        self.call("GET", uri, None, false, true).await.1
    }
    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
    /// A draft with one saved brief (revision 1).
    async fn draft(&self, extra: Value, brief: Value) -> String {
        let mut body = json!({"crew_id": self.crew, "title": "Shop"});
        for (k, v) in extra.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (s, v) = self.send("POST", "/discovery/sessions", body).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let id = v["id"].as_str().unwrap().to_owned();
        let (s, v) = self
            .send(
                "PUT",
                &format!("/discovery/sessions/{id}/brief"),
                json!({"expected_revision": 0, "brief": brief}),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        id
    }
    async fn preview(&self, id: &str, config: &Value) -> (StatusCode, Value) {
        self.send(
            "POST",
            &format!("/discovery/sessions/{id}/provisioning/preview"),
            config.clone(),
        )
        .await
    }
    async fn provision(&self, id: &str, config: &Value, digest: &str) -> (StatusCode, Value) {
        self.send(
            "POST",
            &format!("/discovery/sessions/{id}/provisioning"),
            json!({"config": config, "plan_digest": digest, "confirm": true, "authorize_external": true}),
        )
        .await
    }
    /// Review then confirm.
    async fn create(&self, id: &str, config: &Value) -> Value {
        let (s, p) = self.preview(id, config).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        let (s, v) = self
            .provision(id, config, p["plan_digest"].as_str().unwrap())
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        conforms("ProvisioningResponse", &v);
        v["provisioning"].clone()
    }
    async fn step(&self, id: &str, step: &str, full_name: Option<&str>) -> (StatusCode, Value) {
        self.send(
            "POST",
            &format!("/discovery/sessions/{id}/provisioning/repository"),
            json!({"step": step, "full_name": full_name, "confirm": true}),
        )
        .await
    }
    async fn github(&self, port: u16) -> String {
        let (s, v) = self
            .send(
                "POST",
                "/integrations",
                json!({"kind":"github","name":"GH","secret":"ghp_fixture_token_000000000000000000",
                    "config":{"mode":"scoped_token","api_base":format!("http://127.0.0.1:{port}"),"allow_local":true}}),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let id = v["id"].as_str().unwrap().to_owned();
        let (s, v) = self
            .send("POST", &format!("/integrations/{id}/connect"), json!({}))
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        id
    }
}

fn conforms(schema: &str, value: &Value) {
    let mut document: Value =
        serde_json::from_str(include_str!("../../../contracts/openapi.json")).unwrap();
    document["$ref"] = json!(format!("#/components/schemas/{schema}"));
    jsonschema::validator_for(&document)
        .unwrap()
        .validate(value)
        .unwrap_or_else(|e| panic!("{schema}: {e} in {value}"));
}
fn code(v: &Value) -> &str {
    v["field_errors"][0]["code"].as_str().unwrap_or("")
}
fn brief() -> Value {
    json!({
        "overview": {"name": "Barberly", "description": "Bookings for barbers"},
        "requirements": {"functional": ["Book a slot"]},
        "features": [{"title": "Calendar", "priority": "must", "behaviour": "Shows free slots"}],
        "technical": {"technology": ["Rust"]},
        "decisions": [{"text": "SQLite", "status": "confirmed"}, {"text": "Add SMS", "status": "recommended"}],
    })
}
fn config(slug: &str, repository: Value) -> Value {
    json!({"brief_revision": 1, "name": "Barberly", "slug": slug, "description": "Bookings",
        "output_locale": "en", "repository": repository})
}
fn none() -> Value {
    json!({"action": "none"})
}

#[tokio::test]
async fn a_reviewed_draft_becomes_one_real_project_with_its_prd_and_read_only_history() {
    let h = harness().await;
    let id = h.draft(json!({}), brief()).await;
    let cfg = config("barberly", none());
    let uri = format!("/discovery/sessions/{id}/provisioning");

    // owner session and CSRF are required everywhere
    assert_eq!(
        h.call("GET", &uri, None, false, false).await.0,
        StatusCode::UNAUTHORIZED
    );
    for (u, body) in [
        (
            uri.clone(),
            json!({"config": cfg, "plan_digest": "d", "confirm": true}),
        ),
        (format!("{uri}/preview"), cfg.clone()),
        (
            format!("{uri}/repository"),
            json!({"step": "run", "confirm": true}),
        ),
    ] {
        assert_eq!(
            h.call("POST", &u, Some(body), false, true).await.0,
            StatusCode::FORBIDDEN,
            "{u}"
        );
    }
    assert_eq!(h.get(&uri).await, json!({"provisioning": null}));

    let (s, preview) = h.preview(&id, &cfg).await;
    assert_eq!(s, StatusCode::OK, "{preview}");
    conforms("ProvisioningPreview", &preview);
    assert_eq!(h.count("SELECT COUNT(*) FROM projects").await, 0);
    let digest = preview["plan_digest"].as_str().unwrap();
    assert_eq!(
        preview,
        h.preview(&id, &cfg).await.1,
        "preview is deterministic"
    );

    let (s, v) = h
        .send(
            "POST",
            &uri,
            json!({"config": cfg, "plan_digest": digest, "confirm": false}),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::BAD_REQUEST, "CONFIRMATION_REQUIRED")
    );

    // concurrent double submission: one Project
    let (a, b) = tokio::join!(
        h.provision(&id, &cfg, digest),
        h.provision(&id, &cfg, digest)
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CREATED],
        "{a:?} {b:?}"
    );
    assert_eq!(
        a.1["provisioning"]["project_id"],
        b.1["provisioning"]["project_id"]
    );
    let record = a.1["provisioning"].clone();
    assert_eq!(record["status"], "completed");
    assert_eq!(record["repo_state"], "none");
    assert_eq!(record["crew_name"], "Mira");
    for (sql, n) in [
        ("SELECT COUNT(*) FROM projects", 1),
        ("SELECT COUNT(*) FROM prd_documents", 1),
        ("SELECT COUNT(*) FROM prd_versions", 1),
        ("SELECT COUNT(*) FROM roadmap_tasks", 0),
        ("SELECT COUNT(*) FROM scm_connections", 0),
        ("SELECT COUNT(*) FROM discovery_turns", 0),
        ("SELECT COUNT(*) FROM execution_jobs", 0),
    ] {
        assert_eq!(h.count(sql).await, n, "{sql}");
    }
    let project = record["project_id"].as_str().unwrap();
    assert!(
        h.dir
            .join(format!("projects/{project}/manifest.json"))
            .is_file()
    );
    let p = h.get(&format!("/projects/{project}")).await;
    assert_eq!(
        (p["slug"].clone(), p["local_storage_state"].clone()),
        (json!("barberly"), json!("ready"))
    );

    let versions = h.get(&format!("/projects/{project}/prd/versions")).await;
    let sections = &versions[0]["sections"];
    assert_eq!(
        sections,
        &preview_sections(&preview),
        "what was reviewed is what is written"
    );
    assert!(
        sections["requirements"]
            .as_str()
            .unwrap()
            .contains("- SQLite")
    );
    assert!(
        !sections["requirements"]
            .as_str()
            .unwrap()
            .contains("Add SMS")
    );
    assert!(
        sections["core_features"]
            .as_str()
            .unwrap()
            .contains("**Calendar** (must)")
    );
    for empty in ["user_flow", "database_schema", "testing_strategy"] {
        assert_eq!(sections[empty], "", "{empty}");
    }

    assert_eq!(
        h.get(&format!("/projects/{project}/provisioning")).await["provisioning"]["session_id"],
        json!(id)
    );
    let detail = h.get(&format!("/discovery/sessions/{id}")).await;
    assert_eq!(
        (detail["state"].clone(), detail["project_id"].clone()),
        (json!("provisioned"), json!(project))
    );
    // history is preserved and read-only; a different review cannot make a second Project
    let (s, v) = h
        .send(
            "PUT",
            &format!("/discovery/sessions/{id}/brief"),
            json!({"expected_revision": 1, "brief": brief()}),
        )
        .await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "SESSION_PROVISIONED"));
    let row = detail["session"]["row_version"].as_i64().unwrap();
    let (s, v) = h
        .call(
            "DELETE",
            &format!("/discovery/sessions/{id}?row_version={row}"),
            None,
            true,
            true,
        )
        .await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "SESSION_PROVISIONED"));
    let (s, v) = h.provision(&id, &cfg, "different").await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "ALREADY_PROVISIONED"));
}

/// The preview lists only non-empty sections; the stored snapshot carries all of them.
fn preview_sections(preview: &Value) -> Value {
    let mut all = serde_json::Map::new();
    for key in crewbit_store::PRD_SECTION_KEYS {
        all.insert(
            key.into(),
            preview["sections"]
                .get(key)
                .cloned()
                .unwrap_or_else(|| json!("")),
        );
    }
    Value::Object(all)
}

#[tokio::test]
async fn stale_invalid_and_conflicting_confirmations_create_nothing() {
    let h = harness().await;
    let id = h.draft(json!({}), brief()).await;
    let cfg = config("barberly", none());
    let digest = h.preview(&id, &cfg).await.1["plan_digest"]
        .as_str()
        .unwrap()
        .to_owned();

    // a changed configuration is not what was reviewed
    let (s, v) = h
        .provision(&id, &config("other-slug", none()), &digest)
        .await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "REVIEW_STALE"));
    // a changed brief invalidates the confirmation
    let mut changed = brief();
    changed["requirements"]["functional"] = json!(["Cancel a slot"]);
    h.send(
        "PUT",
        &format!("/discovery/sessions/{id}/brief"),
        json!({"expected_revision": 1, "brief": changed}),
    )
    .await;
    let (s, v) = h.provision(&id, &cfg, &digest).await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::CONFLICT, "BRIEF_REVISION_CONFLICT")
    );

    let mut cfg2 = cfg.clone();
    cfg2["brief_revision"] = json!(2);
    for (key, value, expected) in [
        ("slug", json!("No Good"), "SLUG_INVALID"),
        ("name", json!("  "), "NAME_INVALID"),
        ("output_locale", json!("fr"), "CONFIGURATION_INVALID"),
        (
            "description",
            json!(concat!(
                "-----BEGIN RSA PRIV",
                "ATE KEY-----\nx\nPRIVATE KEY"
            )),
            "SECRET_IN_CONTENT",
        ),
        (
            "repository",
            json!({"action":"existing","integration_id":"x","full_name":"https://u:p@host/r"}),
            "REPOSITORY_NAME_INVALID",
        ),
    ] {
        let mut bad = cfg2.clone();
        bad[key] = value;
        let (s, v) = h.preview(&id, &bad).await;
        assert_eq!((s, code(&v)), (StatusCode::BAD_REQUEST, expected), "{key}");
    }
    // an unavailable integration is refused; no other account or "no repository" is substituted
    let mut missing = cfg2.clone();
    missing["repository"] =
        json!({"action":"existing","integration_id":"missing","full_name":"me/shop"});
    let digest = h.preview(&id, &missing).await.1["plan_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, v) = h.provision(&id, &missing, &digest).await;
    assert_eq!(
        (s, code(&v)),
        (
            StatusCode::BAD_REQUEST,
            "REPOSITORY_INTEGRATION_UNAVAILABLE"
        )
    );
    // external creation needs its own authorization
    let mut external = cfg2.clone();
    external["repository"] =
        json!({"action":"new","integration_id":"x","full_name":"me/shop","private":true});
    let (s, v) = h
        .send(
            "POST",
            &format!("/discovery/sessions/{id}/provisioning"),
            json!({"config": external, "plan_digest": "d", "confirm": true}),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::BAD_REQUEST, "EXTERNAL_AUTHORIZATION_REQUIRED")
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM projects").await, 0);

    // a taken slug leaves no partial Project, PRD, link or directory behind
    let other = h.draft(json!({}), brief()).await;
    h.create(&other, &config("barberly", none())).await;
    let digest = h.preview(&id, &cfg2).await.1["plan_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let (s, v) = h.provision(&id, &cfg2, &digest).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "SLUG_TAKEN"));
    assert_eq!(h.count("SELECT COUNT(*) FROM projects").await, 1);
    assert_eq!(h.count("SELECT COUNT(*) FROM prd_documents").await, 1);
    assert_eq!(
        std::fs::read_dir(h.dir.join("projects")).unwrap().count(),
        1
    );
}

#[tokio::test]
async fn starting_points_fill_only_gaps_and_leave_their_sources_and_secrets_alone() {
    let h = harness().await;
    sqlx::query("INSERT INTO template_items(id,scope_project_id,category,title,status,version_no,row_version,created_at,updated_at) VALUES('tpl1',NULL,'product','Web Template','draft',1,1,?,?)")
        .bind(NOW).bind(NOW).execute(&h.pool).await.unwrap();
    sqlx::query("INSERT INTO template_versions(id,template_id,version_no,payload_json,digest,provenance_json,created_at) VALUES('tv1','tpl1',1,?,'tpl-digest','{}',?)")
        .bind(json!({"markdown": "## Requirements\nTEMPLATE-RULE\n## Testing strategy\nTEMPLATE-TESTS"}).to_string()).bind(NOW)
        .execute(&h.pool).await.unwrap();
    let id = h
        .draft(
            json!({"starting_point": {"kind":"template","id":"tpl1"}}),
            brief(),
        )
        .await;
    let cfg = config("from-template", none());
    let preview = h.preview(&id, &cfg).await.1;
    assert!(
        preview["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["reason"] == "BRIEF_TAKES_PRECEDENCE")
    );
    let record = h.create(&id, &cfg).await;
    assert_eq!(record["starting_point"]["version"], 1);
    assert_eq!(
        record["provenance"]["sections"]["testing_strategy"][0]["source"],
        "template"
    );
    let project = record["project_id"].as_str().unwrap();
    assert_eq!(
        h.get(&format!("/projects/{project}")).await["template_origin"],
        "tpl1"
    );
    let sections = h.get(&format!("/projects/{project}/prd/versions")).await[0]["sections"].clone();
    assert!(!sections.to_string().contains("TEMPLATE-RULE"));
    assert!(
        sections["testing_strategy"]
            .as_str()
            .unwrap()
            .contains("TEMPLATE-TESTS")
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM template_versions").await, 1);

    // previous Project: only its description and PRD are reused; a secret section is withheld
    let source = project.to_owned();
    sqlx::query("INSERT INTO scm_connections(id,project_id,repository_owner,repository_name,actor_login,default_branch,integration_branch,policy_verified,created_at,updated_at) VALUES('s1',?,'me','private-repo','me','main','development',1,?,?)")
        .bind(&source).bind(NOW).bind(NOW).execute(&h.pool).await.unwrap();
    let base = h.get(&format!("/projects/{source}/prd/versions")).await[0]["id"].clone();
    let mut next = sections.clone();
    next["database_schema"] = json!("REUSED-SCHEMA");
    next["security_requirements"] = json!(concat!(
        "-----BEGIN RSA PRIV",
        "ATE KEY-----\nzz\nPRIVATE KEY"
    ));
    let (s, v) = h
        .send(
            "POST",
            &format!("/projects/{source}/prd/versions"),
            json!({"sections": next, "base_version_id": base, "source": "revision"}),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let before = h.count("SELECT COUNT(*) FROM prd_versions").await;
    let second = h
        .draft(
            json!({"starting_point": {"kind":"project","id":source}}),
            brief(),
        )
        .await;
    let record = h.create(&second, &config("from-project", none())).await;
    let copy = record["project_id"].as_str().unwrap();
    let sections = h.get(&format!("/projects/{copy}/prd/versions")).await[0]["sections"].clone();
    assert!(
        sections["database_schema"]
            .as_str()
            .unwrap()
            .contains("REUSED-SCHEMA")
    );
    assert_eq!(sections["security_requirements"], "");
    assert!(
        record["provenance"]["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["reason"] == "SOURCE_CONTENT_WITHHELD_SECRET")
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM scm_connections").await,
        1,
        "no connection is copied"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM prd_versions").await,
        before + 1
    );

    // a source that changed after review invalidates the confirmation
    let third = h
        .draft(
            json!({"starting_point": {"kind":"template","id":"tpl1"}}),
            brief(),
        )
        .await;
    let cfg = config("stale-source", none());
    let digest = h.preview(&third, &cfg).await.1["plan_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    sqlx::query("INSERT INTO template_versions(id,template_id,version_no,payload_json,digest,provenance_json,created_at) VALUES('tv2','tpl1',2,?,'new','{}',?)")
        .bind(json!({"markdown": "## Testing strategy\nNEW"}).to_string()).bind(NOW).execute(&h.pool).await.unwrap();
    let (s, v) = h.provision(&third, &cfg, &digest).await;
    assert_eq!((s, code(&v)), (StatusCode::CONFLICT, "REVIEW_STALE"));
}

#[tokio::test]
async fn an_existing_repository_is_only_read_and_linked_unverified() {
    let h = harness().await;
    let (port, fake) = fake_github().await;
    let github = h.github(port).await;
    fake.lock().unwrap().log.clear();
    let id = h.draft(json!({}), brief()).await;
    let cfg = config(
        "barberly",
        json!({"action":"existing","integration_id":github,"full_name":"me/shop"}),
    );
    let record = h.create(&id, &cfg).await;
    // review and creation contact nothing
    assert!(fake.lock().unwrap().log.is_empty());
    assert_eq!(record["status"], "repository_pending");

    let (_, v) = h.step(&id, "run", None).await;
    assert_eq!(
        (
            v["provisioning"]["repo_state"].clone(),
            v["provisioning"]["repo_error"].clone()
        ),
        (json!("failed"), json!("NOT_FOUND")),
        "{v}"
    );
    fake.lock().unwrap().repos.insert("me/shop".into());
    let (s, v) = h.step(&id, "run", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    conforms("ProvisioningResponse", &v);
    assert_eq!(v["provisioning"]["status"], "completed");
    assert_eq!(fake.lock().unwrap().writes(), 0);
    let project = record["project_id"].as_str().unwrap();
    let scm = h.get(&format!("/projects/{project}/scm")).await;
    assert_eq!(
        (
            scm["repository_name"].clone(),
            scm["policy_verified"].clone()
        ),
        (json!("shop"), json!(0)),
        "{scm}"
    );
    assert_eq!(
        h.get(&format!("/projects/{project}")).await["scm_state"],
        "pending"
    );
}

#[tokio::test]
async fn new_repository_outcomes_are_never_replayed_blindly() {
    let h = harness().await;
    let (port, fake) = fake_github().await;
    let github = h.github(port).await;
    let draft = async |slug: &str, name: &str| {
        let id = h.draft(json!({}), brief()).await;
        let cfg = config(
            slug,
            json!({"action":"new","integration_id":github,"full_name":format!("me/{name}"),"private":true}),
        );
        h.create(&id, &cfg).await;
        id
    };
    let set = |c: Create| fake.lock().unwrap().create = c;
    let posts = || fake.lock().unwrap().writes();
    let state = |v: &Value| {
        (
            v["provisioning"]["repo_state"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
            v["provisioning"]["repo_error"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
        )
    };

    // success: one write, empty private repository, and a repeated step does nothing
    let a = draft("one", "one").await;
    let (_, v) = h.step(&a, "run", None).await;
    assert_eq!(state(&v).0, "linked", "{v}");
    assert_eq!(
        fake.lock().unwrap().bodies[0],
        json!({"name":"one","private":true,"auto_init":false})
    );
    h.step(&a, "run", None).await;
    assert_eq!(posts(), 1);

    // refused: known outcome, safe to retry
    let b = draft("two", "two").await;
    set(Create::Refuse);
    assert_eq!(
        state(&h.step(&b, "run", None).await.1),
        ("failed".into(), "VALIDATION_FAILED".into())
    );
    // server error with nothing created: proven absent by reading, then retryable
    set(Create::Fail);
    assert_eq!(
        state(&h.step(&b, "run", None).await.1),
        ("failed".into(), "NOT_CREATED".into())
    );
    set(Create::Ok);
    assert_eq!(state(&h.step(&b, "run", None).await.1).0, "linked");
    assert_eq!(posts(), 4);

    // created but the answer was lost: owner review, no replay, explicit link
    let c = draft("three", "three").await;
    set(Create::LoseAnswer);
    let (_, v) = h.step(&c, "run", None).await;
    assert_eq!(
        state(&v),
        ("review".into(), "OUTCOME_UNKNOWN_REPOSITORY_EXISTS".into())
    );
    assert_eq!(v["provisioning"]["status"], "owner_review_required");
    let (s, v) = h.step(&c, "run", None).await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::CONFLICT, "REPOSITORY_ACTION_UNAVAILABLE")
    );
    assert_eq!(posts(), 5);
    assert_eq!(
        state(&h.step(&c, "adopt", Some("me/three")).await.1).0,
        "linked"
    );
    assert_eq!(posts(), 5);

    // a restart during the external call leaves the outcome unknown until it is read back
    let d = draft("four", "four").await;
    sqlx::query("UPDATE project_provisionings SET repo_state='running' WHERE session_id=?")
        .bind(&d)
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(
        ProvisioningRepository::interrupt_open(&h.pool)
            .await
            .unwrap(),
        1
    );
    let v = h
        .get(&format!("/discovery/sessions/{d}/provisioning"))
        .await;
    assert_eq!(v["provisioning"]["status"], "interrupted");
    let (s, v) = h.step(&d, "run", None).await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::CONFLICT, "REPOSITORY_ACTION_UNAVAILABLE")
    );
    assert_eq!(
        state(&h.step(&d, "reconcile", None).await.1),
        ("failed".into(), "NOT_CREATED".into())
    );
    assert_eq!(state(&h.step(&d, "skip", None).await.1).0, "skipped");
    assert_eq!(posts(), 5);
    assert_eq!(h.count("SELECT COUNT(*) FROM projects").await, 4);
}

/// Local latency only (no GitHub, no Engine): `cargo test --release -p crewbit-server --test provisioning -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "measurement"]
async fn provisioning_measurements() {
    fn report(label: &str, mut v: Vec<std::time::Duration>) {
        v.sort();
        let at = |p: usize| v[(v.len() - 1) * p / 100].as_secs_f64() * 1000.0;
        println!("{label}: p50 {:.2} ms, p95 {:.2} ms", at(50), at(95));
    }
    let h = harness().await;
    let (mut preview, mut create, mut repeat, mut context, mut prd) =
        (vec![], vec![], vec![], vec![], vec![]);
    for n in 0..50 {
        let id = h.draft(json!({}), brief()).await;
        let cfg = config(&format!("measured-{n}"), none());
        let t = std::time::Instant::now();
        let (s, p) = h.preview(&id, &cfg).await;
        preview.push(t.elapsed());
        assert_eq!(s, StatusCode::OK, "{p}");
        let digest = p["plan_digest"].as_str().unwrap();
        let t = std::time::Instant::now();
        let (s, v) = h.provision(&id, &cfg, digest).await;
        create.push(t.elapsed());
        assert_eq!(s, StatusCode::CREATED, "{v}");
        let t = std::time::Instant::now();
        let (s, _) = h.provision(&id, &cfg, digest).await;
        repeat.push(t.elapsed());
        assert_eq!(s, StatusCode::OK);
        let project = v["provisioning"]["project_id"].as_str().unwrap();
        let t = std::time::Instant::now();
        h.get(&format!("/projects/{project}/provisioning")).await;
        h.get(&format!("/discovery/sessions/{id}")).await;
        context.push(t.elapsed());
        let t = std::time::Instant::now();
        h.get(&format!("/projects/{project}/prd/versions")).await;
        prd.push(t.elapsed());
    }
    assert_eq!(
        h.count("SELECT COUNT(*) FROM project_provisionings").await,
        50
    );
    report("preview", preview);
    report("create Project + PRD (one transaction)", create);
    report("repeated confirmation", repeat);
    report("Project to discovery context", context);
    report("PRD versions read", prd);
}
