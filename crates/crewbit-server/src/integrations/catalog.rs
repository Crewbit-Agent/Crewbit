//! Integration kinds, their configuration schemas and what each one may store. Unknown config keys are
//! rejected; nothing here ever runs a command taken from configuration.
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Local CLI probed with a fixed `--version` invocation.
    Cli(&'static str),
    /// Model API (`openai` / `anthropic` protocol; custom picks one in its config).
    Provider,
    /// Hermes Agent API server (OpenAI-compatible HTTP surface plus `/v1/runs`), optional runtime.
    Hermes,
    /// MCP server: a tool/capability protocol, never an agent runtime by itself.
    Mcp,
    HttpAdapter,
    Github,
    Vault,
    Webhook,
    /// Telegram Bot API (`getMe`, `getChat`, `sendMessage`).
    Telegram,
    /// Discord webhook (`GET` verifies it, `POST` delivers).
    Discord,
    /// SMTP submission over TLS (`EHLO`, `STARTTLS`, `AUTH`, `MAIL`/`RCPT`/`DATA`).
    Email,
}
pub struct Def {
    pub kind: &'static str,
    pub class: Class,
    /// More than one configured instance allowed.
    pub multiple: bool,
    /// May hold an encrypted credential.
    pub secret: bool,
}
const fn d(kind: &'static str, class: Class, multiple: bool, secret: bool) -> Def {
    Def {
        kind,
        class,
        multiple,
        secret,
    }
}
/// Display order of the Integrations page (native Markdown and in-app notifications stay core).
pub const CATALOG: &[Def] = &[
    d("hermes", Class::Hermes, false, true),
    d("open_code", Class::Cli("opencode"), false, false),
    d("codex", Class::Cli("codex"), false, false),
    d("claude_code", Class::Cli("claude"), false, false),
    d("adapter", Class::HttpAdapter, true, true),
    d("mcp", Class::Mcp, true, true),
    d("anthropic", Class::Provider, true, true),
    d("openai", Class::Provider, true, true),
    d("custom-model", Class::Provider, true, true),
    d("github", Class::Github, true, true),
    d("obsidian", Class::Vault, false, false),
    d("email", Class::Email, false, true),
    d("telegram", Class::Telegram, true, true),
    d("discord", Class::Discord, true, true),
    d("webhooks", Class::Webhook, true, true),
];
#[must_use]
pub fn find(kind: &str) -> Option<&'static Def> {
    CATALOG.iter().find(|d| d.kind == kind)
}

