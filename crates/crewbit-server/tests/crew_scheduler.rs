//! Scheduler & autonomous Heartbeat (#207, Slice 2).
//!
//! DETERMINISTIC FIXTURE TESTS. Time is injected (`tick(now)`), the "Engine" is a stub runner that never contacts a
//! provider, and no real Engine, provider, credential or notification channel is involved. None of this is live
//! acceptance. The only clocked test (`the_shared_loop_...`) waits at most a few seconds on the real clock.
#![allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::items_after_statements,
    clippy::missing_const_for_fn,
    clippy::cast_possible_wrap
)]
use crewbit_server::crew_exec::{Hub, RunCtx, RunFuture, RunOutcome, Runner, StartRequest};
use crewbit_server::outbound::Client;
use crewbit_server::scheduler::{EVENT_COOLDOWN_MS, Scheduler, plan};
use crewbit_store::repo::crew_exec::{CrewExecRepository, Limits as Lim};
use crewbit_store::repo::crew_schedule::{CrewScheduleRepository, ScheduleInput};
use crewbit_store::repo::crew_scheduler::{
    Claim, ClaimRequest, CrewSchedulerRepository as Repo, Evaluation, PolicyInput,
};
use crewbit_store::vault::{MasterKey, VaultRepository};
use crewbit_store::{CrewActor, CrewFields, CrewRepository, Store};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

/// Monday 2026-12-28 05:00 UTC = 12:00 in Asia/Jakarta.
const T0: i64 = 1_798_434_000_000;
const DAY: i64 = 86_400_000;
const SECRET: &str = "sk-sched-secret-9f31";

/// What an Engine process would be: counted, never touches a provider.
struct Stub {
    runs: Arc<AtomicUsize>,
    /// Hold the run open until released or cancelled.
    hold: Arc<AtomicBool>,
    release: Arc<Notify>,
    fail: Arc<AtomicBool>,
}
impl Runner for Stub {
    fn run(&self, ctx: RunCtx) -> RunFuture {
        let (runs, hold, release, fail) = (
            self.runs.clone(),
            self.hold.clone(),
            self.release.clone(),
            self.fail.clone(),
        );
        Box::pin(async move {
            runs.fetch_add(1, Ordering::SeqCst);
            if hold.load(Ordering::SeqCst) {
                tokio::select! {
                    () = release.notified() => {},
                    // a real Engine is dropped by the supervisor when cancelled; model that by never finishing
                    () = ctx.grant.cancelled() => std::future::pending::<()>().await,
                }
            }
            if fail.load(Ordering::SeqCst) {
                RunOutcome::Failed("ENGINE_REQUEST_FAILED")
            } else {
                RunOutcome::Completed
            }
        })
    }
}

struct Env {
    hub: Arc<Hub>,
    sch: Arc<Scheduler>,
    pool: SqlitePool,
    runs: Arc<AtomicUsize>,
    hold: Arc<AtomicBool>,
    release: Arc<Notify>,
    fail: Arc<AtomicBool>,
    _tmp: tempfile::TempDir,
}

async fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path().join("db.sqlite")).await.unwrap();
    let kf = tmp.path().join("key");
    let key = MasterKey::create(&kf).unwrap();
    let hub = Hub::new(
        store.pool.clone(),
        Arc::new(Client::new(None)),
        kf,
        "http://127.0.0.1:9/gateway/v1".into(),
    );
    let (runs, hold, release, fail) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
        Arc::new(Notify::new()),
        Arc::new(AtomicBool::new(false)),
    );
    hub.register_runner(
        "open_code",
        Arc::new(Stub {
            runs: runs.clone(),
            hold: hold.clone(),
            release: release.clone(),
            fail: fail.clone(),
        }),
    );
    let pool = store.pool;
    for p in ["p1", "p2"] {
        sqlx::query("INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES(?1,?1,'P','active','ready','projects/'||?1,'not_configured',1,1)")
            .bind(p).execute(&pool).await.unwrap();
    }
    let mut c = pool.acquire().await.unwrap();
    VaultRepository
        .put(&mut c, &key, "sec-b1", "api_key", SECRET, 1)
        .await
        .unwrap();
    sqlx::query("INSERT INTO integrations(id,kind,name,config_json,secret_ref,enabled,status,created_at,updated_at) VALUES('b1','openai','b1','{\"base_url\":\"http://127.0.0.1:9/v1\",\"allow_local\":true}','sec-b1',1,'connected',1,1)")
        .execute(&mut *c).await.unwrap();
    sqlx::query(
        "INSERT INTO integration_models(integration_id,position,model_id) VALUES('b1',0,'m1')",
    )
    .execute(&mut *c)
    .await
    .unwrap();
    sqlx::query("INSERT INTO integrations(id,kind,name,config_json,enabled,status,created_at,updated_at) VALUES('eng','open_code','eng','{}',1,'connected',1,1)")
        .execute(&mut *c).await.unwrap();
    drop(c);
    let sch = Scheduler::new(hub.clone());
    Env {
        hub,
        sch,
        pool,
        runs,
        hold,
        release,
        fail,
        _tmp: tmp,
    }
}

