//! GitHub connection verification (T20): the owner's supervised `gh` session, a scoped token, or an own App.
//!
//! Nothing here claims the official Crewbit identity: attribution stays `pending` until a maintainer-verified
//! manifest exists, and the co-author opt-in is only the owner's recorded preference (the trailer itself is
//! added by the SCM flow, never by a connection probe). Credentials are used for read-only verification only;
//! an App installation token created to check repository access is revoked immediately.
use super::probe::{Input, Outcome, bearer, exec, failed, out_err, refs, tiers};
use crate::outbound::OutError;
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde_json::{Value, json};
use std::ffi::OsString;
use tokio_rustls::rustls::pki_types::PrivateKeyDer;
use tokio_rustls::rustls::pki_types::pem::PemObject;

pub(super) fn b64(bytes: &[u8], url: bool) -> String {
    const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let table = if url { URL } else { STD };
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |a, (i, b)| a | (u32::from(*b) << (16 - 8 * i)));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(table[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else if !url {
                out.push('=');
            }
        }
    }
    out
}

fn attribution(opted_in: bool) -> Value {
    json!({"state": "pending", "reason": "MANIFEST_UNAVAILABLE", "opted_in": opted_in})
}

pub async fn probe(i: &Input) -> Outcome {
    let coauthor = i.config["coauthor_opt_in"] == true;
    match i.config["mode"].as_str().unwrap_or("supervised") {
        "scoped_token" => token(i, coauthor).await,
        "own_app" => app(i, coauthor).await,
        _ => {
            let path = i.search_path.clone();
            let repo = i.config["repository"].as_str().map(str::to_owned);
            tokio::task::spawn_blocking(move || {
                supervised(path.as_deref(), coauthor, repo.as_deref())
            })
            .await
            .unwrap_or_else(|_| {
                failed(
                    "PROBE_FAILED",
                    tiers(Value::Null, "unknown", "not_applicable", "unverified"),
                )
            })
        }
    }
}

/// Supervised mode: the owner's own `gh` session (never stored here) names the verified actor.
fn supervised(path: Option<&std::ffi::OsStr>, coauthor: bool, repo: Option<&str>) -> Outcome {
    let env: Vec<(&str, OsString)> = ["HOME", "GH_CONFIG_DIR", "XDG_CONFIG_HOME"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (*k, v)))
        .collect();
    let pending = attribution(coauthor);
    match exec("gh", &["api", "user"], path, &env) {
        Ok(out) => {
            let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
            let (Some(login), Some(id)) = (
                v["login"].as_str().filter(|l| {
                    l.len() <= 64 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }),
                v["id"].as_i64(),
            ) else {
                return failed(
                    "BAD_RESPONSE",
                    tiers(json!(true), "unknown", "not_applicable", "unverified"),
                );
            };
            let mut d = tiers(json!(true), "verified", "verified", "unverified");
            d["mode"] = json!("supervised");
            d["actor"] = json!({"login": login, "id": id, "type": v["type"].as_str().filter(|t| *t == "User" || *t == "Bot").unwrap_or("Unknown")});
            d["attribution"] = pending;
            let mut caps = vec!["actor_verified"];
            // The configured repository (needed by repository reads and confirmed writes) must be reachable with push rights.
            if let Some(repo) = repo {
                match exec("gh", &["api", &format!("/repos/{repo}")], path, &env) {
                    Ok(body) => {
                        let (facts, write) =
                            repo_facts(&serde_json::from_str(&body).unwrap_or(Value::Null));
                        d["repository"] = facts;
                        if !write {
                            return failed("INSUFFICIENT_PERMISSIONS", d);
                        }
                        caps.push("repository_access");
                        d["capability"] = json!("verified");
                    }
                    Err("PROBE_FAILED") => return failed("REPO_NOT_ACCESSIBLE", d),
                    Err(e) => return failed(e, d),
                }
            }
            Outcome {
                status: "connected",
                version: Some(login.to_owned()),
                error: None,
                caps,
                details: d,
            }
        }
        Err("PROBE_FAILED") => failed(
            "AUTH_REQUIRED",
            tiers(json!(true), "rejected", "unknown", "unverified"),
        ),
        Err(e) => failed(
            e,
            tiers(
                json!(e != "BINARY_NOT_FOUND"),
                "unknown",
                "unknown",
                "unverified",
            ),
        ),
    }
}

