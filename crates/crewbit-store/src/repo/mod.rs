//! Typed repositories owned by the store crate.
//!
//! Repository methods accept `&mut sqlx::sqlite::SqliteConnection` so the same
//! query path works both against a connection acquired from the pool and
//! against a connection inside an active transaction (via `&mut *tx`).

pub mod auth;
pub mod builtin_skills;
pub mod crew;
pub mod crew_auto;
pub mod crew_compat;
pub mod crew_exec;
pub mod crew_recovery;
pub mod crew_reports;
pub mod crew_schedule;
pub mod crew_scheduler;
pub mod discovery;
pub mod discovery_brief;
pub mod events;
pub mod execution;
pub mod integrations;
pub mod knowledge;
pub mod outbox;
pub mod planning;
pub mod prd;
pub mod project;
pub mod prototype;
pub mod provisioning;
pub mod recruitment;
pub mod roadmap;
pub mod scm;
pub mod settings;
pub mod skills;
pub mod task_budget;
pub mod task_progress;

pub use auth::{AuthRepository, LoginLimitBucket, OWNER_ID, OwnerAuth, ValidSession, csrf_matches};
pub use crew::{
    Activity as CrewActivity, Actor as CrewActor, CompatRow as CrewCompatRow, CrewDetail,
    CrewError, CrewMember, CrewRepository, FallbackState as CrewFallbackState,
    Fields as CrewFields, Filter as CrewFilter,
};
pub use crew_auto::{
    AutoError, Cap as AutoCap, CrewAuto, Ctx as AutoCtx, Grants as CrewGrants, Policy as CrewPolicy,
};
pub use events::{Event, EventsRepository};
pub use execution::{ExecutionJob, ExecutionRepository, JobLease, JobState};
pub use integrations::{IntegrationRepository, IntegrationRow};
pub use knowledge::{
    KnowledgeNote, KnowledgeNoteRow, KnowledgeRepository, KnowledgeSearchHit, KnowledgeVersionRow,
    SourceKind,
};
pub use outbox::{OutboxEntry, OutboxGuard, OutboxRepository, OutboxState};
pub use prd::{PRD_SECTION_KEYS, PrdDocument, PrdRepository, PrdVersion};
pub use project::{LocalStorageState, Project, ProjectRepository, ProjectStatus, ScmState};
pub use prototype::{PrototypeDraft, PrototypePage, PrototypeRepository, PrototypeVersion};
pub use scm::{
    AttributionPreferences, DeliveryObservation, ScmConnection, ScmPullRequest, ScmRepository,
};
pub use settings::{Setting, SettingsRepository};
pub use skills::{
    BuiltinDef, Counts as SkillCounts, FileInfo as SkillFileInfo, Filter as SkillFilter,
    Outcome as SkillOutcome, Resolved as ResolvedSkills, ResolvedSkill, SeedReport, SkillDetail,
    SkillError, SkillRepository, SkillSummary, Source as SkillSource,
};

pub use roadmap::{Milestone, RoadmapRepository, RoadmapTask, TaskDependency};