impl Env {
    async fn crew(&self, name: &str) -> String {
        let f = CrewFields {
            name: Some(name.into()),
            responsibilities: Some("Do the work.".into()),
            engine_integration_id: Some("eng".into()),
            brain_integration_id: Some("b1".into()),
            brain_model: Some("m1".into()),
            ..CrewFields::default()
        };
        CrewRepository::create(&self.pool, CrewActor::OWNER, &f, "human", None)
            .await
            .unwrap()
            .id
    }
    /// Automatic member working Mon–Fri 09:00–17:00 Asia/Jakarta with a 30 minute Heartbeat.
    async fn schedule(&self, crew: &str, mode: &str, hb: bool) {
        self.schedule_with(crew, mode, hb, |_| {}).await;
    }
    async fn schedule_with(
        &self,
        crew: &str,
        mode: &str,
        hb: bool,
        f: impl FnOnce(&mut ScheduleInput),
    ) {
        let mut i = ScheduleInput {
            mode: mode.into(),
            enabled: true,
            time_zone: "Asia/Jakarta".into(),
            all_day: false,
            days: 31,
            start_minute: 540,
            end_minute: 1020,
            heartbeat_enabled: hb,
            heartbeat_interval_s: 1800,
        };
        f(&mut i);
        let v = CrewScheduleRepository::get(&self.pool, crew)
            .await
            .unwrap()
            .row_version;
        CrewScheduleRepository::save(&self.pool, crew, &i, v, T0 - 1)
            .await
            .unwrap();
    }
    fn policy_input() -> PolicyInput {
        PolicyInput {
            authorized: true,
            projects: vec!["p1".into()],
            priorities: vec![
                "low".into(),
                "medium".into(),
                "high".into(),
                "critical".into(),
            ],
            allow_unassigned: false,
            allow_events: true,
            max_duration_s: 30,
            max_requests: 10,
            max_tokens: 1000,
            max_fallbacks: 0,
            period_executions: 5,
            period_requests: 50,
            period_tokens: 5000,
            period_fallbacks: 0,
        }
    }
    async fn authorize(&self, crew: &str) {
        self.authorize_with(crew, |_| {}).await;
    }
    async fn authorize_with(&self, crew: &str, f: impl FnOnce(&mut PolicyInput)) {
        let mut i = Self::policy_input();
        f(&mut i);
        let v = Repo::policy(&self.pool, crew)
            .await
            .unwrap()
            .map_or(0, |p| p.row_version);
        Repo::save_policy(&self.pool, crew, &i, v, T0 - 1)
            .await
            .unwrap();
    }
    async fn task(&self, id: &str, project: &str, assignee: Option<&str>, priority: &str) {
        sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,description,lane,priority,status,assignee_crew_id,created_at,updated_at) VALUES(?,?,?,?,'planned',?,'ready',?,?,?)")
            .bind(id).bind(project).bind(format!("Task {id}")).bind("Do it.").bind(priority).bind(assignee)
            .bind(T0 - 1000).bind(T0 - 1000).execute(&self.pool).await.unwrap();
    }
    async fn n(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(&self.pool).await.unwrap()
    }
    async fn executions(&self) -> i64 {
        self.n("SELECT COUNT(*) FROM crew_executions").await
    }
    async fn task_state(&self, id: &str) -> (String, String, Option<String>) {
        sqlx::query_as("SELECT status,lane,claim_intent_id FROM roadmap_tasks WHERE id=?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
    /// Wait (bounded, no fixed sleep) until the execution reached a terminal state.
    async fn finish(&self, id: &str) {
        for _ in 0..400 {
            let e = CrewExecRepository::get(&self.pool, id).await.unwrap();
            if !matches!(e.state.as_str(), "queued" | "running") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("execution did not finish");
    }
    async fn outcome(&self, crew: &str, now: i64) -> String {
        self.sch
            .evaluate(crew, "heartbeat", None, now)
            .await
            .map_or_else(|| "none".to_owned(), |o| o.outcome.to_owned())
    }
}

fn sch_on(e: &Env) -> Arc<Scheduler> {
    e.sch.clone()
}

#[tokio::test]
async fn manual_never_dispatches_and_new_crew_stay_manual() {
    let e = env().await;
    let c = e.crew("Ada").await;
    assert_eq!(
        CrewScheduleRepository::get(&e.pool, &c).await.unwrap().mode,
        "manual"
    );
    assert!(
        Repo::policy(&e.pool, &c).await.unwrap().is_none(),
        "a new member has no authority"
    );
    // even with a policy and assigned ready work, Manual never dispatches
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    let r = sch_on(&e).tick(T0).await;
    assert!(r.evaluated.is_empty());
    assert_eq!(e.outcome(&c, T0).await, "none");
    assert_eq!(e.executions().await, 0);
    assert_eq!(e.runs.load(Ordering::SeqCst), 0);
    // manual execution stays available regardless of any schedule state
    Repo::set_global_paused(&e.pool, true, T0).await.unwrap();
    let x = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "Manual work".into(),
            task_ref: None,
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "owner".into(),
            idempotency_key: None,
        })
        .await
        .unwrap();
    e.finish(&x.id).await;
    assert!(
        Repo::origin(&e.pool, &x.id).await.unwrap().is_none(),
        "manual executions carry no automatic origin"
    );
}

#[tokio::test]
async fn scheduled_dispatches_only_assigned_eligible_work_and_records_origin() {
    let e = env().await;
    let c = e.crew("Ada").await;
    let other = e.crew("Bob").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("unassigned", "p1", None, "critical").await;
    e.task("others", "p1", Some(&other), "critical").await;
    e.task("wrong-project", "p2", Some(&c), "critical").await;
    e.task("blocked", "p1", Some(&c), "critical").await;
    e.task("dep", "p1", Some(&other), "low").await;
    sqlx::query("INSERT INTO task_dependencies(task_id,depends_on_id) VALUES('blocked','dep')")
        .execute(&e.pool)
        .await
        .unwrap();
    e.task("mine", "p1", Some(&c), "low").await;
    let r = e.sch.tick(T0).await;
    assert_eq!(r.evaluated.len(), 1, "{:?}", r.evaluated);
    let o = &r.evaluated[0];
    assert_eq!(o.outcome, "dispatched");
    assert_eq!(
        o.task_id.as_deref(),
        Some("mine"),
        "only the assigned, unblocked, allowed task is eligible"
    );
    let exec = o.execution_id.clone().unwrap();
    e.finish(&exec).await;
    for t in ["unassigned", "others", "wrong-project", "blocked", "dep"] {
        assert_eq!(e.task_state(t).await.0, "ready", "{t} must be untouched");
    }
    let origin = Repo::origin(&e.pool, &exec).await.unwrap().unwrap();
    assert_eq!(
        (origin.origin.as_str(), origin.task_id.as_str()),
        ("heartbeat", "mine")
    );
    assert_eq!(origin.crew_id, c);
    assert_eq!(origin.policy_revision, 1);
    let ex = CrewExecRepository::get(&e.pool, &exec).await.unwrap();
    assert_eq!(
        (ex.brain_integration_id.as_str(), ex.model.as_str()),
        ("b1", "m1"),
        "exact configured Brain/Model"
    );
    assert_eq!(ex.task_ref.as_deref(), Some("mine"));
    assert_eq!(ex.requested_by, "scheduler:heartbeat");
    // immutable attribution
    assert!(
        sqlx::query("UPDATE crew_execution_origins SET origin='event'")
            .execute(&e.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM crew_execution_origins")
            .execute(&e.pool)
            .await
            .is_err()
    );
    // settle: a successful Engine exit does not complete a Task that defines no verified steps (#207 Slice 3b): it waits for
    // the owner in review, and the claim is cleared
    let later = T0 + 60_000;
    e.sch.tick(later).await;
    assert_eq!(
        e.task_state("mine").await,
        ("paused".into(), "review".into(), None)
    );
    assert_eq!(
        e.n("SELECT COUNT(*) FROM crew_dispatch_intents WHERE settled_at IS NULL")
            .await,
        0
    );
}

#[tokio::test]
async fn autonomous_takes_unassigned_work_only_with_policy_permission() {
    let e = env().await;
    let a = e.crew("Auto").await;
    let s = e.crew("Sched").await;
    e.schedule(&a, "autonomous", true).await;
    e.schedule(&s, "scheduled", true).await;
    e.task("free", "p1", None, "high").await;
    e.authorize(&a).await;
    e.authorize_with(&s, |p| p.allow_unassigned = true).await;
    assert_eq!(
        e.outcome(&a, T0).await,
        "no_work",
        "autonomous without allow_unassigned stays inside assigned work"
    );
    assert_eq!(
        e.outcome(&s, T0).await,
        "no_work",
        "Scheduled mode can never take unassigned work, whatever the policy says"
    );
    e.authorize_with(&a, |p| p.allow_unassigned = true).await;
    assert_eq!(e.outcome(&a, T0 + 1000).await, "dispatched");
    assert_eq!(
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT assignee_crew_id FROM roadmap_tasks WHERE id='free'"
        )
        .fetch_one(&e.pool)
        .await
        .unwrap()
        .as_deref(),
        Some(a.as_str())
    );
}

