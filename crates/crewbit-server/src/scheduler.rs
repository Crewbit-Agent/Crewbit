//! The one shared Crew scheduler (#207, Slice 2): a single Tokio task for the whole workspace, deadline driven.
//!
//! * **No per-Crew timers or processes.** The loop sleeps until the earliest of: the next Heartbeat, the next working
//!   window opening, the end of a backoff, or a coalesced event. With nothing scheduled it waits indefinitely (an idle
//!   server wakes it never) and a safety cap of one hour bounds any clock surprise.
//! * **Two-stage Heartbeat.** Stage A is a deterministic local SQL evaluation (assigned ready tasks, dependencies,
//!   policy, budget, concurrency). It starts no Engine and makes no provider request; "no work" is just a recorded
//!   outcome. Stage B claims one task atomically (task claim + dispatch intent + budget reservation in one
//!   transaction) and hands it to the **existing Execution Manager** (`Hub::start`): there is no second execution path.
//! * **Fail closed.** Manual members never dispatch. A mode grants nothing: dispatch needs an owner-authorised
//!   [`PolicyRow`](crewbit_store::repo::crew_scheduler::PolicyRow). Recovery is never automatic (no `retry`, no resume).
//! * Time is injected (`tick(now)`) so every rule is testable with a controlled clock and without sleeping.
use crate::auth::service::now_ms;
use crate::crew_exec::{Hub, StartRequest, notify_pool};
use crewbit_store::CrewRepository;
use crewbit_store::repo::crew_exec::{CrewExecRepository, Limits};
use crewbit_store::repo::crew_schedule::{CrewScheduleRepository, ScheduleRow};
use crewbit_store::repo::crew_scheduler::{
    Candidate, Claim, ClaimRequest, CrewSchedulerRepository as Repo, Evaluation, Finished,
    HeartbeatState, PolicyRow,
};
use crewbit_store::repo::task_progress::TaskProgressRepository;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::Notify;

/// Minimum spacing of two event-triggered evaluations of the same Crew Member (events are coalesced into one).
pub const EVENT_COOLDOWN_MS: i64 = 10_000;
/// Evaluations per tick; the rest are picked up on the next iteration (bounded work, no burst after a long sleep).
pub const MAX_PER_TICK: usize = 16;
/// Never sleep longer than this, whatever is (not) scheduled.
const MAX_SLEEP: Duration = Duration::from_secs(3_600);
const BACKOFF_BASE_MS: i64 = 60_000;
const BACKOFF_MAX_MS: i64 = 3_600_000;
const CLAIM_ATTEMPTS: usize = 3;
/// Consecutive failed dispatches/executions after which the owner is told once.
const FAILURE_NOTICE_AT: i64 = 3;

#[derive(Debug, Clone)]
struct Pending {
    not_before: i64,
    reason: &'static str,
}

/// One Crew Member that must be evaluated now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub crew_id: String,
    /// `heartbeat` | `event` | `schedule`
    pub trigger: &'static str,
    pub event: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub crew_id: String,
    pub outcome: &'static str,
    pub task_id: Option<String>,
    pub execution_id: Option<String>,
}

#[derive(Debug, Default)]
pub struct TickReport {
    pub evaluated: Vec<Outcome>,
    pub next_deadline: Option<i64>,
}

