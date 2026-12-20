use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

use thiserror::Error;
use url::Url;

/// Default bind address: loopback only.
pub const DEFAULT_BIND: &str = "127.0.0.1:8080";
/// Default persistent data directory.
pub const DEFAULT_DATA_DIR: &str = "/var/lib/crewbit";
/// Default built SPA directory served by the Rust server.
pub const DEFAULT_WEB_DIR: &str = "web/dist";
/// Default public origin placeholder (`.invalid` never resolves).
pub const DEFAULT_PUBLIC_ORIGIN: &str = "https://crewbit.example.invalid";
/// Default SQLite database path.
pub const DEFAULT_DATABASE_PATH: &str = "/var/lib/crewbit/crewbit.sqlite";
/// Default master key file path; not read during T01 startup.
pub const DEFAULT_MASTER_KEY_FILE: &str = "/run/secrets/crewbit_master";
/// Default session idle timeout in seconds.
pub const DEFAULT_SESSION_IDLE_SECONDS: u64 = 900;
/// Default session absolute timeout in seconds.
pub const DEFAULT_SESSION_ABSOLUTE_SECONDS: u64 = 43_200;
/// Default log retention in days.
pub const DEFAULT_LOG_RETENTION_DAYS: u32 = 30;
/// Default maximum concurrent agent runs.
pub const DEFAULT_MAX_CONCURRENT_RUNS: usize = 1;
/// Default integration branch.
pub const DEFAULT_INTEGRATION_BRANCH: &str = "development";
/// Default release branch.
pub const DEFAULT_RELEASE_BRANCH: &str = "main";

/// Invalid or conflicting startup configuration.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    /// A single environment key has an invalid value.
    #[error("invalid value for {key}: {reason}")]
    Invalid {
        /// Environment key name.
        key: &'static str,
        /// Safe reason without echoing secret values.
        reason: String,
    },
    /// Two individually valid settings conflict with each other.
    #[error("conflicting configuration: {reason}")]
    Conflict {
        /// Safe conflict description.
        reason: String,
    },
}

/// Supported structured log levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    /// Verbose trace logging.
    Trace,
    /// Debug logging.
    Debug,
    /// Informational logging.
    Info,
    /// Warning logging.
    Warn,
    /// Error-only logging.
    Error,
}

impl LogLevel {
    /// Stable lowercase representation used by tracing filters.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LogLevel {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "trace" => Ok(Self::Trace),
            "debug" => Ok(Self::Debug),
            "info" => Ok(Self::Info),
            "warn" => Ok(Self::Warn),
            "error" => Ok(Self::Error),
            _ => Err(()),
        }
    }
}

/// Configurable knowledge mode. Native SQLite/Markdown always works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnowledgeMode {
    /// Native SQLite FTS5 + Markdown only.
    Native,
    /// Native knowledge plus explicitly opted-in Obsidian vault sync.
    NativePlusObsidian,
}

impl KnowledgeMode {
    /// Stable lowercase config value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::NativePlusObsidian => "native_plus_obsidian",
        }
    }
}

impl FromStr for KnowledgeMode {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "native" => Ok(Self::Native),
            "native_plus_obsidian" => Ok(Self::NativePlusObsidian),
            _ => Err(()),
        }
    }
}

/// GitHub integration mode. Disconnected is always valid and is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubMode {
    /// No GitHub integration configured.
    Disconnected,
    /// Owner-supervised local Git/gh workflow.
    Supervised,
    /// Separately authorized scoped automation token.
    ScopedToken,
    /// Optional owner-owned GitHub App.
    OwnApp,
}

impl GithubMode {
    /// Stable lowercase config value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Supervised => "supervised",
            Self::ScopedToken => "scoped_token",
            Self::OwnApp => "own_app",
        }
    }
}

impl FromStr for GithubMode {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "disconnected" => Ok(Self::Disconnected),
            "supervised" => Ok(Self::Supervised),
            "scoped_token" => Ok(Self::ScopedToken),
            "own_app" => Ok(Self::OwnApp),
            _ => Err(()),
        }
    }
}