#[tokio::test]
async fn authorization_is_required_notified_once_and_revocation_cancels_automatic_runs() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "autonomous", true).await;
    e.task("t1", "p1", Some(&c), "high").await;
    for i in 0..3 {
        assert_eq!(
            e.outcome(&c, T0 + i * 1_800_000).await,
            "authorization_required"
        );
    }
    assert_eq!(e.executions().await, 0);
    assert_eq!(e.runs.load(Ordering::SeqCst), 0);
    assert_eq!(
        e.n("SELECT COUNT(*) FROM notifications WHERE kind='crew.schedule_authorization'")
            .await,
        1,
        "one notification, not one per Heartbeat"
    );
    // authorize -> dispatch; a held run lets us see revocation cancel it
    e.hold.store(true, Ordering::SeqCst);
    e.authorize(&c).await;
    let o = e
        .sch
        .evaluate(&c, "heartbeat", None, T0 + 10_000_000)
        .await
        .unwrap();
    assert_eq!(o.outcome, "dispatched");
    let exec = o.execution_id.unwrap();
    assert!(
        Repo::revoke_policy(&e.pool, &c, T0 + 10_000_001)
            .await
            .unwrap()
    );
    e.sch.revoke_effects(&c).await;
    e.finish(&exec).await;
    assert_eq!(
        CrewExecRepository::get(&e.pool, &exec).await.unwrap().state,
        "cancelled"
    );
    e.sch.tick(T0 + 10_100_000).await;
    assert_eq!(
        e.task_state("t1").await.0,
        "paused",
        "a cancelled task waits for the owner"
    );
    // a revoked policy never dispatches again
    e.task("t2", "p1", Some(&c), "high").await;
    assert_eq!(
        e.outcome(&c, T0 + 12_000_000).await,
        "authorization_required"
    );
    // an owner-started execution is never touched by revocation
    e.hold.store(true, Ordering::SeqCst);
    let m = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "Manual".into(),
            task_ref: None,
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "owner".into(),
            idempotency_key: None,
        })
        .await
        .unwrap();
    e.sch.revoke_effects(&c).await;
    assert!(!e.hub.is_cancelling(&m.id));
    e.release.notify_one();
    e.finish(&m.id).await;
}

#[tokio::test]
async fn policy_validation_and_optimistic_concurrency() {
    let e = env().await;
    let c = e.crew("Ada").await;
    let mut bad = Env::policy_input();
    bad.period_requests = 5; // smaller than one execution
    assert!(Repo::save_policy(&e.pool, &c, &bad, 0, T0).await.is_err());
    let mut bad = Env::policy_input();
    bad.projects = vec!["nope".into()];
    assert!(Repo::save_policy(&e.pool, &c, &bad, 0, T0).await.is_err());
    let mut bad = Env::policy_input();
    bad.priorities = vec!["urgent".into()];
    assert!(Repo::save_policy(&e.pool, &c, &bad, 0, T0).await.is_err());
    let p = Repo::save_policy(&e.pool, &c, &Env::policy_input(), 0, T0)
        .await
        .unwrap();
    assert_eq!((p.revision, p.row_version), (1, 1));
    assert!(
        Repo::save_policy(&e.pool, &c, &Env::policy_input(), 0, T0)
            .await
            .is_err(),
        "create twice"
    );
    assert!(
        Repo::save_policy(&e.pool, &c, &Env::policy_input(), 7, T0)
            .await
            .is_err(),
        "stale version"
    );
    let p = Repo::save_policy(&e.pool, &c, &Env::policy_input(), 1, T0)
        .await
        .unwrap();
    assert_eq!(p.revision, 2);
    assert!(Repo::revoke_policy(&e.pool, &c, T0).await.unwrap());
    assert!(
        !Repo::revoke_policy(&e.pool, &c, T0).await.unwrap(),
        "idempotent"
    );
    let p = Repo::policy(&e.pool, &c).await.unwrap().unwrap();
    assert!(!p.authorized && p.revoked_at.is_some());
}

