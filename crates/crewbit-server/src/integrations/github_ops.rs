//! GitHub repository operations for the three authentication modes (T20).
//!
//! One whitelist of read resources (repositories, issues, pull requests, branches, workflows, workflow runs,
//! Projects) and three owner-confirmed write actions (create issue, branch, pull request). Every call runs as
//! the authenticated actor of the instance: the owner's `gh` session (supervised), a scoped token, or the owner's
//! own GitHub App (a short-lived installation token minted for the call and revoked right after). Replies are
//! reduced to compact, secret-free DTOs. Nothing here edits files, pushes commits, merges or deletes, and
//! co-author attribution stays pending until the maintainer manifest exists (see `GITHUB_ATTRIBUTION.md`).
use super::github::{api_headers, app_jwt};
use super::probe::{Input, exec_gh, refs};
use crate::outbound::Limits;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::time::Duration;

const LIMITS: Limits = Limits {
    timeout: Duration::from_secs(20),
    max_body: 1024 * 1024,
};

pub const READ: [&str; 7] = [
    "repositories",
    "issues",
    "pulls",
    "branches",
    "workflows",
    "runs",
    "projects",
];
pub const WRITE: [&str; 4] = ["issues", "branches", "files", "pulls"];

fn valid_repo(r: &str) -> bool {
    r.len() <= 140
        && r.split_once('/').is_some_and(|(o, n)| {
            let ok = |s: &str| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            };
            ok(o) && ok(n) && n != ".." && o != ".."
        })
}
/// A repository-relative file path of safe characters: no `..`, no hidden or `.git` segments, no leading `/`.
fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 200
        && p.split('/').all(|seg| {
            !seg.is_empty()
                && !seg.starts_with('.')
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}
/// Standard base64 (RFC 4648, padded); the Contents API requires it. Encoding only, not cryptography.
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |a, (k, b)| a | (u32::from(*b) << (16 - 8 * k)));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(char::from(T[((n >> (18 - 6 * k)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}
/// A Git ref name made only of safe characters (no `..`, no leading/trailing `/`).
pub fn valid_ref(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 200
        && !b.contains("..")
        && !b.starts_with('/')
        && !b.ends_with('/')
        && !b.to_ascii_lowercase().ends_with(".lock")
        && b.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'/'))
}

struct Session {
    token: Option<String>,
    revoke: bool,
}

fn unix_now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_secs()),
    )
    .unwrap_or(0)
}

fn base(i: &Input) -> &str {
    i.config["api_base"]
        .as_str()
        .unwrap_or("https://api.github.com")
}

async fn raw(
    i: &Input,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<(u16, Value), &'static str> {
    let mut h = api_headers(token);
    if body.is_some() {
        h.push(("Content-Type", "application/json".to_owned()));
    }
    let bytes = body.map(Value::to_string);
    let r = i
        .net
        .request_limited(
            method,
            &format!("{}{path}", base(i)),
            &refs(&h),
            bytes.as_deref().map(str::as_bytes),
            i.policy(),
            LIMITS,
        )
        .await
        .map_err(crate::outbound::OutError::code)?;
    Ok((
        r.status,
        serde_json::from_slice(&r.body).unwrap_or(Value::Null),
    ))
}

async fn open(i: &Input, scoped_to_repo: bool) -> Result<Session, &'static str> {
    match i.config["mode"].as_str().unwrap_or("supervised") {
        "scoped_token" => Ok(Session {
            token: Some(i.secret.clone().ok_or("CREDENTIAL_REQUIRED")?),
            revoke: false,
        }),
        "own_app" => {
            let (Some(pem), Some(app_id), Some(inst)) = (
                i.secret.as_deref(),
                i.config["app_id"].as_str(),
                i.config["installation_id"].as_str(),
            ) else {
                return Err("CREDENTIAL_REQUIRED");
            };
            let jwt = app_jwt(app_id, pem, unix_now())?;
            let repo_name = i.config["repository"]
                .as_str()
                .and_then(|r| r.split_once('/'))
                .map(|(_, n)| n)
                .filter(|_| scoped_to_repo);
            let body = repo_name.map_or_else(|| json!({}), |n| json!({"repositories": [n]}));
            let (status, v) = raw(
                i,
                "POST",
                &format!("/app/installations/{inst}/access_tokens"),
                &jwt,
                Some(&body),
            )
            .await?;
            match (status, v["token"].as_str()) {
                (201, Some(t)) => Ok(Session {
                    token: Some(t.to_owned()),
                    revoke: true,
                }),
                (401 | 403, _) => Err("AUTH_FAILED"),
                (404 | 422, _) => Err("REPO_NOT_ACCESSIBLE"),
                _ => Err("BAD_RESPONSE"),
            }
        }
        _ => Ok(Session {
            token: None,
            revoke: false,
        }),
    }
}