/// Validated startup configuration loaded from environment variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Bind address for the HTTP service.
    pub bind: SocketAddr,
    /// Dedicated persistent data directory.
    pub data_dir: PathBuf,
    /// Directory containing the built SPA (`index.html` and assets).
    pub web_dir: PathBuf,
    /// Public origin without embedded credentials.
    pub public_origin: String,
    /// SQLite database path.
    pub database_path: PathBuf,
    /// External master key file path; only read by storage/auth tasks.
    pub master_key_file: PathBuf,
    /// Whether first-run local bootstrap is enabled.
    pub bootstrap_enabled: bool,
    /// Session idle timeout in seconds.
    pub session_idle_seconds: u64,
    /// Session absolute timeout in seconds.
    pub session_absolute_seconds: u64,
    /// Maximum concurrent agent runs.
    pub max_concurrent_runs: usize,
    /// Canonical task integration branch.
    pub integration_branch: String,
    /// Production release branch; maintained by humans only.
    pub release_branch: String,
    /// Structured log level.
    pub log_level: LogLevel,
    /// Log retention in days.
    pub log_retention_days: u32,
    /// Explicit owner opt-in for optional Obsidian sync.
    pub obsidian_enabled: bool,
    /// Requested knowledge mode.
    pub knowledge_mode: KnowledgeMode,
    /// GitHub integration mode.
    pub github_mode: GithubMode,
    /// Explicit owner opt-in for co-author attribution.
    pub coauthor_enabled: bool,
}

impl Config {
    /// Load and validate configuration from the process environment.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a value is malformed or settings conflict.
    pub fn from_env() -> Result<Self, ConfigError> {
        // Empty and non-Unicode values both fail closed, without logging values.
        Self::from_lookup(|key| match std::env::var(key) {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => Some(String::new()),
        })
    }

    /// Load and validate configuration using a caller-supplied lookup function.
    ///
    /// An absent key uses the documented default. A present but empty or
    /// whitespace-only value is rejected as invalid rather than silently
    /// falling back.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a value is malformed or settings conflict.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let bind = parse_value("CREWBIT_BIND", &lookup, DEFAULT_BIND, parse_socket_addr)?;
        let data_dir = PathBuf::from(parse_string("CREWBIT_DATA_DIR", &lookup, DEFAULT_DATA_DIR)?);
        let web_dir = PathBuf::from(parse_string("CREWBIT_WEB_DIR", &lookup, DEFAULT_WEB_DIR)?);
        let public_origin = parse_string("CREWBIT_PUBLIC_ORIGIN", &lookup, DEFAULT_PUBLIC_ORIGIN)?;
        validate_public_origin(&public_origin)?;
        let database_path = PathBuf::from(parse_string(
            "CREWBIT_DATABASE_PATH",
            &lookup,
            DEFAULT_DATABASE_PATH,
        )?);
        let master_key_file = PathBuf::from(parse_string(
            "CREWBIT_MASTER_KEY_FILE",
            &lookup,
            DEFAULT_MASTER_KEY_FILE,
        )?);
        let bootstrap_enabled =
            parse_value("CREWBIT_BOOTSTRAP_ENABLED", &lookup, "false", parse_bool)?;
        let session_idle_seconds =
            parse_value("CREWBIT_SESSION_IDLE_SECONDS", &lookup, "900", parse_u64)?;
        let session_absolute_seconds = parse_value(
            "CREWBIT_SESSION_ABSOLUTE_SECONDS",
            &lookup,
            "43200",
            parse_u64,
        )?;
        let max_concurrent_runs =
            parse_value("CREWBIT_MAX_CONCURRENT_RUNS", &lookup, "1", parse_usize)?;
        let integration_branch = parse_string(
            "CREWBIT_INTEGRATION_BRANCH",
            &lookup,
            DEFAULT_INTEGRATION_BRANCH,
        )?;
        validate_branch_name("CREWBIT_INTEGRATION_BRANCH", &integration_branch)?;
        if integration_branch != DEFAULT_INTEGRATION_BRANCH {
            return Err(ConfigError::Invalid {
                key: "CREWBIT_INTEGRATION_BRANCH",
                reason: "must be development; task integration cannot target another branch"
                    .to_owned(),
            });
        }
        let release_branch =
            parse_string("CREWBIT_RELEASE_BRANCH", &lookup, DEFAULT_RELEASE_BRANCH)?;
        validate_branch_name("CREWBIT_RELEASE_BRANCH", &release_branch)?;
        let log_level = parse_value("CREWBIT_LOG_LEVEL", &lookup, "info", |value| {
            value
                .parse::<LogLevel>()
                .map_err(|()| "expected one of trace, debug, info, warn, error".to_owned())
        })?;
        let log_retention_days =
            parse_value("CREWBIT_LOG_RETENTION_DAYS", &lookup, "30", parse_u32)?;
        let obsidian_enabled =
            parse_value("CREWBIT_OBSIDIAN_ENABLED", &lookup, "false", parse_bool)?;
        let knowledge_mode = parse_value("CREWBIT_KNOWLEDGE_MODE", &lookup, "native", |value| {
            value
                .parse::<KnowledgeMode>()
                .map_err(|()| "expected one of native, native_plus_obsidian".to_owned())
        })?;
        let github_mode = parse_value("CREWBIT_GITHUB_MODE", &lookup, "disconnected", |value| {
            value.parse::<GithubMode>().map_err(|()| {
                "expected one of disconnected, supervised, scoped_token, own_app".to_owned()
            })
        })?;
        let coauthor_enabled =
            parse_value("CREWBIT_COAUTHOR_ENABLED", &lookup, "false", parse_bool)?;

