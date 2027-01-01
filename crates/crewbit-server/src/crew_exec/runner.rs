//! Production Engine runners for `OpenCode` and Codex (#186, Slice 2).
//!
//! Crew Member → Execution Manager → **Engine Runner** → Brain Gateway → configured Brain → configured Model.
//!
//! Each execution gets a private, `0700` runtime root (`<data>/runtime/exec/<execution id>`) that becomes the Engine's
//! `HOME`, XDG directories, temp directory and (Codex) `CODEX_HOME`, so nothing of the owner's global Engine
//! configuration, auth files or credential helpers is read or written. The Engine is started with a *cleared*
//! environment plus a short allowlist; the only secret it receives is the execution-scoped Gateway token, in an
//! environment variable (never argv, never a file). The upstream Brain credential never leaves the Gateway.
//!
//! The Engine runs in its own process group. Whenever the run future ends or is dropped (success, failure, cancel,
//! timeout), the guard kills the whole group and deletes the runtime root. After a server crash, [`sweep_stale`]
//! removes leftovers (and still-running orphans, when they can be positively identified) on the next start.
use super::ledger::Ledger;
use super::{Grant, RunCtx, RunFuture, RunOutcome, Runner};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::AsyncReadExt;

/// Which Engine a [`ProcessRunner`] drives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    OpenCode,
    Codex,
}
impl Kind {
    #[must_use]
    pub const fn binary(self) -> &'static str {
        match self {
            Self::OpenCode => "opencode",
            Self::Codex => "codex",
        }
    }
    #[must_use]
    pub const fn engine_kind(self) -> &'static str {
        match self {
            Self::OpenCode => "open_code",
            Self::Codex => "codex",
        }
    }
}

/// Name of the environment variable that carries the execution token.
pub const TOKEN_ENV: &str = "CREWBIT_EXEC_TOKEN";
/// macOS Seatbelt executor used for the Project Discovery planning-only boundary (#226).
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Whether macOS Seatbelt can be used on this host.
fn seatbelt_available() -> bool {
    cfg!(target_os = "macos")
        && std::fs::metadata(SANDBOX_EXEC)
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
/// Whether Crew runs are held inside an OS boundary on this host: Seatbelt on macOS, Landlock on Linux.
#[must_use]
pub fn run_boundary_available() -> bool {
    #[cfg(target_os = "linux")]
    return super::landlock_run::available();
    #[cfg(not(target_os = "linux"))]
    seatbelt_available()
}
/// Whether this host can hold a Project Discovery turn to planning only: the same mechanisms as a Crew run, with a
/// stricter rule set. Every other host fails closed.
#[must_use]
pub fn planning_boundary_available() -> bool {
    run_boundary_available()
}
/// Provider id the Engine sees; it is the Gateway, never a real provider.
const PROVIDER: &str = "crewbit";
const OUTPUT_CAP: usize = 16 * 1024;
const STDERR_CAP: usize = 4 * 1024;
const LINE_CAP: usize = 256 * 1024;
/// How many times a running execution records the output it has so far.
const PARTIAL_OUTPUTS: usize = 40;
/// Output the Engine has produced and not yet recorded, with its truncation flag.
type Progress = std::sync::Arc<std::sync::Mutex<Option<(String, bool)>>>;

/// The per-execution directory layout, all below one private root.
#[derive(Clone, Debug)]
pub struct Layout {
    pub root: PathBuf,
}
impl Layout {
    #[must_use]
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }
    #[must_use]
    pub fn config(&self) -> PathBuf {
        self.root.join("xdg/config")
    }
    #[must_use]
    pub fn data(&self) -> PathBuf {
        self.root.join("xdg/data")
    }
    #[must_use]
    pub fn cache(&self) -> PathBuf {
        self.root.join("xdg/cache")
    }
    #[must_use]
    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
    #[must_use]
    pub fn codex(&self) -> PathBuf {
        self.root.join("codex")
    }
    fn dirs(&self) -> [PathBuf; 6] {
        [
            self.home(),
            self.config(),
            self.data(),
            self.cache(),
            self.tmp(),
            self.codex(),
        ]
    }
}

/// `<data>/runtime/exec`.
#[must_use]
pub fn exec_root(data_dir: &Path) -> PathBuf {
    data_dir.join("runtime").join("exec")
}

fn private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(p)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

/// `OpenCode` inline configuration: one provider (the Gateway) and one model alias; every other provider disabled.
#[must_use]
pub fn opencode_config(gateway_base: &str, protocol: &str) -> Value {
    let npm = if protocol == "anthropic" {
        "@ai-sdk/anthropic"
    } else {
        "@ai-sdk/openai-compatible"
    };
    json!({
        "$schema": "https://opencode.ai/config.json",
        "model": format!("{PROVIDER}/{}", super::ALIAS_MODEL),
        "small_model": format!("{PROVIDER}/{}", super::ALIAS_MODEL),
        "enabled_providers": [PROVIDER],
        "autoupdate": false,
        "share": "disabled",
        // Every native tool is removed (observed: the Model is offered only the Crewbit MCP tools); `crewbit_*` stays.
        "permission": {"*": "deny", "crewbit_*": "allow"},
        "mcp": {PROVIDER: {
            "type": "remote",
            "url": format!("{gateway_base}/mcp"),
            "enabled": true,
            "headers": {"Authorization": format!("Bearer {{env:{TOKEN_ENV}}}")}
        }},
        "provider": {PROVIDER: {
            "npm": npm,
            "name": "Crewbit Gateway",
            "options": {"baseURL": gateway_base, "apiKey": format!("{{env:{TOKEN_ENV}}}")},
            "models": {super::ALIAS_MODEL: {"name": "Assigned"}}
        }}
    })
}

