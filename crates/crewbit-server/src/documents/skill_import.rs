//! Skill import sources: GitHub, HTTPS URL, browser upload and an authorised server-local folder.
//!
//! Every source yields a validated [`Package`] that is only *staged* in memory for owner review; nothing is
//! persisted, executed or installed here. Network access reuses the shared outbound client (SSRF vetting, TLS
//! verification, size and time bounds, no redirects).
#![allow(clippy::too_many_lines, clippy::many_single_char_names)]

use crate::outbound::{Client, Limits, OutError, Policy};
use crewbit_store::skill_package::{
    self as pkg, MAX_FILE, MAX_FILES, MAX_SKILL_MD, Package, PackageError,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const GITHUB_API: &str = "https://api.github.com";
pub const GITHUB_RAW: &str = "https://raw.githubusercontent.com";
const UA: &str = "Crewbit-Skill-Import";
const TTL: Duration = Duration::from_mins(15);
const MAX_STAGED: usize = 8;
const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(15),
    max_body: MAX_FILE + 1,
};
const LISTING: Limits = Limits {
    timeout: Duration::from_secs(15),
    max_body: 512 * 1024,
};

/// Runtime environment of the importers.
pub struct SkillEnv {
    pub net: Client,
    pub policy: Policy,
    pub api_base: String,
    pub raw_base: String,
    pub local_roots: Vec<PathBuf>,
}
impl SkillEnv {
    /// Production environment: public GitHub, no private-network access, local roots from
    /// `CREWBIT_SKILL_IMPORT_DIRS` (an OS path list; unset means local-folder import is unavailable).
    #[must_use]
    pub fn from_env() -> Self {
        let roots = std::env::var_os("CREWBIT_SKILL_IMPORT_DIRS")
            .map_or_else(Vec::new, |v| std::env::split_paths(&v).collect::<Vec<_>>());
        Self::new(roots)
    }
    #[must_use]
    pub fn new(roots: Vec<PathBuf>) -> Self {
        let local_roots = roots
            .into_iter()
            .filter(|p| p.is_absolute())
            .filter_map(|p| std::fs::canonicalize(&p).ok())
            .filter(|p| p.is_dir())
            .collect();
        Self {
            net: Client::new(None),
            policy: Policy::default(),
            api_base: GITHUB_API.into(),
            raw_base: GITHUB_RAW.into(),
            local_roots,
        }
    }
}

#[derive(Debug)]
pub enum ImportError {
    Invalid(PackageError),
    Net(OutError),
    Upstream,
    RateLimited,
    NotFound,
    NoSkill(Vec<String>),
    Unsupported,
}
impl ImportError {
    const fn pe(field: &'static str, code: &'static str) -> Self {
        Self::Invalid(PackageError { field, code })
    }
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            Self::Invalid(e) => e.code.to_owned(),
            Self::Net(e) => e.code().to_owned(),
            Self::Upstream => "SOURCE_REJECTED".into(),
            Self::RateLimited => "SOURCE_RATE_LIMITED".into(),
            Self::NotFound => "SOURCE_NOT_FOUND".into(),
            Self::NoSkill(_) => "SKILL_MD_MISSING".into(),
            Self::Unsupported => "SOURCE_UNSUPPORTED".into(),
        }
    }
    #[must_use]
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Invalid(e) => e.field,
            _ => "source",
        }
    }
}
impl From<PackageError> for ImportError {
    fn from(e: PackageError) -> Self {
        Self::Invalid(e)
    }
}
impl From<OutError> for ImportError {
    fn from(e: OutError) -> Self {
        Self::Net(e)
    }
}

/// A staged, reviewed-but-not-yet-installed import.
pub struct Fetched {
    pub package: Package,
    pub kind: &'static str,
    pub reference: String,
    pub revision: Option<String>,
    pub notes: Vec<&'static str>,
}