        let config = Self {
            bind,
            data_dir,
            web_dir,
            public_origin,
            database_path,
            master_key_file,
            bootstrap_enabled,
            session_idle_seconds,
            session_absolute_seconds,
            max_concurrent_runs,
            integration_branch,
            release_branch,
            log_level,
            log_retention_days,
            obsidian_enabled,
            knowledge_mode,
            github_mode,
            coauthor_enabled,
        };
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.session_idle_seconds == 0 {
            return Err(ConfigError::Invalid {
                key: "CREWBIT_SESSION_IDLE_SECONDS",
                reason: "must be greater than zero".to_owned(),
            });
        }
        if self.session_absolute_seconds == 0 {
            return Err(ConfigError::Invalid {
                key: "CREWBIT_SESSION_ABSOLUTE_SECONDS",
                reason: "must be greater than zero".to_owned(),
            });
        }
        if self.session_idle_seconds > self.session_absolute_seconds {
            return Err(ConfigError::Conflict {
                reason:
                    "CREWBIT_SESSION_IDLE_SECONDS must not exceed CREWBIT_SESSION_ABSOLUTE_SECONDS"
                        .to_owned(),
            });
        }
        if !(1..=64).contains(&self.max_concurrent_runs) {
            return Err(ConfigError::Invalid {
                key: "CREWBIT_MAX_CONCURRENT_RUNS",
                reason: "must be between 1 and 64".to_owned(),
            });
        }
        if self.log_retention_days == 0 {
            return Err(ConfigError::Invalid {
                key: "CREWBIT_LOG_RETENTION_DAYS",
                reason: "must be greater than zero".to_owned(),
            });
        }
        if self.integration_branch == self.release_branch {
            return Err(ConfigError::Conflict {
                reason: "CREWBIT_INTEGRATION_BRANCH and CREWBIT_RELEASE_BRANCH must differ"
                    .to_owned(),
            });
        }
        if self.bootstrap_enabled && !self.bind.ip().is_loopback() {
            return Err(ConfigError::Conflict {
                reason: "CREWBIT_BOOTSTRAP_ENABLED=true requires a loopback CREWBIT_BIND address"
                    .to_owned(),
            });
        }
        if self.knowledge_mode == KnowledgeMode::NativePlusObsidian && !self.obsidian_enabled {
            return Err(ConfigError::Conflict {
                reason: "CREWBIT_KNOWLEDGE_MODE=native_plus_obsidian requires CREWBIT_OBSIDIAN_ENABLED=true"
                    .to_owned(),
            });
        }

