//! Crew execution foundation (#186): the Brain Gateway and the execution manager.
//!
//! * An execution runs a Crew Member's task through its assigned Engine **runner**. The Engine never receives provider
//!   credentials: it is pointed at the loopback Brain Gateway with an execution-scoped token, and the Gateway forwards
//!   to the *assigned* Brain integration with the exact assigned Model, using credentials read from the encrypted
//!   vault into memory for the duration of the execution only.
//! * Lifecycle, leases, idempotency and usage reuse `execution_jobs` / `usage_events`; `crew_executions` adds the Crew,
//!   Engine, Brain and Model attribution.
//! * Everything fails closed: an Engine without a runner or without a usable scoped-provider mechanism never runs.
mod alerts;
pub mod context;
pub mod discovery;
pub mod ledger;

/// Raise (or group) an in-app notification. In-app only: external routing is a separate, owner-configured step.
pub async fn notify_pool(
    pool: &sqlx::SqlitePool,
    kind: &'static str,
    severity: &'static str,
    entity: &str,
    summary: String,
) {
    if let Ok(mut c) = pool.acquire().await {
        let _ = crate::integrations::notifications::raise(
            &mut c,
            &crate::integrations::notifications::Alert {
                kind,
                severity,
                entity_id: entity.to_owned(),
                summary,
                route: false,
            },
            crate::auth::service::now_ms(),
        )
        .await;
    }
    alerts::raised();
}
/// Identify new incidents and notify the owner once for each that needs them. Idempotent.
///
/// Every failed or interrupted execution without an `incident_identified` event gets one (category and eligibility
/// recorded in its trail); only incidents that need the owner raise an in-app notification.
pub async fn sweep_incidents(pool: &sqlx::SqlitePool) {
    use crewbit_store::repo::crew_recovery::{CrewRecoveryRepository, Eligibility};
    let Ok(found) = CrewRecoveryRepository::identify_new(pool).await else {
        return;
    };
    for i in found {
        if matches!(
            i.eligibility,
            Eligibility::OwnerAction | Eligibility::Unavailable | Eligibility::NotRecoverable
        ) {
            notify_pool(
                pool,
                "crew.recovery_required",
                "warning",
                &format!("crew-exec:{}:recovery", i.id),
                format!(
                    "{} needs owner review ({}). Execution {}.",
                    i.crew_name, i.category, i.id
                ),
            )
            .await;
        }
    }
}
pub mod gateway;
#[cfg(target_os = "linux")]
mod landlock_run;
pub mod reports;
pub mod runner;
pub mod tools;

use crewbit_core::agent::{cannot_execute, engine_caps};
use crewbit_store::CrewRepository;
use crewbit_store::repo::crew_exec::{CrewExecRepository, CrewExecution, Limits, NewExecution};
use crewbit_store::vault::{MasterKey, VaultRepository};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

pub const MAX_ACTIVE: i64 = 4;
/// Time an Engine gets to write its last output and exit after the Gateway halted its run.
const HALT_GRACE: Duration = Duration::from_secs(5);
pub const DEFAULT_LIMITS: Limits = Limits {
    max_duration_s: 600,
    max_requests: 60,
    max_tokens: 200_000,
    max_fallbacks: 1,
};
/// Model name an Engine is configured with; the Gateway maps it to the assigned Model of the active target.
pub const ALIAS_MODEL: &str = "crewbit-assigned";

/// One side of an assignment, resolved to the actual integration instance. Holds the credential in memory only.
pub struct Target {
    pub integration_id: String,
    pub kind: String,
    pub protocol: &'static str,
    pub model: String,
    pub base_url: String,
    pub allow_local: bool,
    pub(crate) secret: Option<String>,
}

#[derive(Default)]
pub(crate) struct Flow {
    pub on_fallback: bool,
    pub attempts: u8,
    pub primary_retries: u8,
    pub fallbacks: i64,
    pub stop: Option<&'static str>,
    /// The policy gave up on the provider: later Engine requests are refused without contacting it.
    pub halted: bool,
    /// Requests refused as invalid since the last successful reply.
    pub rejected: u8,
}