#[tokio::test]
async fn no_work_heartbeat_starts_no_engine_and_no_provider_request_and_history_is_bounded() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    for i in 0..5 {
        assert_eq!(e.outcome(&c, T0 + i * 1_800_000).await, "no_work");
    }
    assert_eq!(e.runs.load(Ordering::SeqCst), 0, "zero Engine processes");
    assert_eq!(e.executions().await, 0);
    assert_eq!(e.hub.live_grants(), 0, "no credential was loaded");
    assert_eq!(
        e.n("SELECT COUNT(*) FROM usage_events").await,
        0,
        "zero provider requests, zero tokens"
    );
    let h = Repo::heartbeat(&e.pool, &c).await.unwrap().unwrap();
    assert_eq!(
        (h.evaluations, h.last_outcome.as_deref()),
        (5, Some("no_work"))
    );
    assert_eq!(
        Repo::history(&e.pool, &c, None, 100).await.unwrap().len(),
        1,
        "identical outcomes are counted, not repeated"
    );
    assert_eq!(
        h.next_due_at,
        Some(T0 + 4 * 1_800_000 + 1_800_000),
        "next Heartbeat is one interval after the last"
    );
    // retention: the history is bounded per member
    for i in 0..250_i64 {
        Repo::record(
            &e.pool,
            &Evaluation {
                crew_id: &c,
                eval_id: &format!("e{i}"),
                trigger: "heartbeat",
                outcome: "dispatched",
                signal: None,
                task_id: None,
                execution_id: None,
                detail: json!({}),
                now: T0 + i,
                next_due_at: None,
                backoff_until: None,
                blocked_code: None,
                notified: None,
                append: true,
            },
        )
        .await
        .unwrap();
    }
    assert_eq!(
        Repo::history(&e.pool, &c, None, 100).await.unwrap().len(),
        100,
        "pages are capped"
    );
    assert_eq!(e.n("SELECT COUNT(*) FROM crew_heartbeat_events").await, 200);
    assert_eq!(
        e.n("SELECT COUNT(*) FROM notifications WHERE kind LIKE 'crew.schedule%'")
            .await,
        0,
        "no notification for 'no work'"
    );
}

#[tokio::test]
async fn working_windows_overnight_dst_and_24_7() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    // Jakarta 09:00-17:00: Monday 19:00 local is outside
    e.schedule(&c, "scheduled", true).await;
    assert_eq!(e.outcome(&c, 1_798_459_200_000).await, "outside_hours");
    assert_eq!(e.executions().await, 0);
    // Saturday is outside Mon-Fri
    assert_eq!(e.outcome(&c, 1_798_261_200_000).await, "outside_hours");
    // New York 09:00-17:00 follows DST: 13:00Z is 09:00 EDT on 2026-03-09 (on duty) but 08:00 EST on 2026-03-06 (off)
    e.schedule_with(&c, "scheduled", true, |i| {
        i.time_zone = "America/New_York".into();
    })
    .await;
    assert_eq!(e.outcome(&c, 1_772_802_000_000).await, "outside_hours");
    // overnight 22:00-06:00 in Singapore: Tuesday 00:00 local is on duty, 10:00 local is not
    e.schedule_with(&c, "scheduled", true, |i| {
        i.time_zone = "Asia/Singapore".into();
        i.days = 127;
        i.start_minute = 1320;
        i.end_minute = 360;
    })
    .await;
    assert_eq!(e.outcome(&c, 1_798_423_200_000).await, "outside_hours");
    assert_eq!(
        e.outcome(&c, 1_798_473_600_000).await,
        "dispatched",
        "00:00 local belongs to the window that started the evening before"
    );
    let x = Repo::heartbeat(&e.pool, &c)
        .await
        .unwrap()
        .unwrap()
        .last_execution_id
        .unwrap();
    e.finish(&x).await;
    // the DST on-duty side of the pair (separate member, 24/7 crosses midnight local without a gap)
    let d = e.crew("Dee").await;
    e.authorize(&d).await;
    e.task("t2", "p1", Some(&d), "high").await;
    e.schedule_with(&d, "scheduled", false, |i| {
        i.time_zone = "America/New_York".into();
        i.all_day = true;
        i.days = 127;
    })
    .await;
    assert_eq!(
        e.outcome(&d, 1_773_064_800_000 - 14 * 3_600_000).await,
        "dispatched",
        "24/7 is always on duty"
    );
}

#[tokio::test]
async fn events_are_coalesced_cooldown_limited_and_bounded_and_idle_has_no_deadline() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", false).await; // no Heartbeat: event driven only
    e.authorize(&c).await;
    let scheds = CrewScheduleRepository::all(&e.pool).await.unwrap();
    let states = HashMap::new();
    // idle: on duty, evaluated this window already -> nothing due and nothing to wait for
    let mut pend: HashMap<String, (i64, &'static str)> = HashMap::new();
    let (due, next) = plan(T0, &scheds, &states, &pend, false);
    assert_eq!(due.len(), 1, "first look at the window");
    assert_eq!(due[0].trigger, "schedule");
    // ten events for one member are one pending entry -> one evaluation
    for _ in 0..10 {
        e.sch.request(Some(&c), "task_assigned");
    }
    e.task("t1", "p1", Some(&c), "high").await;
    let r = e.sch.tick(T0).await;
    assert_eq!(r.evaluated.len(), 1, "coalesced");
    let exec = r.evaluated[0].execution_id.clone().unwrap();
    e.finish(&exec).await;
    // another event right away is held back by the cooldown
    e.task("t2", "p1", Some(&c), "high").await;
    e.sch.request(Some(&c), "task_assigned");
    let early = e.sch.tick(T0 + 1000).await;
    assert!(early.evaluated.is_empty(), "inside the cooldown");
    assert!(
        early
            .next_deadline
            .is_some_and(|d| d <= T0 + EVENT_COOLDOWN_MS + 1000),
        "re-planned at the cooldown end: {:?}",
        early.next_deadline
    );
    let late = e.sch.tick(T0 + EVENT_COOLDOWN_MS + 5000).await;
    assert_eq!(late.evaluated.len(), 1);
    // idle again: nothing pending, nothing due, no deadline inside the window
    e.finish(late.evaluated[0].execution_id.as_ref().unwrap())
        .await;
    e.sch.tick(T0 + 30_000).await;
    pend.clear();
    let scheds = CrewScheduleRepository::all(&e.pool).await.unwrap();
    let states: HashMap<_, _> = Repo::heartbeats(&e.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|h| (h.crew_id.clone(), h))
        .collect();
    let (due, next2) = plan(T0 + 60_000, &scheds, &states, &pend, false);
    assert!(due.is_empty());
    assert!(
        next2.is_none(),
        "an idle workspace has no deadline (no wakeups)"
    );
    let _ = next;
    // global pause: nothing is planned at all
    let (due, next3) = plan(T0, &scheds, &HashMap::new(), &pend, true);
    assert!(due.is_empty() && next3.is_none());
}