        Ok(())
    }
}

fn parse_string<F>(key: &'static str, lookup: &F, default: &str) -> Result<String, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    parse_value(key, lookup, default, |value| Ok(value.to_owned()))
}

fn parse_value<F, T>(
    key: &'static str,
    lookup: &F,
    default: &str,
    parser: impl Fn(&str) -> Result<T, String>,
) -> Result<T, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let value = lookup(key).unwrap_or_else(|| default.to_owned());
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::Invalid {
            key,
            reason: "must not be empty".to_owned(),
        });
    }
    parser(trimmed).map_err(|reason| ConfigError::Invalid { key, reason })
}

fn parse_socket_addr(value: &str) -> Result<SocketAddr, String> {
    value
        .parse::<SocketAddr>()
        .map_err(|_| "expected IP:PORT socket address".to_owned())
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err("expected true or false".to_owned()),
    }
}

fn parse_u64(value: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .map_err(|_| "expected a non-negative integer".to_owned())
}

fn parse_u32(value: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| "expected a non-negative 32-bit integer".to_owned())
}

fn parse_usize(value: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|_| "expected a non-negative integer".to_owned())
}

fn validate_public_origin(value: &str) -> Result<(), ConfigError> {
    let parsed = Url::parse(value).map_err(|_| ConfigError::Invalid {
        key: "CREWBIT_PUBLIC_ORIGIN",
        reason: "expected an absolute HTTP(S) URL".to_owned(),
    })?;
    let allowed_scheme = matches!(parsed.scheme(), "http" | "https");
    let has_host = parsed.host_str().is_some();
    let no_credentials = parsed.username().is_empty() && parsed.password().is_none();
    let origin_only =
        parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none();
    if !allowed_scheme || !has_host || !no_credentials || !origin_only {
        return Err(ConfigError::Invalid {
            key: "CREWBIT_PUBLIC_ORIGIN",
            reason: "must be an HTTP(S) origin without credentials, path, query or fragment"
                .to_owned(),
        });
    }
    Ok(())
}