pub(super) fn api_headers(token: &str) -> Vec<(&'static str, String)> {
    let mut h = vec![
        ("Accept", "application/vnd.github+json".to_owned()),
        ("X-GitHub-Api-Version", "2022-11-28".to_owned()),
    ];
    h.extend(bearer(Some(token)));
    h
}
async fn get(i: &Input, path: &str, token: &str) -> Result<(u16, Value), OutError> {
    let base = i.config["api_base"]
        .as_str()
        .unwrap_or("https://api.github.com");
    let h = api_headers(token);
    let r = i
        .net
        .request("GET", &format!("{base}{path}"), &refs(&h), None, i.policy())
        .await?;
    Ok((
        r.status,
        serde_json::from_slice(&r.body).unwrap_or(Value::Null),
    ))
}
fn actor(v: &Value) -> Option<(String, i64, &'static str)> {
    let login = v["login"].as_str().filter(|l| {
        l.len() <= 64
            && l.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'[' || b == b']')
    })?;
    let kind = if v["type"] == "Bot" {
        "Bot"
    } else if v["type"] == "User" {
        "User"
    } else {
        "Unknown"
    };
    Some((login.to_owned(), v["id"].as_i64()?, kind))
}
/// Repository access as the credential sees it. Pushing is the minimum for coding tasks; admin is reported, never requested.
fn repo_facts(v: &Value) -> (Value, bool) {
    let p = &v["permissions"];
    let flag = |k: &str| p[k] == true;
    let write = flag("push") || flag("maintain") || flag("admin");
    (
        json!({"full_name": v["full_name"].as_str().map(|s| s.chars().take(200).collect::<String>()), "private": v["private"] == true,
            "default_branch": v["default_branch"].as_str().map(|s| s.chars().take(100).collect::<String>()),
            "permissions": {"pull": flag("pull"), "push": flag("push"), "maintain": flag("maintain"), "admin": flag("admin")}}),
        write,
    )
}

async fn token(i: &Input, coauthor: bool) -> Outcome {
    let Some(secret) = i.secret.as_deref() else {
        return failed(
            "CREDENTIAL_REQUIRED",
            tiers(json!(true), "none", "unknown", "unverified"),
        );
    };
    let mut d = tiers(json!(true), "unverified", "unknown", "unverified");
    d["mode"] = json!("scoped_token");
    d["attribution"] = attribution(coauthor);
    let (status, user) = match get(i, "/user", secret).await {
        Ok(r) => r,
        Err(e) => return out_err(e, "unverified"),
    };
    d["connectivity"] = json!("verified");
    if status == 401 || status == 403 {
        d["authentication"] = json!("rejected");
        return failed("AUTH_FAILED", d);
    }
    let Some((login, id, kind)) = (status == 200).then(|| actor(&user)).flatten() else {
        return failed("BAD_RESPONSE", d);
    };
    d["authentication"] = json!("verified");
    d["actor"] = json!({"login": login, "id": id, "type": kind});
    let mut caps = vec!["actor_verified"];
    if let Some(repo) = i.config["repository"].as_str() {
        match get(i, &format!("/repos/{repo}"), secret).await {
            Ok((200, v)) => {
                let (facts, write) = repo_facts(&v);
                d["repository"] = facts;
                if !write {
                    return failed("INSUFFICIENT_PERMISSIONS", d);
                }
                caps.push("repository_access");
                d["capability"] = json!("verified");
            }
            Ok((401 | 403 | 404, _)) => return failed("REPO_NOT_ACCESSIBLE", d),
            Ok(_) => return failed("BAD_RESPONSE", d),
            Err(e) => return out_err(e, "verified"),
        }
    }
    Outcome {
        status: "connected",
        version: Some(login),
        error: None,
        caps,
        details: d,
    }
}

/// RS256 JWT for the App (10 minute lifetime, 60 s clock allowance), signed with `ring`.
pub(super) fn app_jwt(app_id: &str, pem: &str, now: i64) -> Result<String, &'static str> {
    let key = PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(|_| "INVALID_PRIVATE_KEY")?;
    let pair = match &key {
        PrivateKeyDer::Pkcs1(k) => RsaKeyPair::from_der(k.secret_pkcs1_der()),
        PrivateKeyDer::Pkcs8(k) => RsaKeyPair::from_pkcs8(k.secret_pkcs8_der()),
        _ => return Err("INVALID_PRIVATE_KEY"),
    }
    .map_err(|_| "INVALID_PRIVATE_KEY")?;
    let head = b64(br#"{"alg":"RS256","typ":"JWT"}"#, true);
    let claims = b64(
        json!({"iat": now - 60, "exp": now + 540, "iss": app_id})
            .to_string()
            .as_bytes(),
        true,
    );
    let signing = format!("{head}.{claims}");
    let mut sig = vec![0u8; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signing.as_bytes(),
        &mut sig,
    )
    .map_err(|_| "INVALID_PRIVATE_KEY")?;
    Ok(format!("{signing}.{}", b64(&sig, true)))
}

