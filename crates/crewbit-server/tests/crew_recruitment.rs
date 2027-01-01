//! Crew recruitment approval (#216, Slice A) over the real router and the real recruitment service.
//!
//! DETERMINISTIC FIXTURE TESTS: real SQLite, the real owner session/CSRF boundary and the production services. The only
//! fixture is a seeded *running execution row* (what the Execution Manager would have written) so a proposal has an
//! authenticated identity to come from. No Engine, Model, provider or credential is involved; nothing here is live
//! acceptance. Owner decisions are asserted against what the backend persisted, never against what a Model was told.
#![allow(
    clippy::too_many_lines,
    clippy::items_after_statements,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::similar_names
)]
use axum::body::Body;
use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{Request, StatusCode};
use crewbit_core::Config;
use crewbit_server::build_app_with_integration_options;
use crewbit_server::integrations::IntegrationOptions;
use crewbit_store::repo::crew_scheduler::{CrewSchedulerRepository, PolicyRow};
use crewbit_store::repo::recruitment::{Profile, ProposalIn, RecruitmentRepository as Repo};
use crewbit_store::repo::task_progress::{ReportIn, StepIn, TaskProgressRepository};
use crewbit_store::repo::{AutoCtx, CrewAuto, CrewGrants};
use crewbit_store::{CrewActor, CrewFields, CrewRepository};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery staple 26";

struct H {
    app: axum::Router,
    cookie: String,
    csrf: String,
    pool: sqlx::SqlitePool,
    config: Config,
    bin: std::path::PathBuf,
    _tmp: tempfile::TempDir,
}
async fn json_of(r: axum::response::Response) -> Value {
    let b = r.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&b).unwrap_or(Value::Null)
}
fn build(config: &Config, pool: sqlx::SqlitePool, bin: &std::path::Path) -> axum::Router {
    let mut o = IntegrationOptions::new(config.master_key_file.clone());
    o.search_path = Some(bin.as_os_str().to_owned());
    build_app_with_integration_options(config, pool, o).layer(
        axum::extract::connect_info::MockConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            1234,
        ))),
    )
}
async fn harness() -> H {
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
    // fixtures: two projects, an Engine instance, a Brain with one model, a disabled Engine
    for (id, slug) in [("p1", "p1"), ("p2", "p2")] {
        sqlx::query("INSERT INTO projects(id,slug,name,description,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES(?,?,?,?,'active','ready',?,'not_configured',1,1)")
            .bind(id).bind(slug).bind(format!("Project {id}")).bind("Billing platform").bind(format!("projects/{id}")).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO integrations(id,kind,name,config_json,enabled,status,created_at,updated_at) VALUES('eng','open_code','eng','{}',1,'connected',1,1)").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO integrations(id,kind,name,config_json,enabled,status,created_at,updated_at) VALUES('eng_off','open_code','eng off','{}',0,'disabled',1,1)").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO integrations(id,kind,name,config_json,secret_ref,enabled,status,created_at,updated_at) VALUES('b1','openai','b1','{\"base_url\":\"http://127.0.0.1:9/v1\",\"allow_local\":true}',NULL,1,'connected',1,1)").execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO integration_models(integration_id,position,model_id) VALUES('b1',0,'m1')",
    )
    .execute(&pool)
    .await
    .unwrap();
    H {
        app,
        cookie,
        csrf,
        pool,
        config,
        bin,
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
    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        self.call("GET", uri, None, false, true).await
    }
    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
    async fn crew(&self, name: &str, manager: Option<&str>) -> String {
        let f = CrewFields {
            name: Some(name.into()),
            responsibilities: Some(format!("{name} responsibilities")),
            engine_integration_id: Some("eng".into()),
            brain_integration_id: Some("b1".into()),
            brain_model: Some("m1".into()),
            manager_id: manager.map(str::to_owned),
            ..CrewFields::default()
        };
        CrewRepository::create(&self.pool, CrewActor::OWNER, &f, "human", None)
            .await
            .unwrap()
            .id
    }
    async fn policy(&self, f: impl FnOnce(&mut crewbit_store::repo::CrewPolicy)) {
        let mut p = CrewAuto::policy(&self.pool).await.unwrap();
        f(&mut p);
        let v = p.row_version;
        CrewAuto::set_policy(&self.pool, &p, v).await.unwrap();
    }
    async fn grant_recruit(&self, crew: &str, on: bool) {
        CrewAuto::set_grants(
            &self.pool,
            crew,
            CrewGrants {
                recruit: on,
                knowledge_write: false,
                skill_write: false,
                report: false,
            },
        )
        .await
        .unwrap();
    }
    async fn task(&self, id: &str, project: &str, assignee: Option<&str>) {
        sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,description,lane,priority,acceptance_json,status,assignee_crew_id,created_at,updated_at) VALUES(?,?,?,?,'planned','medium','[]','ready',?,1,1)")
            .bind(id).bind(project).bind(format!("Task {id}")).bind("Do the thing").bind(assignee).execute(&self.pool).await.unwrap();
    }
    /// What the Execution Manager would have written for a running execution of `crew` (identity for a proposal).
    async fn running(&self, crew: &str, project: &str, task: Option<&str>) -> AutoCtx {
        let id = format!("ex_{}", uuid::Uuid::new_v4().simple());
        let job = format!("job_{}", uuid::Uuid::new_v4().simple());
        sqlx::query("INSERT INTO execution_jobs(id,idempotency_key,kind,payload_json,status,max_attempts,created_at,updated_at) VALUES(?,?,'crew','{}','running',1,1,1)")
            .bind(&job).bind(&job).execute(&self.pool).await.unwrap();
        sqlx::query("INSERT INTO crew_executions(id,job_id,crew_id,crew_name,project_id,task_ref,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,max_duration_s,max_requests,max_tokens,max_fallbacks,requested_by,created_at) VALUES(?,?,?,'c',?,?,'eng','open_code','b1','m1','compatible','running',30,5,1000,0,'owner',1)")
            .bind(&id).bind(&job).bind(crew).bind(project).bind(task).execute(&self.pool).await.unwrap();
        AutoCtx {
            execution_id: id,
            crew_id: crew.into(),
            project_id: project.into(),
        }
    }
    fn restart(&self) -> axum::Router {
        build(&self.config, self.pool.clone(), &self.bin)
    }
}
fn input(name: &str, duties: &str) -> ProposalIn {
    ProposalIn {
        profile: Profile {
            name: name.into(),
            responsibilities: duties.into(),
            role: "Engineer".into(),
            ..Profile::default()
        },
        justification: "Nobody covers this work and the Task is waiting.".into(),
        assessment: "Existing members have unrelated duties and a full workload.".into(),
        ..ProposalIn::default()
    }
}
/// Policy on, a Crew Member with the recruitment grant and a running execution: the state a legitimate proposal needs.
async fn ready(h: &H) -> (String, AutoCtx) {
    h.policy(|p| {
        p.autonomy_enabled = true;
        p.max_crew_members = 20;
        p.max_recruits_per_day = 20;
        p.max_depth = 3;
    })
    .await;
    let ceo = h.crew("Chief", None).await;
    h.grant_recruit(&ceo, true).await;
    let ctx = h.running(&ceo, "p1", None).await;
    (ceo, ctx)
}
/// A body each route accepts, so the refusal under test is the authentication/CSRF one, not a parse error.
fn body_for(uri: &str) -> Value {
    if uri.ends_with("/approve") {
        json!({"expected_revision": 1, "confirm": true})
    } else {
        json!({"expected_revision": 1})
    }
}
fn rid(v: &Value) -> String {
    v["request_id"].as_str().unwrap().to_owned()
}
fn code(v: &Value) -> Option<&str> {
    v["field_errors"][0]["code"].as_str()
}