fn validate_branch_name(key: &'static str, value: &str) -> Result<(), ConfigError> {
    let invalid = value.is_empty()
        || value.starts_with('-')
        || value.starts_with('/')
        || value.ends_with('/')
        || value.ends_with('.')
        || value == "@"
        || value.contains("..")
        || value.contains("@{")
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "~^:?*[\\".contains(c))
        || value.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || part
                    .rsplit_once('.')
                    .is_some_and(|(_, suffix)| suffix == "lock")
        });
    if invalid {
        return Err(ConfigError::Invalid {
            key,
            reason: "must be a valid Git branch name".to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn cfg(overrides: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<&str, &str> = overrides.iter().copied().collect();
        Config::from_lookup(|key| map.get(key).map(|value| (*value).to_owned()))
    }

    #[test]
    fn defaults_are_safe_and_local_first() {
        let config = cfg(&[]).expect("defaults should be valid");
        assert_eq!(config.bind, "127.0.0.1:8080".parse().expect("valid socket"));
        assert_eq!(config.data_dir, PathBuf::from("/var/lib/crewbit"));
        assert_eq!(config.web_dir, PathBuf::from("web/dist"));
        assert_eq!(config.public_origin, "https://crewbit.example.invalid");
        assert!(!config.bootstrap_enabled);
        assert!(!config.obsidian_enabled);
        assert_eq!(config.knowledge_mode, KnowledgeMode::Native);
        assert_eq!(config.github_mode, GithubMode::Disconnected);
        assert!(!config.coauthor_enabled);
        assert_eq!(config.integration_branch, "development");
        assert_eq!(config.release_branch, "main");
        assert_eq!(config.log_level, LogLevel::Info);
        assert_eq!(config.max_concurrent_runs, 1);
    }

    #[test]
    fn accepts_valid_overrides() {
        let config = cfg(&[
            ("CREWBIT_BIND", "127.0.0.1:18080"),
            ("CREWBIT_BOOTSTRAP_ENABLED", "true"),
            ("CREWBIT_LOG_LEVEL", "debug"),
            ("CREWBIT_MAX_CONCURRENT_RUNS", "2"),
            ("CREWBIT_GITHUB_MODE", "supervised"),
            ("CREWBIT_COAUTHOR_ENABLED", "true"),
        ])
        .expect("valid overrides");
        assert_eq!(config.bind.port(), 18080);
        assert!(config.bootstrap_enabled);
        assert_eq!(config.log_level, LogLevel::Debug);
        assert_eq!(config.max_concurrent_runs, 2);
        assert_eq!(config.github_mode, GithubMode::Supervised);
        assert!(config.coauthor_enabled);
    }

    #[test]
    fn rejects_empty_present_value() {
        assert!(matches!(
            cfg(&[("CREWBIT_BIND", "   ")]),
            Err(ConfigError::Invalid {
                key: "CREWBIT_BIND",
                ..
            })
        ));
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(cfg(&[("CREWBIT_BIND", "localhost:8080")]).is_err());
        assert!(cfg(&[("CREWBIT_BOOTSTRAP_ENABLED", "maybe")]).is_err());
        assert!(cfg(&[("CREWBIT_LOG_LEVEL", "verbose")]).is_err());
        assert!(cfg(&[("CREWBIT_GITHUB_MODE", "owner_pat")]).is_err());
        assert!(cfg(&[("CREWBIT_PUBLIC_ORIGIN", "ftp://example.test")]).is_err());
        assert!(cfg(&[("CREWBIT_PUBLIC_ORIGIN", "https://u:p@example.test")]).is_err());
        for origin in [
            "https://example.test/path",
            "https://example.test/?secret=1",
            "https://example.test/#fragment",
        ] {
            assert!(cfg(&[("CREWBIT_PUBLIC_ORIGIN", origin)]).is_err());
        }
        assert!(cfg(&[("CREWBIT_INTEGRATION_BRANCH", "feature/other")]).is_err());
        assert!(cfg(&[("CREWBIT_MAX_CONCURRENT_RUNS", "0")]).is_err());
        assert!(cfg(&[("CREWBIT_LOG_RETENTION_DAYS", "0")]).is_err());
    }

    #[test]
    fn rejects_conflicting_settings() {
        assert!(cfg(&[("CREWBIT_INTEGRATION_BRANCH", "main")]).is_err());
        assert!(cfg(&[("CREWBIT_RELEASE_BRANCH", "development")]).is_err());
        assert!(
            cfg(&[
                ("CREWBIT_SESSION_IDLE_SECONDS", "5000"),
                ("CREWBIT_SESSION_ABSOLUTE_SECONDS", "1000")
            ])
            .is_err()
        );
        assert!(
            cfg(&[
                ("CREWBIT_BIND", "0.0.0.0:8080"),
                ("CREWBIT_BOOTSTRAP_ENABLED", "true")
            ])
            .is_err()
        );
        assert!(cfg(&[("CREWBIT_KNOWLEDGE_MODE", "native_plus_obsidian")]).is_err());
    }

    #[test]
    fn rejects_invalid_branch_names() {
        for bad in [
            "feature branch",
            "-leading-dash",
            "main..next",
            "bad~name",
            "trailing/",
            "component/.hidden",
            "branch.lock",
        ] {
            assert!(
                cfg(&[("CREWBIT_INTEGRATION_BRANCH", bad)]).is_err(),
                "should reject {bad}"
            );
        }
    }

    #[test]
    fn accepts_opt_in_obsidian_mode_when_enabled() {
        let config = cfg(&[
            ("CREWBIT_OBSIDIAN_ENABLED", "true"),
            ("CREWBIT_KNOWLEDGE_MODE", "native_plus_obsidian"),
        ])
        .expect("valid opt-in config");
        assert!(config.obsidian_enabled);
        assert_eq!(config.knowledge_mode, KnowledgeMode::NativePlusObsidian);
    }
}