#[tokio::test]
async fn atomic_claim_has_exactly_one_winner_under_concurrency() {
    let e = env().await;
    let crews: Vec<String> = {
        let mut v = Vec::new();
        for i in 0..6 {
            let c = e.crew(&format!("C{i}")).await;
            e.schedule(&c, "scheduled", true).await;
            e.authorize_with(&c, |p| p.allow_unassigned = true).await;
            v.push(c);
        }
        v
    };
    sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,lane,priority,status,created_at,updated_at) VALUES('hot','p1','Hot','planned','high','ready',1,1)")
        .execute(&e.pool).await.unwrap();
    let mut handles = Vec::new();
    for c in crews {
        let pool = e.pool.clone();
        handles.push(tokio::spawn(async move {
            let p = Repo::policy(&pool, &c).await.unwrap().unwrap();
            let r = Repo::claim(
                &pool,
                &ClaimRequest {
                    crew_id: &c,
                    task_id: "hot",
                    project_id: "p1",
                    trigger: "event",
                    trigger_event: None,
                    eval_id: "x",
                    policy: &p,
                    schedule_row_version: 1,
                    period_start: T0 - 1000,
                    period_end: T0 + DAY,
                    unassigned_ok: true,
                    now: T0,
                },
            )
            .await
            .unwrap();
            matches!(r, Claim::Granted(_))
        }));
    }
    let mut won = 0;
    for h in handles {
        won += i32::from(h.await.unwrap());
    }
    assert_eq!(won, 1, "two members can never own one task");
    assert_eq!(
        e.n("SELECT COUNT(*) FROM crew_dispatch_intents WHERE task_id='hot'")
            .await,
        1
    );
    assert_eq!(e.n("SELECT COUNT(*) FROM crew_budget_ledger").await, 1);
}

#[tokio::test]
async fn manual_and_automatic_runs_of_one_member_never_overlap() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    // an owner run is in progress: the Heartbeat sees a busy member and claims nothing
    e.hold.store(true, Ordering::SeqCst);
    let m = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "Manual".into(),
            task_ref: None,
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "owner".into(),
            idempotency_key: None,
        })
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0).await, "concurrency_limit");
    assert_eq!(
        e.task_state("t1").await,
        ("ready".into(), "planned".into(), None),
        "nothing was claimed"
    );
    assert_eq!(e.n("SELECT COUNT(*) FROM crew_dispatch_intents").await, 0);
    e.release.notify_one();
    e.finish(&m.id).await;
    // an automatic run is in progress: a manual start is refused as busy
    let o = e
        .sch
        .evaluate(&c, "heartbeat", None, T0 + 1_800_000)
        .await
        .unwrap();
    assert_eq!(o.outcome, "dispatched");
    let refused = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "Manual".into(),
            task_ref: None,
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "owner".into(),
            idempotency_key: None,
        })
        .await;
    assert_eq!(refused.unwrap_err().0, "CREW_BUSY");
    e.release.notify_one();
    e.finish(o.execution_id.as_ref().unwrap()).await;
}

#[tokio::test]
async fn automatic_concurrency_is_bounded_workspace_wide() {
    let e = env().await;
    e.hold.store(true, Ordering::SeqCst);
    let mut outs = Vec::new();
    for i in 0..3 {
        let c = e.crew(&format!("C{i}")).await;
        e.schedule(&c, "scheduled", true).await;
        e.authorize(&c).await;
        e.task(&format!("t{i}"), "p1", Some(&c), "high").await;
        outs.push(e.outcome(&c, T0 + i).await);
    }
    assert_eq!(outs, ["dispatched", "dispatched", "concurrency_limit"]);
    e.release.notify_waiters();
}

#[tokio::test]
async fn budget_reservation_period_boundary_and_unmeasured_usage_is_not_zero() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize_with(&c, |p| p.period_executions = 1).await;
    e.task("t1", "p1", Some(&c), "high").await;
    e.task("t2", "p1", Some(&c), "high").await;
    let o = e.sch.evaluate(&c, "heartbeat", None, T0).await.unwrap();
    assert_eq!(o.outcome, "dispatched");
    e.finish(o.execution_id.as_ref().unwrap()).await;
    e.sch.tick(T0 + 1000).await; // settle
    let period = {
        let s = CrewScheduleRepository::get(&e.pool, &c)
            .await
            .unwrap()
            .schedule();
        s.period_at(T0).unwrap().unwrap()
    };
    let u = Repo::period_usage(&e.pool, &c, period.start).await.unwrap();
    assert_eq!(
        (u.executions, u.requests, u.tokens),
        (1, 10, 1000),
        "no measurement -> the reservation stays (unknown is not zero)"
    );
    // same period: exhausted, nothing claimed, no execution created
    assert_eq!(e.outcome(&c, T0 + 3_600_000).await, "budget_exhausted");
    assert_eq!(e.n("SELECT COUNT(*) FROM crew_executions").await, 1);
    assert_eq!(e.task_state("t2").await.0, "ready");
    assert_eq!(
        e.n("SELECT COUNT(*) FROM notifications WHERE kind='crew.schedule_budget'")
            .await,
        1
    );
    // the next working period starts fresh; editing the schedule or retrying never resets a period
    assert_eq!(e.outcome(&c, T0 + DAY).await, "dispatched");
    // a refused dispatch releases its reservation
    let d = e.crew("Dee").await;
    e.schedule(&d, "scheduled", true).await;
    e.authorize(&d).await;
    sqlx::query("UPDATE integrations SET enabled=0,status='disabled' WHERE id='eng'")
        .execute(&e.pool)
        .await
        .unwrap();
    e.task("t3", "p1", Some(&d), "high").await;
    assert_eq!(e.outcome(&d, T0 + 10).await, "dispatch_failed");
    assert_eq!(
        e.task_state("t3").await,
        ("ready".into(), "planned".into(), None),
        "claim released"
    );
    let pd = CrewScheduleRepository::get(&e.pool, &d)
        .await
        .unwrap()
        .schedule()
        .period_at(T0 + 10)
        .unwrap()
        .unwrap();
    assert_eq!(
        Repo::period_usage(&e.pool, &d, pd.start)
            .await
            .unwrap()
            .executions,
        0,
        "reservation released"
    );
}

