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
pub mod schedule;
pub mod skill_package;
pub mod store;
pub mod vault;

pub use crypto::{
    MIN_PASSWORD_LEN, SessionToken, hash_password, is_rejected_default, validate_password_strength,
    verify_password,
};
pub use error::{Result, StoreError};
pub use repo::{
    AttributionPreferences, AuthRepository, DeliveryObservation, Event, EventsRepository,
    ExecutionJob, ExecutionRepository, IntegrationRepository, IntegrationRow, JobLease, JobState,
    KnowledgeNote, KnowledgeNoteRow, KnowledgeRepository, KnowledgeSearchHit, KnowledgeVersionRow,
    LocalStorageState, LoginLimitBucket, Milestone, OutboxEntry, OutboxRepository, OwnerAuth,
    PRD_SECTION_KEYS, PrdDocument, PrdRepository, PrdVersion, Project, ProjectRepository,
    PrototypeDraft, PrototypePage, PrototypeRepository, PrototypeVersion, RoadmapRepository,
    RoadmapTask, ScmConnection, ScmPullRequest, ScmRepository, Setting, SettingsRepository,
    SourceKind, TaskDependency, ValidSession,
};
pub use repo::{
    CrewActivity, CrewActor, CrewCompatRow, CrewDetail, CrewError, CrewFallbackState, CrewFields,
    CrewFilter, CrewMember, CrewRepository, ResolvedSkill, ResolvedSkills, SeedReport, SkillCounts,
    SkillDetail, SkillError, SkillFileInfo, SkillFilter, SkillOutcome, SkillRepository,
    SkillSource, SkillSummary,
};
pub use store::{Store, StoreOptions};