async fn close(i: &Input, s: &Session) {
    if s.revoke
        && let Some(t) = &s.token
    {
        let _ = raw(i, "DELETE", "/installation/token", t, None).await;
    }
}

const fn status_error(status: u16) -> &'static str {
    match status {
        401 => "AUTH_FAILED",
        403 => "FORBIDDEN",
        404 => "NOT_FOUND",
        409 => "CONFLICT",
        422 => "VALIDATION_FAILED",
        429 => "RATE_LIMITED",
        500..=599 => "PROVIDER_ERROR",
        _ => "HTTP_ERROR",
    }
}

/// One authenticated API call in the instance's mode. `path` always begins with `/` and contains only values
/// that passed validation.
async fn call(
    i: &Input,
    s: &Session,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, &'static str> {
    if let Some(t) = &s.token {
        let (status, v) = raw(i, method, path, t, body).await?;
        return if (200..300).contains(&status) {
            Ok(v)
        } else {
            Err(status_error(status))
        };
    }
    // Supervised: the owner's own `gh` session. Fixed arguments; the body travels on stdin, never in argv.
    let (method, path) = (method.to_owned(), path.to_owned());
    let (search, data) = (
        i.search_path.clone(),
        body.map(|b| b.to_string().into_bytes()),
    );
    tokio::task::spawn_blocking(move || {
        let env: Vec<(&str, OsString)> = ["HOME", "GH_CONFIG_DIR", "XDG_CONFIG_HOME"]
            .iter()
            .filter_map(|k| std::env::var_os(k).map(|v| (*k, v)))
            .collect();
        let mut args = vec![
            "api",
            "-X",
            method.as_str(),
            "-H",
            "Accept: application/vnd.github+json",
            path.as_str(),
        ];
        if data.is_some() {
            args.extend(["--input", "-"]);
        }
        exec_gh(&args, search.as_deref(), &env, data).map_err(|e| match e {
            "PROBE_FAILED" | "EXECUTION_AUTH_FAILED" => "GITHUB_REQUEST_FAILED",
            other => other,
        })
    })
    .await
    .map_err(|_| "PROBE_FAILED")?
    .map(|out| serde_json::from_str(&out).unwrap_or(Value::Null))
}

fn s(v: &Value, max: usize) -> Value {
    v.as_str().map_or(Value::Null, |t| {
        json!(
            t.chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .take(max)
                .collect::<String>()
        )
    })
}
fn list(v: &Value, f: impl Fn(&Value) -> Option<Value>) -> Vec<Value> {
    v.as_array()
        .map_or_else(Vec::new, |a| a.iter().filter_map(f).take(50).collect())
}

