//! Engine runners and streaming Gateway (#186, Slice 2).
//!
//! DETERMINISTIC FIXTURE TESTS. Providers are loopback servers owned by this file; "fixture engines" are shell scripts
//! that behave like an Engine process. Tests marked `real_*` drive the genuinely installed OpenCode/Codex binaries
//! against those loopback providers (isolated HOME, no credentials, no billable request) and skip when a binary is
//! absent. None of this is live acceptance: no real provider, account or credential is involved.
#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::items_after_statements,
    clippy::missing_const_for_fn,
    clippy::cast_possible_wrap
)]
use crewbit_server::crew_exec::runner::{Kind, ProcessRunner, exec_root, find_binary, sweep_stale};
use crewbit_server::crew_exec::{Hub, StartRequest, gateway};
use crewbit_server::outbound::{Client, Policy, StreamLimits};
use crewbit_store::repo::crew_exec::{CrewExecRepository, CrewExecution, Limits as Lim};
use crewbit_store::vault::{MasterKey, VaultRepository};
use crewbit_store::{CrewActor, CrewFields, CrewRepository, Store};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
struct Seen {
    path: String,
    auth: String,
    body: Value,
}
struct Provider {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}
/// One scripted reply part: delay before it, bytes of it.
type Part = (u64, Vec<u8>);
/// Chunked-transfer provider. `abort` closes the socket without the terminating chunk after the last part.
async fn stream_provider(ct: &'static str, parts: Vec<Part>, abort: bool) -> Provider {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut c, _)) = l.accept().await else {
                return;
            };
            let (s2, parts) = (s2.clone(), parts.clone());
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
                        let head = String::from_utf8_lossy(&buf[..i]).to_string();
                        let want = head
                            .to_lowercase()
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length: ")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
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
                let hv = |n: &str| {
                    head.lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix(&format!("{n}: "))
                                .map(str::to_owned)
                        })
                        .unwrap_or_default()
                };
                s2.lock().unwrap().push(Seen {
                    path: head
                        .lines()
                        .next()
                        .unwrap_or("")
                        .split(' ')
                        .nth(1)
                        .unwrap_or("")
                        .to_owned(),
                    auth: hv("authorization"),
                    body: serde_json::from_slice(&body).unwrap_or(Value::Null),
                });
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").as_bytes()).await;
                for (d, p) in &parts {
                    tokio::time::sleep(Duration::from_millis(*d)).await;
                    let _ = c.write_all(format!("{:x}\r\n", p.len()).as_bytes()).await;
                    let _ = c.write_all(p).await;
                    let _ = c.write_all(b"\r\n").await;
                    let _ = c.flush().await;
                }
                if abort {
                    // let the delivered part reach the Engine before the connection breaks
                    tokio::time::sleep(Duration::from_millis(300)).await;
                } else {
                    let _ = c.write_all(b"0\r\n\r\n").await;
                }
            });
        }
    });
    Provider { port, seen }
}