// ---------- staging ----------
pub struct Staged {
    pub fetched: Fetched,
    at: Instant,
}
static STAGE: LazyLock<Mutex<HashMap<String, Staged>>> = LazyLock::new(Mutex::default);

/// Keep a fetched package for owner review (bounded count, 15 minute lifetime, memory only).
pub fn stage(fetched: Fetched) -> String {
    let token = uuid::Uuid::new_v4().to_string();
    let mut m = STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    m.retain(|_, s| s.at.elapsed() < TTL);
    while m.len() >= MAX_STAGED {
        let Some(oldest) = m.iter().min_by_key(|(_, s)| s.at).map(|(k, _)| k.clone()) else {
            break;
        };
        m.remove(&oldest);
    }
    m.insert(
        token.clone(),
        Staged {
            fetched,
            at: Instant::now(),
        },
    );
    token
}
/// Take (and consume) a staged import.
pub fn take(token: &str) -> Option<Fetched> {
    let mut m = STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    m.retain(|_, s| s.at.elapsed() < TTL);
    m.remove(token).map(|s| s.fetched)
}
/// Drop a staged import (owner cancelled the review).
pub fn discard(token: &str) {
    STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(token);
}

// ---------- base64 (upload) ----------
#[must_use]
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadFile {
    pub path: String,
    pub content_base64: String,
}

/// # Errors
/// Invalid or oversized packages.
pub fn from_upload(files: Vec<UploadFile>) -> Result<Fetched, ImportError> {
    if files.is_empty() || files.len() > MAX_FILES + 1 {
        return Err(ImportError::pe("files", "TOO_MANY_FILES"));
    }
    let mut raw = Vec::new();
    for f in files {
        if f.content_base64.len() > MAX_FILE.div_ceil(3) * 4 + 8 {
            return Err(ImportError::pe("files", "FILE_TOO_LARGE"));
        }
        let bytes = b64_decode(&f.content_base64)
            .ok_or_else(|| ImportError::pe("files", "FILE_INVALID"))?;
        raw.push((f.path, bytes, false));
    }
    let package = Package::from_files(raw)?;
    let reference = package.front.name.clone();
    Ok(Fetched {
        package,
        kind: "upload",
        reference,
        revision: None,
        notes: vec![],
    })
}

// ---------- URL ----------
fn strip_url(raw: &str) -> Result<String, ImportError> {
    let u = raw.trim();
    let rest = u
        .strip_prefix("https://")
        .ok_or(ImportError::Net(OutError::InvalidUrl))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || u.len() > 2000
        || u.chars().any(char::is_control)
    {
        return Err(ImportError::Net(OutError::InvalidUrl));
    }
    Ok(u.split(['?', '#']).next().unwrap_or(u).to_owned())
}

async fn get(
    env: &SkillEnv,
    url: &str,
    accept: &str,
    limits: Limits,
) -> Result<Vec<u8>, ImportError> {
    let r = env
        .net
        .request_limited(
            "GET",
            url,
            &[("User-Agent", UA), ("Accept", accept)],
            None,
            env.policy,
            limits,
        )
        .await?;
    match r.status {
        200 => Ok(r.body),
        404 => Err(ImportError::NotFound),
        403 | 429 => Err(ImportError::RateLimited),
        _ => Err(ImportError::Upstream),
    }
}

/// # Errors
/// Unsafe URLs, network failures, non-200 answers and invalid documents.
pub async fn from_url(env: &SkillEnv, raw: &str) -> Result<Fetched, ImportError> {
    let reference = strip_url(raw)?;
    if reference.starts_with("https://github.com/") {
        return from_github(env, raw).await;
    }
    let body = get(
        env,
        raw.trim(),
        "text/markdown, text/plain, */*",
        Limits {
            max_body: MAX_SKILL_MD + 1,
            ..LIMITS
        },
    )
    .await?;
    let text =
        String::from_utf8(body).map_err(|_| ImportError::pe("skill_md", "SKILL_MD_INVALID"))?;
    let package = Package::from_files(vec![("SKILL.md".into(), text.into_bytes(), false)])?;
    Ok(Fetched {
        package,
        kind: "url",
        reference,
        revision: None,
        notes: vec!["single_document"],
    })
}

