//! Connection pool construction and migration application.
//!
//! Applies the DATABASE.md v1.3 conventions on every connection: WAL journal,
//! `foreign_keys=ON`, a non-trivial `busy_timeout`, and a bounded pool sized for
//! a single host. Migrations are embedded at compile time and run under the
//! `SQLx` migration lock before any repository is used.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sqlx::ConnectOptions;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use crate::MIGRATOR;
use crate::error::{Result, StoreError};

/// Default maximum pool connections for a single-host SQLite deployment.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 4;
/// Busy timeout used before failing on concurrent writes.
pub const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);
/// Acquire timeout for borrowing a connection from the pool.
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// Options controlling how a [`Store`] is opened.
#[derive(Debug, Clone)]
pub struct StoreOptions {
    /// Database file path. A missing parent directory is created.
    pub database_path: PathBuf,
    /// Maximum pool size. Defaults to [`DEFAULT_MAX_CONNECTIONS`].
    pub max_connections: Option<u32>,
    /// Whether WAL mode is enabled (default: enabled).
    pub wal: bool,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            database_path: PathBuf::from("/var/lib/crewbit/crewbit.sqlite"),
            max_connections: None,
            wal: true,
        }
    }
}

impl StoreOptions {
    /// Validate and normalize a path for a local on-disk database.
    fn validate(&self) -> Result<()> {
        let path = &self.database_path;
        if path.as_os_str().is_empty() {
            return Err(StoreError::Config(
                "database path must not be empty".to_owned(),
            ));
        }
        if let Some(max) = self.max_connections
            && max == 0
        {
            return Err(StoreError::Config(
                "max_connections must be at least 1".to_owned(),
            ));
        }
        Ok(())
    }

    /// Build the SQLite connect options for this database.
    fn connect_options(&self) -> SqliteConnectOptions {
        let mut options = SqliteConnectOptions::new()
            .filename(&self.database_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .busy_timeout(BUSY_TIMEOUT);
        if self.wal {
            options = options.journal_mode(SqliteJournalMode::Wal);
        }
        // Keep pragma/connect logging at a low level; it never contains secrets.
        options
            .log_statements(log::LevelFilter::Off)
            .log_slow_statements(log::LevelFilter::Off, Duration::from_secs(5))
    }

    /// Open the pool and apply all pending migrations, creating the file and
    /// any missing parent directories as needed.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Migrate`] when a migration fails, or
    /// [`StoreError::Connect`] when the pool cannot be opened.
    pub async fn open(self) -> Result<SqlitePool> {
        self.validate()?;
        if let Some(parent) = self.database_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| {
                StoreError::Config(format!(
                    "unable to create database directory {}: {err}",
                    parent.display()
                ))
            })?;
        }

        let pool = SqlitePoolOptions::new()
            .max_connections(self.max_connections.unwrap_or(DEFAULT_MAX_CONNECTIONS))
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_with(self.connect_options())
            .await
            .map_err(|err| StoreError::Connect(err.to_string()))?;

        MIGRATOR
            .run(&pool)
            .await
            .map_err(|source| StoreError::Migrate {
                path: self.database_path.clone(),
                source,
            })?;

        // Built-in Skills are installed idempotently at every start (no network, no duplicates).
        crate::repo::SkillRepository::seed(&pool)
            .await
            .map_err(|e| {
                StoreError::Config(format!(
                    "skill registry initialisation failed: {}",
                    e.code()
                ))
            })?;

        Ok(pool)
    }
}

/// Convenience wrapper bundling a pool with its on-disk path.
#[derive(Debug, Clone)]
pub struct Store {
    /// The SQLite connection pool.
    pub pool: SqlitePool,
    /// On-disk database path.
    pub path: PathBuf,
}

impl Store {
    /// Open the store at `database_path` with default pool options.
    ///
    /// # Errors
    ///
    /// See [`StoreOptions::open`].
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let database_path = path.as_ref().to_path_buf();
        let pool = StoreOptions {
            database_path: database_path.clone(),
            ..StoreOptions::default()
        }
        .open()
        .await?;
        Ok(Self {
            pool,
            path: database_path,
        })
    }

    /// Open the store with explicit options.
    ///
    /// # Errors
    ///
    /// See [`StoreOptions::open`].
    pub async fn open_with_options(options: StoreOptions) -> Result<Self> {
        let path = options.database_path.clone();
        let pool = options.open().await?;
        Ok(Self { pool, path })
    }
}