fn seatbelt_path(p: &Path) -> String {
    let escaped = p
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// macOS Seatbelt profile for discovery.
///
/// Engine may execute only its own binary, read system libraries and its private runtime root, write only that root
/// and `/dev/null`, and use loopback networking only. Local credentials, global Engine configuration, other
/// projects, shell helpers and external network are denied.
///
/// Loopback is not limited to Gateway port because `OpenCode` `run --standalone` starts a helper on a dynamic port.
/// Any loopback host remains reachable while external network is blocked.
#[must_use]
pub fn planning_profile(bin: &Path, root: &Path) -> String {
    let b = seatbelt_path(bin);
    let r = seatbelt_path(root);
    format!(
        "(version 1)\n(deny default)\n(allow process-exec (literal {b}))\n(allow process-fork)\n(allow mach*)\n(allow sysctl-read)\n(allow file-read* (literal \"/\") (subpath \"/usr\") (subpath \"/bin\") (subpath \"/sbin\") (subpath \"/System\") (subpath \"/Library\") (subpath \"/private/etc\") (subpath \"/private/var/db\") (subpath \"/dev\") (literal {b}) (subpath {r}))\n(allow file-write* (subpath {r}) (literal \"/dev/null\"))\n(allow network-bind (local ip \"localhost:*\"))\n(allow network-inbound (local ip \"localhost:*\"))\n(allow network-outbound (remote ip \"localhost:*\"))\n"
    )
}

/// Code an Engine installation needs to read besides its own binary: the package tree it was installed in and, for a
/// script launcher, its interpreter.
fn install_paths(bin: &Path, search_path: Option<&OsStr>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(root) = bin
        .ancestors()
        .filter(|a| a.file_name().is_some_and(|n| n == "node_modules"))
        .last()
    {
        paths.push(root.to_path_buf());
    }
    let mut head = [0u8; 128];
    let n = std::fs::File::open(bin)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..n]);
    if let Some(line) = text.strip_prefix("#!").and_then(|l| l.lines().next()) {
        let mut words = line.split_whitespace();
        let interpreter = match words.next() {
            Some(env) if env.ends_with("/env") => {
                words.next().and_then(|name| find_binary(name, search_path))
            }
            other => other.map(PathBuf::from),
        };
        if let Some(i) = interpreter.and_then(|i| std::fs::canonicalize(i).ok()) {
            paths.push(i);
        }
    }
    paths
}

/// macOS Seatbelt profile for a Crew run: the discovery boundary, widened by exactly what working on a Project needs.
///
/// Helpers may be started (they inherit the profile) and the Project directory is readable, never writable: native
/// Engine tools are off, and a writable `.git` would reach the server's and the owner's git. Everything else on the
/// host, and the external network, stays closed; the Model is reached through the loopback Gateway only.
#[must_use]
pub fn run_profile(bin: &Path, root: &Path, work: &Path, install: &[PathBuf]) -> String {
    let w = seatbelt_path(work);
    let reads: Vec<String> = ["bin", "lib", "opt", "Cellar", "Caskroom", "share"]
        .iter()
        .map(|d| Path::new("/opt/homebrew").join(d))
        .chain(install.iter().cloned())
        .map(|p| format!("(subpath {})", seatbelt_path(&p)))
        .collect();
    let reads = reads.join(" ");
    format!(
        "{}(allow process-exec)\n(allow file-read-metadata)\n(allow user-preference-read)\n(allow ipc-posix-shm-read*)\n(allow file-read* (subpath {w}) {reads})\n(deny mach-lookup (global-name \"com.apple.SecurityServer\") (global-name \"com.apple.securityd\"))\n",
        planning_profile(bin, root)
    )
}

fn safe_task(task: &str) -> String {
    if task.starts_with('-') {
        format!("Task: {task}")
    } else {
        task.to_owned()
    }
}

/// Command-line arguments (never contain a credential).
#[must_use]
pub fn args(kind: Kind, workdir: &Path, gateway_base: &str, task: &str) -> Vec<OsString> {
    let task = safe_task(task);
    match kind {
        Kind::OpenCode => ["run", "--standalone", "--format", "json", "--model"]
            .iter()
            .map(OsString::from)
            .chain([
                OsString::from(format!("{PROVIDER}/{}", super::ALIAS_MODEL)),
                OsString::from(task),
            ])
            .collect(),
        Kind::Codex => {
            let provider = format!(
                "model_providers.{PROVIDER}={{name=\"Crewbit Gateway\",base_url=\"{gateway_base}\",env_key=\"{TOKEN_ENV}\",wire_api=\"responses\"}}"
            );
            let mut v: Vec<OsString> = [
                "exec",
                "--skip-git-repo-check",
                "--ephemeral",
                "--json",
                "--ignore-user-config",
                "--ignore-rules",
                "-s",
                "read-only",
                "-C",
            ]
            .iter()
            .map(OsString::from)
            .collect();
            v.push(workdir.into());
            for s in [
                "-m",
                super::ALIAS_MODEL,
                "-c",
                &format!("model_provider=\"{PROVIDER}\""),
                "-c",
                &provider,
                "-c",
                &format!(
                    "mcp_servers.{PROVIDER}={{url=\"{gateway_base}/mcp\",bearer_token_env_var=\"{TOKEN_ENV}\"}}"
                ),
                "-c",
                "shell_environment_policy.inherit=\"none\"",
                // No shell, no web search, no sub-agents: the Model is offered only the Crewbit MCP tools plus Codex's inert local
                // helpers (observed: view_image, goal and user-input tools; none can write or run commands).
                "-c",
                "features.shell_tool=false",
                "-c",
                "web_search=\"disabled\"",
                "-c",
                "features.multi_agent=false",
                "--",
                &task,
            ] {
                v.push(s.into());
            }
            v
        }
    }
}