pub struct Scheduler {
    hub: Arc<Hub>,
    pool: SqlitePool,
    wake: Notify,
    pending: Mutex<HashMap<String, Pending>>,
    running: AtomicBool,
    stop: AtomicBool,
    gate: tokio::sync::Mutex<()>,
    handle: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// Pure planning step: who is due now and when the next thing happens. Deterministic for a given input.
#[must_use]
#[allow(clippy::implicit_hasher)]
pub fn plan(
    now: i64,
    schedules: &HashMap<String, ScheduleRow>,
    states: &HashMap<String, HeartbeatState>,
    pending: &HashMap<String, (i64, &'static str)>,
    global_paused: bool,
) -> (Vec<Due>, Option<i64>) {
    let mut due = Vec::new();
    let mut next: Option<i64> = None;
    if global_paused {
        return (due, None);
    }
    let keep = |t: i64, next: &mut Option<i64>| *next = Some(next.map_or(t, |n| n.min(t)));
    let mut ids: Vec<&String> = schedules.keys().collect();
    ids.sort();
    for id in ids {
        let r = &schedules[id];
        if !r.is_automatic() || !r.enabled || r.paused {
            continue;
        }
        let Ok(duty) = r.schedule().duty_at(now) else {
            continue;
        };
        let st = states.get(id);
        if !duty.on_duty {
            if let Ok(Some(t)) = r.schedule().next_start(now) {
                keep(t, &mut next);
            }
            continue;
        }
        let backoff = st.and_then(|s| s.backoff_until).filter(|b| *b > now);
        let last_at = st.and_then(|s| s.last_at);
        let floor = backoff
            .unwrap_or(0)
            .max(last_at.map_or(0, |l| l + EVENT_COOLDOWN_MS));
        if let Some((nb, why)) = pending.get(id) {
            let at = (*nb).max(floor);
            if at <= now {
                due.push(Due {
                    crew_id: id.clone(),
                    trigger: "event",
                    event: Some((*why).to_owned()),
                });
                continue;
            }
            keep(at, &mut next);
        }
        if r.heartbeat_enabled {
            let at = st
                .and_then(|s| s.next_due_at)
                .unwrap_or(now)
                .max(backoff.unwrap_or(0));
            if at <= now {
                due.push(Due {
                    crew_id: id.clone(),
                    trigger: "heartbeat",
                    event: None,
                });
            } else {
                keep(at, &mut next);
            }
        } else if duty
            .window_start
            .is_some_and(|w| last_at.is_none_or(|l| l < w))
        {
            // first look at the work in each working window, even without a Heartbeat
            if backoff.is_none() {
                due.push(Due {
                    crew_id: id.clone(),
                    trigger: "schedule",
                    event: None,
                });
            }
        }
        if let Some(b) = backoff {
            keep(b, &mut next);
        } else if st.is_some_and(|s| {
            s.blocked_code.is_none()
                && s.backoff_until.is_some_and(|b| b <= now)
                && s.last_outcome.as_deref() == Some("dispatch_failed")
        }) && !due.iter().any(|d| d.crew_id == *id)
        {
            due.push(Due {
                crew_id: id.clone(),
                trigger: "event",
                event: Some("backoff_expired".into()),
            });
        }
    }
    (due, next)
}

/// Dispatch refusals that can resolve by themselves; everything else blocks until the owner changes something.
fn temporary(code: &str) -> bool {
    matches!(
        code,
        "INTERNAL" | "VAULT_UNAVAILABLE" | "CREW_BRAIN_UNAVAILABLE"
    )
}
/// A provider refusal that waiting cannot fix: the owner has to change the credential, the access or the Model.
fn owner_block(f: &Finished) -> Option<&'static str> {
    if f.state != "failed"
        || !matches!(
            f.outcome_code.as_deref(),
            Some("BRAIN_REQUEST_FAILED" | "ATTEMPTS_EXHAUSTED")
        )
    {
        return None;
    }
    match f.provider_class.as_deref()? {
        "authentication_failed" => Some("BRAIN_AUTHENTICATION_FAILED"),
        "access_denied" => Some("BRAIN_ACCESS_DENIED"),
        "model_unavailable" => Some("BRAIN_MODEL_UNAVAILABLE"),
        _ => None,
    }
}
fn backoff_ms(failures: i64) -> i64 {
    let shift = u32::try_from((failures - 1).clamp(0, 12)).unwrap_or(12);
    (BACKOFF_BASE_MS << shift).min(BACKOFF_MAX_MS)
}

fn task_text(c: &Candidate) -> String {
    task_text_of(&c.title, c.description.as_deref(), &c.acceptance_json)
}
/// The Task as the Execution receives it: objective, description and acceptance criteria (bounded).
#[must_use]
pub fn task_text_of(title: &str, description: Option<&str>, acceptance_json: &str) -> String {
    let mut t = title.to_owned();
    if let Some(d) = description.filter(|d| !d.is_empty()) {
        t.push_str("\n\n");
        t.push_str(d);
    }
    if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(acceptance_json)
        && !a.is_empty()
    {
        t.push_str("\n\nAcceptance criteria:");
        for i in a {
            let s = i.as_str().map_or_else(|| i.to_string(), str::to_owned);
            t.push_str("\n- ");
            t.push_str(&s);
        }
    }
    t.chars().take(7_900).collect()
}

impl Scheduler {
    #[must_use]
    pub fn new(hub: Arc<Hub>) -> Arc<Self> {
        Arc::new(Self {
            pool: hub.pool.clone(),
            hub,
            wake: Notify::new(),
            pending: Mutex::default(),
            running: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            gate: tokio::sync::Mutex::new(()),
            handle: Mutex::default(),
        })
    }