pub struct Grant {
    pub exec_id: String,
    /// Where this run is accounted: a Project execution or a Project Discovery turn (#226).
    pub ledger: ledger::Ledger,
    /// The Engine's final text, handed back by the runner.
    reply: Mutex<Option<String>>,
    pub primary: Target,
    pub fallback: Option<Target>,
    pub deadline: Instant,
    cancelled: AtomicBool,
    wake: Notify,
    /// Signalled by the Gateway when it stops serving this run for good.
    pub(crate) halt: Notify,
    pub(crate) flow: Mutex<Flow>,
    /// Replies whose usage is still being accounted (the Engine may exit before the Gateway sees the end of a stream).
    pub(crate) settling: std::sync::atomic::AtomicUsize,
    /// Subset of `settling` whose body has already ended (the Engine may be sending its next request right now).
    pub(crate) finishing: std::sync::atomic::AtomicUsize,
    /// Crewbit tool calls made so far (bounded per execution).
    pub(crate) tool_calls: std::sync::atomic::AtomicUsize,
}
impl Grant {
    #[allow(clippy::too_many_arguments)]
    fn new(
        exec_id: String,
        ledger: ledger::Ledger,
        primary: Target,
        fallback: Option<Target>,
        seconds: i64,
    ) -> Arc<Self> {
        Arc::new(Self {
            exec_id,
            ledger,
            reply: Mutex::default(),
            primary,
            fallback,
            deadline: Instant::now() + Duration::from_secs(u64::try_from(seconds).unwrap_or(600)),
            cancelled: AtomicBool::new(false),
            wake: Notify::new(),
            halt: Notify::new(),
            flow: Mutex::default(),
            settling: std::sync::atomic::AtomicUsize::new(0),
            finishing: std::sync::atomic::AtomicUsize::new(0),
            tool_calls: std::sync::atomic::AtomicUsize::new(0),
        })
    }
    /// A runner reports the Engine's final answer here.
    pub fn set_reply(&self, text: String) {
        if let Ok(mut r) = self.reply.lock() {
            *r = Some(text);
        }
    }
    fn take_reply(&self) -> Option<String> {
        self.reply.lock().ok().and_then(|mut r| r.take())
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    pub async fn cancelled(&self) {
        loop {
            let n = self.wake.notified();
            if self.is_cancelled() {
                return;
            }
            n.await;
        }
    }
    /// Why the Gateway stopped serving requests (budget, fallback exhausted, …), if it did.
    pub fn stop_reason(&self) -> Option<&'static str> {
        self.flow.lock().ok().and_then(|f| f.stop)
    }
}

