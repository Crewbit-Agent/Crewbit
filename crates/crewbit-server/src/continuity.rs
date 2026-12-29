//! Task continuity checks that need the local file system (#207, Slice 3b): artifact integrity, repository state and the
//! pre-dispatch revalidation. Everything is local, read-only and bounded: no Engine, no provider, no network, no `git`
//! process. Evidence is only ever *read*; nothing here writes into a project directory.
#![allow(
    clippy::too_long_first_doc_paragraph,
    clippy::missing_errors_doc,
    clippy::too_many_lines,
    clippy::option_if_let_else
)]
use crewbit_store::repo::task_progress::{ArtifactRef, Progress, TaskProgressRepository};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Largest artifact whose content is hashed. Bigger files are recorded as unverifiable, never silently trusted.
pub const MAX_ARTIFACT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactState {
    Ok,
    Missing,
    Modified,
    /// Not checkable here (too large, not a regular file, or outside the project storage).
    Unverifiable,
}
impl ArtifactState {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Modified => "modified",
            Self::Unverifiable => "unverifiable",
        }
    }
}

/// The project's storage directory, resolved against the data root. `None` when it does not exist or escapes the root.
pub async fn project_dir(pool: &SqlitePool, data_dir: &Path, project_id: &str) -> Option<PathBuf> {
    let rel: String = sqlx::query_scalar("SELECT storage_relpath FROM projects WHERE id=?")
        .bind(project_id)
        .fetch_optional(pool)
        .await
        .ok()??;
    let base = std::fs::canonicalize(data_dir).ok()?;
    let dir = std::fs::canonicalize(data_dir.join(rel)).ok()?;
    (dir.starts_with(&base) && dir.is_dir()).then_some(dir)
}

/// Digest and size of a file inside `dir`. Symlinks that leave the directory, directories and oversized files are refused.
pub fn fingerprint(dir: &Path, rel: &str) -> Result<(String, u64), ArtifactState> {
    if crewbit_store::repo::task_progress::safe_path(rel).is_err() {
        return Err(ArtifactState::Unverifiable);
    }
    let Ok(path) = std::fs::canonicalize(dir.join(rel)) else {
        return Err(ArtifactState::Missing);
    };
    if !path.starts_with(dir) {
        return Err(ArtifactState::Unverifiable);
    }
    let Ok(meta) = std::fs::metadata(&path) else {
        return Err(ArtifactState::Missing);
    };
    if !meta.is_file() || meta.len() > MAX_ARTIFACT_BYTES {
        return Err(ArtifactState::Unverifiable);
    }
    let Ok(mut f) = std::fs::File::open(&path) else {
        return Err(ArtifactState::Missing);
    };
    let mut h = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => return Err(ArtifactState::Unverifiable),
        }
    }
    let d = h.finalize();
    Ok((
        d.iter().fold(String::new(), |mut s, b| {
            use std::fmt::Write;
            let _ = write!(s, "{b:02x}");
            s
        }),
        meta.len(),
    ))
}