// ---------- GitHub ----------
#[derive(Debug, PartialEq, Eq)]
pub struct GhRef {
    pub owner: String,
    pub repo: String,
    pub git_ref: Option<String>,
    pub path: String,
}
fn gh_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}
/// Parse `https://github.com/<owner>/<repo>[/(tree|blob)/<ref>/<path>]`. The ref is the first segment after
/// `tree`/`blob` (branch names containing `/` are not supported; use a tag, commit or simple branch).
#[must_use]
pub fn parse_github(raw: &str) -> Option<GhRef> {
    let u = raw.trim().split(['?', '#']).next()?;
    let rest = u.strip_prefix("https://github.com/")?.trim_end_matches('/');
    let mut seg = rest.split('/');
    let owner = seg.next()?.to_owned();
    let repo = seg.next()?.trim_end_matches(".git").to_owned();
    if !gh_name(&owner) || !gh_name(&repo) || repo.is_empty() {
        return None;
    }
    let (mut git_ref, mut path) = (None, Vec::new());
    match seg.next() {
        None => {}
        Some("tree" | "blob") => {
            let r = seg.next()?;
            if !gh_name(r) {
                return None;
            }
            git_ref = Some(r.to_owned());
            path = seg.collect();
        }
        Some(_) => return None,
    }
    if path
        .last()
        .is_some_and(|l| l.eq_ignore_ascii_case("SKILL.md"))
    {
        path.pop();
    }
    if path.iter().any(|s| {
        s.is_empty()
            || *s == "."
            || *s == ".."
            || s.chars()
                .any(|c| c.is_control() || matches!(c, '\\' | '?' | '#' | '%'))
    }) {
        return None;
    }
    Some(GhRef {
        owner,
        repo,
        git_ref,
        path: path.join("/"),
    })
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
}

async fn list(env: &SkillEnv, g: &GhRef, sha: &str, path: &str) -> Result<Vec<Entry>, ImportError> {
    let tail = if path.is_empty() {
        String::new()
    } else {
        format!("/{path}")
    };
    let url = format!(
        "{}/repos/{}/{}/contents{tail}?ref={sha}",
        env.api_base, g.owner, g.repo
    );
    let body = get(env, &url, "application/vnd.github+json", LISTING).await?;
    serde_json::from_slice::<Vec<Entry>>(&body)
        .map_err(|_| ImportError::pe("source", "SOURCE_NOT_A_DIRECTORY"))
}