/// Does this instance need a stored credential before it may connect? Local CLIs use the session the owner
/// already verified with the CLI itself; filesystem kinds have no API; GitHub supervised mode uses the owner's
/// `gh` session. Notification services always authenticate. The remaining remote kinds need a key unless the
/// owner explicitly authorised unauthenticated access to a private endpoint (`allow_unauthenticated`).
#[must_use]
pub fn requires_secret(def: &Def, config: &Value) -> bool {
    match def.class {
        Class::Provider | Class::Mcp | Class::Hermes | Class::HttpAdapter => {
            config["allow_unauthenticated"] != true
        }
        Class::Webhook | Class::Telegram | Class::Discord | Class::Email => true,
        Class::Github => matches!(config["mode"].as_str(), Some("scoped_token" | "own_app")),
        Class::Cli(_) | Class::Vault => false,
    }
}
/// May a credential be stored for this configuration (GitHub supervised mode keeps none)?
#[must_use]
pub fn accepts_secret(def: &Def, config: &Value) -> bool {
    def.secret && (def.class != Class::Github || requires_secret(def, config))
}
/// Kinds whose configuration can ask for the owner-authorised unauthenticated mode (private endpoints only).
pub const fn may_be_unauthenticated(class: Class) -> bool {
    matches!(
        class,
        Class::Provider | Class::Mcp | Class::Hermes | Class::HttpAdapter
    )
}
/// Content check for a credential before it is stored (a Discord credential is a webhook URL).
/// # Errors
/// Returns the rejection code for a credential that cannot belong to this kind.
pub fn check_secret(def: &Def, config: &Value, secret: &str) -> Result<(), &'static str> {
    // An endpoint cannot be both "intentionally unauthenticated" and carry a credential: the status shown to the
    // owner (and the request sent) must agree.
    if may_be_unauthenticated(def.class) && config["allow_unauthenticated"] == true {
        return Err("UNAUTHENTICATED_WITH_CREDENTIAL");
    }
    match def.class {
        Class::Discord => {
            let rest = secret.strip_prefix("https://").or_else(|| {
                (config["allow_local"] == true)
                    .then(|| secret.strip_prefix("http://"))
                    .flatten()
            });
            let ok = rest
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(host, path)| {
                    !host.is_empty()
                        && !host.contains(['@', '?', '#'])
                        && path.strip_prefix("api/webhooks/").is_some_and(|t| {
                            t.split_once('/').is_some_and(|(id, tok)| {
                                !id.is_empty()
                                    && id.bytes().all(|b| b.is_ascii_digit())
                                    && !tok.is_empty()
                                    && tok.bytes().all(|b| {
                                        b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
                                    })
                            })
                        })
                });
            if ok {
                Ok(())
            } else {
                Err("INVALID_WEBHOOK_URL")
            }
        }
        Class::Github if config["mode"] == "own_app" => {
            if secret.contains("PRIVATE KEY") {
                Ok(())
            } else {
                Err("INVALID_PRIVATE_KEY")
            }
        }
        Class::Telegram if secret.bytes().any(|b| b.is_ascii_whitespace() || b == b'/') => {
            Err("INVALID_VALUE")
        }
        _ => Ok(()),
    }
}
/// Notification services that can deliver one labelled test message on explicit owner request.
#[must_use]
pub const fn can_deliver_test(def: &Def) -> bool {
    matches!(def.class, Class::Telegram | Class::Discord | Class::Email)
}
/// Runtimes that can be asked to run one owner-authorised smoke task.
#[must_use]
pub const fn can_verify_execution(def: &Def) -> bool {
    matches!(
        def.class,
        Class::Cli(_) | Class::Hermes | Class::HttpAdapter
    )
}

/// Providers that can be asked for one owner-authorised (billable) inference request.
#[must_use]
pub const fn can_infer(def: &Def) -> bool {
    matches!(def.class, Class::Provider)
}

pub type Reject = (&'static str, &'static str); // (field, code)

fn only_keys(m: &Map<String, Value>, allowed: &[&str]) -> Result<(), Reject> {
    m.keys()
        .find(|k| !allowed.contains(&k.as_str()))
        .map_or(Ok(()), |_| Err(("config", "UNKNOWN_FIELD")))
}
fn url_field(m: &Map<String, Value>, key: &'static str) -> Result<String, Reject> {
    let v = m
        .get(key)
        .and_then(Value::as_str)
        .ok_or((key, "REQUIRED"))?
        .trim();
    let rest = v
        .strip_prefix("http://")
        .or_else(|| v.strip_prefix("https://"))
        .ok_or((key, "INVALID_URL"))?;
    if v.len() > 512
        || rest.is_empty()
        || rest.starts_with('/')
        || rest.contains(['@', '?', '#', ' '])
        || v.chars().any(char::is_control)
    {
        return Err((key, "INVALID_URL"));
    }
    Ok(v.trim_end_matches('/').to_owned())
}
fn flag(m: &Map<String, Value>, key: &'static str) -> Result<bool, Reject> {
    m.get(key)
        .map_or(Ok(false), |v| v.as_bool().ok_or((key, "INVALID_VALUE")))
}
/// `allow_unauthenticated` is accepted only where the protocol can run without a credential and only together
/// with an explicitly allowed local/private endpoint.
fn unauth(def: &Def, m: &Map<String, Value>) -> Result<bool, Reject> {
    let on = flag(m, "allow_unauthenticated")?;
    if on && !(may_be_unauthenticated(def.class) && flag(m, "allow_local")?) {
        return Err(("allow_unauthenticated", "NOT_PERMITTED"));
    }
    Ok(on)
}
fn models(m: &Map<String, Value>) -> Result<Vec<String>, Reject> {
    let Some(v) = m.get("models") else {
        return Ok(vec![]);
    };
    let a = v
        .as_array()
        .filter(|a| a.len() <= 50)
        .ok_or(("models", "INVALID_VALUE"))?;
    a.iter()
        .map(|x| {
            x.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 120 && s.chars().all(|c| !c.is_control()))
                .map(str::to_owned)
                .ok_or(("models", "INVALID_VALUE"))
        })
        .collect()
}