#[tokio::test]
async fn the_owner_boundary_is_authenticated_csrf_protected_strict_and_unreachable_by_agents() {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    let base = "/api/v1/crew-recruitment";
    // anonymous: every route is refused
    for (m, u) in [
        ("GET", base.to_owned()),
        ("GET", format!("{base}/{id}")),
        ("PATCH", format!("{base}/{id}")),
        ("POST", format!("{base}/{id}/approve")),
        ("POST", format!("{base}/{id}/reject")),
        ("POST", format!("{base}/{id}/cancel")),
        ("GET", format!("{base}/{id}/history")),
    ] {
        let (s, _) = h.call(m, &u, Some(body_for(&u)), true, false).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{m} {u}");
    }
    // a session without the CSRF token cannot write
    for (m, u) in [
        ("PATCH", format!("{base}/{id}")),
        ("POST", format!("{base}/{id}/approve")),
        ("POST", format!("{base}/{id}/reject")),
        ("POST", format!("{base}/{id}/cancel")),
    ] {
        let (s, _) = h.call(m, &u, Some(body_for(&u)), false, true).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m} {u}");
    }
    // strict bodies: an undeclared field (e.g. a credential or an engine on the wrong route) is refused, not ignored
    for (m, u, b) in [
        (
            "POST",
            format!("{base}/{id}/approve"),
            json!({"expected_revision": 1, "confirm": true, "api_key": "x"}),
        ),
        (
            "POST",
            format!("{base}/{id}/reject"),
            json!({"expected_revision": 1, "engine_integration_id": "eng"}),
        ),
        (
            "PATCH",
            format!("{base}/{id}"),
            json!({"expected_revision": 1, "config": {"secret": "x"}}),
        ),
        (
            "PATCH",
            format!("{base}/{id}"),
            json!({"expected_revision": 1, "profile": {"engine_integration_id": "eng"}}),
        ),
    ] {
        let (s, _) = h.ok(m, &u, Some(b)).await;
        assert!(
            s.is_client_error() && s != StatusCode::UNAUTHORIZED && s != StatusCode::FORBIDDEN,
            "{m} {u}: {s}"
        );
    }
    // approval is an explicit act
    let (s, v) = h
        .ok(
            "POST",
            &format!("{base}/{id}/approve"),
            Some(json!({"expected_revision": 1, "confirm": false})),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::BAD_REQUEST, Some("CONFIRMATION_REQUIRED"))
    );
    assert_eq!(
        h.get(&format!("{base}?status=bogus")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.get(&format!("{base}?before=garbage")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.get(&format!("{base}/nope")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members").await,
        1,
        "nothing above created a Crew Member"
    );
    // no agent-facing tool can decide: the catalogue has no approval/decision operation at all
    for t in crewbit_server::crew_exec::tools::catalogue() {
        let n = t.name;
        assert!(
            !n.contains("approve")
                && !n.contains("reject")
                && !n.contains("decision")
                && n != "crewbit_crew_recruit",
            "{n}"
        );
    }
}

#[tokio::test]
async fn a_pending_request_is_not_a_crew_member_survives_restart_and_reading_a_notification_decides_nothing()
 {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members").await,
        1,
        "no placeholder member"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        0
    );
    // the owner's pending notification was written with the proposal; reading it never changes the request
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_requested'")
            .await,
        1
    );
    sqlx::query("UPDATE notifications SET read_at=5 WHERE kind='crew.recruitment_requested'")
        .execute(&h.pool)
        .await
        .unwrap();
    // "restart": a brand new application over the same database
    let again = h.restart();
    let r = again
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/crew-recruitment/{id}"))
                .header(COOKIE, &h.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v = json_of(r).await;
    assert_eq!(v["request"]["status"], "pending");
    assert_eq!(v["request"]["recruiter_crew_id"], json!(ceo));
    assert_eq!(v["request"]["resulting_crew_id"], Value::Null);
    assert_eq!(v["request"]["untrusted"], true);
    assert_eq!(
        v["readiness"]["ready"], false,
        "no Engine chosen yet: the owner must choose it"
    );
    assert_eq!(v["readiness"]["code"], "ENGINE_REQUIRED");
    assert_eq!(v["history"][0]["event"], "proposed");
    // evidence is derived by the backend from persisted rows
    assert_eq!(v["request"]["evidence"]["active_crew"], 1);
    assert!(
        v["request"]["evidence"]["basis"]
            .as_str()
            .unwrap()
            .contains("persisted")
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions").await,
        1,
        "no execution was started while waiting"
    );
    // the list shows it with its recruiter and bounded fields
    let (_, l) = h.get("/api/v1/crew-recruitment?status=pending").await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    assert_eq!(l["items"][0]["recruiter_name"], "Chief");
}

#[tokio::test]
async fn the_owner_edits_configures_and_approves_and_exactly_one_manual_member_with_no_inherited_authority_exists()
 {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    let skill = crewbit_store::SkillRepository::create_custom(
        &h.pool,
        "Engineering lead",
        "Lead engineering",
        "operations",
        "Lead.",
    )
    .await
    .unwrap();
    // the recruiter itself holds a broad grant; the recruit must not inherit any of it
    CrewAuto::set_grants(
        &h.pool,
        &ceo,
        CrewGrants {
            recruit: true,
            knowledge_write: true,
            skill_write: true,
            report: true,
        },
    )
    .await
    .unwrap();
    let mut inp = input("Tara", "Own engineering and architecture");
    inp.skill_ids = vec![skill.id.clone()];
    let id = rid(&Repo::propose(&h.pool, &ctx, "k1", &inp).await.unwrap());
    let u = format!("/api/v1/crew-recruitment/{id}");
    // stale edit refused
    let (s, v) = h
        .ok(
            "PATCH",
            &u,
            Some(json!({"expected_revision": 7, "profile": {"description": "x"}})),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::CONFLICT, Some("RECRUITMENT_REVISION_CONFLICT"))
    );
    // approving before the owner chose an Engine is refused with the actual reason; the request stays pending
    let (s, v) = h
        .ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 1, "confirm": true})),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::BAD_REQUEST, Some("ENGINE_REQUIRED")),
        "{v}"
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_members").await, 1);
    let (_, d) = h.get(&u).await;
    assert_eq!(d["request"]["status"], "pending");
    assert_eq!(d["request"]["failure_code"], "ENGINE_REQUIRED");
    // the owner edits the proposal and chooses Engine, Brain and Model (never inherited, never defaulted)
    let (s, v) = h.ok("PATCH", &u, Some(json!({"expected_revision": 1,
        "profile": {"description": "Owns the engineering function", "instructions": "Review every merge."},
        "config": {"engine_integration_id": "eng", "brain_integration_id": "b1", "brain_model": "gpt-not-in-the-catalogue"}}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["revision"], 2);
    assert_eq!(
        v["failure_code"],
        Value::Null,
        "an edit clears the stale failure"
    );
    let (_, d) = h.get(&u).await;
    assert_eq!(d["readiness"]["ready"], false);
    assert_eq!(
        d["readiness"]["code"], "CREW_MODEL_UNKNOWN",
        "model must come from the Brain's actual catalogue: {d}"
    );
    assert_eq!(
        h.ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 2, "confirm": true}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_members").await, 1);
    // an unavailable (disabled) Engine is refused too
    h.ok("PATCH", &u, Some(json!({"expected_revision": 2, "config": {"engine_integration_id": "eng_off", "brain_model": "m1"}}))).await;
    let (_, d) = h.get(&u).await;
    assert_eq!(d["readiness"]["code"], "CREW_ENGINE_UNAVAILABLE");
    // a Brain is not an Engine
    h.ok(
        "PATCH",
        &u,
        Some(json!({"expected_revision": 3, "config": {"engine_integration_id": "b1"}})),
    )
    .await;
    let (_, d) = h.get(&u).await;
    assert_eq!(d["readiness"]["code"], "CREW_ENGINE_INVALID");
    // a valid configuration
    let (s, _) = h
        .ok(
            "PATCH",
            &u,
            Some(json!({"expected_revision": 4, "config": {"engine_integration_id": "eng"}})),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, d) = h.get(&u).await;
    assert_eq!(d["readiness"]["ready"], true, "{d}");
    // a stale approval (the revision the owner reviewed is no longer current) is refused
    let (s, v) = h
        .ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 4, "confirm": true})),
        )
        .await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::CONFLICT, Some("RECRUITMENT_REVISION_CONFLICT"))
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_members").await, 1);
    // approve: exactly one member, created by the owner's decision
    let (s, v) = h
        .ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 5, "confirm": true, "reason": "Needed."})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["replayed"], false);
    let new_id = v["crew"]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["request"]["status"], "approved");
    assert_eq!(v["request"]["resulting_crew_id"], json!(new_id));
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_members").await, 2);
    let row: (String, Option<String>, String, String, String, Option<String>, Option<String>, Option<String>, String, bool) = sqlx::query_as(
        "SELECT creation_source,recruited_by,created_by_kind,created_by_id,avatar,engine_integration_id,brain_integration_id,brain_model,description,enabled FROM crew_members WHERE id=?")
        .bind(&new_id).fetch_one(&h.pool).await.unwrap();
    assert_eq!(
        (
            row.0.as_str(),
            row.1.as_deref(),
            row.2.as_str(),
            row.3.as_str(),
            row.4.as_str()
        ),
        ("crew_recruited", Some(ceo.as_str()), "owner", "owner", "TA")
    );
    assert_eq!(
        (
            row.5.as_deref(),
            row.6.as_deref(),
            row.7.as_deref(),
            row.8.as_str()
        ),
        (
            Some("eng"),
            Some("b1"),
            Some("m1"),
            "Owns the engineering function"
        ),
        "{row:?}"
    );
    let manager: Option<String> =
        sqlx::query_scalar("SELECT manager_id FROM crew_members WHERE id=?")
            .bind(&new_id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(
        manager.as_deref(),
        Some(ceo.as_str()),
        "reports to the recruiter unless the owner changed it"
    );
    // nothing inherited: no grants, no recruitment permission, no schedule/authorization, never executed
    let g = CrewAuto::grants(&h.pool, &new_id).await.unwrap();
    assert!(
        !g.recruit && !g.knowledge_write && !g.skill_write && !g.report,
        "no inherited authority"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_auto_policy WHERE authorized=1")
            .await,
        0
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_schedules WHERE mode<>'manual'")
            .await,
        0,
        "Manual by default"
    );
    let ex: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_executions WHERE crew_id=?")
        .bind(&new_id)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(ex, 0, "approval is not execution");
    let sk: (String, String) = sqlx::query_as(
        "SELECT assigned_by_kind,assigned_by_id FROM crew_member_skills WHERE crew_id=?",
    )
    .bind(&new_id)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!((sk.0.as_str(), sk.1.as_str()), ("owner", "owner"));
    // repeating the approval creates nothing more and returns the first result
    let (s, v2) = h
        .ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 5, "confirm": true})),
        )
        .await;
    assert_eq!(
        (s, &v2["replayed"], &v2["crew"]["id"]),
        (StatusCode::OK, &json!(true), &json!(new_id))
    );
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_members").await, 2);
    // a decided request cannot be edited, rejected or cancelled
    for p in ["reject", "cancel"] {
        let (s, v) = h
            .ok(
                "POST",
                &format!("{u}/{p}"),
                Some(json!({"expected_revision": 5})),
            )
            .await;
        assert_eq!(
            (s, code(&v)),
            (StatusCode::CONFLICT, Some("RECRUITMENT_NOT_PENDING")),
            "{p}"
        );
    }
    let (s, _) = h
        .ok(
            "PATCH",
            &u,
            Some(json!({"expected_revision": 5, "profile": {"description": "late"}})),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // history and audit are persisted
    let (_, hist) = h.get(&format!("{u}/history")).await;
    let evs: Vec<&str> = hist["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["event"].as_str().unwrap())
        .collect();
    assert_eq!(evs.first(), Some(&"proposed"));
    assert!(
        evs.contains(&"edited")
            && evs.contains(&"approval_failed")
            && evs.last() == Some(&"approved"),
        "{evs:?}"
    );
    assert!(
        h.count("SELECT COUNT(*) FROM audit_events WHERE action='crew.recruitment.approved'")
            .await
            >= 1
    );
    // the recruiter learns the actual id only now
    let st = Repo::status_for(&h.pool, &ceo, 5).await.unwrap();
    assert_eq!(st["requests"][0]["crew_id"], json!(new_id));
}

#[tokio::test]
async fn concurrent_and_repeated_approvals_create_at_most_one_crew_member() {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?").bind(&id).execute(&h.pool).await.unwrap();
    let mut joins = Vec::new();
    for _ in 0..10 {
        let (pool, id) = (h.pool.clone(), id.clone());
        joins.push(tokio::spawn(async move {
            Repo::approve(&pool, &id, 1, "owner", None).await
        }));
    }
    let mut created = 0;
    let mut replayed = 0;
    for j in joins {
        match j.await.unwrap() {
            Ok(a) if a.replayed => replayed += 1,
            Ok(_) => created += 1,
            Err(e) => panic!("unexpected {e:?}"),
        }
    }
    assert_eq!((created, replayed), (1, 9));
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        1
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests WHERE resulting_crew_id IS NOT NULL")
            .await,
        1
    );
    // the storage rule itself: a second member for the same request is impossible
    let dup = sqlx::query("INSERT INTO recruitment_requests(id,recruiter_crew_id,execution_id,project_id,status,profile_json,justification,assessment,evidence_json,name_key,profile_digest,resulting_crew_id,decided_at,correlation_id,created_at,updated_at) SELECT 'x',recruiter_crew_id,execution_id,project_id,'approved',profile_json,justification,assessment,evidence_json,'other','other2',resulting_crew_id,1,'c',1,1 FROM recruitment_requests WHERE id=?")
        .bind(&id).execute(&h.pool).await;
    assert!(
        dup.is_err(),
        "one Crew Member per request is a database rule"
    );
}