/// # Errors
/// Unsupported URLs, missing `SKILL.md`, unsafe entries, limits and network failures.
pub async fn from_github(env: &SkillEnv, raw: &str) -> Result<Fetched, ImportError> {
    let g = parse_github(raw).ok_or(ImportError::pe("source", "SOURCE_URL_INVALID"))?;
    let want = g.git_ref.as_deref().unwrap_or("HEAD");
    let sha_url = format!(
        "{}/repos/{}/{}/commits/{want}",
        env.api_base, g.owner, g.repo
    );
    let sha = String::from_utf8(
        get(
            env,
            &sha_url,
            "application/vnd.github.sha",
            Limits {
                max_body: 256,
                ..LISTING
            },
        )
        .await?,
    )
    .map_err(|_| ImportError::Upstream)?;
    let sha = sha.trim().to_owned();
    if sha.len() != 40 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ImportError::Upstream);
    }
    let top = list(env, &g, &sha, &g.path).await?;
    if !top.iter().any(|e| e.name == "SKILL.md" && e.kind == "file") {
        let skills_dir = if g.path.is_empty() {
            "skills".to_owned()
        } else {
            format!("{}/skills", g.path)
        };
        let mut candidates: Vec<String> = Vec::new();
        let pool = if top.iter().any(|e| e.name == "skills" && e.kind == "dir") {
            list(env, &g, &sha, &skills_dir).await.unwrap_or_default()
        } else {
            top
        };
        for e in pool
            .iter()
            .filter(|e| e.kind == "dir" && !e.name.starts_with('.'))
            .take(100)
        {
            candidates.push(format!(
                "https://github.com/{}/{}/tree/{sha}/{}",
                g.owner, g.repo, e.path
            ));
        }
        return Err(ImportError::NoSkill(candidates));
    }
    // Walk the skill directory (bounded depth and count); symlinks and submodules are refused.
    let mut files: Vec<(String, u64)> = Vec::new();
    let mut dirs = vec![(g.path.clone(), top, 0usize)];
    while let Some((dir, entries, depth)) = dirs.pop() {
        for e in entries {
            let rel = if g.path.is_empty() {
                e.path.clone()
            } else {
                e.path
                    .strip_prefix(&format!("{}/", g.path))
                    .unwrap_or(&e.path)
                    .to_owned()
            };
            match e.kind.as_str() {
                "file" => {
                    if e.size > MAX_FILE as u64 {
                        return Err(ImportError::pe("files", "FILE_TOO_LARGE"));
                    }
                    files.push((rel, e.size));
                    if files.len() > MAX_FILES + 1 {
                        return Err(ImportError::pe("files", "TOO_MANY_FILES"));
                    }
                }
                "dir" if depth < 3 => {
                    if e.name == ".git" {
                        continue;
                    }
                    let sub = list(env, &g, &sha, &e.path).await?;
                    dirs.push((e.path.clone(), sub, depth + 1));
                }
                "dir" => return Err(ImportError::pe("files", "TOO_DEEP")),
                _ => return Err(ImportError::pe("files", "UNSAFE_ENTRY")),
            }
        }
        let _ = dir;
    }
    if files.iter().map(|f| f.1).sum::<u64>() > pkg::MAX_TOTAL as u64 {
        return Err(ImportError::pe("files", "PACKAGE_TOO_LARGE"));
    }
    let mut raw_files = Vec::new();
    for (rel, _) in files {
        let full = if g.path.is_empty() {
            rel.clone()
        } else {
            format!("{}/{rel}", g.path)
        };
        let url = format!("{}/{}/{}/{sha}/{full}", env.raw_base, g.owner, g.repo);
        let max = if rel == "SKILL.md" {
            MAX_SKILL_MD + 1
        } else {
            MAX_FILE + 1
        };
        raw_files.push((
            rel,
            get(
                env,
                &url,
                "*/*",
                Limits {
                    max_body: max,
                    ..LIMITS
                },
            )
            .await?,
            false,
        ));
    }
    let package = Package::from_files(raw_files)?;
    let reference = format!(
        "https://github.com/{}/{}/tree/{sha}{}",
        g.owner,
        g.repo,
        if g.path.is_empty() {
            String::new()
        } else {
            format!("/{}", g.path)
        }
    );
    Ok(Fetched {
        package,
        kind: "github",
        reference,
        revision: Some(sha),
        notes: vec![],
    })
}