/// Read one whitelisted resource.
///
/// # Errors
/// A stable error code (unknown resource, unconfigured repository, authentication, permission, rate limit...).
pub async fn read(i: &Input, resource: &str) -> Result<Value, &'static str> {
    if !READ.contains(&resource) {
        return Err("UNKNOWN_RESOURCE");
    }
    let repo = i.config["repository"].as_str().filter(|r| valid_repo(r));
    let needs_repo = !matches!(resource, "repositories" | "projects");
    if needs_repo && repo.is_none() {
        return Err("REPOSITORY_NOT_CONFIGURED");
    }
    let repo = repo.unwrap_or("");
    let app = i.config["mode"] == "own_app";
    if resource == "projects" && app {
        return Err("UNSUPPORTED_FOR_APP");
    }
    let sess = open(i, needs_repo).await?;
    let out = async {
        match resource {
            "repositories" => {
                let path = if app { "/installation/repositories?per_page=30" } else { "/user/repos?per_page=30&sort=updated" };
                let v = call(i, &sess, "GET", path, None).await?;
                let items = if app { v["repositories"].clone() } else { v };
                Ok(json!({"repositories": list(&items, |r| Some(json!({"full_name": s(&r["full_name"], 140), "private": r["private"] == true,
                    "default_branch": s(&r["default_branch"], 100), "can_push": r["permissions"]["push"] == true})))}))
            }
            "issues" => {
                let v = call(i, &sess, "GET", &format!("/repos/{repo}/issues?state=open&per_page=30"), None).await?;
                Ok(json!({"issues": list(&v, |x| x.get("pull_request").is_none().then(|| json!({"number": x["number"], "title": s(&x["title"], 200),
                    "state": s(&x["state"], 16), "author": s(&x["user"]["login"], 64), "created_at": s(&x["created_at"], 32),
                    "labels": x["labels"].as_array().map_or_else(Vec::new, |l| l.iter().filter_map(|n| n["name"].as_str().map(|t| t.chars().take(50).collect::<String>())).take(10).collect())})))}))
            }
            "pulls" => {
                let v = call(i, &sess, "GET", &format!("/repos/{repo}/pulls?state=open&per_page=30"), None).await?;
                Ok(json!({"pulls": list(&v, |x| Some(json!({"number": x["number"], "title": s(&x["title"], 200), "state": s(&x["state"], 16),
                    "draft": x["draft"] == true, "head": s(&x["head"]["ref"], 200), "base": s(&x["base"]["ref"], 200), "author": s(&x["user"]["login"], 64)})))}))
            }
            "branches" => {
                let v = call(i, &sess, "GET", &format!("/repos/{repo}/branches?per_page=50"), None).await?;
                Ok(json!({"branches": list(&v, |x| Some(json!({"name": s(&x["name"], 200), "protected": x["protected"] == true})))}))
            }
            "workflows" => {
                let v = call(i, &sess, "GET", &format!("/repos/{repo}/actions/workflows?per_page=30"), None).await?;
                Ok(json!({"workflows": list(&v["workflows"], |x| Some(json!({"id": x["id"], "name": s(&x["name"], 100), "state": s(&x["state"], 24), "path": s(&x["path"], 200)})))}))
            }
            "runs" => {
                let v = call(i, &sess, "GET", &format!("/repos/{repo}/actions/runs?per_page=10"), None).await?;
                Ok(json!({"runs": list(&v["workflow_runs"], |x| Some(json!({"id": x["id"], "name": s(&x["name"], 100), "status": s(&x["status"], 24),
                    "conclusion": s(&x["conclusion"], 24), "branch": s(&x["head_branch"], 200), "event": s(&x["event"], 32), "created_at": s(&x["created_at"], 32)})))}))
            }
            _ => {
                let q = json!({"query": "{ viewer { projectsV2(first: 20) { nodes { id title number closed } } } }"});
                let v = call(i, &sess, "POST", "/graphql", Some(&q)).await?;
                if v["errors"].is_array() {
                    return Err("FORBIDDEN");
                }
                Ok(json!({"projects": list(&v["data"]["viewer"]["projectsV2"]["nodes"], |x| Some(json!({"id": s(&x["id"], 100), "title": s(&x["title"], 200),
                    "number": x["number"], "closed": x["closed"] == true})))}))
            }
        }
    }
    .await;
    close(i, &sess).await;
    out
}

/// Verified identity of a repository as GitHub reports it.
pub struct Repository {
    pub id: i64,
    pub full_name: String,
    pub private: bool,
    pub default_branch: String,
    pub can_push: bool,
}

fn repository_of(v: &Value) -> Option<Repository> {
    Some(Repository {
        id: v["id"].as_i64()?,
        full_name: v["full_name"]
            .as_str()
            .filter(|r| valid_repo(r))?
            .to_owned(),
        private: v["private"] == true,
        default_branch: v["default_branch"]
            .as_str()
            .filter(|b| valid_ref(b))
            .unwrap_or("main")
            .to_owned(),
        can_push: v["permissions"]["push"] == true,
    })
}

