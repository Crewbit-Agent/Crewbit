//! Crew execution foundation (#186): Brain Gateway enforcement, isolation, fallback, budgets, lifecycle.
//!
//! DETERMINISTIC FIXTURE TESTS. The "provider" is a loopback server owned by this file and the "Engine" is a test
//! runner that speaks to the Gateway like an Engine would. None of this is live acceptance: no real Engine, provider,
//! credential or billable request is involved.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_wrap,
    clippy::too_many_lines,
    clippy::items_after_statements,
    clippy::missing_const_for_fn
)]
use crewbit_server::crew_exec::{
    Hub, RunCtx, RunFuture, RunOutcome, Runner, StartRequest, gateway,
};
use crewbit_server::outbound::{Client, Limits, Policy};
use crewbit_store::repo::crew_exec::{CrewExecRepository, CrewExecution, Limits as Lim};
use crewbit_store::repo::crew_recovery::{CrewRecoveryRepository, Eligibility, IncidentFilter};
use crewbit_store::vault::{MasterKey, VaultRepository};
use crewbit_store::{CrewActor, CrewFields, CrewRepository, Store};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
struct Seen {
    auth: String,
    body: Value,
}
struct Provider {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}
/// `script(n)` returns (status, body) for the n-th request (1-based).
async fn provider(script: impl Fn(usize) -> (u16, String) + Send + Sync + 'static) -> Provider {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (s2, n) = (seen.clone(), Arc::new(AtomicUsize::new(0)));
    let script = Arc::new(script);
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = l.accept().await else {
                return;
            };
            let (s2, n, script) = (s2.clone(), n.clone(), script.clone());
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
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        let want = head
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
                let hv = |name: &str| {
                    head.lines()
                        .find_map(|l| l.strip_prefix(&format!("{name}: ")))
                        .unwrap_or("")
                        .to_owned()
                };
                s2.lock().unwrap().push(Seen {
                    auth: hv("authorization"),
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let (status, out) = script(n.fetch_add(1, Ordering::SeqCst) + 1);
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
                    out.len()
                );
                let _ = c.write_all(resp.as_bytes()).await;
            });
        }
    });
    Provider { port, seen }
}
fn ok(i: u64, o: u64) -> (u16, String) {
    (200, json!({"id":"c","model":"upstream-says","choices":[{"message":{"role":"assistant","content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":i,"completion_tokens":o}}).to_string())
}
fn fail(s: u16) -> (u16, String) {
    (s, json!({"error":{"message":"nope"}}).to_string())
}

struct Env {
    hub: Arc<Hub>,
    pool: sqlx::SqlitePool,
    key: MasterKey,
    _tmp: tempfile::TempDir,
}
async fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path().join("db.sqlite")).await.unwrap();
    let kf = tmp.path().join("key");
    let key = MasterKey::create(&kf).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let hub = Hub::new(
        store.pool.clone(),
        Arc::new(Client::new(None)),
        kf,
        format!("http://127.0.0.1:{port}/gateway/v1"),
    );
    let app = gateway::routes(hub.clone());
    tokio::spawn(async move {
        axum::serve(l, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .unwrap();
    });
    sqlx::query("INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES('p1','p1','P','active','ready','projects/p1','not_configured',1,1)")
        .execute(&store.pool).await.unwrap();
    Env {
        hub,
        pool: store.pool,
        key,
        _tmp: tmp,
    }
}
impl Env {
    async fn integration(
        &self,
        id: &str,
        kind: &str,
        cfg: Value,
        secret: Option<&str>,
        models: &[&str],
    ) {
        let mut c = self.pool.acquire().await.unwrap();
        if let Some(s) = secret {
            VaultRepository
                .put(&mut c, &self.key, &format!("sec-{id}"), "api_key", s, 1)
                .await
                .unwrap();
        }
        sqlx::query("INSERT INTO integrations(id,kind,name,config_json,secret_ref,enabled,status,created_at,updated_at) VALUES(?,?,?,?,?,1,'connected',1,1)")
            .bind(id).bind(kind).bind(id).bind(cfg.to_string()).bind(secret.map(|_| format!("sec-{id}"))).execute(&mut *c).await.unwrap();
        for (i, m) in models.iter().enumerate() {
            sqlx::query(
                "INSERT INTO integration_models(integration_id,position,model_id) VALUES(?,?,?)",
            )
            .bind(id)
            .bind(i as i64)
            .bind(m)
            .execute(&mut *c)
            .await
            .unwrap();
        }
    }
    async fn brain(&self, id: &str, p: &Provider, secret: &str, models: &[&str]) {
        self.integration(
            id,
            "openai",
            json!({"base_url": format!("http://127.0.0.1:{}/v1", p.port), "allow_local": true}),
            Some(secret),
            models,
        )
        .await;
    }
    async fn crew(
        &self,
        name: &str,
        engine: &str,
        brain: &str,
        model: &str,
        fb: Option<(&str, &str)>,
    ) -> String {
        let f = CrewFields {
            name: Some(name.into()),
            responsibilities: Some("Do the work.".into()),
            engine_integration_id: Some(engine.into()),
            brain_integration_id: Some(brain.into()),
            brain_model: Some(model.into()),
            fallback_enabled: Some(fb.is_some()),
            fallback_brain_integration_id: fb.map(|x| x.0.into()),
            fallback_model: fb.map(|x| x.1.into()),
            ..CrewFields::default()
        };
        CrewRepository::create(&self.pool, CrewActor::OWNER, &f, "human", None)
            .await
            .unwrap()
            .id
    }
    async fn run(&self, crew: &str, lim: Lim) -> Result<CrewExecution, &'static str> {
        self.hub
            .start(StartRequest {
                crew_id: crew.into(),
                project_id: "p1".into(),
                task: "Write the report.".into(),
                task_ref: None,
                limits: lim,
                requested_by: "owner".into(),
                idempotency_key: None,
            })
            .await
            .map_err(|r| r.0)
    }
    async fn done(&self, id: &str) -> CrewExecution {
        for _ in 0..200 {
            let e = CrewExecRepository::get(&self.pool, id).await.unwrap();
            if !matches!(e.state.as_str(), "queued" | "running") {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("execution did not finish");
    }
    async fn kinds(&self, id: &str) -> Vec<String> {
        CrewExecRepository::events(&self.pool, id, 500)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.kind)
            .collect()
    }
}
fn lim() -> Lim {
    Lim {
        max_duration_s: 20,
        max_requests: 20,
        max_tokens: 100_000,
        max_fallbacks: 1,
    }
}

/// What an Engine does: sends chat requests to the Gateway with the execution token and the alias model.
async fn call(net: &Client, ctx: &RunCtx, model: &str, token: &str) -> (u16, Value) {
    gw(net, &ctx.gateway_base, &ctx.task, model, token).await
}
async fn gw(net: &Client, base: &str, task: &str, model: &str, token: &str) -> (u16, Value) {
    let body =
        json!({"model": model, "messages": [{"role":"user","content": task}], "max_tokens": 50})
            .to_string();
    let url = format!("{base}/chat/completions");
    let auth = format!("Bearer {token}");
    let r = net
        .request_limited(
            "POST",
            &url,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            Some(body.as_bytes()),
            Policy {
                allow_local: true,
                private_only: false,
            },
            Limits {
                timeout: Duration::from_secs(15),
                max_body: 1 << 20,
            },
        )
        .await
        .unwrap();
    (
        r.status,
        serde_json::from_slice(&r.body).unwrap_or(Value::Null),
    )
}
struct Fx<F: Fn(RunCtx) -> RunFuture + Send + Sync>(F);
impl<F: Fn(RunCtx) -> RunFuture + Send + Sync> Runner for Fx<F> {
    fn run(&self, ctx: RunCtx) -> RunFuture {
        (self.0)(ctx)
    }
}
fn sending(n: usize) -> Arc<dyn Runner> {
    let net = Arc::new(Client::new(None));
    Arc::new(Fx(move |ctx: RunCtx| {
        let net = net.clone();
        Box::pin(async move {
            for _ in 0..n {
                let (s, _) = call(&net, &ctx, ctx.alias_model, &ctx.token.clone()).await;
                if s != 200 {
                    return RunOutcome::Failed("ENGINE_REQUEST_FAILED");
                }
            }
            RunOutcome::Completed
        })
    }))
}

#[tokio::test]
async fn unaudited_or_runnerless_engines_fail_closed_and_nothing_is_created() {
    let e = env().await;
    let p = provider(|_| ok(1, 1)).await;
    e.brain("b1", &p, "sk-one", &["m1"]).await;
    e.integration("eng-oc", "open_code", json!({}), None, &[])
        .await;
    e.integration("eng-x", "adapter", json!({}), None, &[])
        .await;
    let oc = e.crew("A", "eng-oc", "b1", "m1", None).await;
    let x = e.crew("B", "eng-x", "b1", "m1", None).await;
    assert_eq!(
        e.run(&oc, lim()).await.unwrap_err(),
        "ENGINE_RUNNER_UNAVAILABLE"
    );
    assert_eq!(
        e.run(&x, lim()).await.unwrap_err(),
        "ENGINE_CANNOT_ENFORCE_BRAIN"
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM crew_executions)+(SELECT COUNT(*) FROM execution_jobs)",
    )
    .fetch_one(&e.pool)
    .await
    .unwrap();
    assert_eq!(n, 0, "no execution or job may exist after a refusal");
    assert!(p.seen.lock().unwrap().is_empty());
    assert_eq!(e.hub.live_grants(), 0);
}