/// The complete environment of the Engine process (nothing else is inherited).
#[must_use]
pub fn env(
    kind: Kind,
    l: &Layout,
    token: &str,
    gateway_base: &str,
    protocol: &str,
    path: Option<&OsStr>,
) -> Vec<(String, OsString)> {
    let mut e: Vec<(String, OsString)> = vec![
        (
            "PATH".into(),
            path.map_or_else(|| "/usr/bin:/bin".into(), OsString::from),
        ),
        ("HOME".into(), l.home().into()),
        ("XDG_CONFIG_HOME".into(), l.config().into()),
        ("XDG_DATA_HOME".into(), l.data().into()),
        ("XDG_CACHE_HOME".into(), l.cache().into()),
        ("TMPDIR".into(), l.tmp().into()),
        ("LANG".into(), "C.UTF-8".into()),
        ("TERM".into(), "dumb".into()),
        ("NO_COLOR".into(), "1".into()),
        (TOKEN_ENV.into(), token.into()),
    ];
    match kind {
        Kind::Codex => e.push(("CODEX_HOME".into(), l.codex().into())),
        Kind::OpenCode => {
            e.push((
                "OPENCODE_CONFIG_CONTENT".into(),
                opencode_config(gateway_base, protocol).to_string().into(),
            ));
            for k in [
                "OPENCODE_DISABLE_PROJECT_CONFIG",
                "OPENCODE_CONFIG_PROJECT_DISABLE",
                "OPENCODE_DISABLE_MODELS_FETCH",
                "OPENCODE_DISABLE_AUTOUPDATE",
                "OPENCODE_DISABLE_CLAUDE_CODE",
                "OPENCODE_DISABLE_FREE_MODELS",
                "OPENCODE_DISABLE_FILEWATCHER",
            ] {
                e.push((k.into(), "1".into()));
            }
        }
    }
    e
}