/// What a runner is given. The token is the only credential an Engine ever sees.
pub struct RunCtx {
    pub exec: CrewExecution,
    pub gateway_base: String,
    pub token: String,
    pub alias_model: &'static str,
    pub protocol: &'static str,
    pub task: String,
    pub grant: Arc<Grant>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum RunOutcome {
    Completed,
    Failed(&'static str),
}
pub type RunFuture = Pin<Box<dyn Future<Output = RunOutcome> + Send>>;
/// An Engine adapter. Dropping the returned future must terminate the Engine process (cancellation and timeout).
pub trait Runner: Send + Sync {
    fn run(&self, ctx: RunCtx) -> RunFuture;

    /// Whether an Engine started by this runner is held inside an OS boundary on this host. Unattended runs need it.
    fn confined(&self) -> bool {
        true
    }

    /// Whether this runner enforces the Project Discovery planning-only boundary at runtime on this host (OS-level
    /// process isolation with no local file, credential, shell or external network access). Defaults to `false`: a
    /// runner without a verified enforcement mechanism can never start a discovery turn.
    fn planning_boundary(&self) -> bool {
        false
    }
}

pub struct Hub {
    pub net: Arc<crate::outbound::Client>,
    pub key_file: PathBuf,
    pub gateway_base: String,
    pub pool: SqlitePool,
    grants: Mutex<HashMap<String, Arc<Grant>>>,
    runners: Mutex<HashMap<String, Arc<dyn Runner>>>,
    pub max_active: i64,
    /// Raised once for every execution that reached a terminal state; the scheduler settles claims and budgets on it.
    pub finished: Notify,
    /// Data root, set once by the application; Task continuity uses it to check artifacts. Unset (tests) = artifact
    /// evidence is reported as unverifiable and automatic continuation of such Tasks fails closed.
    data_dir: std::sync::OnceLock<PathBuf>,
    /// Set when the scheduler is switched off: nothing will settle Task progress, so reports do not wait for it.
    pub settlement_off: std::sync::atomic::AtomicBool,
}

fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Refusal(pub &'static str);

pub(crate) struct Prepared {
    pub crew: crewbit_store::repo::crew::CrewDetail,
    pub engine_id: String,
    pub engine_kind: String,
    pub primary: Target,
    pub fallback: Option<Target>,
    pub compat: String,
}

pub struct StartRequest {
    pub crew_id: String,
    pub project_id: String,
    pub task: String,
    pub task_ref: Option<String>,
    pub limits: Limits,
    pub requested_by: String,
    pub idempotency_key: Option<String>,
}

impl Hub {
    /// Persisted Task progress for an Execution that works on a Task: created from the Task's acceptance criteria when
    /// the Task has none yet, and brought in line with its current requirements. Local reads only.
    async fn continuation_for(&self, task_ref: Option<&str>) -> Option<context::Continuation> {
        let task = task_ref?;
        let now = crate::auth::service::now_ms();
        let progress = crewbit_store::repo::task_progress::TaskProgressRepository::ensure(
            &self.pool, task, now,
        )
        .await
        .ok()?;
        let evidence = crate::continuity::inspect(&self.pool, self.data_dir(), &progress).await;
        let previous: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT state,outcome_code FROM crew_executions WHERE task_ref=? AND state IN ('completed','failed','cancelled','interrupted') ORDER BY created_at DESC,id DESC LIMIT 3",
        )
        .bind(task)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        Some(context::Continuation {
            progress,
            evidence,
            previous,
        })
    }
    /// Tell the Execution Manager where project storage lives (once, at start-up).
    pub fn set_data_dir(&self, d: PathBuf) {
        let _ = self.data_dir.set(d);
    }
    #[must_use]
    pub fn data_dir(&self) -> Option<&std::path::Path> {
        self.data_dir.get().map(PathBuf::as_path)
    }
    #[must_use]
    pub fn new(
        pool: SqlitePool,
        net: Arc<crate::outbound::Client>,
        key_file: PathBuf,
        gateway_base: String,
    ) -> Arc<Self> {
        crate::integrations::delivery::start(crate::integrations::delivery::Sender {
            pool: pool.clone(),
            net: net.clone(),
            key_file: key_file.clone(),
        });
        alerts::forward(alerts::Source {
            net: net.clone(),
            key_file: key_file.clone(),
            pool: pool.clone(),
        });
        Arc::new(Self {
            net,
            key_file,
            gateway_base,
            pool,
            grants: Mutex::default(),
            runners: Mutex::default(),
            max_active: MAX_ACTIVE,
            finished: Notify::new(),
            data_dir: std::sync::OnceLock::new(),
            settlement_off: std::sync::atomic::AtomicBool::new(false),
        })
    }
    pub fn register_runner(&self, engine_kind: &str, r: Arc<dyn Runner>) {
        if let Ok(mut m) = self.runners.lock() {
            m.insert(engine_kind.to_owned(), r);
        }
    }
    /// Whether a production runner is registered for this Engine kind.
    #[must_use]
    pub fn has_runner(&self, kind: &str) -> bool {
        self.runner(kind).is_some()
    }

    /// Whether Project Discovery planning-only isolation is actually enforceable for this Engine right now: static
    /// capability evidence plus a registered runner whose runtime boundary check passes on this host.
    #[must_use]
    pub fn planning_boundary_enforced(&self, kind: &str) -> bool {
        let caps = engine_caps(kind, self.runner(kind).is_some());
        crewbit_core::agent::cannot_plan(&caps).is_none()
            && self.runner(kind).is_some_and(|r| r.planning_boundary())
    }
    fn runner(&self, kind: &str) -> Option<Arc<dyn Runner>> {
        self.runners.lock().ok().and_then(|m| m.get(kind).cloned())
    }
    pub(crate) fn grant_for(&self, token: &str) -> Option<Arc<Grant>> {
        self.grants
            .lock()
            .ok()
            .and_then(|m| m.get(&digest(token)).cloned())
    }

    /// Resolve one (Brain integration, Model) pair to a usable target, or the reason it is not.
    async fn resolve(&self, id: &str, model: &str) -> Result<Target, Refusal> {
        let mut c = self.pool.acquire().await.map_err(|_| Refusal("INTERNAL"))?;
        let row = sqlx::query_as::<_, (String, String, i64, String, Option<String>)>(
            "SELECT kind,config_json,enabled,status,secret_ref FROM integrations WHERE id=?",
        )
        .bind(id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| Refusal("INTERNAL"))?
        .ok_or(Refusal("CREW_BRAIN_UNAVAILABLE"))?;
        let (kind, cfg, enabled, status, secret_ref) = row;
        if !matches!(kind.as_str(), "anthropic" | "openai" | "custom-model")
            || enabled == 0
            || status != "connected"
        {
            return Err(Refusal("CREW_BRAIN_UNAVAILABLE"));
        }
        let config: serde_json::Value = serde_json::from_str(&cfg).unwrap_or_default();
        let known: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM integration_models WHERE integration_id=? AND model_id=?",
        )
        .bind(id)
        .bind(model)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| Refusal("INTERNAL"))?;
        let configured = ["model", "default_model"]
            .iter()
            .any(|k| config[k].as_str() == Some(model));
        if known == 0 && !configured {
            return Err(Refusal("CREW_MODEL_UNKNOWN"));
        }
        let protocol = match crewbit_store::repo::crew_compat::protocol_of(&kind, &cfg) {
            Some("anthropic") => "anthropic",
            Some("openai") => "openai",
            _ => return Err(Refusal("BRAIN_PROTOCOL_UNKNOWN")),
        };
        let base_url = config["base_url"]
            .as_str()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_owned();
        if base_url.is_empty() {
            return Err(Refusal("CREW_BRAIN_UNAVAILABLE"));
        }
        let secret = match secret_ref {
            None => None,
            Some(sid) => {
                let key =
                    MasterKey::load(&self.key_file).map_err(|_| Refusal("VAULT_UNAVAILABLE"))?;
                Some(
                    VaultRepository
                        .open(&mut c, &key, &sid)
                        .await
                        .map_err(|_| Refusal("VAULT_UNAVAILABLE"))?,
                )
            }
        };
        Ok(Target {
            integration_id: id.to_owned(),
            kind,
            protocol,
            model: model.to_owned(),
            base_url,
            allow_local: config["allow_local"].as_bool().unwrap_or(false),
            secret,
        })
    }