/// MCP tool allow-list: at most 50 plain tool names.
fn tool_names(m: &Map<String, Value>) -> Result<Vec<String>, Reject> {
    let a = m
        .get("allowed_tools")
        .and_then(Value::as_array)
        .filter(|a| a.len() <= 50)
        .ok_or(("allowed_tools", "INVALID_VALUE"))?;
    a.iter()
        .map(|x| {
            x.as_str()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 80
                        && s.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/')
                        })
                })
                .map(str::to_owned)
                .ok_or(("allowed_tools", "INVALID_VALUE"))
        })
        .collect()
}

fn model_name(v: &Value) -> Result<String, Reject> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 120 && s.chars().all(|c| !c.is_control()))
        .map(str::to_owned)
        .ok_or(("default_model", "INVALID_VALUE"))
}

/// One plain mailbox: no display name, no control characters, nothing that could add headers or recipients.
fn address(m: &Map<String, Value>, key: &'static str) -> Result<String, Reject> {
    let v = m
        .get(key)
        .and_then(Value::as_str)
        .ok_or((key, "REQUIRED"))?
        .trim();
    let ok = v.len() <= 254
        && v.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && local
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
                && domain.contains('.')
                && domain
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        });
    if ok {
        Ok(v.to_owned())
    } else {
        Err((key, "INVALID_VALUE"))
    }
}
fn github_config(m: &Map<String, Value>) -> Result<Value, Reject> {
    only_keys(
        m,
        &[
            "mode",
            "repository",
            "app_id",
            "installation_id",
            "api_base",
            "allow_local",
            "coauthor_opt_in",
        ],
    )?;
    let mode = m
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("supervised");
    if !["supervised", "scoped_token", "own_app"].contains(&mode) {
        return Err(("mode", "INVALID_VALUE"));
    }
    let repository = match m.get("repository").and_then(Value::as_str).map(str::trim) {
        None | Some("") => None,
        Some(r) => {
            let part = |p: &str| {
                !p.is_empty()
                    && p.len() <= 100
                    && p.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            };
            let ok = r.split_once('/').is_some_and(|(o, n)| part(o) && part(n));
            if !ok {
                return Err(("repository", "INVALID_VALUE"));
            }
            Some(r.to_owned())
        }
    };
    let id = |key: &'static str| -> Result<Option<String>, Reject> {
        match m.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(t))
                if !t.trim().is_empty()
                    && t.trim().len() <= 20
                    && t.trim().bytes().all(|b| b.is_ascii_digit()) =>
            {
                Ok(Some(t.trim().to_owned()))
            }
            _ => Err((key, "INVALID_VALUE")),
        }
    };
    let (app_id, installation_id) = (id("app_id")?, id("installation_id")?);
    if mode == "own_app" && (app_id.is_none() || installation_id.is_none()) {
        return Err((
            if app_id.is_none() {
                "app_id"
            } else {
                "installation_id"
            },
            "REQUIRED",
        ));
    }
    if mode != "own_app" && (app_id.is_some() || installation_id.is_some()) {
        return Err(("app_id", "UNKNOWN_FIELD"));
    }
    let supplied = m.get("api_base").is_some_and(|v| !v.is_null());
    if mode == "supervised" && supplied {
        return Err(("mode", "SUPERVISED_USES_GH_SESSION"));
    }
    let api_base = if mode == "supervised" {
        Value::Null
    } else if supplied {
        json!(url_field(m, "api_base")?)
    } else {
        json!("https://api.github.com")
    };
    Ok(
        json!({"mode": mode, "repository": repository, "app_id": app_id, "installation_id": installation_id,
        "api_base": api_base, "allow_local": flag(m, "allow_local")?, "coauthor_opt_in": flag(m, "coauthor_opt_in")?}),
    )
}