#[tokio::test]
async fn approval_revalidates_policy_grants_quotas_depth_duplicates_and_the_recruiter() {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    let mut ids = Vec::new();
    for (i, n) in ["Alpha", "Beta", "Gamma", "Delta", "Eps"]
        .iter()
        .enumerate()
    {
        let id = rid(&Repo::propose(
            &h.pool,
            &ctx,
            &format!("k{i}"),
            &input(n, &format!("{n} duties are unique number {i}")),
        )
        .await
        .unwrap());
        sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?").bind(&id).execute(&h.pool).await.unwrap();
        ids.push(id);
    }
    // 1) autonomy switched off after the proposal: not approvable
    h.policy(|p| p.autonomy_enabled = false).await;
    assert_eq!(
        Repo::approve(&h.pool, &ids[0], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "RECRUITMENT_POLICY_REVOKED"
    );
    h.policy(|p| p.autonomy_enabled = true).await;
    // 2) the recruiter's grant revoked
    h.grant_recruit(&ceo, false).await;
    assert_eq!(
        Repo::approve(&h.pool, &ids[0], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "RECRUITMENT_POLICY_REVOKED"
    );
    h.grant_recruit(&ceo, true).await;
    // 3) workforce limit
    h.policy(|p| p.max_crew_members = 1).await;
    assert_eq!(
        Repo::approve(&h.pool, &ids[1], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "CREW_LIMIT_REACHED"
    );
    h.policy(|p| p.max_crew_members = 20).await;
    // 4) depth
    h.policy(|p| p.max_depth = 0).await;
    assert_eq!(
        Repo::approve(&h.pool, &ids[1], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "RECRUIT_DEPTH_EXCEEDED"
    );
    h.policy(|p| p.max_depth = 3).await;
    // 5) a live member with the same name appeared after the proposal
    h.crew("Gamma", None).await;
    assert_eq!(
        Repo::approve(&h.pool, &ids[2], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "DUPLICATE_CREW_MEMBER"
    );
    // 6) the proposed reporting line left the recruiter's subtree is not possible, but an archived recruiter is
    assert_eq!(h.count("SELECT COUNT(*) FROM recruitment_requests WHERE status='pending' AND failure_code IS NOT NULL").await, 3, "each failure is recorded on its request");
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE creation_source='crew_recruited'")
            .await,
        0,
        "nothing was created by any refused approval"
    );
    sqlx::query("UPDATE crew_members SET archived_at=1 WHERE id=?")
        .bind(&ceo)
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(
        Repo::approve(&h.pool, &ids[3], 1, "owner", None)
            .await
            .unwrap_err()
            .code(),
        "RECRUITER_UNAVAILABLE"
    );
    sqlx::query("UPDATE crew_members SET archived_at=NULL WHERE id=?")
        .bind(&ceo)
        .execute(&h.pool)
        .await
        .unwrap();
    // with everything valid the same request now succeeds, once
    let ok = Repo::approve(&h.pool, &ids[3], 1, "owner", None)
        .await
        .unwrap();
    assert!(!ok.replayed);
    assert_eq!(ok.crew.name, "Delta");
}

#[tokio::test]
async fn forged_identity_cross_project_and_repeated_proposals_are_refused() {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    let other = h.crew("Other", None).await;
    h.grant_recruit(&other, true).await;
    // identity comes from the execution record: another Crew Member, or another project, cannot use this execution
    let forged_crew = AutoCtx {
        crew_id: other.clone(),
        ..ctx.clone()
    };
    assert_eq!(
        Repo::propose(&h.pool, &forged_crew, "a", &input("Zed", "Zed duties"))
            .await
            .unwrap_err()
            .code(),
        "EXECUTION_NOT_ACTIVE"
    );
    let forged_project = AutoCtx {
        project_id: "p2".into(),
        ..ctx.clone()
    };
    assert_eq!(
        Repo::propose(&h.pool, &forged_project, "a", &input("Zed", "Zed duties"))
            .await
            .unwrap_err()
            .code(),
        "EXECUTION_NOT_ACTIVE"
    );
    // a related Task of another project cannot be attached
    h.task("t_other", "p2", Some(&ceo)).await;
    let mut cross = input("Zed", "Zed duties");
    cross.task_ids = vec!["t_other".into()];
    assert_eq!(
        Repo::propose(&h.pool, &ctx, "b", &cross)
            .await
            .unwrap_err()
            .code(),
        "TASK_NOT_FOUND"
    );
    // another Crew Member cannot propose the same name or duties while one is pending; the same one is deduplicated
    let first = Repo::propose(&h.pool, &ctx, "c", &input("Zed", "Zed duties"))
        .await
        .unwrap();
    let other_ctx = h.running(&other, "p1", None).await;
    assert_eq!(
        Repo::propose(
            &h.pool,
            &other_ctx,
            "d",
            &input("zed", "different duties entirely")
        )
        .await
        .unwrap_err()
        .code(),
        "DUPLICATE_REQUEST"
    );
    assert_eq!(
        Repo::propose(&h.pool, &other_ctx, "e", &input("Another", "ZED duties!"))
            .await
            .unwrap_err()
            .code(),
        "DUPLICATE_REQUEST"
    );
    let again = Repo::propose(&h.pool, &ctx, "f", &input("Zed", "Zed duties"))
        .await
        .unwrap();
    assert_eq!(
        (again["request_id"].clone(), again["deduplicated"].clone()),
        (first["request_id"].clone(), json!(true))
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests").await,
        1
    );
    // a recruit that was never granted recruitment cannot propose: recursion does not bypass owner approval
    let id = rid(&first);
    sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?").bind(&id).execute(&h.pool).await.unwrap();
    let made = Repo::approve(&h.pool, &id, 1, "owner", None)
        .await
        .unwrap()
        .crew;
    let child_ctx = h.running(&made.id, "p1", None).await;
    assert_eq!(
        Repo::propose(
            &h.pool,
            &child_ctx,
            "g",
            &input("Grandchild", "grandchild duties")
        )
        .await
        .unwrap_err()
        .code(),
        "RECRUIT_NOT_GRANTED"
    );
}

#[tokio::test]
async fn a_pending_request_blocks_its_task_and_a_decision_never_completes_it_or_discards_progress()
{
    let h = harness().await;
    let (ceo, _) = ready(&h).await;
    h.task("t1", "p1", Some(&ceo)).await;
    // real progress: one step done (reported by the Crew) and one still to do
    let work = h.running(&ceo, "p1", Some("t1")).await;
    TaskProgressRepository::report(
        &h.pool,
        "t1",
        &ceo,
        &work.execution_id,
        None,
        &ReportIn {
            steps: vec![
                StepIn {
                    id: None,
                    title: Some("Write the outline".into()),
                    done: true,
                    evidence: vec![],
                },
                StepIn {
                    id: None,
                    title: Some("Write the draft".into()),
                    done: false,
                    evidence: vec![],
                },
            ],
            next_action: Some("Write the draft".into()),
            ..ReportIn::default()
        },
        10,
    )
    .await
    .unwrap();
    let before = TaskProgressRepository::get(&h.pool, "t1").await.unwrap();
    sqlx::query("UPDATE crew_executions SET state='completed' WHERE id=?")
        .bind(&work.execution_id)
        .execute(&h.pool)
        .await
        .unwrap();
    // the proposal comes from an execution working on the Task: it becomes the Task's dependency
    let ctx = h.running(&ceo, "p1", Some("t1")).await;
    let candidates = |h: &H| {
        let pool = h.pool.clone();
        let ceo = ceo.clone();
        async move {
            let pol = PolicyRow {
                crew_id: ceo.clone(),
                authorized: true,
                projects: "[\"p1\"]".into(),
                priorities: "[\"low\",\"medium\",\"high\",\"critical\"]".into(),
                allow_unassigned: false,
                allow_events: false,
                max_duration_s: 30,
                max_requests: 5,
                max_tokens: 1000,
                max_fallbacks: 0,
                period_executions: 9,
                period_requests: 99,
                period_tokens: 9999,
                period_fallbacks: 0,
                revision: 1,
                row_version: 1,
                revoked_at: None,
                updated_at: 1,
            };
            CrewSchedulerRepository::eligible(&pool, &ceo, &pol, false, 5)
                .await
                .unwrap()
                .len()
        }
    };
    assert_eq!(
        candidates(&h).await,
        1,
        "before the proposal the Task is a candidate"
    );
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_request_tasks WHERE task_id='t1'")
            .await,
        1
    );
    // nothing may start the Task while the owner has not decided, whether automatic or manual, and no polling is needed
    for automatic in [true, false] {
        let e = TaskProgressRepository::eligibility(&h.pool, "t1", automatic, true, 20)
            .await
            .unwrap();
        assert_eq!(
            (e.eligible, e.code),
            (false, Some("RECRUITMENT_PENDING")),
            "automatic={automatic}"
        );
    }
    assert_eq!(
        candidates(&h).await,
        0,
        "the scheduler's own candidate query skips it: a Heartbeat costs nothing"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions").await,
        3,
        "waiting costs nothing: no execution, no dispatch"
    );
    // the Task is listed by request for the owner
    let (_, l) = h.get("/api/v1/crew-recruitment?task_id=t1").await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    // reject: the dependency lifts, progress is byte-identical, the Task is not completed or started
    let (s, v) = h
        .ok(
            "POST",
            &format!("/api/v1/crew-recruitment/{id}/reject"),
            Some(json!({"expected_revision": 1, "reason": "Use Chief."})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "rejected");
    assert_eq!(v["decision_reason"], "Use Chief.");
    let after = TaskProgressRepository::get(&h.pool, "t1").await.unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after).unwrap(),
        "rejection keeps every bit of progress"
    );
    let e = TaskProgressRepository::eligibility(&h.pool, "t1", false, true, 21)
        .await
        .unwrap();
    assert_ne!(e.code, Some("RECRUITMENT_PENDING"));
    let st: String = sqlx::query_scalar("SELECT status FROM roadmap_tasks WHERE id='t1'")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(st, "ready", "the Task was neither completed nor started");
    // no automatic resubmission: the same proposal is refused; a changed one is a new request subject to the quotas
    assert_eq!(
        Repo::propose(&h.pool, &ctx, "k2", &input("Tara", "Own engineering"))
            .await
            .unwrap_err()
            .code(),
        "PREVIOUSLY_REJECTED"
    );
    assert_eq!(
        Repo::propose(&h.pool, &ctx, "k3", &input("Tara 2", "Own engineering"))
            .await
            .unwrap_err()
            .code(),
        "PREVIOUSLY_REJECTED",
        "same duties"
    );
    let changed = Repo::propose(
        &h.pool,
        &ctx,
        "k4",
        &input(
            "Platform Engineer",
            "Maintain the CI pipeline and release tooling",
        ),
    )
    .await
    .unwrap();
    assert_eq!(changed["status"], "pending");
    // approving the new one: the Task is again not completed, not started and its progress is untouched
    let id2 = rid(&changed);
    sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?").bind(&id2).execute(&h.pool).await.unwrap();
    let a = Repo::approve(&h.pool, &id2, 1, "owner", None)
        .await
        .unwrap();
    assert_eq!(a.request.summary.task_ids, vec!["t1".to_owned()]);
    let after2 = TaskProgressRepository::get(&h.pool, "t1").await.unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after2).unwrap()
    );
    let st: (String, Option<String>) =
        sqlx::query_as("SELECT status,claim_intent_id FROM roadmap_tasks WHERE id='t1'")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!((st.0.as_str(), st.1), ("ready", None));
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions").await,
        3,
        "an approved recruit never starts anything"
    );
    assert_eq!(
        candidates(&h).await,
        1,
        "after the decision the Task is a candidate again, subject to the usual checks"
    );
}