    /// Everything about a Crew Member that must hold before any Engine is started for it: enabled, configured, an
    /// Engine that can be pinned to the Gateway, a connected Brain with the exact Model and a valid fallback.
    ///
    /// # Errors
    /// A stable refusal code; nothing is created and nothing runs.
    pub(crate) async fn prepare(&self, crew_id: &str) -> Result<Prepared, Refusal> {
        let crew = CrewRepository::get(&self.pool, crew_id)
            .await
            .map_err(|_| Refusal("CREW_NOT_FOUND"))?;
        let m = &crew.member;
        if !m.enabled || m.archived_at.is_some() {
            return Err(Refusal("CREW_DISABLED"));
        }
        let (Some(engine_id), Some(brain_id), Some(model)) = (
            &m.engine_integration_id,
            &m.brain_integration_id,
            &m.brain_model,
        ) else {
            return Err(Refusal("CREW_NOT_CONFIGURED"));
        };
        let engine: (String, i64) =
            sqlx::query_as("SELECT kind,enabled FROM integrations WHERE id=?")
                .bind(engine_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|_| Refusal("INTERNAL"))?
                .ok_or(Refusal("CREW_ENGINE_UNAVAILABLE"))?;
        if engine.1 == 0 {
            return Err(Refusal("CREW_ENGINE_UNAVAILABLE"));
        }
        let caps = engine_caps(&engine.0, self.runner(&engine.0).is_some());
        if let Some(code) = cannot_execute(&caps) {
            return Err(Refusal(code));
        }
        if crew
            .compatibility
            .as_ref()
            .is_some_and(|c| c.state == "incompatible" || c.state == "unavailable")
        {
            return Err(Refusal("CREW_ENGINE_BRAIN_INCOMPATIBLE"));
        }
        let primary = self.resolve(brain_id, model).await?;
        let fallback = if m.fallback_enabled {
            let (Some(fb), Some(fm)) = (&m.fallback_brain_integration_id, &m.fallback_model) else {
                return Err(Refusal("CREW_FALLBACK_INVALID"));
            };
            if fb == brain_id && fm == model {
                return Err(Refusal("CREW_FALLBACK_IDENTICAL"));
            }
            Some(
                self.resolve(fb, fm)
                    .await
                    .map_err(|_| Refusal("CREW_FALLBACK_INVALID"))?,
            )
        } else {
            None
        };
        let compat = crew
            .compatibility
            .as_ref()
            .map_or_else(|| "unverified".to_owned(), |c| c.state.to_owned());
        let engine_id = engine_id.clone();
        Ok(Prepared {
            engine_id,
            engine_kind: engine.0,
            primary,
            fallback,
            compat,
            crew,
        })
    }