#[must_use]
pub fn check_artifact(dir: &Path, a: &ArtifactRef) -> ArtifactState {
    match fingerprint(dir, &a.path) {
        Err(s) => s,
        Ok((d, _)) => match &a.digest {
            Some(r) if *r == d => ArtifactState::Ok,
            Some(_) => ArtifactState::Modified,
            None => ArtifactState::Unverifiable,
        },
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoState {
    pub branch: Option<String>,
    pub commit: Option<String>,
}

/// Current branch and commit of the repository inside `dir`, read from `.git` without running git. `None` when the
/// directory is not a repository. Uncommitted changes cannot be seen this way and are reported as unknown by callers.
#[must_use]
pub fn repo_state(dir: &Path) -> Option<RepoState> {
    let git = dir.join(".git");
    if !git.is_dir() {
        return None;
    }
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    let head = head.trim();
    if let Some(r) = head.strip_prefix("ref: ") {
        let branch = r.strip_prefix("refs/heads/").map(str::to_owned);
        let commit = std::fs::read_to_string(git.join(r))
            .ok()
            .map(|c| c.trim().to_owned())
            .or_else(|| {
                std::fs::read_to_string(git.join("packed-refs"))
                    .ok()
                    .and_then(|p| {
                        p.lines()
                            .find(|l| l.ends_with(&format!(" {r}")))
                            .and_then(|l| l.split(' ').next())
                            .map(str::to_owned)
                    })
            });
        Some(RepoState { branch, commit })
    } else {
        Some(RepoState {
            branch: None,
            commit: Some(head.to_owned()),
        })
    }
}

/// What the continuation context and the API say about the current state of the recorded evidence.
pub async fn inspect(pool: &SqlitePool, data_dir: Option<&Path>, p: &Progress) -> Value {
    let Some(dir) = (match data_dir {
        Some(d) => project_dir(pool, d, &p.project_id).await,
        None => None,
    }) else {
        return json!({"checked": false, "artifacts": p.artifacts.iter().map(|a| json!({"path": a.path, "state": "unverifiable"})).collect::<Vec<_>>(), "repository": null});
    };
    let artifacts: Vec<Value> = p
        .artifacts
        .iter()
        .map(|a| json!({"path": a.path, "state": check_artifact(&dir, a).as_str(), "step_id": a.step_id}))
        .collect();
    let repo = repo_state(&dir).map(|r| {
        json!({"branch": r.branch, "commit": r.commit, "recorded_branch": p.repo["branch"], "recorded_commit": p.repo["last_commit"],
               "uncommitted_changes": "unknown"})
    });
    json!({"checked": true, "artifacts": artifacts, "repository": repo})
}

/// Revalidate a Task right before it is (re)started. `Err(code)` means: do not continue; the progress was preserved and,
/// where evidence no longer holds, the affected steps were marked stale and the Task now needs the owner.
pub async fn preflight(
    pool: &SqlitePool,
    data_dir: Option<&Path>,
    task_id: &str,
    now: i64,
) -> Result<(), &'static str> {
    let Ok(Some(p)) = TaskProgressRepository::get(pool, task_id).await else {
        return Ok(());
    };
    let has_evidence = !p.artifacts.is_empty()
        || p.repo.get("branch").is_some()
        || p.repo.get("last_commit").is_some()
        || p.repo.get("worktree").is_some();
    if !has_evidence {
        return Ok(());
    }
    let dir = match data_dir {
        Some(d) => project_dir(pool, d, &p.project_id).await,
        None => None,
    };
    let Some(dir) = dir else {
        // A recorded working tree whose directory is gone or inaccessible is a missing worktree, not "unverifiable".
        let code = if p.repo.get("worktree").is_some() {
            "WORKTREE_MISSING"
        } else {
            "CONTINUATION_EVIDENCE_UNVERIFIABLE"
        };
        let _ = TaskProgressRepository::require_review(pool, task_id, code, now).await;
        return Err(code);
    };
    let mut bad: Vec<String> = Vec::new();
    let mut code = "";
    for a in &p.artifacts {
        let state = check_artifact(&dir, a);
        if matches!(state, ArtifactState::Missing | ArtifactState::Modified) {
            code = if state == ArtifactState::Missing {
                "ARTIFACT_MISSING"
            } else {
                "ARTIFACT_MODIFIED"
            };
            if let Some(s) = &a.step_id {
                bad.push(s.clone());
            }
            for s in &p.steps {
                if s.evidence
                    .iter()
                    .any(|e| e.kind == "artifact" && e.reference == a.path)
                {
                    bad.push(s.id.clone());
                }
            }
        }
    }
    if !code.is_empty() {
        bad.sort();
        bad.dedup();
        let _ = TaskProgressRepository::mark_stale(pool, task_id, &bad, code, now).await;
        if bad.is_empty() {
            let _ = TaskProgressRepository::require_review(pool, task_id, code, now).await;
        }
        return Err(code);
    }
    // The working tree captured at the end of the previous execution is the checkpoint's truth: staged, unstaged and
    // untracked changes, conflicts, a detached HEAD, a different repository or branch and a moved commit are all noticed
    // (an unchanged commit SHA is not enough). Nothing is changed here: files are never reset, cleaned, stashed or
    // checked out; the Task simply waits for the owner.
    if let Some(rec) = p.repo.get("worktree").filter(|v| v.is_object()) {
        let verdict = match worktree(&dir).await {
            Ok(Some(now_wt)) => compare_worktree(rec, &now_wt),
            Ok(None) => Some("REPO_UNAVAILABLE"),
            Err(c) => Some(c),
        };
        return match verdict {
            None => Ok(()),
            Some(c) => {
                let _ = TaskProgressRepository::require_review(pool, task_id, c, now).await;
                Err(c)
            }
        };
    }
    if let Some(r) = repo_state(&dir) {
        let moved_branch = p.repo["branch"]
            .as_str()
            .is_some_and(|b| r.branch.as_deref() != Some(b));
        let moved_commit = p.repo["last_commit"].as_str().is_some_and(|c| {
            r.commit
                .as_deref()
                .is_none_or(|a| !a.starts_with(c) && !c.starts_with(a))
        });
        if moved_branch || moved_commit {
            let c = if moved_branch {
                "REPO_BRANCH_CHANGED"
            } else {
                "REPO_CHANGED"
            };
            let _ = TaskProgressRepository::require_review(pool, task_id, c, now).await;
            return Err(c);
        }
    } else if p.repo.get("branch").is_some() {
        let _ =
            TaskProgressRepository::require_review(pool, task_id, "REPO_UNAVAILABLE", now).await;
        return Err("REPO_UNAVAILABLE");
    }
    Ok(())
}

pub struct ContinueRequest {
    pub task_id: String,
    pub crew_id: String,
    pub expected_revision: i64,
    pub acknowledge_side_effects: bool,
    pub max_duration_s: i64,
    pub max_requests: i64,
    pub max_tokens: i64,
}
pub struct Started {
    pub execution_id: String,
    pub revision: i64,
}

/// Owner-requested Continue Task: a NEW Execution for the same unfinished Task, started through the normal Execution
/// Manager, from the latest checkpoint. It is neither Resume (no native Engine session is continued) nor Retry (#205
/// Recovery is never bypassed: eligibility refuses a Task whose failed Execution was not reviewed). One caller wins the
/// atomic claim; every other concurrent request is refused with `TASK_NOT_CLAIMABLE`.
pub async fn continue_task(
    hub: &std::sync::Arc<crate::crew_exec::Hub>,
    r: ContinueRequest,
    now: i64,
) -> Result<Started, &'static str> {
    use crate::crew_exec::{Refusal, StartRequest};
    use crewbit_store::StoreError;
    let pool = &hub.pool;
    let tid = r.task_id.clone();
    let notice = |code: &'static str| {
        let tid = tid.clone();
        async move {
            crate::crew_exec::notify_pool(
                pool,
                "crew.task_continuation_refused",
                "warning",
                &format!("task:{tid}:refused:{code}"),
                format!("Continuing a Task was refused ({code}). Its progress is preserved."),
            )
            .await;
        }
    };
    let elig = match TaskProgressRepository::eligibility(
        pool,
        &r.task_id,
        false,
        r.acknowledge_side_effects,
        now,
    )
    .await
    {
        Ok(e) => e,
        Err(StoreError::NotFound(_)) => return Err("TASK_NOT_FOUND"),
        Err(_) => return Err("INTERNAL"),
    };
    if let Some(code) = elig.code {
        if !matches!(code, "TASK_CLAIMED" | "TASK_COMPLETED" | "TASK_COMPLETE") {
            notice(code).await;
        }
        return Err(code);
    }
    if elig.revision != r.expected_revision && elig.revision != 0 {
        return Err("TASK_PROGRESS_STALE");
    }
    if elig.assignee.as_deref() != Some(r.crew_id.as_str()) {
        return Err("CREW_NOT_ASSIGNED");
    }
    if let Err(code) = preflight(pool, hub.data_dir(), &r.task_id, now).await {
        notice(code).await;
        return Err(code);
    }
    let t: Option<(String, String, Option<String>, String, String, String)> =
        sqlx::query_as("SELECT project_id,title,description,acceptance_json,status,lane FROM roadmap_tasks WHERE id=?")
            .bind(&r.task_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    let Some((project_id, title, desc, acc, prior_status, prior_lane)) = t else {
        return Err("TASK_NOT_FOUND");
    };
    let limits = crewbit_store::repo::crew_exec::Limits {
        max_duration_s: r.max_duration_s,
        max_requests: r.max_requests,
        max_tokens: r.max_tokens,
        max_fallbacks: 0,
    };
    let claim = match TaskProgressRepository::claim_manual(
        pool, &r.task_id, &r.crew_id, &limits, now,
    )
    .await
    {
        Ok(c) => c,
        Err(StoreError::Conflict(code)) if code.starts_with("TASK_BUDGET_") => {
            return Err(crewbit_store::repo::task_progress::static_code(&code));
        }
        Err(StoreError::Conflict(_)) => return Err("TASK_NOT_CLAIMABLE"),
        Err(_) => return Err("INTERNAL"),
    };
    let req = StartRequest {
        crew_id: r.crew_id.clone(),
        project_id,
        task: crate::scheduler::task_text_of(&title, desc.as_deref(), &acc),
        task_ref: Some(r.task_id.clone()),
        limits: crewbit_store::repo::crew_exec::Limits {
            max_duration_s: r.max_duration_s,
            max_requests: r.max_requests,
            max_tokens: r.max_tokens,
            max_fallbacks: 0,
        },
        requested_by: "owner:continue".to_owned(),
        idempotency_key: Some(format!("continue:{}:{}", r.task_id, elig.revision)),
    };
    match hub.start(req).await {
        Ok(exec) => {
            crate::crew_exec::notify_pool(
                pool,
                "crew.task_continued",
                "info",
                &format!("task:{}:continued:{}", r.task_id, exec.id),
                format!(
                    "Execution {} continues an unfinished Task from its last checkpoint.",
                    exec.id
                ),
            )
            .await;
            Ok(Started {
                execution_id: exec.id,
                revision: elig.revision,
            })
        }
        Err(Refusal(code)) => {
            let lane = if prior_status == "ready" {
                "planned"
            } else {
                prior_lane.as_str()
            };
            let _ = TaskProgressRepository::release_manual(
                pool,
                &r.task_id,
                &claim,
                &prior_status,
                lane,
                now,
            )
            .await;
            Err(code)
        }
    }
}