#[tokio::test]
async fn a_crash_between_claim_and_dispatch_is_reconciled_without_double_dispatch() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    e.task("t2", "p1", Some(&c), "low").await;
    let p = Repo::policy(&e.pool, &c).await.unwrap().unwrap();
    let req = |task: &'static str| ClaimRequest {
        crew_id: &c,
        task_id: task,
        project_id: "p1",
        trigger: "heartbeat",
        trigger_event: None,
        eval_id: "e",
        policy: &p,
        schedule_row_version: 1,
        period_start: T0 - 1000,
        period_end: T0 + DAY,
        unassigned_ok: false,
        now: T0,
    };
    // crash A: claimed, the Execution Manager was never called
    let Claim::Granted(a) = Repo::claim(&e.pool, &req("t1")).await.unwrap() else {
        panic!("claim")
    };
    assert_eq!(e.task_state("t1").await.0, "running");
    // the restarted scheduler releases it: no execution, task back in the queue, reservation released
    e.sch.startup(T0 + 1000).await;
    assert_eq!(e.executions().await, 0, "reconciliation never dispatches");
    assert_eq!(
        e.task_state("t1").await,
        ("ready".into(), "planned".into(), None)
    );
    assert_eq!(
        e.n("SELECT COUNT(*) FROM crew_dispatch_intents WHERE state='abandoned'")
            .await,
        1
    );
    assert_eq!(
        e.n("SELECT COUNT(*) FROM crew_budget_ledger WHERE state='released'")
            .await,
        1
    );
    let _ = a;
    // crash B: the Execution Manager created the execution, the scheduler died before recording it
    let Claim::Granted(b) = Repo::claim(&e.pool, &req("t2")).await.unwrap() else {
        panic!("claim")
    };
    let exec = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "Task t2".into(),
            task_ref: Some("t2".into()),
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "scheduler:heartbeat".into(),
            idempotency_key: Some(b.idempotency_key.clone()),
        })
        .await
        .unwrap();
    e.finish(&exec.id).await;
    e.sch.startup(T0 + 2000).await;
    assert_eq!(e.executions().await, 1, "no second execution");
    let o = Repo::origin(&e.pool, &exec.id)
        .await
        .unwrap()
        .expect("origin recovered");
    assert_eq!(o.intent_id, b.id);
    assert_eq!(
        e.task_state("t2").await,
        ("paused".into(), "review".into(), None),
        "a successful exit without verified steps never completes the Task"
    );
    // the same key can never create a second execution
    let dup = e
        .hub
        .start(StartRequest {
            crew_id: c.clone(),
            project_id: "p1".into(),
            task: "again".into(),
            task_ref: None,
            limits: Lim {
                max_duration_s: 20,
                max_requests: 5,
                max_tokens: 100,
                max_fallbacks: 0,
            },
            requested_by: "scheduler:heartbeat".into(),
            idempotency_key: Some(b.idempotency_key),
        })
        .await;
    assert!(dup.is_err());
    assert_eq!(e.executions().await, 1);
}

#[tokio::test]
async fn pause_resume_global_and_individual_without_silent_changes() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    Repo::set_global_paused(&e.pool, true, T0).await.unwrap();
    assert_eq!(e.outcome(&c, T0).await, "global_paused");
    let tick = e.sch.tick(T0 + 60_000).await;
    assert!(
        tick.evaluated.is_empty() && tick.next_deadline.is_none(),
        "global pause schedules nothing"
    );
    assert_eq!(e.executions().await, 0);
    let st = e.sch.dispatch_state().await;
    assert_eq!(
        (st["active"].as_bool(), st["reason"].as_str()),
        (Some(false), Some("SCHEDULER_NOT_RUNNING"))
    );
    assert!(
        Repo::set_global_paused(&e.pool, false, T0 + 1)
            .await
            .unwrap()
    );
    assert!(
        !Repo::set_global_paused(&e.pool, false, T0 + 2)
            .await
            .unwrap(),
        "idempotent"
    );
    // the schedule itself was never altered by the global switch
    let s = CrewScheduleRepository::get(&e.pool, &c).await.unwrap();
    assert!(s.enabled && !s.paused && s.mode == "scheduled");
    // individual pause
    let v = s.row_version;
    CrewScheduleRepository::set_paused(&e.pool, &c, true, v, T0 + 3)
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0 + 10).await, "schedule_paused");
    let v = CrewScheduleRepository::get(&e.pool, &c)
        .await
        .unwrap()
        .row_version;
    CrewScheduleRepository::set_paused(&e.pool, &c, false, v, T0 + 4)
        .await
        .unwrap();
    // resume revalidates: everything is checked again, and then it dispatches
    assert_eq!(e.outcome(&c, T0 + 20).await, "dispatched");
}

#[tokio::test]
async fn failures_back_off_blocked_codes_wait_for_the_owner_and_nothing_retries_automatically() {
    let e = env().await;
    // blocked: the Engine integration is disabled -> a permanent configuration problem
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    sqlx::query("UPDATE integrations SET enabled=0,status='disabled' WHERE id='eng'")
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0).await, "dispatch_failed");
    let h = Repo::heartbeat(&e.pool, &c).await.unwrap().unwrap();
    assert_eq!(h.blocked_code.as_deref(), Some("CREW_ENGINE_UNAVAILABLE"));
    assert_eq!(h.consecutive_failures, 1);
    for i in 1..4 {
        assert_eq!(
            e.outcome(&c, T0 + i * 1_800_000).await,
            "backoff_active",
            "no retry while blocked"
        );
    }
    assert_eq!(
        e.n("SELECT COUNT(*) FROM notifications WHERE kind='crew.schedule_failing'")
            .await,
        1,
        "no repeated identical notification"
    );
    assert_eq!(e.executions().await, 0);
    // fixing the cause and an owner configuration change lifts the block
    sqlx::query("UPDATE integrations SET enabled=1,status='connected' WHERE id='eng'")
        .execute(&e.pool)
        .await
        .unwrap();
    Repo::clear_block(&e.pool, &c, T0 + 9_000_000)
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0 + 9_000_001).await, "dispatched");
    let x = Repo::heartbeat(&e.pool, &c)
        .await
        .unwrap()
        .unwrap()
        .last_execution_id
        .unwrap();
    e.finish(&x).await;
    // temporary: the Brain is unavailable -> exponential backoff that expires by itself
    let d = e.crew("Dee").await;
    e.schedule(&d, "scheduled", true).await;
    e.authorize(&d).await;
    e.task("t2", "p1", Some(&d), "high").await;
    sqlx::query("UPDATE integrations SET status='unavailable' WHERE id='b1'")
        .execute(&e.pool)
        .await
        .unwrap();
    let n0 = T0 + 10_000_000;
    assert_eq!(e.outcome(&d, n0).await, "dispatch_failed");
    let h = Repo::heartbeat(&e.pool, &d).await.unwrap().unwrap();
    assert_eq!((h.backoff_until, h.blocked_code), (Some(n0 + 60_000), None));
    assert_eq!(e.outcome(&d, n0 + 30_000).await, "backoff_active");
    assert_eq!(e.outcome(&d, n0 + 61_000).await, "dispatch_failed");
    assert_eq!(
        Repo::heartbeat(&e.pool, &d)
            .await
            .unwrap()
            .unwrap()
            .backoff_until,
        Some(n0 + 61_000 + 120_000),
        "doubles"
    );
    sqlx::query("UPDATE integrations SET status='connected' WHERE id='b1'")
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(e.outcome(&d, n0 + 61_000 + 121_000).await, "dispatched");
}