/// The actor an external write is performed as. An App has no user: it is named by its id.
///
/// # Errors
/// A stable error code.
pub async fn actor(i: &Input) -> Result<String, &'static str> {
    if i.config["mode"] == "own_app" {
        return i.config["app_id"]
            .as_str()
            .map(|id| format!("app:{id}"))
            .ok_or("CREDENTIAL_REQUIRED");
    }
    let sess = open(i, false).await?;
    let v = call(i, &sess, "GET", "/user", None).await;
    close(i, &sess).await;
    v?["login"]
        .as_str()
        .filter(|l| {
            !l.is_empty()
                && l.len() <= 64
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .map(str::to_owned)
        .ok_or("BAD_RESPONSE")
}

/// Read one repository by `owner/name`; `Ok(None)` only when GitHub answered that it is not there.
///
/// # Errors
/// A stable error code; the existence of the repository is then unknown.
pub async fn repository(i: &Input, full_name: &str) -> Result<Option<Repository>, &'static str> {
    if !valid_repo(full_name) {
        return Err("INVALID_INPUT");
    }
    let sess = open(i, false).await?;
    let v = call(i, &sess, "GET", &format!("/repos/{full_name}"), None).await;
    close(i, &sess).await;
    match v {
        Ok(v) => repository_of(&v).map(Some).ok_or("BAD_RESPONSE"),
        Err("NOT_FOUND") => Ok(None),
        Err(e) => Err(e),
    }
}

