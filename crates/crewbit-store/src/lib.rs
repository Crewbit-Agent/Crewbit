#![forbid(unsafe_code)]
//! Crewbit persistence layer (T02).
//!
//! Owns the SQLite migration set, the connection pool, typed repositories,
//! the transactional outbox and the durable event/audit foundation. The
//! server and runtime delegate all storage through this crate; no SQL leaks
//! into HTTP handlers.

/// `SQLx` migrations embedded from `migrations/` at compile time.
pub const MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub mod error;
pub mod repo;
pub mod store;

pub use error::{Result, StoreError};
pub use repo::{
    Event, EventsRepository, KnowledgeNote, KnowledgeRepository, LocalStorageState, OutboxEntry,
    OutboxRepository, Project, ProjectRepository, Setting, SettingsRepository,
};
pub use store::{Store, StoreOptions};