// ------------------------------------------------------------------------------------- working-tree continuity

/// Bounded read-only evidence about a repository working tree. A commit SHA alone does not show that nothing changed:
/// staged, unstaged and untracked files, conflicts and a detached HEAD are captured too, and the content of every
/// changed file is hashed so an edit to an already-dirty file is still noticed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WorkTree {
    /// Hash of the canonical worktree path and the kind of `.git` (directory = main worktree, file = linked worktree).
    pub identity: String,
    /// First root commit of the history: tells a replaced/re-cloned repository from the same one.
    pub root_commit: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub detached: bool,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicts: u32,
    /// SHA-256 over `status code, path, content hash` of every changed or untracked file (bounded, see `truncated`).
    pub fingerprint: String,
    /// More changed files than the bound: the fingerprint covers the first ones only (never treated as "unchanged").
    pub truncated: bool,
}
impl WorkTree {
    #[must_use]
    pub fn to_json(&self, now: i64) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_else(|_| json!({}));
        v["captured_at"] = json!(now);
        v
    }
}

const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const GIT_OUTPUT_CAP: u64 = 512 * 1024;
const MAX_CHANGED: usize = 200;
const MAX_FILE_HASH: u64 = 1024 * 1024;
const MAX_TOTAL_HASH: u64 = 16 * 1024 * 1024;