#[tokio::test]
async fn a_failed_execution_is_never_retried_by_a_heartbeat() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    e.fail.store(true, Ordering::SeqCst);
    let o = e.sch.evaluate(&c, "heartbeat", None, T0).await.unwrap();
    e.finish(o.execution_id.as_ref().unwrap()).await;
    e.sch.tick(T0 + 1000).await;
    assert_eq!(
        e.task_state("t1").await,
        ("failed".into(), "in_progress".into(), None),
        "the failure needs the owner"
    );
    let h = Repo::heartbeat(&e.pool, &c).await.unwrap().unwrap();
    assert_eq!(h.consecutive_failures, 1);
    assert!(h.backoff_until.is_some_and(|b| b > T0));
    // later Heartbeats find nothing eligible: no new execution, no retry_of, no resume
    for i in 1..4 {
        let _ = e.outcome(&c, T0 + i * 3_600_000).await;
    }
    assert_eq!(e.executions().await, 1);
    assert_eq!(
        e.n("SELECT COUNT(*) FROM crew_executions WHERE retry_of IS NOT NULL")
            .await,
        0
    );
    assert_eq!(e.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn missed_heartbeats_collapse_into_one_evaluation_after_a_restart() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    // the server was down for three days of Heartbeats
    Repo::record(
        &e.pool,
        &Evaluation {
            crew_id: &c,
            eval_id: "old",
            trigger: "heartbeat",
            outcome: "no_work",
            signal: None,
            task_id: None,
            execution_id: None,
            detail: json!({}),
            now: T0 - 3 * DAY,
            next_due_at: Some(T0 - 3 * DAY + 1_800_000),
            backoff_until: None,
            blocked_code: None,
            notified: None,
            append: true,
        },
    )
    .await
    .unwrap();
    e.sch.startup(T0).await;
    let r = e.sch.tick(T0).await;
    assert_eq!(r.evaluated.len(), 1, "one evaluation, not 144 missed ones");
    assert!(
        r.next_deadline.is_some_and(|d| d > T0),
        "the next Heartbeat is one interval away"
    );
    assert_eq!(e.sch.tick(T0 + 1000).await.evaluated.len(), 0);
}

#[tokio::test]
async fn schedule_and_policy_are_owner_data_and_nothing_leaks_credentials() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    let o = e.sch.evaluate(&c, "heartbeat", None, T0).await.unwrap();
    e.finish(o.execution_id.as_ref().unwrap()).await;
    e.sch.tick(T0 + 1000).await;
    macro_rules! scan {
        ($($t:literal),+) => {$(
            let rows: Vec<sqlx::sqlite::SqliteRow> = sqlx::query(concat!("SELECT * FROM ", $t)).fetch_all(&e.pool).await.unwrap();
            assert!(!rows.is_empty() || $t == "audit_events", "{} should have rows", $t);
            for r in rows {
                use sqlx::{Column, Row};
                for col in r.columns() {
                    if let Ok(Some(s)) = r.try_get::<Option<String>, _>(col.ordinal()) {
                        assert!(!s.contains(SECRET) && !s.contains("sk-"), "{}.{} leaks a credential", $t, col.name());
                    }
                }
            }
        )+};
    }
    scan!(
        "crew_heartbeat_events",
        "crew_heartbeat_state",
        "crew_dispatch_intents",
        "crew_execution_origins",
        "crew_budget_ledger",
        "crew_auto_policy",
        "notifications",
        "crew_execution_events",
        "audit_events"
    );
}

#[tokio::test]
async fn a_disabled_schedule_or_crew_is_never_evaluated_or_dispatched() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule_with(&c, "scheduled", true, |i| i.enabled = false)
        .await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    assert_eq!(e.outcome(&c, T0).await, "none");
    assert!(e.sch.tick(T0).await.evaluated.is_empty());
    e.schedule(&c, "scheduled", false).await;
    sqlx::query("UPDATE crew_members SET enabled=0 WHERE id=?")
        .bind(&c)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0).await, "crew_unavailable");
    assert_eq!(e.executions().await, 0);
}

