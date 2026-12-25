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
    Unsupported(&'static str),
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
    d("github", Class::Github, false, false),
    d("obsidian", Class::Vault, false, false),
    d(
        "email",
        Class::Unsupported("SMTP_CLIENT_REQUIRED"),
        false,
        true,
    ),
    d(
        "telegram",
        Class::Unsupported("TLS_CLIENT_REQUIRED"),
        true,
        true,
    ),
    d(
        "discord",
        Class::Unsupported("TLS_CLIENT_REQUIRED"),
        true,
        true,
    ),
    d("webhooks", Class::Webhook, true, true),
];
#[must_use]
pub fn find(kind: &str) -> Option<&'static Def> {
    CATALOG.iter().find(|d| d.kind == kind)
}

/// Does this instance need a stored credential before it may connect? Local CLIs use the session the owner
/// already verified with the CLI itself; filesystem kinds have no API; remote kinds need a key unless the
/// owner explicitly authorised unauthenticated access (`allow_unauthenticated`).
#[must_use]
pub fn requires_secret(def: &Def, config: &Value) -> bool {
    def.secret
        && matches!(
            def.class,
            Class::Provider | Class::Mcp | Class::Hermes | Class::HttpAdapter | Class::Webhook
        )
        && config["allow_unauthenticated"] != true
}
/// Runtimes that can be asked to run one owner-authorised smoke task.
#[must_use]
pub const fn can_verify_execution(def: &Def) -> bool {
    matches!(def.class, Class::Cli(_) | Class::Hermes)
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

/// Validate and normalise a configuration object for `kind`.
pub fn validate(def: &Def, config: &Value) -> Result<Value, Reject> {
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
                ],
            )?;
            let mut out = json!({"base_url": url_field(m, "base_url")?, "allow_local": flag(m, "allow_local")?, "allow_unauthenticated": flag(m, "allow_unauthenticated")?, "models": models(m)?});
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
            only_keys(m, &["url", "allow_local", "allow_unauthenticated"])?;
            let url = url_field(m, "url")?;
            // Hermes: the server root (default http://127.0.0.1:8642); `/v1` is appended by the adapter, never guessed.
            if def.class == Class::Hermes && url.ends_with("/v1") {
                return Err(("url", "BASE_URL_WITHOUT_V1"));
            }
            Ok(
                json!({"url": url, "allow_local": flag(m, "allow_local")?, "allow_unauthenticated": flag(m, "allow_unauthenticated")?}),
            )
        }
        (Class::Github, _) => {
            only_keys(m, &["mode"])?;
            match m
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("supervised")
            {
                "supervised" => Ok(json!({"mode": "supervised"})),
                "scoped_token" | "own_app" => Err(("mode", "GITHUB_MODE_UNAVAILABLE")),
                _ => Err(("mode", "INVALID_VALUE")),
            }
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
        (Class::Unsupported(_), _) => Err(("kind", "UNSUPPORTED")),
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