fn find_git() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
}

/// One read-only git command: explicit argument array, absolute binary, cleared environment (no user or system config,
/// no hooks, no prompts, no optional locks), output and time bounded. Never a shell.
async fn git(git_bin: &Path, dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut cmd = tokio::process::Command::new(git_bin);
    cmd.args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=/dev/null",
        "-C",
    ])
    .arg(dir)
    .args(args)
    .env_clear()
    .env("GIT_CONFIG_NOSYSTEM", "1")
    .env("GIT_CONFIG_GLOBAL", "/dev/null")
    .env("GIT_OPTIONAL_LOCKS", "0")
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("LC_ALL", "C")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .kill_on_drop(true);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let read = async {
        let mut buf = Vec::new();
        (&mut out)
            .take(GIT_OUTPUT_CAP)
            .read_to_end(&mut buf)
            .await
            .ok()?;
        let st = child.wait().await.ok()?;
        st.success().then_some(buf)
    };
    tokio::time::timeout(GIT_TIMEOUT, read).await.ok()?
}

fn sha_hex(b: &[u8]) -> String {
    use std::fmt::Write;
    Sha256::digest(b).iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// `Ok(None)`: the directory is not a repository. `Err(code)`: it is one but cannot be inspected safely (no git, git
/// refused, timeout), which the caller must treat as "cannot verify", never as "unchanged".
pub async fn worktree(dir: &Path) -> Result<Option<WorkTree>, &'static str> {
    let dotgit = dir.join(".git");
    let Ok(meta) = std::fs::symlink_metadata(&dotgit) else {
        return Ok(None);
    };
    let kind = if meta.is_dir() { "dir" } else { "file" };
    let Some(bin) = find_git() else {
        return Err("WORKTREE_UNVERIFIABLE");
    };
    let st = git(
        &bin,
        dir,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ],
    )
    .await
    .ok_or("WORKTREE_UNVERIFIABLE")?;
    let root = git(
        &bin,
        dir,
        &["rev-list", "--max-parents=0", "-n", "1", "HEAD"],
    )
    .await
    .and_then(|b| String::from_utf8(b).ok())
    .map(|s| s.trim().to_owned())
    .filter(|s| !s.is_empty());
    let canon = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut w = WorkTree {
        identity: sha_hex(format!("{}\0{kind}", canon.display()).as_bytes())[..16].to_owned(),
        root_commit: root,
        branch: None,
        commit: None,
        detached: false,
        staged: 0,
        unstaged: 0,
        untracked: 0,
        conflicts: 0,
        fingerprint: String::new(),
        truncated: false,
    };
    let mut lines = String::new();
    let mut hashed = 0u64;
    let mut changed = 0usize;
    for rec in st.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let Ok(rec) = std::str::from_utf8(rec) else {
            w.truncated = true;
            continue;
        };
        if let Some(h) = rec.strip_prefix("# ") {
            if let Some(o) = h.strip_prefix("branch.oid ") {
                w.commit = (o != "(initial)").then(|| o.to_owned());
            } else if let Some(b) = h.strip_prefix("branch.head ") {
                if b == "(detached)" {
                    w.detached = true;
                } else {
                    w.branch = Some(b.to_owned());
                }
            }
            continue;
        }
        let (code, path) = match rec.as_bytes().first() {
            Some(b'1') => {
                let mut f = rec.splitn(9, ' ');
                (f.nth(1).unwrap_or("..").to_owned(), f.nth(6).unwrap_or(""))
            }
            Some(b'u') => {
                w.conflicts += 1;
                let mut f = rec.splitn(11, ' ');
                (f.nth(1).unwrap_or("UU").to_owned(), f.nth(8).unwrap_or(""))
            }
            Some(b'?') => {
                w.untracked += 1;
                ("??".to_owned(), rec.get(2..).unwrap_or(""))
            }
            _ => continue,
        };
        if code.starts_with('?') || code == "??" {
        } else {
            let b = code.as_bytes();
            if b.first().is_some_and(|c| *c != b'.' && *c != b'U') {
                w.staged += 1;
            }
            if b.get(1).is_some_and(|c| *c != b'.' && *c != b'U') {
                w.unstaged += 1;
            }
        }
        changed += 1;
        if changed > MAX_CHANGED || path.is_empty() {
            w.truncated = true;
            continue;
        }
        let rel = Path::new(path);
        let content = if rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            std::fs::symlink_metadata(dir.join(rel)).ok().map_or_else(
                || "gone".to_owned(),
                |m| {
                    if m.is_file() && m.len() <= MAX_FILE_HASH && hashed + m.len() <= MAX_TOTAL_HASH
                    {
                        hashed += m.len();
                        std::fs::read(dir.join(rel))
                            .map_or_else(|_| "unreadable".to_owned(), |b| sha_hex(&b))
                    } else if m.is_file() {
                        w.truncated = true;
                        format!("size:{}", m.len())
                    } else {
                        "special".to_owned()
                    }
                },
            )
        } else {
            "unsafe".to_owned()
        };
        let _ = writeln!(lines, "{code}\t{path}\t{content}");
    }
    w.fingerprint = sha_hex(lines.as_bytes());
    Ok(Some(w))
}

