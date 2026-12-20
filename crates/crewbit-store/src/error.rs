//! Typed persistence errors shared across the store crate.

use std::path::PathBuf;

use thiserror::Error;

/// Errors produced by the persistence layer.
#[derive(Debug, Error)]
pub enum StoreError {
    /// Configuration rejected before a pool was opened.
    #[error("invalid store configuration: {0}")]
    Config(String),
    /// Failed to open the SQLite pool or establish a connection.
    #[error("database connection failed: {0}")]
    Connect(String),
    /// Migration failed (fresh or upgrade). Includes the path for diagnostics.
    #[error("migration failed at {path}: {source}")]
    Migrate {
        /// Database path that failed to migrate.
        path: PathBuf,
        /// Underlying `SQLx` migration error.
        source: sqlx::migrate::MigrateError,
    },
    /// A SQL/execution error from `SQLx`.
    #[error("database query failed: {0}")]
    Query(#[from] sqlx::Error),
    /// A retryable transaction conflict or state/CAS mismatch.
    #[error("conflict: {0}")]
    Conflict(String),
    /// The requested row does not exist or is outside the caller's scope.
    #[error("not found: {0}")]
    NotFound(String),
    /// Authentication or authorization failed (wrong password, bad session).
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    /// Rejected input that never reaches SQL (validation, traversal, scope).
    #[error("invalid input: {0}")]
    Invalid(String),
    /// Cryptographic operation failed (RNG, Argon2, PBKDF). Secrets are never
    /// included in the message.
    #[error("cryptographic operation failed")]
    Crypto(String),
}

/// Convenience alias for store results.
pub type Result<T> = std::result::Result<T, StoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_and_not_found_are_stable() {
        let conflict = StoreError::Conflict("cas-mismatch".to_owned());
        let not_found = StoreError::NotFound("project".to_owned());
        assert!(conflict.to_string().contains("conflict"));
        assert!(not_found.to_string().contains("not found"));
    }
}