    /// Whether the loop is running in this process.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Ask for an evaluation of one Crew Member (or of everyone with `None`). Coalesced per member; cheap.
    pub fn request(&self, crew: Option<&str>, reason: &'static str) {
        if let Ok(mut p) = self.pending.lock() {
            p.insert(
                crew.unwrap_or("*").to_owned(),
                // due immediately: the per-member cooldown, not the wall clock, spaces evaluations
                Pending {
                    not_before: 0,
                    reason,
                },
            );
        }
        self.wake.notify_one();
    }
    fn request_at(&self, crew: &str, reason: &'static str, at: i64) {
        if let Ok(mut p) = self.pending.lock() {
            p.entry(crew.to_owned()).or_insert(Pending {
                not_before: at,
                reason,
            });
        }
        self.wake.notify_one();
    }

    /// Start the shared loop (idempotent).
    pub fn start(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.stop.store(false, Ordering::SeqCst);
        let me = self.clone();
        let h = tokio::spawn(async move { me.run().await });
        if let Ok(mut g) = self.handle.lock() {
            *g = Some(h);
        }
    }

    /// Kill switch (`CREWBIT_SCHEDULER=off`): no loop, no settlement, no dispatch. Reporting still gets its one pass
    /// for what happened before this start; later reports are built by the events that produce them.
    pub async fn disabled(&self) {
        self.hub.settlement_off.store(true, Ordering::SeqCst);
        crate::crew_exec::reports::startup(&self.hub).await;
    }

    /// Stop dispatching and wait for the loop to end. In-flight executions are not touched (they are owned by the
    /// Execution Manager); an unresolved dispatch intent is reconciled on the next start.
    pub async fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.wake.notify_one();
        let h = self.handle.lock().ok().and_then(|mut g| g.take());
        if let Some(h) = h {
            let _ = h.await;
        }
        self.running.store(false, Ordering::SeqCst);
    }

    async fn run(self: Arc<Self>) {
        self.startup(now_ms()).await;
        while !self.stop.load(Ordering::SeqCst) {
            let report = self.tick(now_ms()).await;
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            let sleep = report.next_deadline.map_or(MAX_SLEEP, |d| {
                Duration::from_millis(u64::try_from((d - now_ms()).max(0)).unwrap_or(0))
                    .min(MAX_SLEEP)
            });
            tokio::select! {
                () = self.wake.notified() => {},
                () = self.hub.finished.notified() => {},
                () = tokio::time::sleep(sleep) => {},
            }
        }
    }

    /// Restart reconciliation: interrupted executions, unresolved dispatch intents, unsettled finished executions.
    /// Missed Heartbeats collapse into at most one evaluation per member (no replay, no burst).
    pub async fn startup(&self, now: i64) {
        let _ = CrewExecRepository::reap_interrupted(&self.pool).await;
        crate::crew_exec::sweep_incidents(&self.pool).await;
        let _g = self.gate.lock().await;
        self.reconcile_intents(now).await;
        self.settle_finished(now).await;
        self.settle_manual(now).await;
        self.redeliver_recruitment_wakes().await;
        crate::crew_exec::reports::startup(&self.hub).await;
    }

    /// A recruitment decision commits its "tell the recruiter's scheduler" intent with the decision. If the process
    /// stopped before the wake was delivered, deliver it now (one coalesced evaluation, never an Engine call) and
    /// clear the intent.
    async fn redeliver_recruitment_wakes(&self) {
        use crewbit_store::repo::recruitment::RecruitmentRepository as R;
        let Ok(r) = R::reconcile(&self.pool).await else {
            return;
        };
        for (id, recruiter) in r.wakes {
            self.request(Some(&recruiter), "recruitment_decision");
            let _ = R::wake_done(&self.pool, &id).await;
        }
    }