/// Compare the recorded working tree with the current one. `Some(code)` = unsafe to continue automatically.
#[must_use]
pub fn compare_worktree(rec: &Value, now: &WorkTree) -> Option<&'static str> {
    let s = |k: &str| rec.get(k).and_then(Value::as_str);
    if now.conflicts > 0 {
        return Some("REPO_CONFLICTS");
    }
    if s("identity").is_some_and(|i| i != now.identity)
        || (s("root_commit").is_some() && s("root_commit") != now.root_commit.as_deref())
    {
        return Some("REPO_IDENTITY_CHANGED");
    }
    if s("branch").is_some() && now.detached {
        return Some("REPO_DETACHED_HEAD");
    }
    if s("branch") != now.branch.as_deref() {
        return Some("REPO_BRANCH_CHANGED");
    }
    if s("commit") != now.commit.as_deref() {
        return Some("REPO_CHANGED");
    }
    if s("fingerprint").is_some_and(|f| f != now.fingerprint) || now.truncated {
        return Some("WORKTREE_CHANGED");
    }
    None
}

/// Capture the working tree after an execution ended and keep it as part of the checkpoint (no-op when unchanged, not a
/// repository, or git is unavailable: then nothing is recorded and a later continuation falls back to branch/commit).
pub async fn capture_worktree(pool: &SqlitePool, data_dir: Option<&Path>, task_id: &str, now: i64) {
    let Ok(Some(p)) = TaskProgressRepository::get(pool, task_id).await else {
        return;
    };
    let Some(dir) = (match data_dir {
        Some(d) => project_dir(pool, d, &p.project_id).await,
        None => None,
    }) else {
        return;
    };
    if let Ok(Some(w)) = worktree(&dir).await {
        let _ = TaskProgressRepository::record_worktree(pool, task_id, w.to_json(now), now).await;
    }
}