    /// A fresh execution-scoped Gateway token for `grant`.
    fn issue_token(&self, grant: &Arc<Grant>) -> String {
        let token = format!(
            "cbx_{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        if let Ok(mut g) = self.grants.lock() {
            g.insert(digest(&token), grant.clone());
        }
        token
    }

    /// Validate everything an execution depends on, create it, and run it in the background.
    ///
    /// # Errors
    /// A stable refusal code; nothing is created and nothing runs when any check fails.
    pub async fn start(self: &Arc<Self>, r: StartRequest) -> Result<CrewExecution, Refusal> {
        self.start_with(r, None).await
    }

    /// Owner-confirmed retry of a failed or interrupted execution: a **new** execution linked to the original through
    /// `retry_of`, validated exactly like a fresh start (Crew, Engine, Brain, exact Model, project, limits) plus the
    /// store's retry gate (same Crew and project, no possible side effects, no duplicate or runaway retries).
    ///
    /// # Errors
    /// A stable refusal code; nothing is created and nothing runs when any check fails.
    pub async fn retry(
        self: &Arc<Self>,
        original: &str,
        r: StartRequest,
    ) -> Result<CrewExecution, Refusal> {
        self.start_with(r, Some(original.to_owned())).await
    }

    #[allow(clippy::too_many_lines)]
    async fn start_with(
        self: &Arc<Self>,
        r: StartRequest,
        retry_of: Option<String>,
    ) -> Result<CrewExecution, Refusal> {
        let limits = &r.limits;
        if r.task.trim().is_empty() || r.task.len() > 8_000 {
            return Err(Refusal("TASK_INVALID"));
        }
        if !(1..=86_400).contains(&limits.max_duration_s)
            || !(1..=1000).contains(&limits.max_requests)
            || !(1..=100_000_000).contains(&limits.max_tokens)
            || !(0..=3).contains(&limits.max_fallbacks)
        {
            return Err(Refusal("LIMIT_INVALID"));
        }
        let project: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE id=?")
            .bind(&r.project_id)
            .fetch_one(&self.pool)
            .await
            .map_err(|_| Refusal("INTERNAL"))?;
        if project == 0 {
            return Err(Refusal("PROJECT_NOT_FOUND"));
        }
        let Prepared {
            crew,
            engine_id,
            engine_kind,
            primary,
            fallback,
            compat,
        } = self.prepare(&r.crew_id).await?;
        // unattended work only goes to an Engine that is held inside an OS boundary; refused before anything exists
        if r.requested_by.starts_with("scheduler:")
            && self.runner(&engine_kind).is_some_and(|x| !x.confined())
        {
            return Err(Refusal("ENGINE_SANDBOX_UNAVAILABLE"));
        }
        let m = &crew.member;
        let (Some(brain_id), Some(model)) = (&m.brain_integration_id, &m.brain_model) else {
            return Err(Refusal("CREW_NOT_CONFIGURED"));
        };
        let new = NewExecution {
            crew_id: m.id.clone(),
            crew_name: m.name.clone(),
            project_id: r.project_id.clone(),
            task_ref: r.task_ref.clone(),
            engine_integration_id: engine_id.clone(),
            engine_kind: engine_kind.clone(),
            brain_integration_id: brain_id.clone(),
            model: model.clone(),
            fallback_enabled: fallback.is_some(),
            fallback_brain_integration_id: fallback.as_ref().map(|t| t.integration_id.clone()),
            fallback_model: fallback.as_ref().map(|t| t.model.clone()),
            compat_state: compat,
            limits: r.limits.clone(),
            requested_by: r.requested_by.clone(),
            idempotency_key: r
                .idempotency_key
                .clone()
                .unwrap_or_else(|| format!("crew-exec:{}", uuid::Uuid::new_v4())),
            retry_of,
        };
        let exec = CrewExecRepository::create(&self.pool, &new, self.max_active)
            .await
            .map_err(|e| match e {
                crewbit_store::StoreError::Conflict(c) if c == "CREW_BUSY" => Refusal("CREW_BUSY"),
                crewbit_store::StoreError::Conflict(c) if c == "EXECUTION_LIMIT" => {
                    Refusal("EXECUTION_LIMIT")
                }
                crewbit_store::StoreError::Conflict(c) => Refusal(match c.as_str() {
                    "RETRY_NOT_ELIGIBLE" => "RETRY_NOT_ELIGIBLE",
                    "RETRY_SIDE_EFFECTS" => "RETRY_SIDE_EFFECTS",
                    "RETRY_EXISTS" => "RETRY_EXISTS",
                    "RETRY_LIMIT" => "RETRY_LIMIT",
                    _ => "DUPLICATE_EXECUTION",
                }),
                crewbit_store::StoreError::NotFound(_) => Refusal("NOT_FOUND"),
                _ => Refusal("INTERNAL"),
            })?;
        let _ = CrewExecRepository::event(
            &self.pool,
            &exec.id,
            "engine_selected",
            &serde_json::json!({"engine_integration_id":engine_id,"engine_kind":engine_kind}),
        )
        .await;
        let _ = CrewExecRepository::event(&self.pool, &exec.id, "brain_model_selected", &serde_json::json!({"brain_integration_id":brain_id,"model":model,
            "fallback": fallback.as_ref().map(|t| serde_json::json!({"brain_integration_id":t.integration_id,"model":t.model}))})).await;
        let Some(runner) = self.runner(&engine_kind) else {
            return Err(Refusal("ENGINE_RUNNER_UNAVAILABLE"));
        };
        let protocol = primary.protocol;
        let grant = Grant::new(
            exec.id.clone(),
            ledger::Ledger::Execution,
            primary,
            fallback,
            r.limits.max_duration_s,
        );
        let token = self.issue_token(&grant);
        // Crew Context Assembly: identity, hierarchy, relevant assigned Skills/Knowledge, authorised tools; bounded.
        let tool_names = tools::planned(&self.pool, &m.id, &engine_kind).await;
        let continuation = self.continuation_for(r.task_ref.as_deref()).await;
        let task = if let Ok(a) = context::assemble(
            &self.pool,
            &crew,
            &r.project_id,
            &r.task,
            &tool_names,
            None,
            continuation.as_ref(),
        )
        .await
        {
            let _ = CrewExecRepository::event(&self.pool, &exec.id, "context_assembled", &a.record)
                .await;
            a.prompt
        } else {
            let _ = CrewExecRepository::event(
                &self.pool,
                &exec.id,
                "context_unavailable",
                &serde_json::json!({"fallback": "task_only"}),
            )
            .await;
            r.task.clone()
        };
        let ctx = RunCtx {
            exec: exec.clone(),
            gateway_base: self.gateway_base.clone(),
            token: token.clone(),
            alias_model: ALIAS_MODEL,
            protocol,
            task,
            grant: grant.clone(),
        };
        tokio::spawn(Self::supervise(
            self.clone(),
            exec.id.clone(),
            token,
            grant,
            runner,
            ctx,
            r.limits.max_duration_s,
        ));
        Ok(exec)
    }