    /// A pending intent is a crash between the claim and the answer of the Execution Manager. If an execution exists
    /// for its idempotency key the dispatch happened and is only recorded; otherwise the claim is released. Nothing is
    /// ever dispatched twice and nothing is re-dispatched here.
    async fn reconcile_intents(&self, now: i64) {
        let Ok(list) = Repo::pending_intents(&self.pool).await else {
            return;
        };
        for i in list {
            match Repo::execution_for_key(&self.pool, &i.idempotency_key).await {
                Ok(Some(exec)) => {
                    let _ = Repo::bind_execution(&self.pool, &i.id, &exec, now).await;
                }
                Ok(None) => {
                    let _ = Repo::release(&self.pool, &i.id, "ABANDONED_AT_RESTART", now).await;
                }
                Err(_) => {}
            }
        }
    }

    /// Tell the owner what became of a Task after an execution ended (one notice per state, deduplicated; routine
    /// checkpoints and progress reports never notify).
    async fn announce_task(&self, task_id: &str) {
        let Ok(Some(p)) = TaskProgressRepository::get(&self.pool, task_id).await else {
            return;
        };
        let (kind, sev, text) = match p.continuation.as_str() {
            "complete" => (
                "crew.task_completed",
                "info",
                "A Task is complete: every step is verified.",
            ),
            "continuable" => (
                "crew.task_partial",
                "info",
                "A Task is partly done. It will continue from its last checkpoint in the next eligible working session.",
            ),
            "blocked" => (
                "crew.task_blocked",
                "warning",
                "A Task is blocked. Its progress is preserved.",
            ),
            "recovery_required" => (
                "crew.task_review",
                "warning",
                "A Task's execution failed or was interrupted. Review it in Recovery before it continues.",
            ),
            "review_required" | "awaiting_verification" => (
                "crew.task_review",
                "warning",
                "A Task needs your review before it continues or completes.",
            ),
            _ => return,
        };
        notify_pool(
            &self.pool,
            kind,
            sev,
            &format!("task:{task_id}:{}:{}", p.continuation, p.revision),
            text.to_owned(),
        )
        .await;
    }

    /// Manual runs that worked on a Task (Continue Task, owner starts): settle their outcome the same way.
    async fn settle_manual(&self, now: i64) {
        let Ok(list) = TaskProgressRepository::unsettled_manual(&self.pool).await else {
            return;
        };
        for (task, exec, state, code, side) in list {
            if TaskProgressRepository::settle_execution(
                &self.pool,
                &task,
                &exec,
                &state,
                code.as_deref(),
                &side,
                now,
            )
            .await
            .is_ok()
            {
                crate::continuity::capture_worktree(&self.pool, self.hub.data_dir(), &task, now)
                    .await;
                self.announce_task(&task).await;
            }
        }
    }

    async fn settle_finished(&self, now: i64) {
        let Ok(list) = Repo::unsettled_finished(&self.pool).await else {
            return;
        };
        for f in list {
            if Repo::settle(&self.pool, &f, now).await.is_err() {
                continue;
            }
            crate::continuity::capture_worktree(&self.pool, self.hub.data_dir(), &f.task_id, now)
                .await;
            self.announce_task(&f.task_id).await;
            let ok = matches!(f.state.as_str(), "completed" | "cancelled");
            let failures = Repo::heartbeat(&self.pool, &f.crew_id)
                .await
                .ok()
                .flatten()
                .map_or(0, |s| s.consecutive_failures);
            let block = owner_block(&f);
            let backoff = if ok || block.is_some() {
                None
            } else {
                Some(now + backoff_ms(failures + 1))
            };
            let _ = Repo::note_execution_result(
                &self.pool,
                &f.crew_id,
                ok,
                backoff,
                block,
                &f.execution_id,
                now,
            )
            .await;
            // A Task that was only partly done is re-queued for the NEXT heartbeat: re-dispatching it the moment the
            // previous execution ended could loop on a Task that makes no progress. Other assigned work is looked at
            // right away, through the normal (coalesced) event path.
            let requeued = TaskProgressRepository::get(&self.pool, &f.task_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|p| p.continuation == "continuable");
            if block.is_some() {
                notify_pool(
                    &self.pool,
                    "crew.schedule_failing",
                    "warning",
                    &format!("crew-sched:{}:blocked", f.crew_id),
                    "Automatic dispatch is blocked: the Brain refused the credential, the access or the Model. Fix it in Integrations, then lift the block on the Crew schedule."
                        .to_owned(),
                )
                .await;
            } else if ok {
                if !requeued {
                    self.request_at(&f.crew_id, "execution_finished", now);
                }
            } else if failures + 1 >= FAILURE_NOTICE_AT {
                notify_pool(
                    &self.pool,
                    "crew.schedule_failing",
                    "warning",
                    &format!("crew-sched:{}:failing", f.crew_id),
                    "Automatic executions keep failing; scheduled dispatch is backing off. Review the Crew and its Engine/Brain."
                        .to_owned(),
                )
                .await;
            }
        }
    }