/// The owner's explicit Task budget decision (the only way a limit changes). Saving is atomic and audited; when the Task
/// was blocked only because the budget was used up and the new limits leave room for another execution, it becomes
/// continuable again. Returns whether it was released.
pub async fn apply_budget(
    pool: &SqlitePool,
    task_id: &str,
    input: &crewbit_store::repo::task_budget::BudgetInput,
    row_version: i64,
    now: i64,
) -> Result<bool, crewbit_store::StoreError> {
    use crewbit_store::repo::task_budget::TaskBudgetRepository as B;
    B::save(pool, task_id, input, row_version, "owner", now).await?;
    let Ok(Some(p)) = TaskProgressRepository::get(pool, task_id).await else {
        return Ok(false);
    };
    if p.continuation != "blocked" || p.end_reason.as_deref() != Some("TASK_BUDGET_EXHAUSTED") {
        return Ok(false);
    }
    let ask = ask_for(pool, task_id).await;
    let mut c = pool.acquire().await?;
    if !matches!(B::check_in(&mut c, task_id, &ask).await, Ok(None)) {
        return Ok(false);
    }
    drop(c);
    Ok(
        TaskProgressRepository::owner_set(pool, task_id, "continuable", p.revision, now)
            .await
            .is_ok(),
    )
}

/// The per-execution limits a continuation of this Task would ask for (the assigned Crew's authorization), used for the
/// finite implicit default and for the "can it continue now" answer. Nothing is reserved by reading.
pub async fn ask_for(
    pool: &sqlx::SqlitePool,
    task_id: &str,
) -> crewbit_store::repo::crew_exec::Limits {
    let crew: Option<String> =
        sqlx::query_scalar("SELECT assignee_crew_id FROM roadmap_tasks WHERE id=?")
            .bind(task_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .flatten();
    let policy = match crew {
        Some(c) => crewbit_store::repo::crew_scheduler::CrewSchedulerRepository::policy(pool, &c)
            .await
            .ok()
            .flatten(),
        None => None,
    };
    policy.map_or(
        crewbit_store::repo::crew_exec::Limits {
            max_duration_s: 600,
            max_requests: 100,
            max_tokens: 50_000,
            max_fallbacks: 0,
        },
        |p| crewbit_store::repo::crew_exec::Limits {
            max_duration_s: p.max_duration_s,
            max_requests: p.max_requests,
            max_tokens: p.max_tokens,
            max_fallbacks: p.max_fallbacks,
        },
    )
}