#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
async fn app(i: &Input, coauthor: bool) -> Outcome {
    let (Some(pem), Some(app_id), Some(inst)) = (
        i.secret.as_deref(),
        i.config["app_id"].as_str(),
        i.config["installation_id"].as_str(),
    ) else {
        return failed(
            "CREDENTIAL_REQUIRED",
            tiers(json!(true), "none", "unknown", "unverified"),
        );
    };
    let mut d = tiers(json!(true), "unverified", "unknown", "unverified");
    d["mode"] = json!("own_app");
    d["attribution"] = attribution(coauthor);
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_secs()),
    )
    .unwrap_or(0);
    let jwt = match app_jwt(app_id, pem, now) {
        Ok(j) => j,
        Err(code) => {
            d["authentication"] = json!("rejected");
            return failed(code, d);
        }
    };
    let (status, info) = match get(i, "/app", &jwt).await {
        Ok(r) => r,
        Err(e) => return out_err(e, "unverified"),
    };
    d["connectivity"] = json!("verified");
    if status == 401 || status == 403 {
        d["authentication"] = json!("rejected");
        return failed("AUTH_FAILED", d);
    }
    if status != 200 {
        return failed("BAD_RESPONSE", d);
    }
    if info["id"] != app_id.parse::<u64>().unwrap_or(0) {
        d["authentication"] = json!("rejected");
        return failed("APP_ID_MISMATCH", d);
    }
    d["authentication"] = json!("verified");
    d["app"] = json!({"id": app_id, "slug": info["slug"].as_str().map(|s| s.chars().take(100).collect::<String>()), "permissions": info["permissions"]});
    let (status, install) = match get(i, &format!("/app/installations/{inst}"), &jwt).await {
        Ok(r) => r,
        Err(e) => return out_err(e, "verified"),
    };
    if status == 404 {
        return failed("INSTALLATION_NOT_FOUND", d);
    }
    if status != 200 {
        return failed("BAD_RESPONSE", d);
    }
    d["installation"] = json!({"id": inst, "account": install["account"]["login"].as_str().map(|s| s.chars().take(100).collect::<String>()),
        "repository_selection": install["repository_selection"], "permissions": install["permissions"]});
    let mut caps = vec!["app_verified", "installation_verified"];
    if let Some(repo) = i.config["repository"].as_str() {
        let name = repo.split_once('/').map_or(repo, |(_, n)| n);
        let base = i.config["api_base"]
            .as_str()
            .unwrap_or("https://api.github.com");
        let h = api_headers(&jwt);
        let created = i
            .net
            .request(
                "POST",
                &format!("{base}/app/installations/{inst}/access_tokens"),
                &refs(&h),
                Some(json!({"repositories": [name]}).to_string().as_bytes()),
                i.policy(),
            )
            .await;
        let installation_token = match created {
            Ok(r) if r.status == 201 => serde_json::from_slice::<Value>(&r.body)
                .ok()
                .and_then(|v| v["token"].as_str().map(str::to_owned)),
            Ok(r) if r.status == 404 || r.status == 422 => return failed("REPO_NOT_ACCESSIBLE", d),
            Ok(r) if r.status == 401 || r.status == 403 => return failed("AUTH_FAILED", d),
            Ok(_) => None,
            Err(e) => return out_err(e, "verified"),
        };
        let Some(t) = installation_token else {
            return failed("BAD_RESPONSE", d);
        };
        let checked = get(i, &format!("/repos/{repo}"), &t).await;
        // The short-lived token only existed to read repository permissions; revoke it right away.
        let hh = api_headers(&t);
        let _ = i
            .net
            .request(
                "DELETE",
                &format!("{base}/installation/token"),
                &refs(&hh),
                None,
                i.policy(),
            )
            .await;
        match checked {
            Ok((200, v)) => {
                let (facts, write) = repo_facts(&v);
                d["repository"] = facts;
                if !write {
                    return failed("INSUFFICIENT_PERMISSIONS", d);
                }
                caps.push("repository_access");
                d["capability"] = json!("verified");
            }
            Ok((401 | 403 | 404, _)) => return failed("REPO_NOT_ACCESSIBLE", d),
            Ok(_) => return failed("BAD_RESPONSE", d),
            Err(e) => return out_err(e, "verified"),
        }
    }
    Outcome {
        status: "connected",
        version: info["slug"].as_str().map(|s| s.chars().take(64).collect()),
        error: None,
        caps,
        details: d,
    }
}