/// Locate an executable in an explicit search path.
#[must_use]
pub fn find_binary(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .map(|d| d.join(name))
        .find(|p| {
            p.is_file() && std::fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
}

fn kill_group(pgid: u32) {
    // `unsafe` is forbidden in this workspace, so signal the whole group through kill(1).
    let _ = std::process::Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{pgid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Ends the Engine's whole process group and deletes the runtime root on every exit path (also when dropped mid-run).
struct Cleanup {
    pgid: Option<u32>,
    root: PathBuf,
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(p) = self.pgid {
            kill_group(p);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn started_at(pid: u32) -> Option<String> {
    let o = std::process::Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).trim().to_owned();
    (o.status.success() && !t.is_empty()).then_some(t)
}

/// Remember an Engine process group so a later server start can recognise it again: the id plus the process start time.
pub fn record_group(root: &Path, pid: u32) {
    let body = started_at(pid).map_or_else(|| pid.to_string(), |t| format!("{pid}\n{t}"));
    let _ = std::fs::write(root.join("pgid"), body);
}

/// Removes execution roots left by a previous server process (crash/restart).
///
/// A recorded process group is killed only when a process with that id exists *and* its start time equals the recorded
/// one, so an unrelated process that reused the id is never touched. Returns the number of roots removed.
#[must_use]
pub fn sweep_stale(data_dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(exec_root(data_dir)) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        let root = e.path();
        let rec = std::fs::read_to_string(root.join("pgid")).unwrap_or_default();
        let mut l = rec.lines();
        if let (Some(pid), Some(when)) = (
            l.next().and_then(|s| s.trim().parse::<u32>().ok()),
            l.next(),
        ) && started_at(pid).is_some_and(|t| t == when.trim())
        {
            kill_group(pid);
        }
        if std::fs::remove_dir_all(&root).is_ok() {
            n += 1;
        }
    }
    n
}

/// Bounded line collector: keeps only a capped excerpt and never an unbounded line.
#[derive(Default)]
struct Out {
    text: String,
    overflowed: bool,
    parsed: bool,
}
impl Out {
    fn push(&mut self, s: &str) {
        if self.text.len() >= OUTPUT_CAP {
            self.overflowed = true;
            return;
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let room = OUTPUT_CAP - self.text.len();
        let cut = s
            .char_indices()
            .map(|(i, _)| i)
            .take_while(|i| *i <= room)
            .last()
            .unwrap_or(0);
        self.text
            .push_str(&s[..if s.len() <= room { s.len() } else { cut }]);
    }
    fn line(&mut self, kind: Kind, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let text = match kind {
            Kind::OpenCode => (v["type"] == "text")
                .then(|| v["part"]["text"].as_str().or_else(|| v["text"].as_str()))
                .flatten(),
            Kind::Codex => (v["type"] == "item.completed" && v["item"]["type"] == "agent_message")
                .then(|| v["item"]["text"].as_str())
                .flatten(),
        };
        if let Some(t) = text {
            self.parsed = true;
            self.push(t);
        }
    }
}

async fn read_lines<R: tokio::io::AsyncRead + Unpin>(mut r: R, mut on_line: impl FnMut(&str)) {
    let (mut buf, mut cur, mut skip) = ([0u8; 8192], Vec::<u8>::new(), false);
    while let Ok(n) = r.read(&mut buf).await {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' {
                if !skip {
                    on_line(&String::from_utf8_lossy(&cur));
                }
                cur.clear();
                skip = false;
            } else if !skip {
                if cur.len() >= LINE_CAP {
                    skip = true;
                    cur.clear();
                } else {
                    cur.push(b);
                }
            }
        }
    }
    if !skip && !cur.is_empty() {
        on_line(&String::from_utf8_lossy(&cur));
    }
}

fn redact(s: &str, token: &str) -> String {
    s.replace(token, "[redacted]")
}

/// Where one run lives on disk, and the port of its helper server.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
struct RunPaths<'a> {
    bin: &'a Path,
    layout: &'a Layout,
    work: &'a Path,
    helper_port: Option<u16>,
    planning: bool,
}

/// Drives one Engine binary as a short-lived child process through the Brain Gateway.
pub struct ProcessRunner {
    kind: Kind,
    pool: SqlitePool,
    data_dir: PathBuf,
    search_path: Option<OsString>,
    binary: Option<PathBuf>,
}
impl ProcessRunner {
    #[must_use]
    pub const fn new(
        kind: Kind,
        pool: SqlitePool,
        data_dir: PathBuf,
        search_path: Option<OsString>,
    ) -> Self {
        Self {
            kind,
            pool,
            data_dir,
            search_path,
            binary: None,
        }
    }
    /// Use an explicit executable instead of searching (regression tests drive fixture engines this way).
    #[must_use]
    pub fn with_binary(mut self, b: PathBuf) -> Self {
        self.binary = Some(b);
        self
    }

    async fn workdir(&self, project_id: &str) -> Option<PathBuf> {
        let rel: String = sqlx::query_scalar("SELECT storage_relpath FROM projects WHERE id=?")
            .bind(project_id)
            .fetch_optional(&self.pool)
            .await
            .ok()??;
        let base = std::fs::canonicalize(&self.data_dir).ok()?;
        let dir = std::fs::canonicalize(self.data_dir.join(rel)).ok()?;
        (dir.starts_with(&base) && dir.is_dir()).then_some(dir)
    }

    async fn event(&self, g: &Grant, kind: &'static str, d: Value) {
        let _ = g.ledger.event(&self.pool, &g.exec_id, kind, &d).await;
    }

    /// Wait for the Engine, recording the output of each step it completes (at most once a second) so the owner can
    /// follow a running execution.
    async fn wait_reporting(
        &self,
        g: &Grant,
        child: &mut tokio::process::Child,
        progress: &Progress,
        token: &str,
    ) -> std::io::Result<std::process::ExitStatus> {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut recorded = 0;
        loop {
            tokio::select! {
                status = child.wait() => return status,
                _ = tick.tick(), if recorded < PARTIAL_OUTPUTS => {
                    let next = progress.lock().ok().and_then(|mut p| p.take());
                    if let Some((text, truncated)) = next {
                        recorded += 1;
                        let detail = json!({"excerpt": redact(&text, token), "truncated": truncated, "partial": true});
                        self.event(g, "engine_output", detail).await;
                    }
                }
            }
        }
    }

    /// Start the Engine inside the Linux boundary. `OpenCode` normally picks a random port for its private server,
    /// which a port-based boundary cannot allow, so here the server is started on a port chosen by Crewbit (with a
    /// password of its own) and the Engine connects to it. Both share one process group.
    #[cfg(target_os = "linux")]
    async fn spawn_landlocked(
        &self,
        ctx: &RunCtx,
        cmd: &mut tokio::process::Command,
        at: &RunPaths<'_>,
        cleanup: &mut Cleanup,
    ) -> std::io::Result<tokio::process::Child> {
        use super::landlock_run::{Rules, spawn};
        let no_boundary = || std::io::Error::other("no boundary for this run");
        let gateway_port = ctx
            .gateway_base
            .split('/')
            .nth(2)
            .and_then(|host| host.rsplit(':').next())
            .and_then(|p| p.parse().ok())
            .ok_or_else(no_boundary)?;
        let RunPaths {
            bin,
            layout,
            work: workdir,
            helper_port,
            planning,
        } = *at;
        if self.kind == Kind::OpenCode && helper_port.is_none() {
            return Err(no_boundary());
        }
        let canon_bin = std::fs::canonicalize(bin)?;
        let install = install_paths(&canon_bin, self.search_path.as_deref());
        let rules = Rules {
            root: &layout.root,
            work: workdir,
            bin: &canon_bin,
            install: &install,
            gateway_port,
            helper_port,
            planning,
        };
        let Some(port) = helper_port else {
            return spawn(cmd, &rules);
        };
        let password = uuid::Uuid::new_v4().simple().to_string();
        let mut server = tokio::process::Command::new(bin);
        server
            .args(["serve", "--hostname", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .env_clear()
            .envs(env(
                self.kind,
                layout,
                &ctx.token,
                &ctx.gateway_base,
                ctx.protocol,
                self.search_path.as_deref(),
            ))
            .env("OPENCODE_PASSWORD", &password)
            .current_dir(workdir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .process_group(0);
        let mut server = spawn(&mut server, &rules)?;
        let group = server.id().ok_or_else(no_boundary)?;
        cleanup.pgid = Some(group);
        // the server stays until the group is killed; wait (bounded) until it listens
        let mut listening = false;
        for _ in 0..300 {
            if server.try_wait()?.is_some() {
                break;
            }
            if tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
            {
                listening = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        if !listening {
            return Err(std::io::Error::other("the Engine server did not start"));
        }
        tokio::spawn(async move {
            let _ = server.wait().await;
        });
        cmd.env("OPENCODE_PASSWORD", &password)
            .process_group(i32::try_from(group).map_err(|_| no_boundary())?);
        spawn(cmd, &rules)
    }

    #[allow(clippy::too_many_lines)]
    async fn execute(&self, ctx: RunCtx) -> RunOutcome {
        let id = ctx.exec.id.clone();
        let discovery = ctx.grant.ledger == Ledger::Discovery;
        if discovery && !planning_boundary_available() {
            self.event(
                &ctx.grant,
                "engine_start_refused",
                json!({"code":"ENGINE_PLANNING_BOUNDARY_UNVERIFIED"}),
            )
            .await;
            return RunOutcome::Failed("ENGINE_PLANNING_BOUNDARY_UNVERIFIED");
        }
        if self.kind == Kind::Codex && ctx.protocol != "openai" {
            self.event(&ctx.grant, "engine_start_refused", json!({"code":"ENGINE_BRAIN_PROTOCOL_UNSUPPORTED","reason":"Codex speaks the OpenAI Responses API; the assigned Brain uses another API."})).await;
            return RunOutcome::Failed("ENGINE_BRAIN_PROTOCOL_UNSUPPORTED");
        }
        let Some(bin) = self
            .binary
            .clone()
            .or_else(|| find_binary(self.kind.binary(), self.search_path.as_deref()))
        else {
            self.event(
                &ctx.grant,
                "engine_start_refused",
                json!({"code":"ENGINE_BINARY_NOT_FOUND"}),
            )
            .await;
            return RunOutcome::Failed("ENGINE_BINARY_NOT_FOUND");
        };
        let mut layout = Layout {
            root: exec_root(&self.data_dir).join(&id),
        };
        // A discovery turn has no Project: the Engine works in an empty private directory of its own.
        let workdir = if discovery {
            let empty = layout.root.join("work");
            private_dir(&empty).ok().map(|()| empty)
        } else {
            self.workdir(&ctx.exec.project_id).await
        };
        let Some(mut workdir) = workdir else {
            self.event(
                &ctx.grant,
                "engine_start_refused",
                json!({"code":"PROJECT_DIR_UNAVAILABLE"}),
            )
            .await;
            return RunOutcome::Failed("PROJECT_DIR_UNAVAILABLE");
        };
        let mut cleanup = Cleanup {
            pgid: None,
            root: layout.root.clone(),
        };
        if layout
            .dirs()
            .iter()
            .try_for_each(|d| private_dir(d))
            .is_err()
        {
            return RunOutcome::Failed("EXEC_DIR_UNAVAILABLE");
        }
        let confined = run_boundary_available();
        let seatbelt = seatbelt_available();
        let boundary = if seatbelt {
            "macos_seatbelt"
        } else if confined {
            "linux_landlock"
        } else {
            "none"
        };
        if confined {
            // The OS sandbox matches canonical paths: /var/folders is a symlink to /private/var/folders on macOS.
            // Hand every Engine path (workdir, HOME, TMPDIR, profile) in canonical form so the allowlist is usable
            // without widening it to the symlink target's parent.
            let Ok(canon_root) = std::fs::canonicalize(&layout.root) else {
                return RunOutcome::Failed("EXEC_DIR_UNAVAILABLE");
            };
            let Ok(canon_work) = std::fs::canonicalize(&workdir) else {
                return RunOutcome::Failed("EXEC_DIR_UNAVAILABLE");
            };
            cleanup.root.clone_from(&canon_root);
            layout = Layout { root: canon_root };
            workdir = canon_work;
        }
        let envs = env(
            self.kind,
            &layout,
            &ctx.token,
            &ctx.gateway_base,
            ctx.protocol,
            self.search_path.as_deref(),
        );
        let mut engine_args = args(self.kind, &workdir, &ctx.gateway_base, &ctx.task);
        // Linux: `OpenCode` connects to a server Crewbit starts on a known port (see `spawn_landlocked`)
        let helper_port = if cfg!(target_os = "linux") && confined && self.kind == Kind::OpenCode {
            std::net::TcpListener::bind(("127.0.0.1", 0))
                .and_then(|l| l.local_addr())
                .ok()
                .map(|a| a.port())
        } else {
            None
        };
        if let Some(port) = helper_port
            && let Some(i) = engine_args.iter().position(|a| a == "--standalone")
        {
            let url = format!("http://127.0.0.1:{port}");
            engine_args.splice(i..=i, ["--server".into(), OsString::from(url)]);
        }
        let mut cmd = if seatbelt {
            let Ok(canon_bin) = std::fs::canonicalize(&bin) else {
                self.event(
                    &ctx.grant,
                    "engine_start_refused",
                    json!({"code":"ENGINE_PLANNING_BOUNDARY_UNVERIFIED"}),
                )
                .await;
                return RunOutcome::Failed("ENGINE_PLANNING_BOUNDARY_UNVERIFIED");
            };
            let profile = layout.root.join("engine.sb");
            let rules = if discovery {
                planning_profile(&canon_bin, &layout.root)
            } else {
                let install = install_paths(&canon_bin, self.search_path.as_deref());
                run_profile(&canon_bin, &layout.root, &workdir, &install)
            };
            if std::fs::write(&profile, rules).is_err()
                || std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o600))
                    .is_err()
            {
                return RunOutcome::Failed("EXEC_DIR_UNAVAILABLE");
            }
            let mut c = tokio::process::Command::new(SANDBOX_EXEC);
            c.arg("-f").arg(&profile).arg(&canon_bin).args(&engine_args);
            c
        } else {
            let mut c = tokio::process::Command::new(&bin);
            c.args(&engine_args);
            c
        };
        cmd.env_clear()
            .envs(envs)
            .current_dir(&workdir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .process_group(0);
        #[cfg(not(target_os = "linux"))]
        let _ = helper_port;
        #[cfg(target_os = "linux")]
        let spawned = if confined {
            let at = RunPaths {
                bin: &bin,
                layout: &layout,
                work: &workdir,
                helper_port,
                planning: discovery,
            };
            self.spawn_landlocked(&ctx, &mut cmd, &at, &mut cleanup)
                .await
        } else {
            cmd.spawn()
        };
        #[cfg(not(target_os = "linux"))]
        let spawned = cmd.spawn();
        let Ok(mut child) = spawned else {
            self.event(
                &ctx.grant,
                "engine_start_failed",
                json!({"code":"ENGINE_START_FAILED"}),
            )
            .await;
            return RunOutcome::Failed("ENGINE_START_FAILED");
        };
        if cleanup.pgid.is_none() {
            cleanup.pgid = child.id();
        }
        if let Some(p) = cleanup.pgid {
            record_group(&layout.root, p);
        }
        self.event(
            &ctx.grant,
            "engine_started",
            json!({
                "engine_kind": self.kind.engine_kind(),
                "working_dir": if discovery { "discovery_private" } else { "project" },
                "process_group": true,
                "planning_boundary": boundary,
            }),
        )
        .await;
        let (Some(so), Some(se)) = (child.stdout.take(), child.stderr.take()) else {
            return RunOutcome::Failed("ENGINE_START_FAILED");
        };
        let token = ctx.token.clone();
        let kind = self.kind;
        let progress = Progress::default();
        // Discovery text is the conversation itself and is never written to the event log.
        let shared = (!discovery).then(|| progress.clone());
        let out = tokio::spawn(async move {
            let mut o = Out::default();
            let mut raw = Out::default();
            read_lines(so, |l| {
                let before = o.text.len();
                o.line(kind, l);
                raw.push(l);
                if o.text.len() != before
                    && let Some(shared) = &shared
                    && let Ok(mut p) = shared.lock()
                {
                    *p = Some((o.text.clone(), o.overflowed));
                }
            })
            .await;
            if o.parsed { o } else { raw }
        });
        let err = tokio::spawn(async move {
            let mut s = String::new();
            read_lines(se, |l| {
                if s.len() < STDERR_CAP {
                    s.push_str(l);
                    s.push('\n');
                }
            })
            .await;
            s
        });
        let status = self
            .wait_reporting(&ctx.grant, &mut child, &progress, &token)
            .await;
        // The Engine may have left helpers behind; end the whole group before collecting.
        if let Some(p) = cleanup.pgid {
            kill_group(p);
        }
        let (out, err) = (out.await.unwrap_or_default(), err.await.unwrap_or_default());
        let ok = status.as_ref().is_ok_and(std::process::ExitStatus::success);
        // Discovery text is the conversation itself: it is handed back to be stored as a message, never logged.
        if discovery && ok && out.parsed {
            ctx.grant.set_reply(redact(&out.text, &token));
        }
        let excerpt = if discovery {
            String::new()
        } else {
            redact(&out.text, &token)
        };
        self.event(
            &ctx.grant,
            "engine_output",
            json!({"excerpt": excerpt, "truncated": out.overflowed}),
        )
        .await;
        if ok {
            self.event(&ctx.grant, "engine_exited", json!({"success":true}))
                .await;
            RunOutcome::Completed
        } else {
            let code = status.ok().and_then(|s| s.code());
            self.event(&ctx.grant, "engine_exited", json!({"success":false,"exit_code":code,"stderr_tail": if discovery { String::new() } else { redact(err.trim_end(), &token) }})).await;
            RunOutcome::Failed("ENGINE_EXIT_NONZERO")
        }
    }
}

impl Runner for ProcessRunner {
    fn run(&self, ctx: RunCtx) -> RunFuture {
        let me = Self {
            kind: self.kind,
            pool: self.pool.clone(),
            data_dir: self.data_dir.clone(),
            search_path: self.search_path.clone(),
            binary: self.binary.clone(),
        };
        Box::pin(async move { me.execute(ctx).await })
    }

    fn confined(&self) -> bool {
        run_boundary_available()
    }
    fn planning_boundary(&self) -> bool {
        planning_boundary_available()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout {
            root: PathBuf::from("/tmp/x/exec/e1"),
        }
    }

    #[test]
    #[allow(clippy::literal_string_with_formatting_args)]
    fn opencode_config_has_gateway_only_and_no_secret() {
        let c = opencode_config("http://127.0.0.1:8080/gateway/v1", "openai");
        assert_eq!(c["enabled_providers"], json!(["crewbit"]));
        assert_eq!(
            c["permission"],
            json!({"*": "deny", "crewbit_*": "allow"}),
            "every native tool is denied"
        );
        assert_eq!(
            c["mcp"]["crewbit"]["url"],
            "http://127.0.0.1:8080/gateway/v1/mcp"
        );
        assert_eq!(
            c["mcp"]["crewbit"]["headers"]["Authorization"],
            "Bearer {env:CREWBIT_EXEC_TOKEN}"
        );
        assert_eq!(
            c["provider"]["crewbit"]["options"]["baseURL"],
            "http://127.0.0.1:8080/gateway/v1"
        );
        assert_eq!(
            c["provider"]["crewbit"]["options"]["apiKey"],
            "{env:CREWBIT_EXEC_TOKEN}"
        );
        assert_eq!(c["provider"].as_object().map(serde_json::Map::len), Some(1));
        assert_eq!(
            opencode_config("b", "anthropic")["provider"]["crewbit"]["npm"],
            "@ai-sdk/anthropic"
        );
    }

    #[test]
    fn args_never_carry_the_token_and_pin_the_alias() {
        for k in [Kind::OpenCode, Kind::Codex] {
            let a: Vec<String> = args(k, Path::new("/w"), "http://127.0.0.1:1/gateway/v1", "do it")
                .iter()
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            let j = a.join(" ");
            assert!(!j.contains("cbx_") && !j.contains("sk-"), "{j}");
            assert!(j.contains("crewbit-assigned"));
        }
        let codex: Vec<String> = args(Kind::Codex, Path::new("/w"), "http://x/v1", "t")
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(codex.iter().any(|s| s.contains("wire_api=\"responses\"")));
        for flag in [
            "features.shell_tool=false",
            "web_search=\"disabled\"",
            "features.multi_agent=false",
        ] {
            assert!(codex.iter().any(|s| s == flag), "{flag}");
        }
        assert!(codex.iter().any(|s| s.contains("mcp_servers.crewbit=")
            && s.contains("bearer_token_env_var=\"CREWBIT_EXEC_TOKEN\"")));
        assert!(codex.windows(2).any(|w| w == ["-s", "read-only"]));
        let o: Vec<String> = args(Kind::OpenCode, Path::new("/w"), "b", "-rm")
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(o.contains(&"--standalone".to_owned()));
        assert_eq!(o.last().map(String::as_str), Some("Task: -rm"));
    }

    #[test]
    fn environment_is_an_allowlist_rooted_in_the_execution_dir() {
        let l = layout();
        for k in [Kind::OpenCode, Kind::Codex] {
            let e = env(
                k,
                &l,
                "cbx_tok",
                "http://127.0.0.1:1/gateway/v1",
                "openai",
                Some(OsStr::new("/usr/bin")),
            );
            let names: Vec<&str> = e.iter().map(|(k, _)| k.as_str()).collect();
            for forbidden in [
                "OPENAI_API_KEY",
                "ANTHROPIC_API_KEY",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "OPENAI_BASE_URL",
                "CODEX_API_KEY",
                "SSH_AUTH_SOCK",
                "GITHUB_TOKEN",
                "GH_TOKEN",
            ] {
                assert!(!names.contains(&forbidden));
            }
            let get = |n: &str| {
                e.iter()
                    .find(|(k, _)| k == n)
                    .map(|(_, v)| v.to_string_lossy().into_owned())
            };
            assert_eq!(get("HOME").as_deref(), Some("/tmp/x/exec/e1/home"));
            assert!(get("XDG_CONFIG_HOME").is_some_and(|v| v.starts_with("/tmp/x/exec/e1")));
            assert_eq!(get(TOKEN_ENV).as_deref(), Some("cbx_tok"));
            // The token appears exactly once, under its own variable.
            assert_eq!(
                e.iter()
                    .filter(|(_, v)| v.to_string_lossy().contains("cbx_tok"))
                    .count(),
                1
            );
            if k == Kind::Codex {
                assert!(get("CODEX_HOME").is_some_and(|v| v.starts_with("/tmp/x/exec/e1")));
            } else {
                assert_eq!(get("OPENCODE_DISABLE_PROJECT_CONFIG").as_deref(), Some("1"));
                assert!(
                    !get("OPENCODE_CONFIG_CONTENT")
                        .unwrap_or_default()
                        .contains("cbx_tok")
                );
            }
        }
    }

    #[test]
    fn output_is_bounded_and_extracted_per_engine() {
        let mut o = Out::default();
        o.line(Kind::OpenCode, r#"{"type":"text","part":{"text":"hello"}}"#);
        o.line(
            Kind::Codex,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"hi"}}"#,
        );
        assert!(o.parsed);
        assert_eq!(o.text, "hello\nhi");
        let mut big = Out::default();
        for _ in 0..10_000 {
            big.push(&"x".repeat(100));
        }
        assert!(big.text.len() <= OUTPUT_CAP && big.overflowed);
        assert_eq!(redact("a cbx_t b", "cbx_t"), "a [redacted] b");
    }

    #[test]
    fn planning_profile_declares_deny_default_and_a_narrow_allowlist() {
        let p = planning_profile(Path::new("/opt/x/opencode"), Path::new("/tmp/run/e1"));
        for needed in [
            "(version 1)",
            "(deny default)",
            "(allow process-exec (literal \"/opt/x/opencode\"))",
            "(allow file-read*",
            "(subpath \"/tmp/run/e1\")",
            "(allow file-write* (subpath \"/tmp/run/e1\")",
            "(allow network-outbound (remote ip \"localhost:*\"))",
        ] {
            assert!(p.contains(needed), "{needed}");
        }
        assert!(!p.contains("(allow default)"));
        assert!(!p.contains("(allow file-read* (subpath \"/\"))"));
        assert!(!p.contains("(allow network-outbound (remote ip \"*:*\"))"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn planning_profile_enforces_process_isolation_at_the_os_level() {
        if !planning_boundary_available() {
            eprintln!("SKIP: {SANDBOX_EXEC} unavailable");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let tmp_root = std::fs::canonicalize(tmp.path()).unwrap();
        let root = tmp_root.join("run");
        std::fs::create_dir_all(&root).unwrap();
        let outside_secret = tmp_root.join("outside-secret.txt");
        std::fs::write(&outside_secret, "secret-outside-runtime").unwrap();
        let outside_write = tmp_root.join("outside-write.txt");
        // Global Engine configuration, credentials, and an unrelated Project repository all live outside the runtime root.
        let global_config = tmp_root.join("opencode-config.json");
        std::fs::write(&global_config, "{\"api_key\":\"global-engine-credential\"}").unwrap();
        let credentials = tmp_root.join("credentials.json");
        std::fs::write(&credentials, "{\"provider\":\"secret\"}").unwrap();
        let unrelated_project = tmp_root.join("unrelated-project");
        std::fs::create_dir_all(&unrelated_project).unwrap();
        let unrelated_file = unrelated_project.join("README.md");
        std::fs::write(&unrelated_file, "private-project-content").unwrap();
        let run_with = |allowed_bin: &str, exec_bin: &str, args: &[&str]| {
            let allowed = std::fs::canonicalize(allowed_bin).unwrap();
            let exec = std::fs::canonicalize(exec_bin).unwrap();
            let canon_root = std::fs::canonicalize(&root).unwrap();
            let profile = root.join("planning.sb");
            std::fs::write(&profile, planning_profile(&allowed, &canon_root)).unwrap();
            std::process::Command::new(SANDBOX_EXEC)
                .arg("-f")
                .arg(&profile)
                .arg(&exec)
                .args(args)
                .output()
                .unwrap()
        };
        let run = |bin: &str, args: &[&str]| run_with(bin, bin, args);
        // Reading a file outside the runtime root is denied by the OS sandbox.
        let out = run("/bin/cat", &[outside_secret.to_str().unwrap()]);
        assert!(!out.status.success(), "outside read unexpectedly succeeded");
        assert!(String::from_utf8_lossy(&out.stderr).contains("Operation not permitted"));
        // Writing outside the runtime root is denied.
        let out = run("/usr/bin/touch", &[outside_write.to_str().unwrap()]);
        assert!(
            !out.status.success(),
            "outside write unexpectedly succeeded"
        );
        assert!(!outside_write.exists());
        // Global Engine configuration and credential files are unreadable.
        for path in [&global_config, &credentials] {
            let out = run("/bin/cat", &[path.to_str().unwrap()]);
            assert!(!out.status.success(), "credential path read: {path:?}");
            assert_eq!(out.stdout, b"");
        }
        // An unrelated Project repository outside the runtime root cannot be read or listed.
        let out = run("/bin/cat", &[unrelated_file.to_str().unwrap()]);
        assert!(!out.status.success(), "unrelated project read");
        assert_eq!(out.stdout, b"");
        let out = run("/bin/ls", &[unrelated_project.to_str().unwrap()]);
        assert!(!out.status.success(), "unrelated project listing");
        // External network is denied at the OS level; only loopback is allowed by the profile.
        if std::path::Path::new("/usr/bin/nc").is_file() {
            let out = run_with("/usr/bin/nc", "/usr/bin/nc", &["-w", "1", "1.1.1.1", "80"]);
            assert!(
                !out.status.success(),
                "external network unexpectedly allowed"
            );
        }
        // The runtime root remains writable and readable for the one allowed binary.
        let inside = root.join("inside.txt");
        std::fs::write(&inside, "ok").unwrap();
        let out = run("/bin/cat", &[inside.to_str().unwrap()]);
        assert!(
            out.status.success(),
            "inside read failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, b"ok");
        // Executing any other program is denied: the profile allows exactly one canonical binary.
        let out = run_with("/bin/cat", "/bin/sh", &["-c", "echo escaped"]);
        assert!(!out.status.success(), "other binary unexpectedly executed");
        assert_eq!(out.stdout, b"");
    }

    #[test]
    fn runtime_dirs_are_private_and_sweep_removes_stale_roots() {
        let d = std::env::temp_dir().join(format!("cb-sweep-{}", std::process::id()));
        let l = Layout {
            root: exec_root(&d).join("old"),
        };
        for p in l.dirs() {
            private_dir(&p).unwrap();
            assert_eq!(
                std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        assert_eq!(sweep_stale(&d), 1);
        assert!(!l.root.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
