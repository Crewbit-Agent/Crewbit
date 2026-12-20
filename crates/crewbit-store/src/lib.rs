#![forbid(unsafe_code)]
//! Crewbit persistence layer (T02).
//!
//! Owns the SQLite migration set, the connection pool, typed repositories,
//! the transactional outbox and the durable event/audit foundation. The
//! server and runtime delegate all storage through this crate; no SQL leaks
//! into HTTP handlers.

/// `SQLx` migrations embedded from `migrations/` at compile time.
pub const MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub mod crypto;
pub mod error;
pub mod repo;
pub mod store;

pub use crypto::{
    MIN_PASSWORD_LEN, SessionToken, hash_password, is_rejected_default, validate_password_strength,
    verify_password,
};
pub use error::{Result, StoreError};
pub use repo::{
    AuthRepository, Event, EventsRepository, ExecutionJob, ExecutionRepository, JobLease, JobState,
    KnowledgeNote, KnowledgeRepository, LocalStorageState, LoginLimitBucket, OutboxEntry,
    OutboxRepository, OwnerAuth, Project, ProjectRepository, Setting, SettingsRepository,
    ValidSession,
};
pub use store::{Store, StoreOptions};