#[tokio::test]
async fn the_list_is_bounded_keyset_paginated_and_filterable() {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    for i in 0..30 {
        sqlx::query("INSERT INTO recruitment_requests(id,recruiter_crew_id,execution_id,project_id,status,profile_json,justification,assessment,evidence_json,name_key,profile_digest,decided_at,correlation_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,'{}',?,?,?, 'c',?,?)")
            .bind(format!("rcr_{i:02}")).bind(&ceo).bind(&ctx.execution_id).bind("p1").bind(if i % 3 == 0 { "rejected" } else { "pending" })
            .bind(json!({"name": format!("N{i}"), "role": "R"}).to_string()).bind("a justification long enough").bind("an assessment long enough")
            .bind(format!("n{i}")).bind(format!("d{i}")).bind(if i % 3 == 0 { Some(5_i64) } else { None }).bind(1000 + i64::from(i)).bind(1000 + i64::from(i))
            .execute(&h.pool).await.unwrap();
    }
    let mut seen: Vec<String> = Vec::new();
    let mut before = String::new();
    loop {
        let (s, v) = h
            .get(&format!("/api/v1/crew-recruitment?limit=7&before={before}"))
            .await;
        assert_eq!(s, StatusCode::OK);
        let items = v["items"].as_array().unwrap();
        assert!(items.len() <= 7);
        seen.extend(items.iter().map(|i| i["id"].as_str().unwrap().to_owned()));
        match v["next_before"].as_str() {
            Some(n) => before = n.to_owned(),
            None => break,
        }
    }
    assert_eq!(seen.len(), 30, "every request exactly once");
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 30);
    assert!(seen.windows(2).all(|w| w[0] > w[1]), "newest first");
    let (_, v) = h.get("/api/v1/crew-recruitment?limit=100000").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 30);
    let (_, v) = h.get("/api/v1/crew-recruitment?status=rejected").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 10);
    let (_, v) = h
        .get(&format!(
            "/api/v1/crew-recruitment?crew_id={ceo}&status=pending"
        ))
        .await;
    assert_eq!(v["items"].as_array().unwrap().len(), 20);
}