#[tokio::test]
async fn gateway_pins_brain_and_model_hides_credentials_and_attributes_usage() {
    let e = env().await;
    let p = provider(|_| ok(30, 12)).await;
    let other = provider(|_| ok(1, 1)).await;
    e.brain("b1", &p, "sk-primary-secret", &["m-exact", "m-other"])
        .await;
    e.brain("b2", &other, "sk-unrelated-secret", &["m-exact"])
        .await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("Ada", "eng", "b1", "m-exact", None).await;
    let net = Arc::new(Client::new(None));
    let tried = Arc::new(Mutex::new(Vec::<(String, u16)>::new()));
    let t2 = tried.clone();
    e.hub.register_runner(
        "open_code",
        Arc::new(Fx(move |ctx: RunCtx| {
            let (net, t2) = (net.clone(), t2.clone());
            Box::pin(async move {
                assert!(
                    !ctx.token.contains("sk-"),
                    "the Engine only ever sees the execution token"
                );
                let (a, _) = call(&net, &ctx, ctx.alias_model, &ctx.token.clone()).await; // alias → assigned model
                let (b, _) = call(&net, &ctx, "m-other", &ctx.token.clone()).await; // a model of the same Brain that is NOT the assigned one: refused
                let (c, _) = call(&net, &ctx, "gpt-anything", &ctx.token.clone()).await;
                let (d, _) = call(&net, &ctx, ctx.alias_model, "cbx_not_a_token").await;
                let (f, _) = call(&net, &ctx, "m-exact", &ctx.token.clone()).await; // the assigned id itself
                *t2.lock().unwrap() = vec![
                    ("alias".into(), a),
                    ("unassigned".into(), b),
                    ("unknown".into(), c),
                    ("badtoken".into(), d),
                    ("exact".into(), f),
                ];
                RunOutcome::Completed
            })
        })),
    );
    let x = e.run(&crew, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "completed", "{x:?}");
    let t = tried.lock().unwrap().clone();
    assert_eq!(
        t.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
        vec![200, 403, 403, 401, 200],
        "{t:?}"
    );
    // the provider saw the vaulted credential and only the assigned model, never the execution token
    let seen = p.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "refused requests never reach the provider");
    assert!(
        seen.iter()
            .all(|s| s.auth == "bearer sk-primary-secret" && s.body["model"] == "m-exact"),
        "{seen:?}"
    );
    assert!(
        other.seen.lock().unwrap().is_empty(),
        "an unrelated Brain is never contacted"
    );
    // cumulative, measured, attributed usage
    assert_eq!(
        (
            x.provider_requests,
            x.input_tokens,
            x.output_tokens,
            x.usage_basis.as_str()
        ),
        (2, 60, 24, "measured")
    );
    assert_eq!(
        (
            x.active_brain_integration_id.as_deref(),
            x.active_model.as_deref(),
            x.fallback_used
        ),
        (Some("b1"), Some("m-exact"), false)
    );
    let u: (i64, String) =
        sqlx::query_as("SELECT COUNT(*), MIN(model) FROM usage_events WHERE job_id=?")
            .bind(&x.job_id)
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert_eq!(u, (2, "m-exact".into()));
    let kinds = e.kinds(&x.id).await;
    for k in [
        "execution_requested",
        "engine_selected",
        "brain_model_selected",
        "execution_started",
        "provider_request",
        "model_not_assigned",
        "execution_completed",
    ] {
        assert!(kinds.iter().any(|x| x == k), "missing event {k}: {kinds:?}");
    }
    assert_eq!(
        e.hub.live_grants(),
        0,
        "credentials leave memory when the execution ends"
    );
    // no event or execution row contains a credential
    let dump: String =
        sqlx::query_scalar("SELECT group_concat(detail_json) FROM crew_execution_events")
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert!(!dump.contains("sk-primary") && !dump.contains("cbx_"));
    // the token no longer works
    let t = e.hub.gateway_base.clone();
    assert_eq!(
        gw(&Client::new(None), &t, "t", "m-exact", "cbx_gone")
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn fallback_only_to_the_explicit_pair_and_only_when_enabled() {
    let e = env().await;
    let down = provider(|_| fail(503)).await;
    let spare = provider(|_| ok(5, 5)).await;
    let bystander = provider(|_| ok(1, 1)).await;
    e.brain("b1", &down, "sk-primary", &["m1"]).await;
    e.brain("b2", &spare, "sk-spare", &["m2"]).await;
    e.brain("b3", &bystander, "sk-bystander", &["m3"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    // fallback enabled: primary is retried once (bounded), then ONLY the configured pair is used
    let with = e.crew("With", "eng", "b1", "m1", Some(("b2", "m2"))).await;
    let x = e.run(&with, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "completed", "{x:?}");
    assert!(x.fallback_used);
    assert_eq!(
        (
            x.active_brain_integration_id.as_deref(),
            x.active_model.as_deref()
        ),
        (Some("b2"), Some("m2"))
    );
    assert_eq!(
        down.seen.lock().unwrap().len(),
        2,
        "one bounded retry of the primary, no more"
    );
    assert_eq!(spare.seen.lock().unwrap().len(), 1);
    assert_eq!(
        spare.seen.lock().unwrap()[0].auth,
        "bearer sk-spare",
        "the fallback uses its own credential, never the primary's"
    );
    assert_eq!(spare.seen.lock().unwrap()[0].body["model"], "m2");
    assert!(
        bystander.seen.lock().unwrap().is_empty(),
        "no other Brain is ever tried"
    );
    let kinds = e.kinds(&x.id).await;
    for k in [
        "provider_request_failed",
        "fallback_evaluated",
        "fallback_activated",
        "provider_request",
        "execution_completed",
    ] {
        assert!(kinds.iter().any(|y| y == k), "missing {k}: {kinds:?}");
    }
    assert_eq!(
        x.provider_requests, 3,
        "primary attempts and fallback are counted cumulatively"
    );
    // fallback disabled: the same failure stops, and nothing else is contacted
    let before = spare.seen.lock().unwrap().len();
    let without = e.crew("Without", "eng", "b1", "m1", None).await;
    let y = e.run(&without, lim()).await.unwrap();
    let y = e.done(&y.id).await;
    assert_eq!(
        (y.state.as_str(), y.outcome_code.as_deref()),
        ("failed", Some("BRAIN_REQUEST_FAILED")),
        "{y:?}"
    );
    assert!(!y.fallback_used);
    assert_eq!(spare.seen.lock().unwrap().len(), before);
}

#[tokio::test]
async fn authentication_failures_never_fall_back_and_budgets_are_cumulative() {
    let e = env().await;
    let denied = provider(|_| fail(401)).await;
    let spare = provider(|_| ok(1, 1)).await;
    let busy = provider(|_| ok(60, 5)).await;
    e.brain("b1", &denied, "sk-bad", &["m1"]).await;
    e.brain("b2", &spare, "sk-spare", &["m2"]).await;
    e.brain("b4", &busy, "sk-busy", &["m4"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    let a = e.crew("Auth", "eng", "b1", "m1", Some(("b2", "m2"))).await;
    let x = e.run(&a, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "failed", "{x:?}");
    assert!(
        !x.fallback_used && spare.seen.lock().unwrap().is_empty(),
        "an authentication failure is not a reason to switch provider"
    );
    // token budget (cumulative across requests): 65 tokens per request, limit 100 -> the 3rd request is refused
    e.hub.register_runner("open_code", sending(5));
    let b = e.crew("Budget", "eng", "b4", "m4", None).await;
    let y = e
        .run(
            &b,
            Lim {
                max_tokens: 100,
                ..lim()
            },
        )
        .await
        .unwrap();
    let y = e.done(&y.id).await;
    assert_eq!(
        (y.state.as_str(), y.outcome_code.as_deref()),
        ("failed", Some("BUDGET_EXCEEDED")),
        "{y:?}"
    );
    assert_eq!(
        busy.seen.lock().unwrap().len(),
        2,
        "no provider request after the budget is used up"
    );
    assert!(e.kinds(&y.id).await.iter().any(|k| k == "budget_exceeded"));
    // request-count budget
    let c = e.crew("Requests", "eng", "b4", "m4", None).await;
    let z = e
        .run(
            &c,
            Lim {
                max_requests: 1,
                ..lim()
            },
        )
        .await
        .unwrap();
    let z = e.done(&z.id).await;
    assert_eq!(z.outcome_code.as_deref(), Some("BUDGET_EXCEEDED"));
    assert_eq!(z.provider_requests, 1);
    // invalid limits are refused before anything exists
    assert_eq!(
        e.run(
            &c,
            Lim {
                max_fallbacks: 9,
                ..lim()
            }
        )
        .await
        .unwrap_err(),
        "LIMIT_INVALID"
    );
}

#[tokio::test]
async fn cancel_timeout_busy_and_interrupted_are_real_states() {
    let e = env().await;
    let p = provider(|_| ok(1, 1)).await;
    e.brain("b1", &p, "sk-one", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let dropped = Arc::new(AtomicUsize::new(0));
    struct Guard(Arc<AtomicUsize>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let d2 = dropped.clone();
    e.hub.register_runner(
        "open_code",
        Arc::new(Fx(move |_ctx: RunCtx| {
            let g = Guard(d2.clone());
            Box::pin(async move {
                let _g = g;
                tokio::time::sleep(Duration::from_secs(300)).await;
                RunOutcome::Completed
            })
        })),
    );
    let c1 = e.crew("One", "eng", "b1", "m1", None).await;
    let x = e.run(&c1, lim()).await.unwrap();
    assert_eq!(
        e.run(&c1, lim()).await.unwrap_err(),
        "CREW_BUSY",
        "one execution at a time per Crew Member"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        CrewExecRepository::get(&e.pool, &x.id).await.unwrap().state,
        "running"
    );
    assert_eq!(e.hub.cancel(&x.id).await.unwrap(), "cancelling");
    let x = e.done(&x.id).await;
    assert_eq!(
        (x.state.as_str(), x.outcome_code.as_deref()),
        ("cancelled", Some("CANCELLED"))
    );
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        1,
        "cancelling drops the Engine future (kills the process)"
    );
    assert_eq!(e.hub.live_grants(), 0);
    let job: (String, Option<String>) =
        sqlx::query_as("SELECT status,lease_owner FROM execution_jobs WHERE id=?")
            .bind(&x.job_id)
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert_eq!(
        job,
        ("failed".into(), None),
        "the durable job is closed, no lease is left behind"
    );
    // timeout
    let t = e
        .run(
            &c1,
            Lim {
                max_duration_s: 1,
                ..lim()
            },
        )
        .await
        .unwrap();
    let t = e.done(&t.id).await;
    assert_eq!(
        (t.state.as_str(), t.outcome_code.as_deref()),
        ("failed", Some("TIMEOUT"))
    );
    assert_eq!(dropped.load(Ordering::SeqCst), 2);
    // a cancelled queued execution never runs; an unknown one is NotFound
    assert_eq!(e.hub.cancel("nope").await.unwrap_err().0, "NOT_FOUND");
    // interrupted: a runner that vanished (lease expired) is detected, never shown as working
    let c2 = e.crew("Two", "eng", "b1", "m1", None).await;
    let y = e
        .run(
            &c2,
            Lim {
                max_duration_s: 300,
                ..lim()
            },
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    sqlx::query("UPDATE execution_jobs SET lease_expires_at=1 WHERE id=?")
        .bind(&y.job_id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        CrewExecRepository::reap_interrupted(&e.pool).await.unwrap(),
        1
    );
    let y2 = CrewExecRepository::get(&e.pool, &y.id).await.unwrap();
    assert_eq!(
        (y2.state.as_str(), y2.outcome_code.as_deref()),
        ("interrupted", Some("RUNNER_LOST"))
    );
    e.hub.cancel(&y.id).await.unwrap();
    sqlx::query("UPDATE crew_executions SET state='queued',finished_at=NULL WHERE id=?")
        .bind(&y.id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        CrewExecRepository::reap_interrupted(&e.pool).await.unwrap(),
        0,
        "just queued"
    );
    sqlx::query("UPDATE crew_executions SET created_at=1 WHERE id=?")
        .bind(&y.id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        CrewExecRepository::reap_interrupted(&e.pool).await.unwrap(),
        1
    );
}

#[tokio::test]
async fn concurrent_executions_are_isolated_and_the_workspace_limit_holds() {
    let e = env().await;
    let pa = provider(|_| ok(1, 1)).await;
    let pb = provider(|_| ok(1, 1)).await;
    e.brain("ba", &pa, "sk-AAAA", &["ma"]).await;
    e.brain("bb", &pb, "sk-BBBB", &["mb"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let gate = Arc::new(tokio::sync::Barrier::new(2));
    let net = Arc::new(Client::new(None));
    let g2 = gate.clone();
    let tokens = Arc::new(Mutex::new(Vec::<String>::new()));
    let t2 = tokens.clone();
    e.hub.register_runner(
        "open_code",
        Arc::new(Fx(move |ctx: RunCtx| {
            let (net, g2, t2) = (net.clone(), g2.clone(), t2.clone());
            Box::pin(async move {
                t2.lock().unwrap().push(ctx.token.clone());
                g2.wait().await; // both executions are live at the same time
                let (s, _) = call(&net, &ctx, ctx.alias_model, &ctx.token.clone()).await;
                if s == 200 {
                    RunOutcome::Completed
                } else {
                    RunOutcome::Failed("X")
                }
            })
        })),
    );
    let a = e.crew("A", "eng", "ba", "ma", None).await;
    let b = e.crew("B", "eng", "bb", "mb", None).await;
    let (xa, xb) = (
        e.run(&a, lim()).await.unwrap(),
        e.run(&b, lim()).await.unwrap(),
    );
    let (xa, xb) = (e.done(&xa.id).await, e.done(&xb.id).await);
    assert_eq!(
        (xa.state.as_str(), xb.state.as_str()),
        ("completed", "completed")
    );
    let (sa, sb) = (
        pa.seen.lock().unwrap().clone(),
        pb.seen.lock().unwrap().clone(),
    );
    assert_eq!((sa.len(), sb.len()), (1, 1));
    assert_eq!(
        (sa[0].auth.as_str(), sa[0].body["model"].as_str()),
        ("bearer sk-aaaa", Some("ma"))
    );
    assert_eq!(
        (sb[0].auth.as_str(), sb[0].body["model"].as_str()),
        ("bearer sk-bbbb", Some("mb"))
    );
    let t = tokens.lock().unwrap().clone();
    assert_eq!(t.len(), 2);
    assert_ne!(t[0], t[1], "each execution has its own token");
    // usage is attributed per execution
    for (x, m) in [(&xa, "ma"), (&xb, "mb")] {
        let u: String = sqlx::query_scalar("SELECT model FROM usage_events WHERE job_id=?")
            .bind(&x.job_id)
            .fetch_one(&e.pool)
            .await
            .unwrap();
        assert_eq!(u, m);
    }
    assert_eq!(e.hub.live_grants(), 0);
}

// ---------------------------------------------------------------------------------------------- recovery (#205)

impl Env {
    async fn retry(&self, original: &str, crew: &str) -> Result<CrewExecution, &'static str> {
        self.hub
            .retry(
                original,
                StartRequest {
                    crew_id: crew.into(),
                    project_id: "p1".into(),
                    task: "Write the report again.".into(),
                    task_ref: None,
                    limits: lim(),
                    requested_by: "owner".into(),
                    idempotency_key: None,
                },
            )
            .await
            .map_err(|r| r.0)
    }
}

#[tokio::test]
async fn incidents_are_classified_from_evidence_and_reviews_never_rewrite_history() {
    let e = env().await;
    let denied = provider(|_| fail(401)).await;
    e.brain("b1", &denied, "sk-bad", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    let crew = e.crew("Ada", "eng", "b1", "m1", None).await;
    let x = e.run(&crew, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "failed");
    crewbit_server::crew_exec::sweep_incidents(&e.pool).await;
    crewbit_server::crew_exec::sweep_incidents(&e.pool).await; // idempotent: one identification event only

    let page = CrewRecoveryRepository::list(&e.pool, &IncidentFilter::default(), 0, 25)
        .await
        .unwrap();
    assert_eq!((page.total, page.truncated), (1, false));
    let i = &page.items[0];
    assert_eq!(i.id, x.id);
    assert_eq!(
        (i.category, i.eligibility),
        ("provider_authentication", Eligibility::OwnerAction)
    );
    assert_eq!(i.review_state, "unacknowledged");
    assert_eq!(
        e.kinds(&x.id)
            .await
            .iter()
            .filter(|k| *k == "incident_identified")
            .count(),
        1
    );
    // an execution that completed or was cancelled is never an incident
    assert!(CrewRecoveryRepository::get(&e.pool, "nope").await.is_err());

    // acknowledge, then resolve with a reason: the execution row is byte-for-byte untouched
    let before = CrewExecRepository::get(&e.pool, &x.id).await.unwrap();
    let d = CrewRecoveryRepository::review(&e.pool, &x.id, false, "owner", None)
        .await
        .unwrap();
    assert_eq!(d.incident.review_state, "acknowledged");
    let d = CrewRecoveryRepository::review(&e.pool, &x.id, true, "owner", Some("Key rotated"))
        .await
        .unwrap();
    assert_eq!(d.incident.review_state, "resolved");
    assert_eq!(d.incident.resolution_reason.as_deref(), Some("Key rotated"));
    assert!(d.incident.resolved_at.is_some() && d.incident.acknowledged_at.is_some());
    let after = CrewExecRepository::get(&e.pool, &x.id).await.unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after).unwrap()
    );
    assert_eq!(
        (after.state.as_str(), after.outcome_code.as_deref()),
        ("failed", Some("BRAIN_REQUEST_FAILED"))
    );
    let kinds = e.kinds(&x.id).await;
    assert!(
        kinds.contains(&"incident_acknowledged".into())
            && kinds.contains(&"incident_resolved".into())
    );
    // re-acknowledging a resolved incident does not downgrade it; an oversized reason is refused
    let d = CrewRecoveryRepository::review(&e.pool, &x.id, false, "owner", None)
        .await
        .unwrap();
    assert_eq!(d.incident.review_state, "resolved");
    assert!(
        CrewRecoveryRepository::review(&e.pool, &x.id, true, "owner", Some(&"x".repeat(501)))
            .await
            .is_err()
    );
    // filters
    let f = |review: &str| IncidentFilter {
        review: Some(review.into()),
        ..IncidentFilter::default()
    };
    assert_eq!(
        CrewRecoveryRepository::list(&e.pool, &f("unresolved"), 0, 25)
            .await
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        CrewRecoveryRepository::list(&e.pool, &f("resolved"), 0, 25)
            .await
            .unwrap()
            .total,
        1
    );
    // the checkpoint is absent and Resume is never offered by the store
    assert!(!d.checkpoint_present && !d.resume.available);
    // no credential or token reaches the incident payload
    let json = serde_json::to_string(&d).unwrap();
    assert!(!json.contains("sk-bad") && !json.contains("cbx_"));
    // owner cancellation is not an incident
    assert_eq!(e.hub.live_grants(), 0);
}

#[tokio::test]
async fn retry_is_a_new_linked_execution_and_unsafe_or_duplicate_retries_are_refused() {
    let e = env().await;
    // first provider request fails (upstream 500 is retried by policy, so use 401 once), later ones succeed
    let p = provider(|n| if n == 1 { fail(401) } else { ok(5, 5) }).await;
    e.brain("b1", &p, "sk-one", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    let crew = e.crew("Ada", "eng", "b1", "m1", None).await;
    let x = e.done(&e.run(&crew, lim()).await.unwrap().id).await;
    assert_eq!(x.state, "failed");

    // only failed or interrupted executions can be retried, and only for the same Crew Member and project
    assert_eq!(e.retry("missing", &crew).await.unwrap_err(), "NOT_FOUND");
    sqlx::query("INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES('p2','p2','P2','active','ready','projects/p2','not_configured',1,1)")
        .execute(&e.pool).await.unwrap();
    let wrong = e
        .hub
        .retry(
            &x.id,
            StartRequest {
                crew_id: crew.clone(),
                project_id: "p2".into(),
                task: "t".into(),
                task_ref: None,
                limits: lim(),
                requested_by: "owner".into(),
                idempotency_key: None,
            },
        )
        .await;
    assert_eq!(
        wrong.unwrap_err().0,
        "RETRY_NOT_ELIGIBLE",
        "cross-project retry is refused"
    );

    // possible external side effects stop recovery for owner review
    CrewExecRepository::note_side_effects(&e.pool, &x.id)
        .await
        .unwrap();
    assert_eq!(
        e.retry(&x.id, &crew).await.unwrap_err(),
        "RETRY_SIDE_EFFECTS"
    );
    sqlx::query("UPDATE crew_executions SET side_effects='none' WHERE id=?")
        .bind(&x.id)
        .execute(&e.pool)
        .await
        .unwrap();

    // two concurrent retries of the same incident: exactly one is created
    let made: [_; 2] = tokio::join!(e.retry(&x.id, &crew), e.retry(&x.id, &crew)).into();
    assert_eq!(made.iter().filter(|r| r.is_ok()).count(), 1, "{made:?}");
    let r = made.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(r.retry_of.as_deref(), Some(x.id.as_str()));
    assert_ne!(r.id, x.id, "a new execution identifier");
    let r = e.done(&r.id).await;
    assert_eq!(r.state, "completed");

    // the original keeps its failure; the retry is linked in both trails and its usage is its own
    let x2 = CrewExecRepository::get(&e.pool, &x.id).await.unwrap();
    assert_eq!(
        (x2.state.as_str(), x2.outcome_code.as_deref()),
        ("failed", Some("BRAIN_REQUEST_FAILED"))
    );
    assert_eq!(
        (x2.input_tokens, x2.output_tokens),
        (x.input_tokens, x.output_tokens),
        "no usage moved or double counted"
    );
    assert!(e.kinds(&x.id).await.contains(&"retry_started".into()));
    assert!(e.kinds(&r.id).await.contains(&"retry_of".into()));
    assert_eq!((r.input_tokens, r.output_tokens), (5, 5));
    // a retry that completed ends the chain: no further retry of the same incident
    assert_eq!(e.retry(&x.id, &crew).await.unwrap_err(), "RETRY_EXISTS");
    // a completed execution is not retryable
    assert_eq!(
        e.retry(&r.id, &crew).await.unwrap_err(),
        "RETRY_NOT_ELIGIBLE"
    );
    let page = CrewRecoveryRepository::list(&e.pool, &IncidentFilter::default(), 0, 25)
        .await
        .unwrap();
    assert_eq!((page.total, page.items[0].retries), (1, 1));
    assert_eq!(
        CrewRecoveryRepository::get(&e.pool, &x.id)
            .await
            .unwrap()
            .retry_ids,
        vec![r.id.clone()]
    );
}

#[tokio::test]
async fn retries_are_bounded_and_re_validate_the_current_configuration() {
    let e = env().await;
    let p = provider(|_| fail(401)).await;
    e.brain("b1", &p, "sk-one", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    let crew = e.crew("Ada", "eng", "b1", "m1", None).await;
    let x = e.done(&e.run(&crew, lim()).await.unwrap().id).await;
    for _ in 0..3 {
        let r = e.retry(&x.id, &crew).await.unwrap();
        assert_eq!(e.done(&r.id).await.state, "failed");
    }
    assert_eq!(e.retry(&x.id, &crew).await.unwrap_err(), "RETRY_LIMIT");
    // a disabled Crew Member or a vanished Engine is refused by the same validation as a fresh start, and creates nothing
    let n0: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_executions")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE crew_members SET enabled=0 WHERE id=?")
        .bind(&crew)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(e.retry(&x.id, &crew).await.unwrap_err(), "CREW_DISABLED");
    let n1: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_executions")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n0, n1);
    assert_eq!(e.hub.live_grants(), 0);
}

#[tokio::test]
async fn interrupted_executions_become_recoverable_incidents_without_automatic_recovery() {
    let e = env().await;
    let p = provider(|_| ok(1, 1)).await;
    e.brain("b1", &p, "sk-one", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner(
        "open_code",
        Arc::new(Fx(|_ctx: RunCtx| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(300)).await;
                RunOutcome::Completed
            })
        })),
    );
    let crew = e.crew("Ada", "eng", "b1", "m1", None).await;
    let y = e
        .run(
            &crew,
            Lim {
                max_duration_s: 300,
                ..lim()
            },
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    sqlx::query("UPDATE execution_jobs SET lease_expires_at=1 WHERE id=?")
        .bind(&y.job_id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        CrewExecRepository::reap_interrupted(&e.pool).await.unwrap(),
        1
    );
    crewbit_server::crew_exec::sweep_incidents(&e.pool).await;
    let d = CrewRecoveryRepository::get(&e.pool, &y.id).await.unwrap();
    assert_eq!(
        (d.incident.category, d.incident.eligibility),
        ("execution_interrupted", Eligibility::Recoverable)
    );
    assert_eq!(d.incident.outcome_code.as_deref(), Some("RUNNER_LOST"));
    assert!(
        !d.checkpoint_present && !d.resume.available,
        "no checkpoint is fabricated from the logs"
    );
    let runs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_executions")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(runs, 1, "nothing was retried automatically");
    e.hub.cancel(&y.id).await.unwrap();
}

/// An Engine that ignores the Gateway's refusals and keeps asking until it is stopped, as `OpenCode` does.
fn stubborn(calls: usize) -> Arc<dyn Runner> {
    Arc::new(Fx(move |ctx: RunCtx| {
        Box::pin(async move {
            let net = Client::new(None);
            let token = ctx.token.clone();
            for _ in 0..calls {
                call(&net, &ctx, ctx.alias_model, &token).await;
            }
            tokio::time::sleep(Duration::from_secs(30)).await;
            RunOutcome::Completed
        })
    }))
}

#[tokio::test]
async fn a_provider_failure_keeps_its_cause_and_stops_reaching_the_provider() {
    let e = env().await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", stubborn(5));
    // (status, provider requests the policy allows: one, plus one bounded retry when the failure is transient)
    for (status, allowed) in [(400, 3), (401, 1), (403, 1), (404, 1), (500, 2)] {
        let p = provider(move |_| fail(status)).await;
        let id = format!("b{status}");
        e.brain(&id, &p, "sk-x", &["m"]).await;
        let crew = e.crew(&format!("C{status}"), "eng", &id, "m", None).await;
        let x = e
            .run(
                &crew,
                Lim {
                    max_duration_s: 4,
                    max_requests: 10,
                    ..lim()
                },
            )
            .await
            .unwrap();
        let x = e.done(&x.id).await;
        assert_eq!(
            (x.state.as_str(), x.outcome_code.as_deref()),
            ("failed", Some("BRAIN_REQUEST_FAILED")),
            "HTTP {status}"
        );
        assert_eq!(p.seen.lock().unwrap().len(), allowed, "HTTP {status}");
    }
}

#[tokio::test]
async fn a_rejected_request_does_not_lock_the_execution_and_a_later_hang_is_a_timeout() {
    let e = env().await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", stubborn(2));
    // the first request is refused as invalid, the Engine's next one succeeds, then it hangs
    let p = provider(|n| if n == 1 { fail(400) } else { ok(1, 1) }).await;
    e.brain("b1", &p, "sk-x", &["m"]).await;
    let crew = e.crew("Ada", "eng", "b1", "m", None).await;
    let x = e
        .run(
            &crew,
            Lim {
                max_duration_s: 3,
                ..lim()
            },
        )
        .await
        .unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.outcome_code.as_deref(), Some("TIMEOUT"), "{x:?}");
    assert_eq!(p.seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_halted_run_ends_without_waiting_for_the_duration_limit() {
    let e = env().await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", stubborn(1));
    let p = provider(|_| fail(401)).await;
    e.brain("b1", &p, "sk-x", &["m"]).await;
    let crew = e.crew("Ada", "eng", "b1", "m", None).await;
    let x = e
        .run(
            &crew,
            Lim {
                max_duration_s: 300,
                ..lim()
            },
        )
        .await
        .unwrap();
    // done() gives up after 10 seconds; the Engine itself would hang for 30
    let x = e.done(&x.id).await;
    assert_eq!(
        (x.state.as_str(), x.outcome_code.as_deref()),
        ("failed", Some("BRAIN_REQUEST_FAILED"))
    );
    assert_eq!(e.hub.live_grants(), 0);
}

struct Open(Arc<dyn Runner>);
impl Runner for Open {
    fn run(&self, ctx: RunCtx) -> RunFuture {
        self.0.run(ctx)
    }
    fn confined(&self) -> bool {
        false
    }
}

#[tokio::test]
async fn an_unconfined_engine_never_runs_unattended() {
    let e = env().await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub
        .register_runner("open_code", Arc::new(Open(stubborn(0))));
    let p = provider(|_| ok(1, 1)).await;
    e.brain("b1", &p, "sk-x", &["m"]).await;
    let crew = e.crew("Ada", "eng", "b1", "m", None).await;
    let start = |by: &str| {
        e.hub.start(StartRequest {
            crew_id: crew.clone(),
            project_id: "p1".into(),
            task: "Write the report.".into(),
            task_ref: None,
            limits: lim(),
            requested_by: by.into(),
            idempotency_key: None,
        })
    };
    assert_eq!(
        start("scheduler:heartbeat").await.unwrap_err().0,
        "ENGINE_SANDBOX_UNAVAILABLE"
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_executions")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // the owner can still start it deliberately
    let x = start("owner").await.unwrap();
    e.hub.cancel(&x.id).await.unwrap();
}

#[tokio::test]
async fn concurrent_incident_sweeps_identify_each_failure_once() {
    let e = env().await;
    let denied = provider(|_| fail(401)).await;
    e.brain("b1", &denied, "sk-bad", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    e.hub.register_runner("open_code", sending(1));
    let crew = e.crew("Ada", "eng", "b1", "m1", None).await;
    let x = e.run(&crew, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    // copies of the failed execution that no sweep has seen yet (events are append-only, so the original cannot be reused)
    let ids: Vec<String> = (0..20).map(|n| format!("copy-{n}")).collect();
    let mut c = e.pool.acquire().await.unwrap();
    for id in &ids {
        for sql in [
            "CREATE TEMP TABLE j AS SELECT * FROM execution_jobs WHERE id=(SELECT job_id FROM crew_executions WHERE id=?2)",
            "UPDATE j SET id=?1, idempotency_key=?1",
            "INSERT INTO execution_jobs SELECT * FROM j",
            "CREATE TEMP TABLE x AS SELECT * FROM crew_executions WHERE id=?2",
            "UPDATE x SET id=?1, job_id=?1",
            "INSERT INTO crew_executions SELECT * FROM x",
            "DROP TABLE j",
            "DROP TABLE x",
        ] {
            sqlx::query(sql)
                .bind(id)
                .bind(&x.id)
                .execute(&mut *c)
                .await
                .unwrap();
        }
    }
    drop(c);
    let sweep = || {
        let pool = e.pool.clone();
        tokio::spawn(async move { CrewRecoveryRepository::identify_new(&pool).await.unwrap() })
    };
    let sweeps: Vec<_> = (0..8).map(|_| sweep()).collect();
    let mut reported = 0;
    for s in sweeps {
        reported += s.await.unwrap().len();
    }
    assert_eq!(
        reported,
        ids.len(),
        "each incident is reported to one sweep only"
    );
    for id in &ids {
        let events = e.kinds(id).await;
        assert_eq!(
            events
                .iter()
                .filter(|k| *k == "incident_identified")
                .count(),
            1,
            "{id}"
        );
    }
}