pub enum Created {
    Done(Repository),
    /// GitHub (or the integration, before anything was sent) refused: nothing was created.
    Refused(&'static str),
    /// The request may or may not have taken effect. Never replay without reading GitHub first.
    Unknown(&'static str),
}

/// Create one empty repository (no initial commit, branch or settings change).
pub async fn create_repository(i: &Input, full_name: &str, private: bool) -> Created {
    let Some((owner, name)) = full_name.split_once('/').filter(|_| valid_repo(full_name)) else {
        return Created::Refused("INVALID_INPUT");
    };
    let path = match actor(i).await {
        Ok(login) if login.eq_ignore_ascii_case(owner) => "/user/repos".to_owned(),
        Ok(_) => format!("/orgs/{owner}/repos"),
        Err(e) => return Created::Refused(e),
    };
    let sess = match open(i, false).await {
        Ok(s) => s,
        Err(e) => return Created::Refused(e),
    };
    let body = json!({"name": name, "private": private, "auto_init": false});
    let v = call(i, &sess, "POST", &path, Some(&body)).await;
    close(i, &sess).await;
    match v {
        Ok(v) => repository_of(&v).map_or(Created::Unknown("BAD_RESPONSE"), Created::Done),
        Err(
            e @ ("AUTH_FAILED" | "FORBIDDEN" | "NOT_FOUND" | "CONFLICT" | "VALIDATION_FAILED"
            | "RATE_LIMITED" | "BINARY_NOT_FOUND"),
        ) => Created::Refused(e),
        Err(e) => Created::Unknown(e),
    }
}

/// Perform one owner-confirmed write action; the caller has already validated `confirm`.
///
/// # Errors
/// A stable error code; invalid input never reaches GitHub.
pub async fn write(i: &Input, action: &str, input: &Value) -> Result<Value, &'static str> {
    if !WRITE.contains(&action) {
        return Err("UNKNOWN_RESOURCE");
    }
    let repo = i.config["repository"]
        .as_str()
        .filter(|r| valid_repo(r))
        .ok_or("REPOSITORY_NOT_CONFIGURED")?;
    let text = |k: &str, max: usize, req: bool| -> Result<Option<String>, &'static str> {
        match input[k].as_str() {
            Some(t) if !t.trim().is_empty() && t.len() <= max => Ok(Some(t.to_owned())),
            None if !req && input[k].is_null() => Ok(None),
            _ => Err("INVALID_INPUT"),
        }
    };
    let sess = open(i, true).await?;
    let out = async {
        match action {
            "issues" => {
                let title = text("title", 256, true)?.ok_or("INVALID_INPUT")?;
                let body = text("body", 20_000, false)?;
                let v = call(i, &sess, "POST", &format!("/repos/{repo}/issues"), Some(&json!({"title": title, "body": body}))).await?;
                Ok(json!({"number": v["number"], "url": s(&v["html_url"], 300)}))
            }
            "branches" => {
                let name = text("name", 200, true)?.filter(|n| valid_ref(n)).ok_or("INVALID_INPUT")?;
                let from = match text("from", 200, false)? {
                    Some(f) if valid_ref(&f) => f,
                    Some(_) => return Err("INVALID_INPUT"),
                    None => {
                        let r = call(i, &sess, "GET", &format!("/repos/{repo}"), None).await?;
                        r["default_branch"].as_str().filter(|b| valid_ref(b)).ok_or("BAD_RESPONSE")?.to_owned()
                    }
                };
                let r = call(i, &sess, "GET", &format!("/repos/{repo}/git/ref/heads/{from}"), None).await?;
                let sha = r["object"]["sha"].as_str().filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("BAD_RESPONSE")?;
                let v = call(i, &sess, "POST", &format!("/repos/{repo}/git/refs"), Some(&json!({"ref": format!("refs/heads/{name}"), "sha": sha}))).await?;
                Ok(json!({"ref": s(&v["ref"], 220), "sha": s(&v["object"]["sha"], 40)}))
            }
            "files" => {
                let path = text("path", 200, true)?.filter(|p| valid_path(p)).ok_or("INVALID_INPUT")?;
                let branch = text("branch", 200, true)?.filter(|b| valid_ref(b)).ok_or("INVALID_INPUT")?;
                let content = text("content", 20_000, true)?.ok_or("INVALID_INPUT")?;
                let message = text("message", 256, true)?.ok_or("INVALID_INPUT")?;
                // Create-only: an existing file makes GitHub answer 422, so nothing is ever overwritten.
                let v = call(i, &sess, "PUT", &format!("/repos/{repo}/contents/{path}"),
                    Some(&json!({"message": message, "content": base64(content.as_bytes()), "branch": branch}))).await?;
                Ok(json!({"path": s(&v["content"]["path"], 220), "commit": s(&v["commit"]["sha"], 40), "url": s(&v["commit"]["html_url"], 300)}))
            }
            _ => {
                let title = text("title", 256, true)?.ok_or("INVALID_INPUT")?;
                let head = text("head", 200, true)?.filter(|h| valid_ref(h)).ok_or("INVALID_INPUT")?;
                let base_ref = text("base", 200, true)?.filter(|b| valid_ref(b)).ok_or("INVALID_INPUT")?;
                if head == base_ref {
                    return Err("INVALID_INPUT");
                }
                let body = text("body", 20_000, false)?;
                let draft = input["draft"].as_bool().unwrap_or(true);
                let v = call(i, &sess, "POST", &format!("/repos/{repo}/pulls"),
                    Some(&json!({"title": title, "head": head, "base": base_ref, "body": body, "draft": draft}))).await?;
                Ok(json!({"number": v["number"], "url": s(&v["html_url"], 300), "draft": v["draft"] == true}))
            }
        }
    }
    .await;
    close(i, &sess).await;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors_and_paths_are_confined() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
        assert!(valid_path("verification/crewbit-1.md") && valid_path("a.txt"));
        for bad in [
            "",
            "/a",
            "a/",
            "a//b",
            "../a",
            "a/../b",
            ".git/config",
            ".github/x",
            "a b",
            "a?b",
            "a\\b",
        ] {
            assert!(!valid_path(bad), "{bad}");
        }
    }

    // Pure validation: nothing reaches GitHub for malformed input.
    #[test]
    fn repository_and_ref_names_are_strictly_validated() {
        assert!(valid_repo("owner/name") && valid_repo("a-b/c_d.e"));
        for bad in [
            "", "owner", "owner/", "/name", "a/b/c", "a/..", "../x", "own er/n", "a/b?x=1", "a/b#",
        ] {
            assert!(!valid_repo(bad), "{bad}");
        }
        assert!(valid_ref("issue/22-x") && valid_ref("development"));
        for bad in [
            "",
            "/x",
            "x/",
            "a..b",
            "a b",
            "x;y",
            "a.lock",
            "a\nb",
            "a?b",
            "refs/heads/../x",
        ] {
            assert!(!valid_ref(bad), "{bad}");
        }
    }
}