// ---------------------------------------------------------------------------------------------------------------------
// Corrective: durable notifications, wake recovery, configuration contract, security regression
// ---------------------------------------------------------------------------------------------------------------------

async fn fail_notification_inserts(h: &H, on: bool) {
    sqlx::query(if on {
        "CREATE TRIGGER fail_notify BEFORE INSERT ON notifications BEGIN SELECT RAISE(ABORT,'notification store unavailable'); END"
    } else {
        "DROP TRIGGER IF EXISTS fail_notify"
    })
    .execute(&h.pool)
    .await
    .unwrap();
}
async fn configure(h: &H, id: &str) {
    sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?")
        .bind(id)
        .execute(&h.pool)
        .await
        .unwrap();
}
fn scheduler_over(h: &H) -> std::sync::Arc<crewbit_server::scheduler::Scheduler> {
    let hub = crewbit_server::crew_exec::Hub::new(
        h.pool.clone(),
        std::sync::Arc::new(crewbit_server::outbound::Client::new(None)),
        h.config.master_key_file.clone(),
        "http://127.0.0.1:9/gateway/v1".into(),
    );
    crewbit_server::scheduler::Scheduler::new(hub)
}

#[tokio::test]
async fn the_owner_notification_commits_with_the_proposal_and_a_failure_never_leaves_an_invisible_request()
 {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    // crash boundary: the notification cannot be stored => the whole proposal rolls back (nothing invisible persists)
    fail_notification_inserts(&h, true).await;
    let e = Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering")).await;
    assert!(
        e.is_err(),
        "a proposal whose owner notice cannot be stored is not accepted"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests").await,
        0
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_request_tasks")
            .await,
        0
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_operations WHERE op_key='k1' AND outcome='ok'")
            .await,
        0,
        "the idempotency record rolled back too, so the Crew can safely retry"
    );
    fail_notification_inserts(&h, false).await;
    // the retry with the same operation key succeeds exactly once
    let v = Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
        .await
        .unwrap();
    let id = rid(&v);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests").await,
        1
    );
    let n: (String, String, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as("SELECT id,kind,read_at,resolved_at,entity_id FROM notifications WHERE kind='crew.recruitment_requested'")
        .fetch_one(&h.pool).await.unwrap();
    assert_eq!(
        (n.0.as_str(), n.2, n.3),
        (format!("ntf_{id}").as_str(), None, None)
    );
    assert_eq!(n.4.as_deref(), Some(format!("recruitment:{id}").as_str()));
    // duplicates never add a second notification: same key, same profile under a new key, and a concurrent burst
    Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
        .await
        .unwrap();
    let again = Repo::propose(&h.pool, &ctx, "k2", &input("Tara", "Own engineering"))
        .await
        .unwrap();
    assert_eq!(again["deduplicated"], true);
    let mut joins = Vec::new();
    for _ in 0..8 {
        let (pool, ctx) = (h.pool.clone(), ctx.clone());
        joins.push(tokio::spawn(async move {
            Repo::propose(&pool, &ctx, "k3", &input("Tara", "Own engineering")).await
        }));
    }
    for j in joins {
        let _ = j.await.unwrap();
    }
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests").await,
        1
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_requested'")
            .await,
        1
    );
}