// ---------- local folder ----------
fn walk(
    dir: &Path,
    base: &Path,
    depth: usize,
    out: &mut Vec<(String, Vec<u8>, bool)>,
) -> Result<(), ImportError> {
    let rd = std::fs::read_dir(dir).map_err(|_| ImportError::NotFound)?;
    for entry in rd {
        let entry = entry.map_err(|_| ImportError::NotFound)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = std::fs::symlink_metadata(entry.path()).map_err(|_| ImportError::NotFound)?;
        if meta.file_type().is_symlink() {
            return Err(ImportError::pe("files", "UNSAFE_ENTRY"));
        }
        if meta.is_dir() {
            if name == ".git" {
                continue;
            }
            if depth >= 5 {
                return Err(ImportError::pe("files", "TOO_DEEP"));
            }
            walk(&entry.path(), base, depth + 1, out)?;
        } else if meta.is_file() {
            if name == ".DS_Store" {
                continue;
            }
            if meta.len() > MAX_FILE as u64 {
                return Err(ImportError::pe("files", "FILE_TOO_LARGE"));
            }
            if out.len() > MAX_FILES {
                return Err(ImportError::pe("files", "TOO_MANY_FILES"));
            }
            let rel = entry
                .path()
                .strip_prefix(base)
                .map_err(|_| ImportError::pe("files", "UNSAFE_PATH"))?
                .to_string_lossy()
                .replace('\\', "/");
            #[cfg(unix)]
            let exec = {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            };
            #[cfg(not(unix))]
            let exec = false;
            let bytes = std::fs::read(entry.path()).map_err(|_| ImportError::NotFound)?;
            out.push((rel, bytes, exec));
        } else {
            return Err(ImportError::pe("files", "UNSAFE_ENTRY"));
        }
    }
    Ok(())
}