#[tokio::test]
async fn the_shared_loop_dispatches_on_the_real_clock_and_stops_cleanly() {
    let e = env().await;
    let c = e.crew("Ada").await;
    e.schedule_with(&c, "scheduled", true, |i| {
        i.all_day = true;
        i.days = 127;
    })
    .await;
    e.authorize(&c).await;
    e.task("t1", "p1", Some(&c), "high").await;
    assert!(!e.sch.is_running());
    e.sch.start();
    e.sch.start(); // idempotent: still one loop
    assert!(e.sch.is_running());
    let mut seen = false;
    for _ in 0..300 {
        if e.executions().await == 1 {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(seen, "the loop evaluated the member and dispatched");
    assert_eq!(e.sch.dispatch_state().await["active"], true);
    e.sch.stop().await;
    assert!(!e.sch.is_running());
    assert_eq!(
        e.sch.dispatch_state().await["reason"],
        "SCHEDULER_NOT_RUNNING"
    );
    let _ = Value::Null;
}

#[tokio::test]
async fn assignment_is_the_owners_approval_and_claimed_tasks_cannot_change_hands() {
    let e = env().await;
    let c = e.crew("Ada").await;
    let d = e.crew("Dee").await;
    e.schedule(&c, "scheduled", true).await;
    e.authorize(&c).await;
    sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,lane,priority,status,created_at,updated_at) VALUES('d1','p1','Draft','backlog','high','draft',1,1)")
        .execute(&e.pool).await.unwrap();
    // a draft is never eligible, even when assigned without approval
    Repo::assign_task(&e.pool, "d1", Some(&c), None, 1, T0)
        .await
        .unwrap();
    assert_eq!(e.outcome(&c, T0).await, "no_work");
    // stale version and unknown Crew Member are refused
    assert!(
        Repo::assign_task(&e.pool, "d1", Some(&c), Some(true), 1, T0)
            .await
            .is_err()
    );
    assert!(
        Repo::assign_task(&e.pool, "d1", Some("nobody"), Some(true), 2, T0)
            .await
            .is_err()
    );
    // approval: draft -> ready in the planned lane; now the next Heartbeat takes it
    Repo::assign_task(&e.pool, "d1", Some(&c), Some(true), 2, T0)
        .await
        .unwrap();
    assert_eq!(
        e.task_state("d1").await,
        ("ready".into(), "planned".into(), None)
    );
    // unassign returns it to draft: never started
    Repo::assign_task(&e.pool, "d1", None, Some(false), 3, T0)
        .await
        .unwrap();
    assert_eq!(e.task_state("d1").await.0, "draft");
    Repo::assign_task(&e.pool, "d1", Some(&c), Some(true), 4, T0)
        .await
        .unwrap();
    let o = e
        .sch
        .evaluate(&c, "heartbeat", None, T0 + 1_800_000)
        .await
        .unwrap();
    assert_eq!(o.outcome, "dispatched");
    // a running (claimed) task cannot be reassigned or re-approved
    let v: i64 = sqlx::query_scalar("SELECT row_version FROM roadmap_tasks WHERE id='d1'")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert!(
        Repo::assign_task(&e.pool, "d1", Some(&d), Some(true), v, T0)
            .await
            .is_err()
    );
    // a task already in progress/review cannot be approved from a later lane
    sqlx::query("INSERT INTO roadmap_tasks(id,project_id,title,lane,priority,status,created_at,updated_at) VALUES('r1','p1','Rev','review','high','draft',1,1)")
        .execute(&e.pool).await.unwrap();
    assert!(
        Repo::assign_task(&e.pool, "r1", Some(&c), Some(true), 1, T0)
            .await
            .is_err()
    );
    e.finish(o.execution_id.as_ref().unwrap()).await;
}

/// Preliminary scheduler overhead (not part of the normal suite; the 1/10/50/100-member benchmarks belong to Slice 3):
/// `cargo test --release -p crewbit-server --test crew_scheduler -- --ignored --nocapture`
#[tokio::test]
#[ignore = "measurement, not a correctness test"]
async fn measure_idle_stage_a_overhead_for_100_automatic_members() {
    let e = env().await;
    for i in 0..100 {
        let c = e.crew(&format!("C{i}")).await;
        e.schedule(&c, "scheduled", true).await;
        e.authorize(&c).await;
    }
    // everyone is due at once: the worst case for one tick (bounded to 16 evaluations per tick)
    let t = std::time::Instant::now();
    let mut evaluated = 0;
    for _ in 0..7 {
        evaluated += e.sch.tick(T0).await.evaluated.len();
    }
    let first = t.elapsed();
    assert_eq!(evaluated, 100);
    // steady state: nothing due -> planning only
    let t = std::time::Instant::now();
    for _ in 0..200 {
        let r = e.sch.tick(T0 + 1000).await;
        assert!(r.evaluated.is_empty());
    }
    let idle = t.elapsed();
    println!(
        "MEASURE 100 members: first pass {evaluated} evaluations in {first:?} ({:?} each); 200 idle ticks in {idle:?} ({:?} per tick); runner calls {}; executions {}",
        first / 100,
        idle / 200,
        e.runs.load(Ordering::SeqCst),
        e.executions().await
    );
}

#[tokio::test]
async fn a_refused_credential_or_model_blocks_dispatch_until_the_owner_acts() {
    for class in [
        "authentication_failed",
        "access_denied",
        "model_unavailable",
    ] {
        let e = env().await;
        let c = e.crew("Ada").await;
        e.schedule(&c, "scheduled", true).await;
        e.authorize(&c).await;
        e.task("t1", "p1", Some(&c), "high").await;
        e.task("t2", "p1", Some(&c), "high").await;
        e.fail.store(true, Ordering::SeqCst);
        assert_eq!(e.outcome(&c, T0).await, "dispatched");
        let x = Repo::heartbeat(&e.pool, &c)
            .await
            .unwrap()
            .unwrap()
            .last_execution_id
            .unwrap();
        e.finish(&x).await;
        // what the Gateway records when the provider refuses the request
        sqlx::query("UPDATE crew_executions SET outcome_code='BRAIN_REQUEST_FAILED' WHERE id=?")
            .bind(&x)
            .execute(&e.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO crew_execution_events(execution_id,crew_id,project_id,kind,detail_json,occurred_at)
                VALUES(?,?,'p1','provider_request_failed',json_object('class',?),?)")
            .bind(&x).bind(&c).bind(class).bind(T0).execute(&e.pool).await.unwrap();
        e.sch.tick(T0 + 1_000).await;
        let code = Repo::heartbeat(&e.pool, &c)
            .await
            .unwrap()
            .unwrap()
            .blocked_code;
        assert!(
            code.as_deref().is_some_and(|b| b.starts_with("BRAIN_")),
            "{class}: {code:?}"
        );
        // neither time, nor a closed working window, nor a workspace pause lifts it
        assert_eq!(e.outcome(&c, T0 + 12 * 3_600_000).await, "outside_hours");
        assert_eq!(e.outcome(&c, T0 + DAY).await, "backoff_active", "{class}");
        assert_eq!(e.executions().await, 1);
        assert_eq!(
            e.n("SELECT COUNT(*) FROM notifications WHERE kind='crew.schedule_failing'")
                .await,
            1
        );
        // the owner handled the cause and says so
        Repo::clear_block(&e.pool, &c, T0 + DAY + 1).await.unwrap();
        e.fail.store(false, Ordering::SeqCst);
        assert_eq!(e.outcome(&c, T0 + DAY + 2).await, "dispatched");
    }
}