    async fn supervise(
        hub: Arc<Self>,
        id: String,
        token: String,
        grant: Arc<Grant>,
        runner: Arc<dyn Runner>,
        ctx: RunCtx,
        secs: i64,
    ) {
        let owner = format!("crew-exec:{}", std::process::id());
        let Ok(Some(lease)) = CrewExecRepository::start(&hub.pool, &id, &owner).await else {
            hub.drop_grant(&token);
            return;
        };
        let limit = Duration::from_secs(u64::try_from(secs).unwrap_or(600));
        if let Ok(e) = CrewExecRepository::get(&hub.pool, &id).await {
            notify_pool(
                &hub.pool,
                "crew.execution_started",
                "info",
                &format!("crew-exec:{id}:started"),
                format!("{} started execution {id}.", e.crew_name),
            )
            .await;
        }
        let halted = async {
            grant.halt.notified().await;
            tokio::time::sleep(HALT_GRACE).await;
        };
        let (state, code): (&str, Option<&str>) = tokio::select! {
            () = grant.cancelled() => ("cancelled", Some("CANCELLED")),
            // nothing more can reach the provider: an Engine that does not exit by itself is stopped
            () = halted => ("failed", Some(grant.stop_reason().unwrap_or("BRAIN_REQUEST_FAILED"))),
            r = tokio::time::timeout(limit, runner.run(ctx)) => match r {
                // an Engine that keeps retrying a refused request ends here: report why it was refused
                Err(_) => ("failed", Some(grant.stop_reason().unwrap_or("TIMEOUT"))),
                Ok(RunOutcome::Completed) => ("completed", None),
                Ok(RunOutcome::Failed(c)) => ("failed", Some(grant.stop_reason().unwrap_or(c))),
            },
        };
        // Usage of replies still in flight is accounted before the execution is closed (bounded wait).
        for _ in 0..150 {
            if grant.settling.load(Ordering::SeqCst) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // Credentials leave memory before anything else happens (success, failure, cancel and timeout alike).
        hub.drop_grant(&token);
        let _ = CrewExecRepository::finish(&hub.pool, &lease, state, code).await;
        hub.announce_finish(&id, state, code).await;
        hub.finished.notify_one();
        // an execution without a Task is reported now; a Task execution once the scheduler has settled it
        reports::process(&hub).await;
    }

    /// One in-app notification per terminal state (never per token or provider request) and one when the
    /// configured fallback was actually used. Text carries ids/codes only: no task text, output or credentials.
    async fn announce_finish(&self, id: &str, state: &str, code: Option<&str>) {
        let Ok(e) = CrewExecRepository::get(&self.pool, id).await else {
            return;
        };
        let (kind, sev, verb) = match state {
            "completed" => ("crew.execution_completed", "info", "completed"),
            "cancelled" => ("crew.execution_cancelled", "info", "was cancelled"),
            _ => ("crew.execution_failed", "error", "failed"),
        };
        let why = code.map_or_else(String::new, |c| format!(" ({c})"));
        notify_pool(
            &self.pool,
            kind,
            sev,
            &format!("crew-exec:{id}"),
            format!("{} {verb}{why}. Execution {id}.", e.crew_name),
        )
        .await;
        if e.fallback_used {
            notify_pool(
                &self.pool,
                "crew.fallback_activated",
                "warning",
                &format!("crew-exec:{id}:fallback"),
                format!(
                    "{} used its configured fallback Brain/Model during execution {id}.",
                    e.crew_name
                ),
            )
            .await;
        }
        sweep_incidents(&self.pool).await;
        if let Some(c) = code.filter(|c| c.contains("BUDGET")) {
            notify_pool(
                &self.pool,
                "crew.budget_exceeded",
                "warning",
                &format!("crew-exec:{id}:budget"),
                format!(
                    "{} reached an execution limit ({c}). Execution {id}.",
                    e.crew_name
                ),
            )
            .await;
        }
    }

    fn drop_grant(&self, token: &str) {
        if let Ok(mut g) = self.grants.lock() {
            g.remove(&digest(token));
        }
    }

    /// Cancel an execution: a running one is stopped (its Engine future is dropped, so the process ends), a queued one never runs.
    ///
    /// # Errors
    /// `NotFound` for an unknown id.
    pub async fn cancel(&self, id: &str) -> Result<String, Refusal> {
        let running = self.grants.lock().ok().and_then(|g| {
            g.values()
                .find(|x| x.ledger == ledger::Ledger::Execution && x.exec_id == id)
                .cloned()
        });
        if let Some(g) = running {
            g.cancel();
            return Ok("cancelling".into());
        }
        CrewExecRepository::cancel_queued(&self.pool, id)
            .await
            .map_err(|_| Refusal("NOT_FOUND"))
    }

    /// True while a running execution has been asked to stop but its runner has not finished yet (in-memory only).
    #[must_use]
    pub fn is_cancelling(&self, id: &str) -> bool {
        self.grants
            .lock()
            .is_ok_and(|g| g.values().any(|x| x.exec_id == id && x.is_cancelled()))
    }

    /// Number of live grants (credentials held in memory); zero when nothing is executing.
    #[must_use]
    pub fn live_grants(&self) -> usize {
        self.grants.lock().map_or(0, |g| g.len())
    }
}