/// Import a directory that lives on the Crewbit *server*, only under an owner-configured root.
///
/// # Errors
/// Paths outside the roots, symlinks, special files, limits and invalid packages.
pub async fn from_local(env: &SkillEnv, raw: &str) -> Result<Fetched, ImportError> {
    if env.local_roots.is_empty() {
        return Err(ImportError::Unsupported);
    }
    let roots = env.local_roots.clone();
    let raw = raw.trim().to_owned();
    tokio::task::spawn_blocking(move || {
        let p = PathBuf::from(&raw);
        if !p.is_absolute() || raw.chars().any(char::is_control) {
            return Err(ImportError::pe("source", "PATH_NOT_ALLOWED"));
        }
        let canon =
            std::fs::canonicalize(&p).map_err(|_| ImportError::pe("source", "PATH_NOT_ALLOWED"))?;
        if !roots.iter().any(|r| canon.starts_with(r)) {
            return Err(ImportError::pe("source", "PATH_NOT_ALLOWED"));
        }
        if !canon.is_dir() {
            return Err(ImportError::pe("source", "SOURCE_NOT_A_DIRECTORY"));
        }
        let mut files = Vec::new();
        if !canon.join("SKILL.md").is_file() {
            let mut cands: Vec<String> = std::fs::read_dir(&canon).map_or_else(
                |_| Vec::new(),
                |rd| {
                    rd.flatten()
                        .filter(|e| {
                            e.path().join("SKILL.md").is_file()
                                && !e.file_type().is_ok_and(|t| t.is_symlink())
                        })
                        .map(|e| e.path().to_string_lossy().into_owned())
                        .collect()
                },
            );
            cands.sort();
            cands.truncate(100);
            return Err(ImportError::NoSkill(cands));
        }
        walk(&canon, &canon, 0, &mut files)?;
        let package = Package::from_files(files)?;
        let reference = canon
            .file_name()
            .map_or_else(|| "folder".into(), |n| n.to_string_lossy().into_owned());
        Ok(Fetched {
            package,
            kind: "local",
            reference,
            revision: None,
            notes: vec![],
        })
    })
    .await
    .map_err(|_| ImportError::NotFound)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";
    /// Minimal plain-HTTP fixture standing in for api.github.com and raw.githubusercontent.com (loopback only).
    async fn fixture(symlink: bool) -> u16 {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut c, _)) = l.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = c.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let md = "---\nname: demo\ndescription: Fixture skill.\n---\n\nSteps.\n";
                    let dir = |extra: &str| {
                        format!(
                            r#"[{{"name":"SKILL.md","path":"skills/demo/SKILL.md","type":"file","size":{}}},{{"name":"scripts","path":"skills/demo/scripts","type":"dir","size":0}}{extra}]"#,
                            md.len()
                        )
                    };
                    let (status, body) = match path.split('?').next().unwrap_or("") {
                        "/repos/o/r/commits/main" => (200, SHA.to_owned()),
                        "/repos/o/r/contents/skills/demo" => (200, dir(if symlink { r#",{"name":"evil","path":"skills/demo/evil","type":"symlink","size":0}"# } else { "" })),
                        "/repos/o/r/contents/skills/demo/scripts" => (200, r#"[{"name":"run.sh","path":"skills/demo/scripts/run.sh","type":"file","size":4}]"#.into()),
                        "/repos/o/r/contents/skills" => (200, r#"[{"name":"demo","path":"skills/demo","type":"dir","size":0}]"#.into()),
                        "/repos/o/r/contents" => (200, r#"[{"name":"skills","path":"skills","type":"dir","size":0},{"name":"README.md","path":"README.md","type":"file","size":3}]"#.into()),
                        p if p == format!("/o/r/{SHA}/skills/demo/SKILL.md") => (200, md.to_owned()),
                        p if p == format!("/o/r/{SHA}/skills/demo/scripts/run.sh") => (200, "echo".into()),
                        _ => (404, "{}".into()),
                    };
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = c.write_all(reply.as_bytes()).await;
                });
            }
        });
        port
    }
    fn local_env(port: u16) -> SkillEnv {
        let mut e = SkillEnv::new(vec![]);
        e.policy.allow_local = true;
        e.api_base = format!("http://127.0.0.1:{port}");
        e.raw_base = format!("http://127.0.0.1:{port}");
        e
    }

    #[tokio::test]
    async fn github_import_pins_commit_and_collects_package() {
        let env = local_env(fixture(false).await);
        let f = from_github(&env, "https://github.com/o/r/tree/main/skills/demo")
            .await
            .unwrap();
        assert_eq!(f.revision.as_deref(), Some(SHA));
        assert!(f.reference.contains(SHA) && !f.reference.contains("main"));
        assert_eq!(
            (
                f.package.front.name.as_str(),
                f.package.files.len(),
                f.package.has_scripts()
            ),
            ("demo", 1, true)
        );
        // repository root without SKILL.md offers the skills inside `skills/`
        match from_github(&env, "https://github.com/o/r/tree/main").await {
            Err(ImportError::NoSkill(c)) => assert_eq!(c.len(), 1),
            other => panic!("unexpected {other:?}", other = other.map(|_| ())),
        }
        assert!(matches!(
            from_github(&env, "https://github.com/o/r/tree/missing/skills/demo").await,
            Err(ImportError::NotFound)
        ));
    }

    #[tokio::test]
    async fn github_symlink_entries_are_refused_and_private_hosts_blocked() {
        let env = local_env(fixture(true).await);
        assert!(
            matches!(from_github(&env, "https://github.com/o/r/tree/main/skills/demo").await, Err(ImportError::Invalid(e)) if e.code == "UNSAFE_ENTRY")
        );
        // production policy never reaches loopback, private or metadata addresses
        let prod = SkillEnv::new(vec![]);
        for u in [
            "https://127.0.0.1/SKILL.md",
            "https://169.254.169.254/latest/SKILL.md",
            "https://10.0.0.1/SKILL.md",
            "https://[::1]/SKILL.md",
            "http://example.com/SKILL.md",
        ] {
            assert!(from_url(&prod, u).await.is_err(), "{u}");
        }
    }

    #[test]
    fn github_urls() {
        let g = parse_github("https://github.com/anthropics/skills/tree/main/skills/pdf").unwrap();
        assert_eq!(
            (
                g.owner.as_str(),
                g.repo.as_str(),
                g.git_ref.as_deref(),
                g.path.as_str()
            ),
            ("anthropics", "skills", Some("main"), "skills/pdf")
        );
        let g = parse_github("https://github.com/o/r/blob/v1/x/SKILL.md?plain=1").unwrap();
        assert_eq!((g.path.as_str(), g.git_ref.as_deref()), ("x", Some("v1")));
        assert_eq!(
            parse_github("https://github.com/o/r.git").unwrap().repo,
            "r"
        );
        for bad in [
            "https://evil.com/o/r",
            "http://github.com/o/r",
            "https://github.com/o",
            "https://github.com/o/r/tree/main/../x",
            "https://github.com/o/r/issues/1",
            "https://github.com/o/r/tree/ma%69n/x",
            "https://github.com/o r/x",
        ] {
            assert!(parse_github(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn url_rules() {
        assert_eq!(
            strip_url("https://example.com/a/SKILL.md?token=abc#x").unwrap(),
            "https://example.com/a/SKILL.md"
        );
        for bad in [
            "http://example.com/x",
            "https://user:pw@example.com/x",
            "ftp://x",
            "https:///x",
            "file:///etc/passwd",
        ] {
            assert!(strip_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn base64_and_upload() {
        assert_eq!(b64_decode("aGVsbG8=").unwrap(), b"hello");
        assert!(b64_decode("a$b").is_none());
        let md = "---\nname: up-skill\ndescription: Uploaded.\n---\nBody\n";
        let enc = |s: &str| {
            const T: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut o = String::new();
            for c in s.as_bytes().chunks(3) {
                let n = (u32::from(c[0]) << 16)
                    | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
                    | u32::from(*c.get(2).unwrap_or(&0));
                for i in 0..4 {
                    if i <= c.len() {
                        o.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
                    } else {
                        o.push('=');
                    }
                }
            }
            o
        };
        let f = from_upload(vec![
            UploadFile {
                path: "up-skill/SKILL.md".into(),
                content_base64: enc(md),
            },
            UploadFile {
                path: "up-skill/scripts/x.sh".into(),
                content_base64: enc("echo"),
            },
        ])
        .unwrap();
        assert_eq!(f.package.skill_md, md);
        assert!(f.package.has_scripts());
        assert!(
            from_upload(vec![UploadFile {
                path: "../SKILL.md".into(),
                content_base64: enc(md)
            }])
            .is_err()
        );
        assert!(from_upload(vec![]).is_err());
    }

    #[tokio::test]
    async fn local_import_is_confined_and_symlink_free() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let skill = root.path().join("my-skill");
        std::fs::create_dir_all(skill.join("scripts")).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: my-skill\ndescription: Local.\n---\nBody\n",
        )
        .unwrap();
        std::fs::write(skill.join("scripts/go.sh"), "echo").unwrap();
        let env = SkillEnv::new(vec![root.path().to_owned()]);
        let f = from_local(&env, skill.to_str().unwrap()).await.unwrap();
        assert!(f.package.has_scripts() && f.reference == "my-skill");
        assert!(matches!(
            from_local(&env, outside.path().to_str().unwrap()).await,
            Err(ImportError::Invalid(_))
        ));
        assert!(from_local(&env, "relative/path").await.is_err());
        let sneaky = format!(
            "{}/../{}",
            root.path().display(),
            outside.path().file_name().unwrap().to_string_lossy()
        );
        assert!(from_local(&env, &sneaky).await.is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", skill.join("link")).unwrap();
            assert!(
                matches!(from_local(&env, skill.to_str().unwrap()).await, Err(ImportError::Invalid(e)) if e.code == "UNSAFE_ENTRY")
            );
            let escape = root.path().join("escape");
            std::os::unix::fs::symlink(outside.path(), &escape).unwrap();
            assert!(from_local(&env, escape.to_str().unwrap()).await.is_err());
        }
        let none = SkillEnv::new(vec![]);
        assert!(matches!(
            from_local(&none, skill.to_str().unwrap()).await,
            Err(ImportError::Unsupported)
        ));
    }
}