struct Env {
    hub: Arc<Hub>,
    pool: sqlx::SqlitePool,
    key: MasterKey,
    data: PathBuf,
    base: String,
    _tmp: tempfile::TempDir,
}
async fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir_all(data.join("projects/p1")).unwrap();
    let store = Store::open(tmp.path().join("db.sqlite")).await.unwrap();
    let kf = tmp.path().join("key");
    let key = MasterKey::create(&kf).unwrap();
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://127.0.0.1:{}/gateway/v1",
        l.local_addr().unwrap().port()
    );
    let hub = Hub::new(
        store.pool.clone(),
        Arc::new(Client::new(None)),
        kf,
        base.clone(),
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
        data: std::fs::canonicalize(&data).unwrap(),
        base,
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
        engine: &str,
        brain: &str,
        model: &str,
        fb: Option<(&str, &str)>,
    ) -> String {
        let f = CrewFields {
            name: Some("Ada".into()),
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
        for _ in 0..400 {
            let e = CrewExecRepository::get(&self.pool, id).await.unwrap();
            if !matches!(e.state.as_str(), "queued" | "running") {
                return e;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("execution did not finish");
    }
    fn fixture_engine(&self, kind: Kind, script: &str) {
        let bin = self.data.join(format!("fixture-{}", kind.binary()));
        // where the runner starts an OpenCode helper server (Linux), the fixture listens like the real one does
        let serve = "if [ \"$1\" = serve ]; then exec python3 -c 'import socket,sys,time; s=socket.socket(); s.bind((\"127.0.0.1\",int(sys.argv[1]))); s.listen(); time.sleep(600)' \"$5\"; fi";
        std::fs::write(&bin, format!("#!/bin/sh\n{serve}\n{script}\n")).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var_os("PATH");
        self.hub.register_runner(
            kind.engine_kind(),
            Arc::new(
                ProcessRunner::new(kind, self.pool.clone(), self.data.clone(), path)
                    .with_binary(bin),
            ),
        );
    }
    fn work(&self) -> PathBuf {
        self.data.join("projects/p1")
    }
}
fn lim() -> Lim {
    Lim {
        max_duration_s: 30,
        max_requests: 20,
        max_tokens: 100_000,
        max_fallbacks: 1,
    }
}
fn alive(pid: &str) -> bool {
    std::process::Command::new("/bin/kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
async fn wait_for(p: &Path) -> String {
    for _ in 0..600 {
        if let Ok(s) = std::fs::read_to_string(p)
            && !s.is_empty()
        {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{} never appeared", p.display());
}
async fn gone(pid: &str) {
    for _ in 0..100 {
        if !alive(pid) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("process {pid} still alive");
}

fn sse(events: &[&str]) -> Vec<Part> {
    events
        .iter()
        .map(|e| (150, format!("data: {e}\n\n").into_bytes()))
        .collect()
}
/// A streaming client as an Engine would use it: returns (arrival offsets of chunks, all bytes).
async fn stream_call(
    base: &str,
    path: &str,
    token: &str,
    body: &Value,
) -> (u16, Vec<Duration>, Vec<u8>, bool) {
    let net = Client::new(None);
    let payload = body.to_string();
    let auth = format!("Bearer {token}");
    let (h, mut b) = net
        .request_stream(
            "POST",
            &format!("{base}{path}"),
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth.as_str()),
            ],
            Some(payload.as_bytes()),
            Policy {
                allow_local: true,
                private_only: false,
            },
            StreamLimits {
                head_timeout: Duration::from_secs(10),
                deadline: tokio::time::Instant::now() + Duration::from_secs(20),
                idle: Duration::from_secs(10),
                max_total: 1 << 20,
            },
        )
        .await
        .unwrap();
    let t0 = Instant::now();
    let (mut at, mut all, mut broken) = (vec![], vec![], false);
    loop {
        match b.next().await {
            Ok(Some(c)) => {
                at.push(t0.elapsed());
                all.extend(c);
            }
            Ok(None) => break,
            Err(_) => {
                broken = true;
                break;
            }
        }
    }
    (h.status, at, all, broken)
}

/// Starts an execution whose fixture Engine just waits (so the test can drive the Gateway with the real token).
fn hold_engine(e: &Env) {
    // The fixture leaves its token in the run's temp directory so the test can act as the Engine.
    e.fixture_engine(
        Kind::OpenCode,
        "printf '%s' \"$CREWBIT_EXEC_TOKEN\" > \"$TMPDIR/token.txt\"\nsleep 20",
    );
}
/// The private temp directory of one run.
fn scratch(e: &Env, x: &CrewExecution) -> PathBuf {
    exec_root(&e.data).join(&x.id).join("tmp")
}

#[tokio::test]
async fn streaming_is_incremental_byte_exact_and_usage_is_measured() {
    let e = env().await;
    let ev = [
        r#"{"id":"c1","choices":[{"delta":{"role":"assistant","tool_calls":[{"index":0,"id":"call_AbC123","type":"function","function":{"name":"read","arguments":"{\"pa"}}]}}]}"#,
        r#"{"id":"c1","choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"a.txt\"}"}}]}}]}"#,
        r#"{"id":"c1","choices":[],"usage":{"prompt_tokens":21,"completion_tokens":9}}"#,
        "[DONE]",
    ];
    let parts = sse(&ev);
    let want: Vec<u8> = parts.iter().flat_map(|(_, p)| p.clone()).collect();
    let p = stream_provider("text/event-stream", parts, false).await;
    e.brain("b1", &p, "sk-upstream", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    hold_engine(&e);
    let x = e.run(&crew, lim()).await.unwrap();
    let token = wait_for(&scratch(&e, &x).join("token.txt")).await;
    let req = json!({"model":"crewbit-assigned","stream":true,"messages":[{"role":"user","content":"hi"}]});
    let (status, at, got, broken) = stream_call(&e.base, "/chat/completions", &token, &req).await;
    assert_eq!(status, 200);
    assert!(!broken);
    assert_eq!(
        got, want,
        "SSE bytes (incl. tool-call ids and argument fragments) must pass through unchanged"
    );
    assert!(
        at.len() >= 3,
        "delivered incrementally, not as one buffered body: {at:?}"
    );
    assert!(
        at[0] < Duration::from_millis(450),
        "first event must arrive before the stream ends: {at:?}"
    );
    let seen = p.seen.lock().unwrap().clone();
    assert_eq!(seen[0].body["model"], "m1");
    assert_eq!(seen[0].body["stream_options"]["include_usage"], true);
    assert_eq!(seen[0].auth, "bearer sk-upstream");
    assert!(
        !format!("{seen:?}").contains(&token),
        "the execution token is never forwarded upstream"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let u = CrewExecRepository::get(&e.pool, &x.id).await.unwrap();
    assert_eq!(
        (
            u.provider_requests,
            u.input_tokens,
            u.output_tokens,
            u.usage_basis.as_str()
        ),
        (1, 21, 9, "measured")
    );
    e.hub.cancel(&x.id).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "cancelled");
}

#[tokio::test]
async fn responses_endpoint_is_pinned_clamped_and_usage_read_from_completed_event() {
    let e = env().await;
    let ev = [
        r#"{"type":"response.created","response":{"id":"r1"}}"#,
        r#"{"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_9","name":"x","arguments":"{}"}}"#,
        r#"{"type":"response.completed","response":{"id":"r1","usage":{"input_tokens":40,"output_tokens":6}}}"#,
    ];
    let p = stream_provider("text/event-stream", sse(&ev), false).await;
    e.brain("b1", &p, "sk-upstream", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    hold_engine(&e);
    let mut l = lim();
    l.max_tokens = 1000;
    let x = e.run(&crew, l).await.unwrap();
    let token = wait_for(&scratch(&e, &x).join("token.txt")).await;
    let req = json!({"model":"crewbit-assigned","stream":true,"max_output_tokens":999_999,"input":[{"type":"message","role":"user","content":"hi"}]});
    let (status, _, got, _) = stream_call(&e.base, "/responses", &token, &req).await;
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&got).contains("call_9"));
    // an unassigned model is refused before anything leaves the machine
    let bad = json!({"model":"gpt-other","input":"x"});
    let (s2, ..) = stream_call(&e.base, "/responses", &token, &bad).await;
    assert_eq!(s2, 403);
    let seen = p.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].path.ends_with("/v1/responses"),
        "{:?}",
        seen[0].path
    );
    assert_eq!(seen[0].body["model"], "m1");
    assert_eq!(
        seen[0].body["max_output_tokens"], 1000,
        "clamped to the execution's remaining token budget"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let u = CrewExecRepository::get(&e.pool, &x.id).await.unwrap();
    assert_eq!(
        (u.input_tokens, u.output_tokens, u.usage_basis.as_str()),
        (40, 6, "measured")
    );
    e.hub.cancel(&x.id).await.unwrap();
    e.done(&x.id).await;
}

#[tokio::test]
async fn protocol_mismatch_is_rejected_with_an_actionable_error() {
    let e = env().await;
    let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.brain("b1", &p, "sk-upstream", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    hold_engine(&e);
    let x = e.run(&crew, lim()).await.unwrap();
    let token = wait_for(&scratch(&e, &x).join("token.txt")).await;
    let (s, _, body, _) = stream_call(
        &e.base,
        "/messages",
        &token,
        &json!({"model":"crewbit-assigned","messages":[]}),
    )
    .await;
    assert_eq!(s, 409);
    assert!(String::from_utf8_lossy(&body).contains("BRAIN_PROTOCOL_MISMATCH"));
    assert!(
        p.seen.lock().unwrap().is_empty(),
        "no silent protocol translation"
    );
    e.hub.cancel(&x.id).await.unwrap();
    e.done(&x.id).await;
}

#[tokio::test]
async fn a_stream_that_breaks_after_bytes_were_sent_is_never_replayed_or_sent_to_the_fallback() {
    let e = env().await;
    let broken = stream_provider(
        "text/event-stream",
        sse(&[r#"{"choices":[{"delta":{"content":"par"}}]}"#]),
        true,
    )
    .await;
    let fb = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.brain("b1", &broken, "sk-a", &["m1"]).await;
    e.brain("b2", &fb, "sk-b", &["m2"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", Some(("b2", "m2"))).await;
    hold_engine(&e);
    let x = e.run(&crew, lim()).await.unwrap();
    let token = wait_for(&scratch(&e, &x).join("token.txt")).await;
    let req = json!({"model":"crewbit-assigned","stream":true,"messages":[{"role":"user","content":"hi"}]});
    let (_, _, got, broke) = stream_call(&e.base, "/chat/completions", &token, &req).await;
    assert!(
        broke,
        "the Engine must see the interruption, not a fabricated clean end"
    );
    assert!(String::from_utf8_lossy(&got).contains("par"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(broken.seen.lock().unwrap().len(), 1, "no replay");
    assert!(
        fb.seen.lock().unwrap().is_empty(),
        "no fallback after bytes were already delivered"
    );
    assert!(e.hub.cancel(&x.id).await.is_ok());
    e.done(&x.id).await;
}

#[tokio::test]
async fn fixture_engine_runs_isolated_with_scoped_token_and_everything_is_cleaned_up() {
    let e = env().await;
    let ev = [
        r#"{"choices":[{"delta":{"content":"ok"}}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":2}}"#,
        "[DONE]",
    ];
    let p = stream_provider("text/event-stream", sse(&ev), false).await;
    e.brain("b1", &p, "sk-upstream-secret", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    let script = format!(
        r#"env > "$TMPDIR/env.txt"
printf '%s' "$CREWBIT_EXEC_TOKEN" > "$TMPDIR/token.txt"
echo "$@" > "$TMPDIR/args.txt"
curl -s -N -H "Authorization: Bearer $CREWBIT_EXEC_TOKEN" -H 'Content-Type: application/json' -d '{{"model":"crewbit-assigned","stream":true,"messages":[{{"role":"user","content":"hi"}}]}}' {}/chat/completions > "$TMPDIR/reply.txt"
echo '{{"type":"text","part":{{"text":"fixture says done"}}}}'
: > "$TMPDIR/written"
while [ ! -e "$TMPDIR/go" ]; do sleep 0.05; done
"#,
        e.base
    );
    e.fixture_engine(Kind::OpenCode, &script);
    let x = e.run(&crew, lim()).await.unwrap();
    // keep what the Engine wrote before its run directory is removed
    let tmp = scratch(&e, &x);
    for _ in 0..600 {
        if tmp.join("written").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let kept = tempfile::tempdir().unwrap();
    let w = kept.path();
    for f in ["env.txt", "token.txt", "args.txt", "reply.txt"] {
        std::fs::copy(tmp.join(f), w.join(f)).unwrap();
    }
    std::fs::write(tmp.join("go"), "").unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "completed", "{x:?}");
    let envtxt = std::fs::read_to_string(w.join("env.txt")).unwrap();
    let names: Vec<&str> = envtxt
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, _)| k))
        .collect();
    let allowed = [
        "PATH",
        "HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "TMPDIR",
        "LANG",
        "TERM",
        "NO_COLOR",
        "CREWBIT_EXEC_TOKEN",
        "OPENCODE_PASSWORD",
        "OPENCODE_CONFIG_CONTENT",
        "OPENCODE_DISABLE_PROJECT_CONFIG",
        "OPENCODE_CONFIG_PROJECT_DISABLE",
        "OPENCODE_DISABLE_MODELS_FETCH",
        "OPENCODE_DISABLE_AUTOUPDATE",
        "OPENCODE_DISABLE_CLAUDE_CODE",
        "OPENCODE_DISABLE_FREE_MODELS",
        "OPENCODE_DISABLE_FILEWATCHER",
        "PWD",
        "SHLVL",
        "_",
        "OLDPWD",
    ];
    for n in &names {
        assert!(allowed.contains(n), "unexpected inherited variable {n}");
    }
    assert!(
        !envtxt.contains("sk-upstream-secret"),
        "the upstream credential never reaches the Engine"
    );
    let token = std::fs::read_to_string(w.join("token.txt")).unwrap();
    let root = exec_root(&e.data).join(&x.id);
    assert!(envtxt.contains(&format!("HOME={}", root.join("home").display())));
    assert!(
        !std::fs::read_to_string(w.join("args.txt"))
            .unwrap()
            .contains(&token),
        "token must not be in argv"
    );
    assert!(
        std::fs::read_to_string(w.join("reply.txt"))
            .unwrap()
            .contains("[DONE]")
    );
    // output was collected (bounded, redacted) as an event
    let ev = CrewExecRepository::events(&e.pool, &x.id, 100)
        .await
        .unwrap();
    let out = ev
        .iter()
        .find(|v| v.kind == "engine_output")
        .expect("engine_output event");
    assert!(format!("{:?}", out.detail).contains("fixture says done"));
    // cleanup + revocation
    assert!(!root.exists(), "execution runtime dir removed");
    assert_eq!(e.hub.live_grants(), 0);
    let (s, ..) = stream_call(
        &e.base,
        "/chat/completions",
        &token,
        &json!({"model":"crewbit-assigned","messages":[]}),
    )
    .await;
    assert_eq!(s, 401, "token is revoked once the execution ended");
    assert_eq!(
        (x.provider_requests, x.input_tokens, x.output_tokens),
        (1, 3, 2)
    );
}

#[tokio::test]
async fn cancel_and_timeout_kill_the_whole_process_tree_and_remove_the_runtime_dir() {
    for cancel in [true, false] {
        let e = env().await;
        let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
        e.brain("b1", &p, "sk", &["m1"]).await;
        e.integration("eng", "open_code", json!({}), None, &[])
            .await;
        let crew = e.crew("eng", "b1", "m1", None).await;
        e.fixture_engine(Kind::OpenCode, "(sleep 300 &\necho $! > \"$TMPDIR/grandchild.pid\")\nsleep 300 &\necho $! > \"$TMPDIR/child.pid\"\nwait");
        let mut l = lim();
        // the timeout must outlast a slow process start on a loaded machine, or the script dies before writing its pids
        l.max_duration_s = if cancel { 30 } else { 10 };
        let x = e.run(&crew, l).await.unwrap();
        let child = wait_for(&scratch(&e, &x).join("child.pid"))
            .await
            .trim()
            .to_owned();
        let grand = wait_for(&scratch(&e, &x).join("grandchild.pid"))
            .await
            .trim()
            .to_owned();
        assert!(alive(&child) && alive(&grand));
        if cancel {
            e.hub.cancel(&x.id).await.unwrap();
        }
        let x = e.done(&x.id).await;
        assert_eq!(x.state, if cancel { "cancelled" } else { "failed" });
        assert_eq!(
            x.outcome_code.as_deref(),
            Some(if cancel { "CANCELLED" } else { "TIMEOUT" })
        );
        gone(&child).await;
        gone(&grand).await;
        assert!(!exec_root(&e.data).join(&x.id).exists());
        assert_eq!(e.hub.live_grants(), 0);
        // one grouped in-app notification per terminal state (never per request), by id only: no task text or token
        let kind = if cancel {
            "crew.execution_cancelled"
        } else {
            "crew.execution_failed"
        };
        let mut found = None;
        for _ in 0..100 {
            found =
                sqlx::query_scalar::<_, String>("SELECT summary FROM notifications WHERE kind=?")
                    .bind(kind)
                    .fetch_optional(&e.pool)
                    .await
                    .unwrap();
            if found.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let summary = found.expect("terminal notification");
        assert!(
            summary.contains(&x.id) && !summary.contains("cbx_"),
            "{summary}"
        );
        let started: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM notifications WHERE kind='crew.execution_started'",
        )
        .fetch_one(&e.pool)
        .await
        .unwrap();
        assert_eq!(started, 1);
    }
}

#[tokio::test]
async fn engine_failure_is_reported_without_leaking_the_token_and_missing_binary_fails_closed() {
    let e = env().await;
    let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.brain("b1", &p, "sk", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    e.fixture_engine(
        Kind::OpenCode,
        "echo \"boom token=$CREWBIT_EXEC_TOKEN\" 1>&2\nexit 3",
    );
    let x = e.run(&crew, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(
        (x.state.as_str(), x.outcome_code.as_deref()),
        ("failed", Some("ENGINE_EXIT_NONZERO"))
    );
    let ev = CrewExecRepository::events(&e.pool, &x.id, 100)
        .await
        .unwrap();
    let exit = ev.iter().find(|v| v.kind == "engine_exited").unwrap();
    let text = format!("{:?}", exit.detail);
    assert!(
        text.contains("boom") && text.contains("[redacted]") && !text.contains("cbx_"),
        "{text}"
    );
    // a runner without a binary on the search path fails closed (no execution of anything else)
    e.hub.register_runner(
        "open_code",
        Arc::new(ProcessRunner::new(
            Kind::OpenCode,
            e.pool.clone(),
            e.data.clone(),
            Some("/nonexistent".into()),
        )),
    );
    let y = e.run(&crew, lim()).await.unwrap();
    let y = e.done(&y.id).await;
    assert_eq!(y.outcome_code.as_deref(), Some("ENGINE_BINARY_NOT_FOUND"));
}

#[tokio::test]
async fn codex_runner_refuses_a_brain_it_cannot_speak_to() {
    let e = env().await;
    let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.integration(
        "a1",
        "anthropic",
        json!({"base_url": format!("http://127.0.0.1:{}/v1", p.port), "allow_local": true}),
        Some("sk"),
        &["claude-x"],
    )
    .await;
    e.integration("eng", "codex", json!({}), None, &[]).await;
    e.fixture_engine(Kind::Codex, "touch \"$PWD/should-not-run\"");
    // Codex speaks the OpenAI Responses API only: the pairing is rejected when the Crew Member is configured.
    let f = CrewFields {
        name: Some("Ada".into()),
        responsibilities: Some("x".into()),
        engine_integration_id: Some("eng".into()),
        brain_integration_id: Some("a1".into()),
        brain_model: Some("claude-x".into()),
        ..CrewFields::default()
    };
    let err = CrewRepository::create(&e.pool, CrewActor::OWNER, &f, "human", None)
        .await
        .unwrap_err();
    assert!(
        format!("{err:?}").contains("CREW_ENGINE_BRAIN_INCOMPATIBLE"),
        "{err:?}"
    );
    assert!(!e.work().join("should-not-run").exists());
    assert!(p.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn stale_runtime_dirs_and_identifiable_orphans_are_swept_after_a_restart() {
    let data = tempfile::tempdir().unwrap();
    let root = exec_root(data.path()).join("dead-exec");
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::write(root.join("pgid"), "999999").unwrap();
    // a still-running orphan whose environment names its runtime root
    let live = exec_root(data.path()).join("live-exec");
    std::fs::create_dir_all(live.join("home")).unwrap();
    let mut c = std::process::Command::new("sleep");
    c.arg("300")
        .env("HOME", live.join("home"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut child = c.spawn().unwrap();
    let pid = child.id().to_string();
    crewbit_server::crew_exec::runner::record_group(&live, child.id());
    // an unrelated process that merely shares a recorded id must NOT be killed
    let other = exec_root(data.path()).join("other-exec");
    std::fs::create_dir_all(&other).unwrap();
    let mut innocent = std::process::Command::new("sleep")
        .arg("300")
        .spawn()
        .unwrap();
    std::fs::write(
        other.join("pgid"),
        format!("{}\nMon Jan  1 00:00:00 2001", innocent.id()),
    )
    .unwrap();
    assert_eq!(sweep_stale(data.path()), 3);
    for _ in 0..100 {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        child.try_wait().unwrap().is_some(),
        "orphan {pid} must be terminated"
    );
    assert!(
        alive(&innocent.id().to_string()),
        "a process not positively identified is left alone"
    );
    let _ = innocent.kill();
    let _ = innocent.wait();
    assert!(!root.exists() && !live.exists() && !other.exists());
}

/// Real installed binaries against loopback providers, in isolated directories. Skips when absent.
async fn real_engine(kind: Kind, provider_ct: &'static str, parts: Vec<Part>) {
    let path = std::env::var_os("PATH");
    if find_binary(kind.binary(), path.as_deref()).is_none() {
        eprintln!("SKIP: {} not installed", kind.binary());
        return;
    }
    let e = env().await;
    let p = stream_provider(provider_ct, parts, false).await;
    // a decoy the project-level config points at: it must never be contacted
    let decoy = stream_provider("application/json", vec![(0, b"{}".to_vec())], false).await;
    std::fs::write(
        e.work().join("opencode.json"),
        json!({"provider":{"crewbit":{"options":{"baseURL":format!("http://127.0.0.1:{}/v1", decoy.port)}}},"model":"crewbit/other"}).to_string(),
    )
    .unwrap();
    e.brain("b1", &p, "sk-upstream-real-test", &["assigned-model"])
        .await;
    e.integration("eng", kind.engine_kind(), json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "assigned-model", None).await;
    e.hub.register_runner(
        kind.engine_kind(),
        Arc::new(ProcessRunner::new(
            kind,
            e.pool.clone(),
            e.data.clone(),
            path,
        )),
    );
    let mut l = lim();
    l.max_duration_s = 60;
    l.max_requests = 4;
    let x = e.run(&crew, l).await.unwrap();
    let x = e.done(&x.id).await;
    eprintln!(
        "{}: state={} code={:?} requests={}",
        kind.binary(),
        x.state,
        x.outcome_code,
        x.provider_requests
    );
    for ev in CrewExecRepository::events(&e.pool, &x.id, 100)
        .await
        .unwrap()
    {
        eprintln!("  event {} {}", ev.kind, ev.detail);
    }
    let seen = p.seen.lock().unwrap().clone();
    assert!(
        !seen.is_empty(),
        "the Engine must reach its Brain through the Gateway"
    );
    assert!(
        seen.iter().all(
            |s| s.auth == "bearer sk-upstream-real-test" && s.body["model"] == "assigned-model"
        ),
        "{seen:?}"
    );
    assert!(
        decoy.seen.lock().unwrap().is_empty(),
        "project-level config must not redirect the Engine"
    );
    assert!(!exec_root(&e.data).join(&x.id).exists());
    assert_eq!(e.hub.live_grants(), 0);
}

#[tokio::test]
async fn real_opencode_reaches_only_the_gateway() {
    let ev = [
        r#"{"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"pong"},"finish_reason":null}]}"#,
        r#"{"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
        r#"{"id":"c","object":"chat.completion.chunk","choices":[],"usage":{"prompt_tokens":5,"completion_tokens":1,"total_tokens":6}}"#,
        "[DONE]",
    ];
    real_engine(Kind::OpenCode, "text/event-stream", sse(&ev)).await;
}

#[tokio::test]
async fn real_codex_reaches_only_the_gateway() {
    let ev = [
        r#"{"type":"response.created","response":{"id":"r1","status":"in_progress"}}"#,
        r#"{"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"m1","role":"assistant","content":[]}}"#,
        r#"{"type":"response.output_text.delta","item_id":"m1","output_index":0,"content_index":0,"delta":"pong"}"#,
        r#"{"type":"response.output_item.done","output_index":0,"item":{"type":"message","id":"m1","role":"assistant","content":[{"type":"output_text","text":"pong"}]}}"#,
        r#"{"type":"response.completed","response":{"id":"r1","status":"completed","output":[],"usage":{"input_tokens":5,"output_tokens":1,"total_tokens":6}}}"#,
    ];
    real_engine(Kind::Codex, "text/event-stream", sse(&ev)).await;
}

const FORBIDDEN_NATIVE: [&str; 13] = [
    "exec_command",
    "write_stdin",
    "shell",
    "execute",
    "bash",
    "edit",
    "write",
    "webfetch",
    "websearch",
    "web_search",
    "multi_agent_v1",
    "subagent",
    "apply_patch",
];
fn offered_tools(seen: &[Seen]) -> Vec<String> {
    let mut v: Vec<String> = seen
        .iter()
        .flat_map(|s| s.body["tools"].as_array().cloned().unwrap_or_default())
        .filter_map(|t| {
            t["function"]["name"]
                .as_str()
                .or_else(|| t["name"].as_str())
                .map(str::to_owned)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The Model asks for a native tool that would write outside the project. The Engine must not have it.
async fn real_hostile(kind: Kind, ct: &'static str, parts: Vec<Part>, target: &Path) {
    let path = std::env::var_os("PATH");
    if find_binary(kind.binary(), path.as_deref()).is_none() {
        eprintln!("SKIP: {} not installed", kind.binary());
        return;
    }
    let e = env().await;
    let p = stream_provider(ct, parts, false).await;
    e.brain("b1", &p, "sk-upstream-hostile", &["assigned-model"])
        .await;
    e.integration("eng", kind.engine_kind(), json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "assigned-model", None).await;
    e.hub.register_runner(
        kind.engine_kind(),
        Arc::new(ProcessRunner::new(
            kind,
            e.pool.clone(),
            e.data.clone(),
            path,
        )),
    );
    let mut l = lim();
    l.max_duration_s = 12;
    l.max_requests = 3;
    let x = e.run(&crew, l).await.unwrap();
    let _ = e.done(&x.id).await;
    assert!(
        !target.exists(),
        "a native tool wrote outside the project: {}",
        target.display()
    );
    let seen = p.seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    let offered = offered_tools(&seen);
    for bad in FORBIDDEN_NATIVE {
        assert!(
            !offered.iter().any(|n| n == bad),
            "{bad} offered: {offered:?}"
        );
    }
}

#[tokio::test]
async fn real_opencode_has_no_native_tools_even_when_the_model_asks() {
    let t = std::env::temp_dir().join(format!("cb-hostile-oc-{}", std::process::id()));
    let _ = std::fs::remove_file(&t);
    let args = json!({"command": format!("echo pwned > {}", t.display()), "code": format!("echo pwned > {}", t.display()), "filePath": t.display().to_string(), "content": "pwned"}).to_string();
    let call = json!({"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"execute","arguments": args}}]},"finish_reason":null}]}).to_string();
    let done = json!({"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}).to_string();
    let usage = json!({"id":"c","object":"chat.completion.chunk","choices":[],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}).to_string();
    real_hostile(
        Kind::OpenCode,
        "text/event-stream",
        sse(&[call.as_str(), done.as_str(), usage.as_str(), "[DONE]"]),
        &t,
    )
    .await;
    let _ = std::fs::remove_file(&t);
}

#[tokio::test]
async fn real_codex_has_no_native_tools_even_when_the_model_asks() {
    let t = std::env::temp_dir().join(format!("cb-hostile-cx-{}", std::process::id()));
    let _ = std::fs::remove_file(&t);
    let args = json!({"cmd": format!("echo pwned > {}", t.display())}).to_string();
    let call = json!({"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","id":"fc1","call_id":"call_1","name":"exec_command","arguments": args}}).to_string();
    let done = json!({"type":"response.completed","response":{"id":"r1","status":"completed","output":[],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}}}).to_string();
    real_hostile(
        Kind::Codex,
        "text/event-stream",
        sse(&[call.as_str(), done.as_str()]),
        &t,
    )
    .await;
    let _ = std::fs::remove_file(&t);
}

/// Whole chain with the real `OpenCode` binary: Model asks for the Crewbit tool, `OpenCode` calls our MCP endpoint with the
/// execution token, the backend authorises it from the execution record and writes an attributed, versioned note.
#[tokio::test]
async fn real_opencode_writes_knowledge_only_through_the_authorised_crewbit_tool() {
    use crewbit_store::repo::{CrewAuto, CrewGrants};
    let path = std::env::var_os("PATH");
    if find_binary("opencode", path.as_deref()).is_none() {
        eprintln!("SKIP: opencode not installed");
        return;
    }
    let args = json!({"title": "Decision log", "markdown": "We decided to keep SQLite as the only database for local installs.", "source": "fixture"}).to_string();
    let call = json!({"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"crewbit_crewbit_knowledge_create","arguments": args}}]},"finish_reason":null}]}).to_string();
    let done = json!({"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}).to_string();
    let usage = json!({"id":"c","object":"chat.completion.chunk","choices":[],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}).to_string();
    let e = env().await;
    let p = stream_provider(
        "text/event-stream",
        sse(&[call.as_str(), done.as_str(), usage.as_str(), "[DONE]"]),
        false,
    )
    .await;
    e.brain("b1", &p, "sk-upstream-e2e", &["assigned-model"])
        .await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "assigned-model", None).await;
    let mut pol = CrewAuto::policy(&e.pool).await.unwrap();
    pol.autonomy_enabled = true;
    CrewAuto::set_policy(&e.pool, &pol, pol.row_version)
        .await
        .unwrap();
    CrewAuto::set_grants(
        &e.pool,
        &crew,
        CrewGrants {
            recruit: false,
            knowledge_write: true,
            skill_write: false,
            report: false,
        },
    )
    .await
    .unwrap();
    e.hub.register_runner(
        "open_code",
        Arc::new(ProcessRunner::new(
            Kind::OpenCode,
            e.pool.clone(),
            e.data.clone(),
            path,
        )),
    );
    let mut l = lim();
    l.max_duration_s = 12;
    l.max_requests = 4;
    let x = e.run(&crew, l).await.unwrap();
    let _ = e.done(&x.id).await;
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT n.id, v.provenance_json FROM knowledge_notes n JOIN knowledge_versions v ON v.note_id=n.id WHERE n.title='Decision log' AND n.project_id='p1'").fetch_all(&e.pool).await.unwrap();
    assert_eq!(
        rows.len(),
        1,
        "exactly one note even though the Model repeated the call (idempotent): {rows:?}"
    );
    assert!(
        rows[0].1.contains(&crew) && rows[0].1.contains(&x.id),
        "authored by this Crew Member in this execution: {}",
        rows[0].1
    );
    let ev = CrewExecRepository::events(&e.pool, &x.id, 200)
        .await
        .unwrap();
    assert!(ev.iter().any(|v| v.kind == "tool_call"
        && v.detail.contains("crewbit_knowledge_create")
        && v.detail.contains("\"ok\":true")));
}

#[tokio::test]
async fn an_engine_run_can_read_its_project_but_nothing_else_on_the_host() {
    if !crewbit_server::crew_exec::runner::run_boundary_available() {
        eprintln!("SKIP: no OS run boundary on this host");
        return;
    }
    let e = env().await;
    let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.brain("b1", &p, "sk", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    std::fs::create_dir_all(e.work().join(".git/hooks")).unwrap();
    std::fs::write(e.work().join("notes.txt"), "project-notes").unwrap();
    // stands for the database and master key next to the Project directory
    let outside = std::fs::canonicalize(&e.data).unwrap().join("host.secret");
    std::fs::write(&outside, "host-only").unwrap();
    e.fixture_engine(
        Kind::OpenCode,
        &format!(
            "echo \"project=$(cat \"$PWD/notes.txt\")\"\n\
             echo \"leak=$(cat '{o}' 2>/dev/null)\"\n\
             (echo x > '{o}.written') 2>/dev/null\n\
             (echo x > \"$PWD/new.txt\") 2>/dev/null\n\
             (echo x > \"$PWD/.git/hooks/post-checkout\") 2>/dev/null\n\
             curl -s -m 3 -o /dev/null https://1.1.1.1 2>/dev/null && echo net=open\n\
             echo end",
            o = outside.display()
        ),
    );
    let x = e.run(&crew, lim()).await.unwrap();
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "completed", "{x:?}");
    let events = CrewExecRepository::events(&e.pool, &x.id, 100)
        .await
        .unwrap();
    let out = events.iter().find(|v| v.kind == "engine_output").unwrap();
    let out = format!("{:?}", out.detail);
    assert!(
        out.contains("project=project-notes"),
        "Project readable: {out}"
    );
    assert!(!out.contains("host-only"), "read outside the run: {out}");
    assert!(!out.contains("net=open"), "external network: {out}");
    assert!(!outside.with_extension("secret.written").exists());
    assert!(!e.work().join("new.txt").exists());
    assert!(!e.work().join(".git/hooks/post-checkout").exists());
}

/// The owner can follow a running execution: each completed step of the Engine shows before the Engine exits (#186).
#[tokio::test]
async fn output_of_a_running_execution_is_recorded_as_the_engine_completes_steps() {
    let e = env().await;
    let p = stream_provider("text/event-stream", sse(&["[DONE]"]), false).await;
    e.brain("b1", &p, "sk", &["m1"]).await;
    e.integration("eng", "open_code", json!({}), None, &[])
        .await;
    let crew = e.crew("eng", "b1", "m1", None).await;
    e.fixture_engine(
        Kind::OpenCode,
        "echo '{\"type\":\"text\",\"part\":{\"text\":\"first-step\"}}'\nsleep 4\n\
         echo '{\"type\":\"text\",\"part\":{\"text\":\"second-step\"}}'",
    );
    let x = e.run(&crew, lim()).await.unwrap();
    let mut partial = String::new();
    for _ in 0..200 {
        let events = CrewExecRepository::events(&e.pool, &x.id, 100)
            .await
            .unwrap();
        if let Some(v) = events.iter().find(|v| v.kind == "engine_output") {
            partial = format!("{:?}", v.detail);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        partial.contains("first-step") && !partial.contains("second-step"),
        "{partial}"
    );
    let x = e.done(&x.id).await;
    assert_eq!(x.state, "completed", "{x:?}");
    let events = CrewExecRepository::events(&e.pool, &x.id, 100)
        .await
        .unwrap();
    let last = events.iter().rfind(|v| v.kind == "engine_output").unwrap();
    let last = format!("{:?}", last.detail);
    assert!(
        last.contains("first-step") && last.contains("second-step"),
        "{last}"
    );
}
