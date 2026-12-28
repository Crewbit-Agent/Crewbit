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
        || p.repo.get("last_commit").is_some();
    if !has_evidence {
        return Ok(());
    }
    let dir = match data_dir {
        Some(d) => project_dir(pool, d, &p.project_id).await,
        None => None,
    };
    let Some(dir) = dir else {
        return Err("CONTINUATION_EVIDENCE_UNVERIFIABLE");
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
    let claim = match TaskProgressRepository::claim_manual(pool, &r.task_id, &r.crew_id, now).await
    {
        Ok(c) => c,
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