    /// One scheduler iteration at `now`: settle, plan, evaluate the due Crew Members (bounded), plan again.
    pub async fn tick(&self, now: i64) -> TickReport {
        let _g = self.gate.lock().await;
        self.reconcile_intents(now).await;
        self.settle_finished(now).await;
        self.settle_manual(now).await;
        crate::crew_exec::reports::process(&self.hub).await;
        let paused = Repo::global_paused(&self.pool).await.is_ok_and(|p| p.0);
        let (Ok(schedules), Ok(states)) = (
            CrewScheduleRepository::all(&self.pool).await,
            Repo::heartbeats(&self.pool).await,
        ) else {
            return TickReport::default();
        };
        let states: HashMap<String, HeartbeatState> =
            states.into_iter().map(|s| (s.crew_id.clone(), s)).collect();
        let snapshot = self.snapshot(&schedules);
        let (due, next) = plan(now, &schedules, &states, &snapshot, paused);
        let mut report = TickReport::default();
        for d in due.iter().take(MAX_PER_TICK) {
            if let Ok(mut p) = self.pending.lock() {
                p.remove(&d.crew_id);
            }
            if let Some(o) = self
                .evaluate(&d.crew_id, d.trigger, d.event.as_deref(), now)
                .await
            {
                report.evaluated.push(o);
            }
        }
        report.next_deadline = if due.len() > MAX_PER_TICK {
            Some(now + 1_000)
        } else if report.evaluated.is_empty() {
            next
        } else if let (Ok(s2), Ok(st2)) = (
            CrewScheduleRepository::all(&self.pool).await,
            Repo::heartbeats(&self.pool).await,
        ) {
            let st2: HashMap<String, HeartbeatState> =
                st2.into_iter().map(|s| (s.crew_id.clone(), s)).collect();
            plan(now, &s2, &st2, &self.snapshot(&s2), paused).1
        } else {
            next
        };
        report
    }

    /// Pending events with "everyone" expanded to every automatic member (so one burst of events is one pass).
    fn snapshot(
        &self,
        schedules: &HashMap<String, ScheduleRow>,
    ) -> HashMap<String, (i64, &'static str)> {
        let Ok(mut p) = self.pending.lock() else {
            return HashMap::new();
        };
        if let Some(all) = p.remove("*") {
            for (id, r) in schedules {
                if r.is_automatic() {
                    p.entry(id.clone()).or_insert_with(|| all.clone());
                }
            }
        }
        p.retain(|id, _| schedules.get(id).is_some_and(ScheduleRow::is_automatic));
        p.iter()
            .map(|(k, v)| (k.clone(), (v.not_before, v.reason)))
            .collect()
    }