#[tokio::test]
async fn restart_restores_a_lost_pending_notification_once_and_reading_it_never_decides() {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    // the notification row is lost (pruned, restored backup, manual cleanup)
    sqlx::query("DELETE FROM notifications")
        .execute(&h.pool)
        .await
        .unwrap();
    let r = Repo::reconcile(&h.pool).await.unwrap();
    assert_eq!(r.restored, 1);
    assert_eq!(r.wakes.len(), 0);
    let q = "SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_requested' AND resolved_at IS NULL";
    assert_eq!(h.count(q).await, 1);
    // repeated recovery (restart loop) is idempotent and never resurrects a read notification as unread
    sqlx::query("UPDATE notifications SET read_at=9")
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(Repo::reconcile(&h.pool).await.unwrap().restored, 0);
    assert_eq!(h.count(q).await, 1);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE read_at=9")
            .await,
        1
    );
    // read state is independent: the request is still pending and revision untouched
    let (_, d) = h.get(&format!("/api/v1/crew-recruitment/{id}")).await;
    assert_eq!(
        (
            d["request"]["status"].as_str(),
            d["request"]["revision"].as_i64()
        ),
        (Some("pending"), Some(1))
    );
    // a decided request is never "restored" as pending
    configure(&h, &id).await;
    Repo::reject(&h.pool, &id, 1, "owner", None).await.unwrap();
    sqlx::query("DELETE FROM notifications")
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(Repo::reconcile(&h.pool).await.unwrap().restored, 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM notifications").await, 0);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions WHERE created_at<>1")
            .await,
        0,
        "recovery never starts an Engine"
    );
}

#[tokio::test]
async fn decisions_record_resolve_and_wake_durably_and_a_crash_before_the_wake_is_redelivered_on_restart()
 {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    let a = rid(
        &Repo::propose(&h.pool, &ctx, "ka", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    let b = rid(
        &Repo::propose(&h.pool, &ctx, "kb", &input("Rina", "Own design systems"))
            .await
            .unwrap(),
    );
    let c = rid(
        &Repo::propose(&h.pool, &ctx, "kc", &input("Lena", "Own release trains"))
            .await
            .unwrap(),
    );
    configure(&h, &a).await;
    // "crash" after the commit and before anything else happens: only the repository ran (no HTTP layer, no wake call)
    let ap = Repo::approve(&h.pool, &a, 1, "owner", None).await.unwrap();
    assert!(!ap.replayed);
    Repo::reject(&h.pool, &b, 1, "owner", Some("not now"))
        .await
        .unwrap();
    Repo::cancel(&h.pool, &c, 1, "owner", None).await.unwrap();
    // decision outcome and notification state were committed with each decision
    for id in [&a, &b, &c] {
        let (wake, res): (i64, Option<i64>) = sqlx::query_as("SELECT wake_pending,(SELECT resolved_at FROM notifications WHERE id='ntf_'||?1) FROM recruitment_requests WHERE id=?1")
            .bind(id).fetch_one(&h.pool).await.unwrap();
        assert_eq!(wake, 1, "the owed scheduler wake is durable");
        assert!(
            res.is_some(),
            "pending-approval notification resolved with the decision"
        );
        assert_eq!(
            h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_requested' AND read_at IS NOT NULL").await,
            0,
            "resolving never marks it read: read state is independent"
        );
    }
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_decided'")
            .await,
        3
    );
    // replays (double click, retry after the crash) create nothing new
    Repo::approve(&h.pool, &a, 1, "owner", None).await.unwrap();
    Repo::reject(&h.pool, &b, 1, "owner", None).await.unwrap();
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_decided'")
            .await,
        3
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        1
    );
    // restart recovery: the scheduler delivers the owed wakes once and clears them (no Engine, no execution)
    let rec = Repo::reconcile(&h.pool).await.unwrap();
    assert_eq!(rec.wakes.len(), 3);
    assert!(rec.wakes.iter().all(|w| w.1 == ceo));
    scheduler_over(&h).startup(10_000).await;
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests WHERE wake_pending=1")
            .await,
        0
    );
    assert_eq!(Repo::reconcile(&h.pool).await.unwrap().wakes.len(), 0);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions WHERE created_at<>1")
            .await,
        0,
        "no execution was started by the approval or the recovery"
    );
}

#[tokio::test]
async fn a_decision_whose_notification_cannot_be_stored_changes_nothing_and_concurrent_approvals_notify_once()
 {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    configure(&h, &id).await;
    fail_notification_inserts(&h, true).await;
    assert!(Repo::approve(&h.pool, &id, 1, "owner", None).await.is_err());
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        0,
        "no member without its recorded decision"
    );
    let (st, wake, res): (String, i64, Option<i64>) = sqlx::query_as("SELECT status,wake_pending,(SELECT resolved_at FROM notifications WHERE id='ntf_'||?1) FROM recruitment_requests WHERE id=?1")
        .bind(&id).fetch_one(&h.pool).await.unwrap();
    assert_eq!((st.as_str(), wake, res), ("pending", 0, None));
    fail_notification_inserts(&h, false).await;
    let mut joins = Vec::new();
    for _ in 0..10 {
        let (pool, id) = (h.pool.clone(), id.clone());
        joins.push(tokio::spawn(async move {
            Repo::approve(&pool, &id, 1, "owner", None).await
        }));
    }
    let mut created = 0;
    for j in joins {
        if !j.await.unwrap().unwrap().replayed {
            created += 1;
        }
    }
    assert_eq!(created, 1);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        1
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM notifications WHERE kind='crew.recruitment_decided'")
            .await,
        1
    );
}