/// Validate and normalise a configuration object for `kind`.
///
/// # Errors
/// Returns `(field, code)` for the first invalid or unknown field.
pub fn validate(def: &Def, config: &Value) -> Result<Value, Reject> {
    let m = config.as_object().ok_or(("config", "INVALID_VALUE"))?;
    // Owner opt-ins to route Crewbit alerts through a notification channel (default off, channels only). Integration
    // alerts and Crew alerts are separate consents.
    let mut rest = m.clone();
    let mut chosen = Vec::new();
    for key in ["notify_alerts", "notify_crew_alerts"] {
        if !m.contains_key(key) {
            continue;
        }
        if !matches!(
            def.class,
            Class::Telegram | Class::Discord | Class::Email | Class::Webhook
        ) {
            return Err((key, "UNKNOWN_FIELD"));
        }
        if flag(m, key)? {
            chosen.push(key);
        }
        rest.remove(key);
    }
    if rest.len() != m.len() {
        let mut out = validate_inner(def, &Value::Object(rest))?;
        for key in chosen {
            out[key] = json!(true);
        }
        return Ok(out);
    }
    validate_inner(def, config)
}

#[allow(clippy::too_many_lines)]
fn validate_inner(def: &Def, config: &Value) -> Result<Value, Reject> {
    let m = config.as_object().ok_or(("config", "INVALID_VALUE"))?;
    match (def.class, def.kind) {
        (Class::Cli(_), _) => only_keys(m, &[]).map(|()| json!({})),
        (Class::Provider, kind) => {
            only_keys(
                m,
                &[
                    "base_url",
                    "allow_local",
                    "models",
                    "protocol",
                    "allow_unauthenticated",
                    "default_model",
                ],
            )?;
            let mut out = json!({"base_url": url_field(m, "base_url")?, "allow_local": flag(m, "allow_local")?, "allow_unauthenticated": unauth(def, m)?, "models": models(m)?});
            if let Some(v) = m.get("default_model").filter(|v| !v.is_null()) {
                out["default_model"] = json!(model_name(v)?);
            }
            if kind == "custom-model" {
                let p = m
                    .get("protocol")
                    .and_then(Value::as_str)
                    .filter(|p| ["openai", "anthropic"].contains(p))
                    .ok_or(("protocol", "INVALID_VALUE"))?;
                out["protocol"] = json!(p);
                if out["models"].as_array().is_some_and(Vec::is_empty) {
                    return Err(("models", "REQUIRED"));
                }
            } else if m.contains_key("protocol") {
                return Err(("protocol", "UNKNOWN_FIELD"));
            }
            Ok(out)
        }
        (Class::Mcp | Class::HttpAdapter | Class::Webhook | Class::Hermes, _) => {
            only_keys(
                m,
                &[
                    "url",
                    "allow_local",
                    "allow_unauthenticated",
                    "allowed_tools",
                ],
            )?;
            let url = url_field(m, "url")?;
            // Hermes: the server root (default http://127.0.0.1:8642); `/v1` is appended by the adapter, never guessed.
            if def.class == Class::Hermes && url.ends_with("/v1") {
                return Err(("url", "BASE_URL_WITHOUT_V1"));
            }
            let mut out = json!({"url": url, "allow_local": flag(m, "allow_local")?, "allow_unauthenticated": unauth(def, m)?});
            if m.contains_key("allowed_tools") {
                if def.class != Class::Mcp {
                    return Err(("allowed_tools", "UNKNOWN_FIELD"));
                }
                out["allowed_tools"] = json!(tool_names(m)?);
            }
            Ok(out)
        }
        (Class::Github, _) => github_config(m),
        (Class::Telegram, _) => {
            only_keys(m, &["api_base", "chat_id", "allow_local"])?;
            let chat = m
                .get("chat_id")
                .and_then(Value::as_str)
                .ok_or(("chat_id", "REQUIRED"))?
                .trim();
            if chat.is_empty()
                || chat.len() > 64
                || !chat
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'@'))
            {
                return Err(("chat_id", "INVALID_VALUE"));
            }
            let base = if m.contains_key("api_base") {
                url_field(m, "api_base")?
            } else {
                "https://api.telegram.org".to_owned()
            };
            Ok(json!({"api_base": base, "chat_id": chat, "allow_local": flag(m, "allow_local")?}))
        }
        (Class::Discord, _) => {
            only_keys(m, &["allow_local"])?;
            Ok(json!({"allow_local": flag(m, "allow_local")?}))
        }
        (Class::Email, _) => {
            only_keys(
                m,
                &[
                    "host",
                    "port",
                    "security",
                    "username",
                    "from",
                    "to",
                    "allow_local",
                ],
            )?;
            let host = m
                .get("host")
                .and_then(Value::as_str)
                .ok_or(("host", "REQUIRED"))?
                .trim();
            if host.is_empty()
                || host.len() > 253
                || !host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
            {
                return Err(("host", "INVALID_VALUE"));
            }
            let port = m
                .get("port")
                .and_then(Value::as_u64)
                .filter(|p| (1..=65535).contains(p))
                .ok_or(("port", "INVALID_VALUE"))?;
            let security = m
                .get("security")
                .and_then(Value::as_str)
                .filter(|s| ["starttls", "tls", "none"].contains(s))
                .ok_or(("security", "INVALID_VALUE"))?;
            let allow = flag(m, "allow_local")?;
            // Plain SMTP would send the password in clear text: only to an owner-approved local relay.
            if security == "none" && !allow {
                return Err(("security", "CLEARTEXT_NOT_ALLOWED"));
            }
            let username = m
                .get("username")
                .and_then(Value::as_str)
                .ok_or(("username", "REQUIRED"))?
                .trim();
            if username.is_empty() || username.len() > 254 || username.chars().any(char::is_control)
            {
                return Err(("username", "INVALID_VALUE"));
            }
            let from = address(m, "from")?;
            let to = address(m, "to")?;
            Ok(
                json!({"host": host, "port": port, "security": security, "username": username, "from": from, "to": to, "allow_local": allow}),
            )
        }
        (Class::Vault, _) => {
            only_keys(m, &["path", "access"])?;
            let path = m
                .get("path")
                .and_then(Value::as_str)
                .ok_or(("path", "REQUIRED"))?
                .trim();
            let p = std::path::Path::new(path);
            if !p.is_absolute()
                || path.len() > 400
                || path.chars().any(char::is_control)
                || p.components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(("path", "INVALID_PATH"));
            }
            let access = m
                .get("access")
                .and_then(Value::as_str)
                .filter(|a| ["read_only", "read_write"].contains(a))
                .ok_or(("access", "INVALID_VALUE"))?;
            Ok(json!({"path": path, "access": access}))
        }
    }
}
/// Config safe to return to the browser (the vault path stays on the server).
#[must_use]
pub fn public_config(kind: &str, config: &Value) -> Value {
    let mut c = config.clone();
    if kind == "obsidian"
        && let Some(path) = c.get("path").and_then(Value::as_str).map(str::to_owned)
    {
        {
            let name = std::path::Path::new(&path)
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            c.as_object_mut().map(|o| o.remove("path"));
            c["vault_name"] = json!(name);
        }
    }
    c
}