    /// Everything a dispatch needs to know about the Crew Member, in the order the owner-visible reasons apply.
    #[allow(clippy::too_many_lines, clippy::useless_let_if_seq)]
    pub async fn evaluate(
        &self,
        crew_id: &str,
        trigger: &'static str,
        event: Option<&str>,
        now: i64,
    ) -> Option<Outcome> {
        let sched = CrewScheduleRepository::get(&self.pool, crew_id)
            .await
            .ok()?;
        if !sched.is_automatic() || !sched.enabled {
            return None;
        }
        let state = Repo::heartbeat(&self.pool, crew_id).await.ok().flatten();
        let policy = Repo::policy(&self.pool, crew_id).await.ok().flatten();
        if trigger == "event" && policy.as_ref().is_some_and(|p| !p.allow_events) {
            return None;
        }
        let eval_id = format!("hb_{}", uuid::Uuid::new_v4().simple());
        let interval = sched.heartbeat_interval_s * 1000;
        let next_due = if !sched.heartbeat_enabled {
            None
        } else if trigger == "heartbeat" {
            Some(now + interval)
        } else {
            state
                .as_ref()
                .and_then(|s| s.next_due_at)
                .filter(|n| *n > now)
                .or(Some(now + interval))
        };
        let last_outcome = state.as_ref().and_then(|s| s.last_outcome.clone());
        let failures = state.as_ref().map_or(0, |s| s.consecutive_failures);
        let record = |outcome: &'static str,
                      signal: Option<&str>,
                      task: Option<&str>,
                      exec: Option<&str>,
                      detail: Value,
                      backoff: Option<i64>,
                      blocked: Option<&str>,
                      notified: Option<&str>| {
            let append = last_outcome.as_deref() != Some(outcome)
                || matches!(outcome, "dispatched" | "dispatch_failed");
            let pool = self.pool.clone();
            let (eval_id, crew, trig) = (eval_id.clone(), crew_id.to_owned(), trigger);
            let (signal, task, exec, blocked, notified) = (
                signal.map(str::to_owned),
                task.map(str::to_owned),
                exec.map(str::to_owned),
                blocked.map(str::to_owned),
                notified.map(str::to_owned),
            );
            async move {
                let _ = Repo::record(
                    &pool,
                    &Evaluation {
                        crew_id: &crew,
                        eval_id: &eval_id,
                        trigger: trig,
                        outcome,
                        signal: signal.as_deref(),
                        task_id: task.as_deref(),
                        execution_id: exec.as_deref(),
                        detail,
                        now,
                        next_due_at: next_due,
                        backoff_until: backoff,
                        blocked_code: blocked.as_deref(),
                        notified: notified.as_deref(),
                        append,
                    },
                )
                .await;
                Outcome {
                    crew_id: crew,
                    outcome,
                    task_id: task,
                    execution_id: exec,
                }
            }
        };
        let signal = event.or(Some(trigger));

        if Repo::global_paused(&self.pool).await.is_ok_and(|p| p.0) {
            return Some(
                record(
                    "global_paused",
                    signal,
                    None,
                    None,
                    json!({}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        }
        if sched.paused {
            return Some(
                record(
                    "schedule_paused",
                    signal,
                    None,
                    None,
                    json!({}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        }
        let Ok(crew) = CrewRepository::get(&self.pool, crew_id).await else {
            return None;
        };
        if !crew.member.enabled || crew.member.archived_at.is_some() {
            return Some(
                record(
                    "crew_unavailable",
                    signal,
                    None,
                    None,
                    json!({"reason":"CREW_DISABLED"}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        }
        let schedule = sched.schedule();
        let Ok(Some(period)) = schedule.period_at(now) else {
            return Some(
                record(
                    "outside_hours",
                    signal,
                    None,
                    None,
                    json!({}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        };
        if !schedule.duty_at(now).is_ok_and(|d| d.on_duty) {
            return Some(
                record(
                    "outside_hours",
                    signal,
                    None,
                    None,
                    json!({}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        }
        if let Some(code) = state.as_ref().and_then(|s| s.blocked_code.as_deref()) {
            return Some(
                record(
                    "backoff_active",
                    signal,
                    None,
                    None,
                    json!({"blocked":code}),
                    None,
                    Some(code),
                    None,
                )
                .await,
            );
        }
        if let Some(b) = state
            .as_ref()
            .and_then(|s| s.backoff_until)
            .filter(|b| *b > now)
        {
            return Some(
                record(
                    "backoff_active",
                    signal,
                    None,
                    None,
                    json!({"until":b}),
                    Some(b),
                    None,
                    None,
                )
                .await,
            );
        }
        let Some(policy) = policy.filter(|p| p.authorized) else {
            let key = "authorization";
            let waiting = self.assigned_ready(crew_id).await;
            let mut notified = None;
            if waiting > 0 && state.as_ref().and_then(|s| s.last_notified.as_deref()) != Some(key) {
                notify_pool(
                    &self.pool,
                    "crew.schedule_authorization",
                    "warning",
                    &format!("crew-sched:{crew_id}:authorization"),
                    format!(
                        "{} has assigned work but no owner authorization for automatic execution.",
                        crew.member.name
                    ),
                )
                .await;
                notified = Some(key);
            }
            return Some(
                record(
                    "authorization_required",
                    signal,
                    None,
                    None,
                    json!({"waiting_tasks":waiting}),
                    None,
                    None,
                    notified,
                )
                .await,
            );
        };
        // ---- Stage A: deterministic local evaluation (no Engine, no provider, no tokens)
        let unassigned_ok = sched.mode == "autonomous" && policy.allow_unassigned;
        let Ok(candidates) = Repo::eligible(&self.pool, crew_id, &policy, unassigned_ok, 5).await
        else {
            return None;
        };
        if candidates.is_empty() {
            return Some(
                record(
                    "no_work",
                    signal,
                    None,
                    None,
                    json!({"mode":sched.mode}),
                    None,
                    None,
                    None,
                )
                .await,
            );
        }
        // ---- Stage B: atomic claim, then the existing Execution Manager
        let mut refused: &'static str = "TASK_NOT_CLAIMABLE";
        for cand in candidates.iter().take(CLAIM_ATTEMPTS) {
            let claim = Repo::claim(
                &self.pool,
                &ClaimRequest {
                    crew_id,
                    task_id: &cand.task_id,
                    project_id: &cand.project_id,
                    trigger,
                    trigger_event: event,
                    eval_id: &eval_id,
                    policy: &policy,
                    schedule_row_version: sched.row_version,
                    period_start: period.start,
                    period_end: period.end,
                    unassigned_ok,
                    now,
                },
            )
            .await;
            let intent = match claim {
                Ok(Claim::Granted(i)) => i,
                Ok(Claim::Refused(code)) => {
                    refused = code;
                    if code == "TASK_BUDGET_EXHAUSTED" {
                        // The Task's cumulative budget is used up. Its progress stays exactly as it is; it stops being
                        // continuable until the owner decides (so nothing loops and the idle Heartbeat stays free). The owner
                        // is told once, because only the owner can act on it.
                        let newly = TaskProgressRepository::block_for_budget(
                            &self.pool,
                            &cand.task_id,
                            "TASK_BUDGET_EXHAUSTED",
                            now,
                        )
                        .await
                        .unwrap_or(false);
                        if newly {
                            notify_pool(
                                &self.pool,
                                "crew.task_budget_exhausted",
                                "warning",
                                &format!("task:{}:budget", cand.task_id),
                                "A Task used up its cumulative budget. Its progress is preserved; raise the Task budget to let it continue."
                                    .to_owned(),
                            )
                            .await;
                        }
                        refused = "TASK_NOT_CLAIMABLE";
                        continue;
                    }
                    if code == "TASK_NOT_CLAIMABLE" {
                        continue;
                    }
                    break;
                }
                Err(_) => return None,
            };
            // Dispatch-boundary revalidation of unfinished work (#207 Slice 3b): the recorded artifacts and repository must
            // still be what the progress says. Anything else fails closed: the claim and the reservation are given back, the
            // progress is kept and the owner is asked.
            if cand.resumed
                && let Err(code) = crate::continuity::preflight(
                    &self.pool,
                    self.hub.data_dir(),
                    &cand.task_id,
                    now,
                )
                .await
            {
                let _ = Repo::release(&self.pool, &intent.id, code, now).await;
                notify_pool(
                    &self.pool,
                    "crew.task_continuation_refused",
                    "warning",
                    &format!("task:{}:refused:{code}", cand.task_id),
                    format!("Automatic continuation of a Task was refused ({code}). Its progress is preserved and needs your review."),
                )
                .await;
                refused = "TASK_NOT_CLAIMABLE";
                continue;
            }
            let req = StartRequest {
                crew_id: crew_id.to_owned(),
                project_id: cand.project_id.clone(),
                task: task_text(cand),
                task_ref: Some(cand.task_id.clone()),
                limits: limits_of(&policy),
                requested_by: format!("scheduler:{trigger}"),
                idempotency_key: Some(intent.idempotency_key.clone()),
            };
            return match self.hub.start(req).await {
                Ok(exec) => {
                    let _ = Repo::bind_execution(&self.pool, &intent.id, &exec.id, now).await;
                    if cand.resumed {
                        notify_pool(
                            &self.pool,
                            "crew.task_continued",
                            "info",
                            &format!("task:{}:continued:{}", cand.task_id, exec.id),
                            format!("{} continues an unfinished Task from its last checkpoint. Execution {}.", crew.member.name, exec.id),
                        )
                        .await;
                    }
                    notify_pool(
                        &self.pool,
                        "crew.schedule_started",
                        "info",
                        &format!("crew-exec:{}:scheduled", exec.id),
                        format!(
                            "{} started task {} automatically ({trigger}). Execution {}.",
                            crew.member.name, cand.task_id, exec.id
                        ),
                    )
                    .await;
                    Some(
                        record(
                            "dispatched",
                            signal,
                            Some(&cand.task_id),
                            Some(&exec.id),
                            json!({"intent":intent.id,"policy_revision":policy.revision}),
                            None,
                            None,
                            None,
                        )
                        .await,
                    )
                }
                Err(crate::crew_exec::Refusal(code)) => {
                    let _ = Repo::release(&self.pool, &intent.id, code, now).await;
                    if matches!(
                        code,
                        "CREW_BUSY" | "EXECUTION_LIMIT" | "DUPLICATE_EXECUTION"
                    ) {
                        return Some(
                            record(
                                "concurrency_limit",
                                signal,
                                Some(&cand.task_id),
                                None,
                                json!({"code":code}),
                                None,
                                None,
                                None,
                            )
                            .await,
                        );
                    }
                    let n = failures + 1;
                    let (backoff, blocked) = if temporary(code) {
                        (Some(now + backoff_ms(n)), None)
                    } else {
                        (None, Some(code))
                    };
                    let key = format!("fail:{code}");
                    let mut notified = None;
                    if state.as_ref().and_then(|s| s.last_notified.as_deref()) != Some(key.as_str())
                    {
                        notify_pool(
                            &self.pool,
                            "crew.schedule_failing",
                            "warning",
                            &format!("crew-sched:{crew_id}:failing"),
                            format!(
                                "{} could not start scheduled work ({code}).",
                                crew.member.name
                            ),
                        )
                        .await;
                        notified = Some(key.as_str());
                    }
                    Some(
                        record(
                            "dispatch_failed",
                            signal,
                            Some(&cand.task_id),
                            None,
                            json!({"code":code,"attempt":n,"retryable":temporary(code)}),
                            backoff,
                            blocked,
                            notified,
                        )
                        .await,
                    )
                }
            };
        }
        let outcome = match refused {
            "BUDGET_EXHAUSTED" => "budget_exhausted",
            "CREW_BUSY" | "WORKSPACE_AUTOMATIC_LIMIT" => "concurrency_limit",
            _ => "no_work",
        };
        let mut notified = None;
        let key = format!("budget:{}", period.start);
        if outcome == "budget_exhausted"
            && state.as_ref().and_then(|s| s.last_notified.as_deref()) != Some(key.as_str())
        {
            notify_pool(
                &self.pool,
                "crew.schedule_budget",
                "warning",
                &format!("crew-sched:{crew_id}:budget"),
                format!(
                    "{} used its automatic execution budget for this working period.",
                    crew.member.name
                ),
            )
            .await;
            notified = Some(key.as_str());
        }
        Some(
            record(
                outcome,
                signal,
                None,
                None,
                json!({"code":refused}),
                None,
                None,
                notified,
            )
            .await,
        )
    }

    async fn assigned_ready(&self, crew_id: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM roadmap_tasks WHERE assignee_crew_id=? AND status='ready' AND lane='planned' AND claim_intent_id IS NULL",
        )
        .bind(crew_id)
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0)
    }

    /// Effects of revoking a Crew Member's authorization: dispatch stops at once, unresolved intents are released and
    /// executions that were started automatically are cancelled (owner-started ones are never touched).
    pub async fn revoke_effects(&self, crew_id: &str) {
        let now = now_ms();
        if let Ok(list) = Repo::pending_intents(&self.pool).await {
            for i in list.into_iter().filter(|i| i.crew_id == crew_id) {
                let _ = Repo::release(&self.pool, &i.id, "POLICY_REVOKED", now).await;
            }
        }
        if let Ok(ids) = Repo::active_auto_executions(&self.pool, crew_id).await {
            for id in ids {
                let _ = self.hub.cancel(&id).await;
            }
        }
    }

    /// Honest runtime state for the API: dispatch is active only while the loop runs and nothing is globally paused.
    pub async fn dispatch_state(&self) -> Value {
        let (paused, paused_at) = Repo::global_paused(&self.pool)
            .await
            .unwrap_or((false, None));
        let (active, reason) = if !self.is_running() {
            (false, Some("SCHEDULER_NOT_RUNNING"))
        } else if paused {
            (false, Some("GLOBAL_PAUSED"))
        } else {
            (true, None)
        };
        json!({"active": active, "reason": reason, "global_paused": paused, "global_paused_at": paused_at})
    }
}

const fn limits_of(p: &PolicyRow) -> Limits {
    Limits {
        max_duration_s: p.max_duration_s,
        max_requests: p.max_requests,
        max_tokens: p.max_tokens,
        max_fallbacks: p.max_fallbacks,
    }
}