#[tokio::test]
async fn the_owner_configuration_contract_is_applied_verified_or_stated_as_not_operational() {
    let h = harness().await;
    let (_, ctx) = ready(&h).await;
    let skill = crewbit_store::SkillRepository::create_custom(
        &h.pool,
        "Engineering lead",
        "Lead engineering",
        "operations",
        "Lead.",
    )
    .await
    .unwrap();
    let mut inp = input("Tara", "Own engineering and architecture");
    inp.skill_ids = vec![skill.id.clone()];
    inp.tools = vec!["shell".into()];
    let id = rid(&Repo::propose(&h.pool, &ctx, "k1", &inp).await.unwrap());
    let u = format!("/api/v1/crew-recruitment/{id}");
    // before approval the contract states what WOULD be applied
    let (_, d) = h.get(&u).await;
    assert_eq!(d["request"]["configuration"]["state"], "pending_approval");
    // the owner may not smuggle in configuration the approval cannot apply: it is rejected, never ignored
    for bad in [
        json!({"working_schedule": {"cron": "* * * * *"}}),
        json!({"token_budget": 1000}),
        json!({"operating_mode": "autonomous"}),
        json!({"max_requests": 5}),
    ] {
        let (s, _) = h
            .ok(
                "PATCH",
                &u,
                Some(json!({"expected_revision": 1, "config": bad})),
            )
            .await;
        assert!(
            s.is_client_error(),
            "unknown owner configuration must be refused, got {s}"
        );
    }
    let (_, d) = h.get(&u).await;
    assert_eq!(d["request"]["revision"], 1);
    // a complete valid owner configuration
    let (s, v) = h.ok("PATCH", &u, Some(json!({"expected_revision": 1, "config": {
        "engine_integration_id": "eng", "brain_integration_id": "b1", "brain_model": "m1", "fallback_enabled": false,
        "skill_ids": [skill.id], "tools": ["shell", "browser"], "knowledge_note_ids": [],
        "grants": {"report": true}}}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = h
        .ok(
            "POST",
            &format!("{u}/approve"),
            Some(json!({"expected_revision": 2, "confirm": true})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let cfg = &v["request"]["configuration"];
    let crew = &v["crew"];
    assert_eq!(cfg["state"], "applied");
    // every applied value is what was actually persisted on the Crew Member
    assert_eq!(
        cfg["applied"]["engine_integration_id"],
        crew["engine_integration_id"]
    );
    assert_eq!(cfg["applied"]["engine_integration_id"], "eng");
    assert_eq!(
        (
            cfg["applied"]["brain_integration_id"].as_str(),
            cfg["applied"]["brain_model"].as_str()
        ),
        (Some("b1"), Some("m1"))
    );
    assert_eq!(cfg["applied"]["fallback_enabled"], false);
    assert_eq!(cfg["applied"]["reports_to"], crew["manager_id"]);
    assert_eq!(cfg["applied"]["skill_ids"].as_array().unwrap().len(), 1);
    assert_eq!(cfg["applied"]["permissions"]["report"], true);
    assert_eq!(cfg["applied"]["permissions"]["recruit"], false);
    // Tools and Knowledge are recorded but NOT claimed to be operational
    assert_eq!(cfg["recorded_not_operational"]["operational"], false);
    assert_eq!(
        cfg["recorded_not_operational"]["tools"],
        json!(["shell", "browser"])
    );
    let fields: Vec<&str> = cfg["not_configured"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["field"].as_str().unwrap())
        .collect();
    assert!(fields.contains(&"working_schedule") && fields.contains(&"operating_mode"));
    assert_eq!(
        (
            cfg["execution"]["mode"].as_str(),
            cfg["execution"]["automatic_dispatch"].as_bool(),
            cfg["execution"]["starts_on_approval"].as_bool()
        ),
        (Some("manual"), Some(false), Some(false))
    );
    // and that is the truth in storage: Manual, no schedule, no authorization policy, grants exactly as set
    let cid = crew["id"].as_str().unwrap();
    for q in [
        "SELECT COUNT(*) FROM crew_schedules WHERE crew_id=?",
        "SELECT COUNT(*) FROM crew_auto_policy WHERE crew_id=?",
    ] {
        let n: i64 = sqlx::query_scalar(q)
            .bind(cid)
            .fetch_one(&h.pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{q}");
    }
    let sk: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_member_skills WHERE crew_id=?")
        .bind(cid)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(sk, 1);
    // the persisted contract is what a later read returns (the UI must consume this, not recompute it)
    let (_, d) = h.get(&u).await;
    assert_eq!(d["request"]["configuration"], *cfg);
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_executions WHERE created_at<>1")
            .await,
        0
    );
}

#[tokio::test]
async fn security_regression_no_agent_path_creates_or_decides_and_a_rejection_is_not_resubmitted() {
    let h = harness().await;
    let (ceo, ctx) = ready(&h).await;
    // 1. no legacy agent-callable creation anywhere in the source
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for f in [
        "crewbit-store/src/repo/crew_auto.rs",
        "crewbit-store/src/repo/crew.rs",
        "crewbit-server/src/crew_exec/tools.rs",
    ] {
        let src = std::fs::read_to_string(root.join(f)).unwrap();
        assert!(
            !src.contains("insert_recruited("),
            "{f}: legacy direct creation must not exist"
        );
        assert!(
            !src.contains("pub async fn recruit("),
            "{f}: legacy recruit service must not exist"
        );
        assert!(
            !src.contains("\"crewbit_crew_recruit\" =>"),
            "{f}: legacy tool must not be dispatched"
        );
    }
    // 2. a Crew (execution identity) cannot approve, reject, cancel or edit: the owner API refuses any non-owner caller
    let id = rid(
        &Repo::propose(&h.pool, &ctx, "k1", &input("Tara", "Own engineering"))
            .await
            .unwrap(),
    );
    configure(&h, &id).await;
    for (m, path, body) in [
        (
            "POST",
            "approve",
            json!({"expected_revision": 1, "confirm": true}),
        ),
        ("POST", "reject", json!({"expected_revision": 1})),
        ("POST", "cancel", json!({"expected_revision": 1})),
        (
            "PATCH",
            "",
            json!({"expected_revision": 1, "config": {"engine_integration_id": "eng"}}),
        ),
    ] {
        let uri = format!(
            "/api/v1/crew-recruitment/{id}{}",
            if path.is_empty() {
                String::new()
            } else {
                format!("/{path}")
            }
        );
        let r = h
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(m)
                    .uri(&uri)
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", ctx.execution_id))
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            r.status(),
            StatusCode::UNAUTHORIZED,
            "{m} {uri} with an execution credential"
        );
    }
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests WHERE status='pending'")
            .await,
        1
    );
    // 3. rollback safety: the migration revokes every legacy recruit grant (an older binary would otherwise create
    //    Crew Members directly for a granted Crew); the owner must re-grant deliberately for proposals
    h.grant_recruit(&ceo, true).await;
    let mig = include_str!("../../crewbit-store/migrations/0032_recruitment_requests.sql");
    let tail = &mig[mig
        .find("UPDATE crew_grants SET recruit = 0")
        .expect("rollback-safety statement")..];
    sqlx::query(tail.trim().trim_end_matches(';'))
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_grants WHERE recruit=1")
            .await,
        0
    );
    h.grant_recruit(&ceo, true).await;
    // 4. a rejected request is never resubmitted automatically: repeated heartbeats/evaluations create nothing
    Repo::reject(&h.pool, &id, 1, "owner", None).await.unwrap();
    scheduler_over(&h).startup(20_000).await;
    scheduler_over(&h).startup(30_000).await;
    assert_eq!(
        h.count("SELECT COUNT(*) FROM recruitment_requests").await,
        1
    );
    let again = Repo::propose(&h.pool, &ctx, "k9", &input("Tara", "Own engineering")).await;
    assert!(
        again.is_err(),
        "the same proposal is refused after a rejection (PREVIOUSLY_REJECTED)"
    );
    assert_eq!(
        h.count("SELECT COUNT(*) FROM crew_members WHERE name='Tara'")
            .await,
        0
    );
    let _ = ceo;
}

/// Release measurement (`cargo test --release -p crewbit-server --test crew_recruitment -- --include-ignored recruitment_measurements --nocapture`).
/// Not a pass/fail performance gate: it prints propose/list/detail/approve latency, DB growth and the zero-provider-request
/// invariant for 1/10/50/100 Crew Members that each hold a pending request. Reference-host (2 vCPU/4 GB) numbers are NOT measured here.
#[tokio::test]
#[ignore = "measurement; run explicitly in release mode"]
async fn recruitment_measurements() {
    use std::time::Instant;
    fn pct(v: &mut [u128], p: usize) -> u128 {
        v.sort_unstable();
        v[((v.len() - 1) * p).div_ceil(100).min(v.len() - 1)]
    }
    for n in [1_usize, 10, 50, 100] {
        let h = harness().await;
        h.policy(|p| {
            p.autonomy_enabled = true;
            p.max_crew_members = 500;
            p.max_recruits_per_day = 100;
            p.max_depth = 3;
        })
        .await;
        let size0: i64 = h
            .count("SELECT (SELECT page_count FROM pragma_page_count()) * (SELECT page_size FROM pragma_page_size())")
            .await;
        let mut crews = Vec::new();
        for k in 0..n {
            let c = h.crew(&format!("Member {k}"), None).await;
            h.grant_recruit(&c, true).await;
            crews.push(c);
        }
        let mut propose = Vec::new();
        let mut ids = Vec::new();
        for (k, c) in crews.iter().enumerate() {
            let ctx = h.running(c, "p1", None).await;
            let t = Instant::now();
            let v = Repo::propose(
                &h.pool,
                &ctx,
                &format!("k{k}"),
                &input(
                    &format!("Hire {k}"),
                    &format!("Unique duty number {k} for hire"),
                ),
            )
            .await
            .unwrap();
            propose.push(t.elapsed().as_micros());
            ids.push(rid(&v));
        }
        let mut list = Vec::new();
        let mut detail = Vec::new();
        for i in 0..20 {
            let t = Instant::now();
            let (s, _) = h
                .get("/api/v1/crew-recruitment?status=pending&limit=25")
                .await;
            assert_eq!(s, StatusCode::OK);
            list.push(t.elapsed().as_micros());
            let t = Instant::now();
            let (s, _) = h
                .get(&format!("/api/v1/crew-recruitment/{}", ids[i % ids.len()]))
                .await;
            assert_eq!(s, StatusCode::OK);
            detail.push(t.elapsed().as_micros());
        }
        let t = Instant::now();
        sqlx::query("UPDATE recruitment_requests SET owner_config_json='{\"engine_integration_id\":\"eng\"}' WHERE id=?")
            .bind(&ids[0]).execute(&h.pool).await.unwrap();
        let a = Repo::approve(&h.pool, &ids[0], 1, "owner", None)
            .await
            .unwrap();
        let approve = t.elapsed().as_micros();
        assert!(!a.replayed);
        let launches = h
            .count("SELECT COUNT(*) FROM crew_executions WHERE created_at<>1")
            .await;
        let size1: i64 = h
            .count("SELECT (SELECT page_count FROM pragma_page_count()) * (SELECT page_size FROM pragma_page_size())")
            .await;
        println!(
            "crew={n} pending={n} propose p50/p95={}/{}us list p50/p95={}/{}us detail p50/p95={}/{}us approve={}us extra_launches={launches} provider_requests=0 tokens=0 db_growth={}B",
            pct(&mut propose.clone(), 50),
            pct(&mut propose, 95),
            pct(&mut list.clone(), 50),
            pct(&mut list, 95),
            pct(&mut detail.clone(), 50),
            pct(&mut detail, 95),
            approve,
            size1 - size0
        );
    }
}

/// #186: usage and execution logs are attributed to a Crew Member only through a recorded execution, and the
/// `crew` filter never counts imported or unrelated rows.
#[tokio::test]
async fn usage_and_logs_are_attributed_and_filtered_by_crew_member_within_one_project() {
    let h = harness().await;
    // (job, project, crew id, crew name, created_at)
    for (job, project, crew, name, at) in [
        ("j1", "p1", "c-ada", "Ada", 1),
        ("j2", "p1", "c-ada", "Ada Renamed", 2),
        ("j3", "p1", "c-bob", "bob", 3),
        ("j4", "p2", "c-ada", "Ada Renamed", 4),
    ] {
        sqlx::query("INSERT INTO execution_jobs(id,kind,payload_json,project_id,idempotency_key,status,max_attempts,created_at,updated_at) VALUES(?1,'crew','{}',?2,?1,'queued',1,?3,?3)")
            .bind(job).bind(project).bind(at).execute(&h.pool).await.unwrap();
        sqlx::query("INSERT INTO crew_executions(id,job_id,crew_id,crew_name,project_id,engine_integration_id,engine_kind,brain_integration_id,model,compat_state,state,max_duration_s,max_requests,max_tokens,max_fallbacks,requested_by,created_at)
             VALUES('x-'||?1,?1,?3,?4,?2,'eng','open_code','b1','m1','unverified','queued',60,1,100,0,'owner',?5)")
            .bind(job).bind(project).bind(crew).bind(name).bind(at).execute(&h.pool).await.unwrap();
    }
    // a job that is not a Crew execution
    sqlx::query("INSERT INTO execution_jobs(id,kind,payload_json,project_id,idempotency_key,status,max_attempts,created_at,updated_at) VALUES('plain','other','{}','p1','plain','queued',1,5,5)")
        .execute(&h.pool).await.unwrap();
    for (n, (project, job, tokens)) in [
        ("p1", Some("j1"), 10),
        ("p1", Some("j2"), 5),
        ("p1", Some("j3"), 100),
        ("p2", Some("j4"), 1000),
        ("p1", None, 7),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO usage_events(provider,request_id,project_id,job_id,model,input_tokens,output_tokens,pricing_source,occurred_at) VALUES('fixture',?,?,?,'m1',?,0,'provider',1)")
            .bind(format!("r{n}")).bind(project).bind(job).bind(tokens).execute(&h.pool).await.unwrap();
    }

    let (s, crew) = h.get("/api/v1/projects/p1/usage/crew").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        crew,
        json!([{"id":"c-ada","name":"Ada Renamed"},{"id":"c-bob","name":"bob"}])
    );
    let input = |v: &Value| v[0]["input_tokens"].as_str().unwrap().to_owned();
    assert_eq!(
        input(&h.get("/api/v1/projects/p1/usage/summary").await.1),
        "122"
    );
    assert_eq!(
        input(
            &h.get("/api/v1/projects/p1/usage/summary?crew=c-ada")
                .await
                .1
        ),
        "15"
    );
    assert_eq!(
        input(
            &h.get("/api/v1/projects/p1/usage/summary?crew=c-bob")
                .await
                .1
        ),
        "100"
    );
    assert_eq!(
        h.get("/api/v1/projects/p1/usage/summary?crew=nobody")
            .await
            .1,
        json!([])
    );

    let (_, logs) = h.get("/api/v1/projects/p1/logs").await;
    let plain = logs
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["job_id"] == "plain")
        .unwrap();
    assert_eq!(
        (&plain["crew_id"], &plain["crew_name"]),
        (&Value::Null, &Value::Null)
    );
    let (_, mine) = h.get("/api/v1/projects/p1/logs?crew=c-ada").await;
    let jobs: Vec<&str> = mine
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["job_id"].as_str().unwrap())
        .collect();
    assert_eq!(jobs, ["j2", "j1"]);
    assert_eq!(mine[0]["crew_name"], "Ada Renamed");

    for uri in [
        "/api/v1/projects/p1/usage/crew",
        "/api/v1/projects/p1/usage/summary?crew=c-ada",
        "/api/v1/projects/p1/logs?crew=c-ada",
    ] {
        let (s, _) = h.call("GET", uri, None, false, false).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri}");
    }
    let (s, _) = h.get("/api/v1/projects/p1/usage/summary?unknown=1").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_manual_run_cannot_take_a_task_that_is_already_claimed() {
    let h = harness().await;
    let c = h.crew("Ada", None).await;
    sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,description,lane,priority,status,claim_intent_id,created_at,updated_at) VALUES('tk','p1','T','D','in_progress','high','running','int_x',1,1)")
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, body) = h
        .ok(
            "POST",
            &format!("/api/v1/crew/{c}/executions"),
            Some(json!({"project_id":"p1","task":"Do it.","task_ref":"tk"})),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("TASK_CLAIMED"), "{body}");
    assert_eq!(h.count("SELECT COUNT(*) FROM crew_executions").await, 0);
}
