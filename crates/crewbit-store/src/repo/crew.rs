//! Crew Members (#186, slice 1): identity, organisation, Engine/Brain references and Skill assignments.
//!
//! A Crew Member stores *references* only: the Engine and Brain are existing integration instances (credentials stay in
//! the vault), Skills are registry ids pinned to the revision/digest assigned. Nothing here grants a permission, runs
//! work or reports activity that did not happen; readiness is computed from persisted evidence.
#![allow(clippy::too_many_lines)]

use super::crew_compat;
use crate::error::StoreError;
use serde::Serialize;
use sqlx::{Connection, SqlitePool};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

/// Who performs an operation. Crew actors never receive owner capabilities; the server derives this from the
/// authenticated context, never from request fields.
#[derive(Debug, Clone, Copy)]
pub struct Actor<'a> {
    pub kind: &'a str,
    pub id: &'a str,
}
impl Actor<'_> {
    pub const OWNER: Actor<'static> = Actor {
        kind: "owner",
        id: "owner",
    };
}

/// Integration kinds that can never be an execution Engine (model providers, tool protocol, channels,
/// vaults and SCM); every other kind is a runtime and is still subject to the readiness evidence check.
pub const NON_ENGINE_KINDS: [&str; 10] = [
    "anthropic",
    "openai",
    "custom-model",
    "mcp",
    "github",
    "obsidian",
    "email",
    "telegram",
    "discord",
    "webhooks",
];
/// Integration kinds that can deliver Crew reports; Notification In-app is the implicit default (no reference).
pub const NOTIFY_KINDS: [&str; 4] = ["telegram", "discord", "email", "webhooks"];
pub const BRAIN_KINDS: [&str; 3] = ["anthropic", "openai", "custom-model"];
/// Neutral internal title used when none is given (the owner no longer types one).
pub const DEFAULT_ROLE: &str = "Crew Member";
pub const MAX_SKILLS: i64 = 64;

#[derive(Debug)]
pub enum CrewError {
    NotFound,
    Invalid {
        field: &'static str,
        code: &'static str,
    },
    /// Version mismatch: the member changed since the caller read it.
    Conflict,
    /// Refused because other records depend on the member (direct reports, recruits).
    InUse,
    Db(StoreError),
}
impl CrewError {
    const fn bad(field: &'static str, code: &'static str) -> Self {
        Self::Invalid { field, code }
    }
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "CREW_NOT_FOUND",
            Self::Invalid { code, .. } => code,
            Self::Conflict => "CREW_VERSION_CONFLICT",
            Self::InUse => "CREW_IN_USE",
            Self::Db(_) => "INTERNAL_ERROR",
        }
    }
    #[must_use]
    pub const fn field(&self) -> &'static str {
        match self {
            Self::Invalid { field, .. } => field,
            _ => "crew",
        }
    }
}
impl From<sqlx::Error> for CrewError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(d) = &e {
            let m = d.message();
            if m.contains("crew reporting cycle") {
                return Self::bad("manager_id", "CREW_MANAGER_CYCLE");
            }
            if m.contains("FOREIGN KEY") {
                return Self::InUse;
            }
        }
        Self::Db(e.into())
    }
}
type R<T> = std::result::Result<T, CrewError>;

/// Avatar initials: the first two characters of the trimmed name, upper-cased (Unicode-aware); empty for an empty name.
#[must_use]
pub fn initials(name: &str) -> String {
    name.trim()
        .chars()
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct CrewMember {
    pub id: String,
    pub name: String,
    pub role: String,
    pub avatar: String,
    pub description: String,
    pub responsibilities: String,
    pub objectives: String,
    pub instructions: String,
    pub enabled: bool,
    pub engine_integration_id: Option<String>,
    pub brain_mode: String,
    pub brain_integration_id: Option<String>,
    pub brain_model: Option<String>,
    pub manager_id: Option<String>,
    pub report_channel_integration_id: Option<String>,
    pub fallback_enabled: bool,
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
    pub recruited_by: Option<String>,
    pub duplicated_from: Option<String>,
    pub creation_source: String,
    pub created_by_kind: String,
    pub created_by_id: String,
    pub archived_at: Option<i64>,
    pub row_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}
macro_rules! cols {
    () => {
        "id,name,role,avatar,description,responsibilities,objectives,instructions,enabled,engine_integration_id,brain_mode,brain_integration_id,brain_model,manager_id,report_channel_integration_id,fallback_enabled,fallback_brain_integration_id,fallback_model,recruited_by,duplicated_from,creation_source,created_by_kind,created_by_id,archived_at,row_version,created_at,updated_at"
    };
}

#[derive(Debug, sqlx::FromRow)]
struct IntegrationInfo {
    kind: String,
    enabled: bool,
    status: String,
    config_json: String,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub name: Option<String>,
    pub role: Option<String>,
    pub description: Option<String>,
    pub responsibilities: Option<String>,
    pub objectives: Option<String>,
    pub instructions: Option<String>,
    /// Empty string clears the reference.
    pub engine_integration_id: Option<String>,
    pub brain_integration_id: Option<String>,
    pub brain_model: Option<String>,
    pub manager_id: Option<String>,
    /// Empty string selects Notification In-app; otherwise a notification integration instance.
    pub report_channel_integration_id: Option<String>,
    pub fallback_enabled: Option<bool>,
    /// Empty string clears the fallback Brain (and Model).
    pub fallback_brain_integration_id: Option<String>,
    pub fallback_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AssignedSkill {
    pub skill_id: String,
    pub slug: String,
    pub name: String,
    pub origin: String,
    pub enabled: bool,
    pub pinned_revision: i64,
    pub pinned_digest: String,
    pub current_revision: i64,
    /// The registry has a newer revision than the one assigned.
    pub stale: bool,
    pub assigned_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reason {
    pub code: &'static str,
    /// Owner-facing path to fix it (a route key), when one exists.
    pub fix: &'static str,
}
#[derive(Debug, Clone, Serialize)]
pub struct Readiness {
    /// `draft` | `incomplete` | `ready` | `unavailable` | `disabled`. Configuration only; never current activity.
    pub state: &'static str,
    pub reasons: Vec<Reason>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrewDetail {
    #[serde(flatten)]
    pub member: CrewMember,
    pub skills: Vec<AssignedSkill>,
    pub direct_reports: Vec<String>,
    pub readiness: Readiness,
    /// Engine ↔ Brain compatibility of the primary configuration (None until both are assigned).
    pub compatibility: Option<crew_compat::Compat>,
    pub fallback: FallbackState,
}

/// One Engine instance paired with one Brain instance and the registry's verdict.
#[derive(Debug, Clone, Serialize)]
pub struct CompatRow {
    pub engine_id: String,
    pub brain_id: String,
    pub state: &'static str,
    pub code: &'static str,
}

/// Truthful state of the optional fallback pair: `off`, `ready`, or `unavailable` with the reason.
#[derive(Debug, Clone, Serialize)]
pub struct FallbackState {
    pub state: &'static str,
    pub code: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Activity {
    pub id: String,
    pub actor_type: String,
    pub actor_id: String,
    pub action: String,
    pub result: String,
    pub detail: Option<String>,
    pub occurred_at: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub q: Option<String>,
    pub role: Option<String>,
    pub engine_kind: Option<String>,
    pub enabled: Option<bool>,
    pub archived: bool,
}

fn now() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis()),
    )
    .unwrap_or(0)
}
fn text(v: &str, field: &'static str, min: usize, max: usize) -> R<String> {
    let t = v.trim();
    let n = t.chars().count();
    if n < min || n > max {
        return Err(CrewError::bad(field, "CREW_FIELD_LENGTH"));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(CrewError::bad(field, "CREW_FIELD_CONTROL_CHARACTER"));
    }
    Ok(t.to_owned())
}

pub struct CrewRepository;

/// Rows that derivation reads, loaded once per request.
struct Refs {
    integrations: HashMap<String, RefRow>,
    /// Selected models that the integration actually discovered.
    models: HashSet<(String, String)>,
}
struct RefRow {
    kind: String,
    enabled: bool,
    status: String,
    config_json: String,
    details_json: String,
}
impl Refs {
    /// Same rule as [`CrewRepository::model_known`]: discovered, or the one the owner configured.
    fn model_known(&self, integration: &str, model: &str) -> bool {
        self.models
            .contains(&(integration.to_owned(), model.to_owned()))
            || self.integrations.get(integration).is_some_and(|i| {
                serde_json::from_str::<serde_json::Value>(&i.config_json)
                    .is_ok_and(|v| v["model"].as_str() == Some(model))
            })
    }
}
#[derive(sqlx::FromRow)]
struct SkillOf {
    crew_id: String,
    #[sqlx(flatten)]
    skill: AssignedSkill,
}

impl CrewRepository {
    async fn audit(
        c: &mut sqlx::SqliteConnection,
        actor: Actor<'_>,
        action: &str,
        target: &str,
        diff: Option<&serde_json::Value>,
    ) -> R<()> {
        crate::EventsRepository
            .append_audit(
                c,
                actor.kind,
                actor.id,
                "crew",
                action,
                Some(target),
                "success",
                diff,
                "crew",
                now(),
            )
            .await
            .map_err(CrewError::Db)
    }

    async fn integration_info(
        c: &mut sqlx::SqliteConnection,
        id: &str,
    ) -> R<Option<IntegrationInfo>> {
        Ok(
            sqlx::query_as("SELECT kind,enabled,status,config_json FROM integrations WHERE id=?")
                .bind(id)
                .fetch_optional(c)
                .await?,
        )
    }

    /// A newly chosen Brain must be a configured, enabled and connected model provider instance.
    async fn check_brain(c: &mut sqlx::SqliteConnection, id: &str, field: &'static str) -> R<()> {
        match Self::integration_info(c, id).await? {
            Some(i) if BRAIN_KINDS.contains(&i.kind.as_str()) => {
                if i.enabled && i.status == "connected" {
                    Ok(())
                } else {
                    Err(CrewError::bad(field, "CREW_BRAIN_UNAVAILABLE"))
                }
            }
            _ => Err(CrewError::bad(field, "CREW_BRAIN_INVALID")),
        }
    }

    /// An exact identifier must be one the integration actually discovered or the owner configured.
    async fn check_model(
        c: &mut sqlx::SqliteConnection,
        integration: &str,
        model: &str,
        field: &'static str,
    ) -> R<()> {
        if Self::model_known(c, integration, model).await? {
            Ok(())
        } else {
            Err(CrewError::bad(field, "CREW_MODEL_UNKNOWN"))
        }
    }

    async fn model_known(
        c: &mut sqlx::SqliteConnection,
        integration: &str,
        model: &str,
    ) -> R<bool> {
        let known: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM integration_models WHERE integration_id=? AND model_id=?",
        )
        .bind(integration)
        .bind(model)
        .fetch_optional(&mut *c)
        .await?;
        if known.is_some() {
            return Ok(true);
        }
        let configured: Option<String> = sqlx::query_scalar(
            "SELECT json_extract(config_json,'$.model') FROM integrations WHERE id=?",
        )
        .bind(integration)
        .fetch_optional(&mut *c)
        .await?
        .flatten();
        Ok(configured.as_deref() == Some(model))
    }

    /// One explicit fallback pair. Disabled fallback keeps its saved selection but is never validated as active.
    async fn apply_fallback(
        c: &mut sqlx::SqliteConnection,
        m: &mut CrewMember,
        f: &Fields,
    ) -> R<()> {
        if let Some(on) = f.fallback_enabled {
            m.fallback_enabled = on;
        }
        if let Some(v) = &f.fallback_brain_integration_id {
            if v.is_empty() {
                m.fallback_brain_integration_id = None;
                m.fallback_model = None;
            } else if m.fallback_brain_integration_id.as_ref() != Some(v) {
                Self::check_brain(c, v, "fallback_brain_integration_id").await?;
                m.fallback_brain_integration_id = Some(v.clone());
            }
        }
        if let Some(v) = &f.fallback_model {
            m.fallback_model = if v.is_empty() {
                None
            } else {
                Some(text(v, "fallback_model", 1, 200)?)
            };
        }
        if !m.fallback_enabled {
            return Ok(());
        }
        if let (Some(i), Some(model)) = (&m.fallback_brain_integration_id, &m.fallback_model) {
            Self::check_model(c, i, model, "fallback_model").await?;
        }
        let Some(fb) = &m.fallback_brain_integration_id else {
            return Err(CrewError::bad(
                "fallback_brain_integration_id",
                "CREW_FALLBACK_BRAIN_REQUIRED",
            ));
        };
        let Some(fm) = &m.fallback_model else {
            return Err(CrewError::bad(
                "fallback_model",
                "CREW_FALLBACK_MODEL_REQUIRED",
            ));
        };
        let (Some(pb), Some(pm)) = (&m.brain_integration_id, &m.brain_model) else {
            return Err(CrewError::bad(
                "fallback_enabled",
                "CREW_FALLBACK_NEEDS_PRIMARY",
            ));
        };
        if pb == fb && pm == fm {
            return Err(CrewError::bad("fallback_model", "CREW_FALLBACK_IDENTICAL"));
        }
        Ok(())
    }

    async fn check_compat(c: &mut sqlx::SqliteConnection, m: &CrewMember) -> R<()> {
        let Some(engine_id) = &m.engine_integration_id else {
            return Ok(());
        };
        let Some(engine) = Self::integration_info(c, engine_id).await? else {
            return Ok(());
        };
        for (id, field) in [
            (&m.brain_integration_id, "brain_integration_id"),
            (
                if m.fallback_enabled {
                    &m.fallback_brain_integration_id
                } else {
                    &None
                },
                "fallback_brain_integration_id",
            ),
        ] {
            let Some(id) = id else { continue };
            let Some(brain) = Self::integration_info(c, id).await? else {
                continue;
            };
            let proto = crew_compat::protocol_of(&brain.kind, &brain.config_json);
            if crew_compat::evaluate(&engine.kind, proto, false).state == "incompatible" {
                return Err(CrewError::bad(field, "CREW_ENGINE_BRAIN_INCOMPATIBLE"));
            }
        }
        Ok(())
    }

    /// Apply validated field changes to `m` (already loaded). Checks every reference; nothing is silently substituted.
    #[allow(clippy::too_many_lines)]
    async fn apply(c: &mut sqlx::SqliteConnection, m: &mut CrewMember, f: &Fields) -> R<()> {
        if let Some(v) = &f.name {
            m.name = text(v, "name", 1, 80)?;
        }
        if let Some(v) = &f.role {
            // The title is internal metadata (the table requires one); it is optional input and never grants authority.
            m.role = text(v, "role", 0, 80)?;
            if m.role.is_empty() {
                DEFAULT_ROLE.clone_into(&mut m.role);
            }
        }
        // The avatar is never input: it is always the initials of the current name (create, rename, recruitment).
        m.avatar = initials(&m.name);
        if let Some(v) = &f.description {
            m.description = text(v, "description", 0, 600)?;
        }
        if let Some(v) = &f.responsibilities {
            m.responsibilities = text(v, "responsibilities", 1, 4000)?;
        }
        if let Some(v) = &f.objectives {
            m.objectives = text(v, "objectives", 0, 4000)?;
        }
        if let Some(v) = &f.instructions {
            m.instructions = text(v, "instructions", 0, 16000)?;
        }
        let before_engine = m.engine_integration_id.clone();
        if let Some(v) = &f.engine_integration_id {
            if v.is_empty() {
                m.engine_integration_id = None;
            } else if m.engine_integration_id.as_ref() != Some(v) {
                // A newly chosen Engine must be a configured, enabled runtime instance.
                match Self::integration_info(c, v).await? {
                    Some(i) if !NON_ENGINE_KINDS.contains(&i.kind.as_str()) => {
                        if !i.enabled {
                            return Err(CrewError::bad(
                                "engine_integration_id",
                                "CREW_ENGINE_UNAVAILABLE",
                            ));
                        }
                    }
                    _ => {
                        return Err(CrewError::bad(
                            "engine_integration_id",
                            "CREW_ENGINE_INVALID",
                        ));
                    }
                }
                m.engine_integration_id = Some(v.clone());
            }
        }
        // Brain and Model: one direct reference to a Brain instance plus an exact model from its own catalog.
        let before_brain = m.brain_integration_id.clone();
        let before_model = m.brain_model.clone();
        let before_fb = (
            m.fallback_enabled,
            m.fallback_brain_integration_id.clone(),
            m.fallback_model.clone(),
        );
        if let Some(v) = &f.brain_integration_id {
            if v.is_empty() {
                m.brain_integration_id = None;
                m.brain_model = None;
                if m.brain_mode == "integration" {
                    "none".clone_into(&mut m.brain_mode);
                }
            } else if m.brain_integration_id.as_ref() != Some(v) {
                Self::check_brain(c, v, "brain_integration_id").await?;
                m.brain_integration_id = Some(v.clone());
                "integration".clone_into(&mut m.brain_mode);
            }
        }
        if let Some(v) = &f.brain_model {
            m.brain_model = if v.is_empty() {
                None
            } else {
                Some(text(v, "brain_model", 1, 200)?)
            };
        }
        // Only a changed Brain/Model is validated: a saved reference that later became invalid never blocks unrelated
        // edits (readiness reports it), but it is never carried onto a different Brain either.
        if m.brain_integration_id != before_brain || m.brain_model != before_model {
            if let Some(i) = &m.brain_integration_id {
                let Some(model) = &m.brain_model else {
                    return Err(CrewError::bad("brain_model", "CREW_MODEL_REQUIRED"));
                };
                Self::check_model(c, i, model, "brain_model").await?;
            } else if m.brain_mode == "integration" {
                "none".clone_into(&mut m.brain_mode);
            }
        }
        Self::apply_fallback(c, m, f).await?;
        // Engine ↔ Brain protocol compatibility is enforced here, not only in the form.
        if m.engine_integration_id != before_engine
            || m.brain_integration_id != before_brain
            || (
                m.fallback_enabled,
                &m.fallback_brain_integration_id,
                &m.fallback_model,
            ) != (before_fb.0, &before_fb.1, &before_fb.2)
        {
            Self::check_compat(c, m).await?;
        }
        if let Some(v) = &f.manager_id {
            if v.is_empty() {
                m.manager_id = None;
            } else {
                if *v == m.id {
                    return Err(CrewError::bad("manager_id", "CREW_MANAGER_SELF"));
                }
                let live: Option<i64> = sqlx::query_scalar(
                    "SELECT 1 FROM crew_members WHERE id=? AND archived_at IS NULL",
                )
                .bind(v)
                .fetch_optional(&mut *c)
                .await?;
                if live.is_none() {
                    return Err(CrewError::bad("manager_id", "CREW_MANAGER_INVALID"));
                }
                m.manager_id = Some(v.clone());
            }
        }
        if let Some(v) = &f.report_channel_integration_id {
            if v.is_empty() {
                m.report_channel_integration_id = None;
            } else if m.report_channel_integration_id.as_ref() != Some(v) {
                // Only a newly chosen channel is checked; a saved reference that later became unavailable is kept as-is.
                let row: Option<(String, bool, Option<i64>)> = sqlx::query_as(
                    "SELECT kind, enabled, json_extract(config_json,'$.notify_alerts') FROM integrations WHERE id=?",
                )
                .bind(v)
                .fetch_optional(&mut *c)
                .await?;
                match row {
                    Some((kind, enabled, alerts)) if NOTIFY_KINDS.contains(&kind.as_str()) => {
                        if !enabled || alerts != Some(1) {
                            return Err(CrewError::bad(
                                "report_channel_integration_id",
                                "CREW_REPORT_CHANNEL_UNAVAILABLE",
                            ));
                        }
                    }
                    _ => {
                        return Err(CrewError::bad(
                            "report_channel_integration_id",
                            "CREW_REPORT_CHANNEL_INVALID",
                        ));
                    }
                }
                m.report_channel_integration_id = Some(v.clone());
            }
        }
        Ok(())
    }

    pub(crate) async fn load(c: &mut sqlx::SqliteConnection, id: &str) -> R<CrewMember> {
        sqlx::query_as(concat!("SELECT ", cols!(), " FROM crew_members WHERE id=?"))
            .bind(id)
            .fetch_optional(c)
            .await?
            .ok_or(CrewError::NotFound)
    }

    async fn write(c: &mut sqlx::SqliteConnection, m: &CrewMember, expect: i64) -> R<()> {
        let r = sqlx::query(
            "UPDATE crew_members SET name=?,role=?,avatar=?,description=?,responsibilities=?,objectives=?,instructions=?,
             engine_integration_id=?,brain_mode=?,brain_integration_id=?,brain_model=?,manager_id=?,report_channel_integration_id=?,fallback_enabled=?,fallback_brain_integration_id=?,fallback_model=?,
             row_version=row_version+1,updated_at=? WHERE id=? AND row_version=?",
        )
        .bind(&m.name)
        .bind(&m.role)
        .bind(&m.avatar)
        .bind(&m.description)
        .bind(&m.responsibilities)
        .bind(&m.objectives)
        .bind(&m.instructions)
        .bind(&m.engine_integration_id)
        .bind(&m.brain_mode)
        .bind(&m.brain_integration_id)
        .bind(&m.brain_model)
        .bind(&m.manager_id)
        .bind(&m.report_channel_integration_id)
        .bind(m.fallback_enabled)
        .bind(&m.fallback_brain_integration_id)
        .bind(&m.fallback_model)
        .bind(now())
        .bind(&m.id)
        .bind(expect)
        .execute(c)
        .await?;
        if r.rows_affected() == 0 {
            return Err(CrewError::Conflict);
        }
        Ok(())
    }

    async fn insert(tx: &mut sqlx::SqliteConnection, m: &CrewMember) -> R<()> {
        sqlx::query(concat!(
            "INSERT INTO crew_members(",
            cols!(),
            ") VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"
        ))
        .bind(&m.id)
        .bind(&m.name)
        .bind(&m.role)
        .bind(&m.avatar)
        .bind(&m.description)
        .bind(&m.responsibilities)
        .bind(&m.objectives)
        .bind(&m.instructions)
        .bind(m.enabled)
        .bind(&m.engine_integration_id)
        .bind(&m.brain_mode)
        .bind(&m.brain_integration_id)
        .bind(&m.brain_model)
        .bind(&m.manager_id)
        .bind(&m.report_channel_integration_id)
        .bind(m.fallback_enabled)
        .bind(&m.fallback_brain_integration_id)
        .bind(&m.fallback_model)
        .bind(&m.recruited_by)
        .bind(&m.duplicated_from)
        .bind(&m.creation_source)
        .bind(&m.created_by_kind)
        .bind(&m.created_by_id)
        .bind(m.archived_at)
        .bind(m.row_version)
        .bind(m.created_at)
        .bind(m.updated_at)
        .execute(&mut *tx)
        .await?;
        Ok(())
    }

    /// Create the member of an **owner-approved** recruitment request inside the caller's transaction. Approval,
    /// quota, revision and idempotency are decided by the recruitment service (`recruitment`); this only validates
    /// the member exactly as an owner-created one is. Provenance keeps both facts: `recruited_by` is the proposing
    /// Crew Member, `created_by_*` is the owner who approved and configured it. There is no other way for a
    /// `crew_recruited` member to come into existence.
    pub(crate) async fn insert_approved_recruit(
        tx: &mut sqlx::SqliteConnection,
        recruiter: &str,
        approver: &str,
        f: &Fields,
    ) -> R<CrewMember> {
        let t = now();
        let mut m = CrewMember {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            role: DEFAULT_ROLE.to_owned(),
            avatar: String::new(),
            description: String::new(),
            responsibilities: String::new(),
            objectives: String::new(),
            instructions: String::new(),
            enabled: true,
            engine_integration_id: None,
            brain_mode: "none".into(),
            brain_integration_id: None,
            brain_model: None,
            manager_id: None,
            report_channel_integration_id: None,
            fallback_enabled: false,
            fallback_brain_integration_id: None,
            fallback_model: None,
            recruited_by: Some(recruiter.to_owned()),
            duplicated_from: None,
            creation_source: "crew_recruited".to_owned(),
            created_by_kind: "owner".to_owned(),
            created_by_id: approver.to_owned(),
            archived_at: None,
            row_version: 1,
            created_at: t,
            updated_at: t,
        };
        if f.name.is_none() {
            return Err(CrewError::bad("name", "CREW_NAME_REQUIRED"));
        }
        if f.responsibilities.is_none() {
            return Err(CrewError::bad(
                "responsibilities",
                "CREW_RESPONSIBILITIES_REQUIRED",
            ));
        }
        Self::apply(tx, &mut m, f).await?;
        Self::insert(tx, &m).await?;
        Ok(m)
    }

    /// Create a Crew Member. `source` is `human` or `duplicated`; Owner-approved recruits are created only by the
    /// recruitment service and are refused here.
    ///
    /// # Errors
    /// Validation failures and unknown references.
    pub async fn create(
        pool: &SqlitePool,
        actor: Actor<'_>,
        f: &Fields,
        source: &str,
        duplicated_from: Option<&str>,
    ) -> R<CrewMember> {
        if actor.kind != "owner" || source == "crew_recruited" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let t = now();
        let mut m = CrewMember {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            role: DEFAULT_ROLE.to_owned(),
            avatar: String::new(),
            description: String::new(),
            responsibilities: String::new(),
            objectives: String::new(),
            instructions: String::new(),
            enabled: true,
            engine_integration_id: None,
            brain_mode: "none".into(),
            brain_integration_id: None,
            brain_model: None,
            manager_id: None,
            report_channel_integration_id: None,
            fallback_enabled: false,
            fallback_brain_integration_id: None,
            fallback_model: None,
            recruited_by: None,
            duplicated_from: duplicated_from.map(str::to_owned),
            creation_source: source.to_owned(),
            created_by_kind: actor.kind.to_owned(),
            created_by_id: actor.id.to_owned(),
            archived_at: None,
            row_version: 1,
            created_at: t,
            updated_at: t,
        };
        if f.name.is_none() {
            return Err(CrewError::bad("name", "CREW_NAME_REQUIRED"));
        }
        // A copy inherits what the source already has; every other new member must state what it is responsible for.
        if duplicated_from.is_none() && f.responsibilities.is_none() {
            return Err(CrewError::bad(
                "responsibilities",
                "CREW_RESPONSIBILITIES_REQUIRED",
            ));
        }
        Self::apply(&mut tx, &mut m, f).await?;
        Self::insert(&mut tx, &m).await?;
        Self::audit(
            &mut tx,
            actor,
            "crew.created",
            &m.id,
            Some(&serde_json::json!({"source": source, "role": m.role})),
        )
        .await?;
        tx.commit().await?;
        Ok(m)
    }

    /// Edit identity, Engine/Brain references and the manager. Optimistic concurrency via `expected_version`.
    ///
    /// # Errors
    /// Not found, version conflict, validation (including reporting cycles).
    pub async fn update(
        pool: &SqlitePool,
        actor: Actor<'_>,
        id: &str,
        f: &Fields,
        expected_version: i64,
    ) -> R<CrewMember> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let before = Self::load(&mut tx, id).await?;
        if before.archived_at.is_some() {
            return Err(CrewError::bad("crew", "CREW_ARCHIVED"));
        }
        let mut m = before.clone();
        Self::apply(&mut tx, &mut m, f).await?;
        Self::write(&mut tx, &m, expected_version).await?;
        let mut changed = vec![];
        for (k, a, b) in [
            (
                "engine",
                &before.engine_integration_id,
                &m.engine_integration_id,
            ),
            (
                "brain",
                &before.brain_integration_id,
                &m.brain_integration_id,
            ),
            ("manager", &before.manager_id, &m.manager_id),
            (
                "fallback",
                &before.fallback_brain_integration_id,
                &m.fallback_brain_integration_id,
            ),
        ] {
            if a != b {
                changed.push(k);
            }
        }
        if before.brain_model != m.brain_model || before.brain_mode != m.brain_mode {
            changed.push("brain_model");
        }
        if before.fallback_enabled != m.fallback_enabled
            || before.fallback_model != m.fallback_model
        {
            changed.push("fallback_model");
        }
        let action = if changed.contains(&"engine") {
            "crew.engine_changed"
        } else {
            "crew.updated"
        };
        Self::audit(
            &mut tx,
            actor,
            action,
            id,
            Some(&serde_json::json!({"changed": changed})),
        )
        .await?;
        tx.commit().await?;
        Self::load(&mut conn, id).await
    }

    /// # Errors
    /// Not found.
    pub async fn set_enabled(
        pool: &SqlitePool,
        actor: Actor<'_>,
        id: &str,
        enabled: bool,
    ) -> R<CrewMember> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = sqlx::query("UPDATE crew_members SET enabled=?,row_version=row_version+1,updated_at=? WHERE id=? AND archived_at IS NULL")
            .bind(enabled).bind(now()).bind(id).execute(&mut *tx).await?;
        if r.rows_affected() == 0 {
            return Err(CrewError::NotFound);
        }
        Self::audit(
            &mut tx,
            actor,
            if enabled {
                "crew.enabled"
            } else {
                "crew.disabled"
            },
            id,
            None,
        )
        .await?;
        tx.commit().await?;
        Self::load(&mut conn, id).await
    }

    /// Archive hides a member from active use and keeps its history and relationships. It never deletes.
    ///
    /// # Errors
    /// Not found; refused while active direct reports remain (reassign them first).
    pub async fn set_archived(
        pool: &SqlitePool,
        actor: Actor<'_>,
        id: &str,
        archived: bool,
    ) -> R<CrewMember> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let _ = Self::load(&mut tx, id).await?;
        if archived {
            let reports: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM crew_members WHERE manager_id=? AND archived_at IS NULL",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if reports > 0 {
                return Err(CrewError::InUse);
            }
        }
        sqlx::query("UPDATE crew_members SET archived_at=?,enabled=CASE WHEN ? THEN 0 ELSE enabled END,row_version=row_version+1,updated_at=? WHERE id=?")
            .bind(if archived { Some(now()) } else { None }).bind(archived).bind(now()).bind(id)
            .execute(&mut *tx).await?;
        Self::audit(
            &mut tx,
            actor,
            if archived {
                "crew.archived"
            } else {
                "crew.restored"
            },
            id,
            None,
        )
        .await?;
        tx.commit().await?;
        Self::load(&mut conn, id).await
    }

    /// Permanent removal: owner only, and refused while anyone reports to or was recruited by the member.
    ///
    /// # Errors
    /// Not found, or [`CrewError::InUse`].
    pub async fn remove(pool: &SqlitePool, actor: Actor<'_>, id: &str) -> R<()> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let _ = Self::load(&mut tx, id).await?;
        sqlx::query("DELETE FROM crew_members WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        Self::audit(&mut tx, actor, "crew.removed", id, None).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Duplicate identity, instructions, Engine/Brain references and Skill assignments; the copy starts without a
    /// manager, recruiter or activity and is attributed to the actor.
    ///
    /// # Errors
    /// Not found.
    pub async fn duplicate(pool: &SqlitePool, actor: Actor<'_>, id: &str) -> R<CrewMember> {
        let src = {
            let mut c = pool.acquire().await?;
            Self::load(&mut c, id).await?
        };
        let name = format!("{} (copy)", src.name.chars().take(70).collect::<String>());
        let f = Fields {
            name: Some(name),
            role: Some(src.role.clone()),
            description: Some(src.description.clone()),
            responsibilities: Some(src.responsibilities.clone()).filter(|r| !r.is_empty()),
            objectives: Some(src.objectives.clone()),
            instructions: Some(src.instructions.clone()),
            manager_id: None,
            ..Fields::default()
        };
        let copy = Self::create(pool, actor, &f, "duplicated", Some(id)).await?;
        sqlx::query(
            "INSERT INTO crew_member_skills(crew_id,skill_id,pinned_revision,pinned_digest,assigned_by_kind,assigned_by_id,assigned_at)
             SELECT ?,skill_id,pinned_revision,pinned_digest,?,?,? FROM crew_member_skills WHERE crew_id=?",
        )
        .bind(&copy.id).bind(actor.kind).bind(actor.id).bind(now()).bind(id)
        .execute(pool).await?;
        // Saved references are copied as they are (not re-validated), so a copy keeps its source's configuration
        // and shows the same truthful state when something it references has since become unavailable.
        sqlx::query(
            "UPDATE crew_members SET engine_integration_id=?,brain_mode=?,brain_integration_id=?,brain_model=?,
             report_channel_integration_id=?,fallback_enabled=?,fallback_brain_integration_id=?,fallback_model=? WHERE id=?",
        )
        .bind(&src.engine_integration_id)
        .bind(&src.brain_mode)
        .bind(&src.brain_integration_id)
        .bind(&src.brain_model)
        .bind(&src.report_channel_integration_id)
        .bind(src.fallback_enabled)
        .bind(&src.fallback_brain_integration_id)
        .bind(&src.fallback_model)
        .bind(&copy.id)
        .execute(pool)
        .await?;
        Self::get(pool, &copy.id).await.map(|d| d.member)
    }

    /// Assign a Skill (pinned to its current revision). Assigning grants no permission.
    ///
    /// # Errors
    /// Unknown member or Skill, duplicate assignment, or the per-member cap.
    pub async fn assign_skill(
        pool: &SqlitePool,
        actor: Actor<'_>,
        crew_id: &str,
        skill_id: &str,
    ) -> R<()> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let m = Self::load(&mut tx, crew_id).await?;
        if m.archived_at.is_some() {
            return Err(CrewError::bad("crew", "CREW_ARCHIVED"));
        }
        let pin: Option<(i64, String)> = sqlx::query_as(
            "SELECT s.current_revision, r.digest FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.id=?",
        )
        .bind(skill_id).fetch_optional(&mut *tx).await?;
        let Some((rev, digest)) = pin else {
            return Err(CrewError::bad("skill_id", "CREW_SKILL_NOT_FOUND"));
        };
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_member_skills WHERE crew_id=?")
            .bind(crew_id)
            .fetch_one(&mut *tx)
            .await?;
        if n >= MAX_SKILLS {
            return Err(CrewError::bad("skill_id", "CREW_SKILL_LIMIT"));
        }
        let r = sqlx::query("INSERT OR IGNORE INTO crew_member_skills(crew_id,skill_id,pinned_revision,pinned_digest,assigned_by_kind,assigned_by_id,assigned_at) VALUES (?,?,?,?,?,?,?)")
            .bind(crew_id).bind(skill_id).bind(rev).bind(digest).bind(actor.kind).bind(actor.id).bind(now())
            .execute(&mut *tx).await?;
        if r.rows_affected() == 0 {
            return Err(CrewError::bad("skill_id", "CREW_SKILL_DUPLICATE"));
        }
        Self::audit(
            &mut tx,
            actor,
            "crew.skill_assigned",
            crew_id,
            Some(&serde_json::json!({"skill_id": skill_id, "revision": rev})),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Remove an assignment; the Skill itself is untouched.
    ///
    /// # Errors
    /// Not found.
    pub async fn unassign_skill(
        pool: &SqlitePool,
        actor: Actor<'_>,
        crew_id: &str,
        skill_id: &str,
    ) -> R<()> {
        if actor.kind != "owner" {
            return Err(CrewError::bad("actor", "CREW_ACTOR_NOT_AUTHORISED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let r = sqlx::query("DELETE FROM crew_member_skills WHERE crew_id=? AND skill_id=?")
            .bind(crew_id)
            .bind(skill_id)
            .execute(&mut *tx)
            .await?;
        if r.rows_affected() == 0 {
            return Err(CrewError::NotFound);
        }
        Self::audit(
            &mut tx,
            actor,
            "crew.skill_unassigned",
            crew_id,
            Some(&serde_json::json!({"skill_id": skill_id})),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Truthful configuration readiness. `ready` needs an enabled Engine whose integration records verified execution
    /// and a verified Brain with a known model (or an engine-managed Brain); detection alone is never enough.
    fn readiness(refs: &Refs, m: &CrewMember, skills: &[AssignedSkill]) -> Readiness {
        if !m.enabled || m.archived_at.is_some() {
            return Readiness {
                state: "disabled",
                reasons: vec![],
            };
        }
        let mut missing = vec![];
        let mut unavailable = vec![];
        let mut draft = true;
        match &m.engine_integration_id {
            None => missing.push(Reason {
                code: "ENGINE_NOT_ASSIGNED",
                fix: "integrations",
            }),
            Some(id) => {
                draft = false;
                match refs.integrations.get(id) {
                    None => unavailable.push(Reason {
                        code: "ENGINE_INTEGRATION_MISSING",
                        fix: "integrations",
                    }),
                    Some(e) if !e.enabled => unavailable.push(Reason {
                        code: "ENGINE_DISABLED",
                        fix: "integrations",
                    }),
                    Some(e) => {
                        let ok = serde_json::from_str::<serde_json::Value>(&e.details_json)
                            .is_ok_and(|d| d["execution_ready"] == true);
                        if e.status == "unavailable" {
                            unavailable.push(Reason {
                                code: "ENGINE_UNAVAILABLE",
                                fix: "integrations",
                            });
                        } else if !ok {
                            missing.push(Reason {
                                code: "ENGINE_EXECUTION_UNVERIFIED",
                                fix: "integrations",
                            });
                        }
                    }
                }
            }
        }
        match (
            m.brain_mode.as_str(),
            &m.brain_integration_id,
            &m.brain_model,
        ) {
            // Engine-managed intelligence is no longer assignable; a legacy member must be given a Brain and Model.
            ("engine_managed", ..) => {
                draft = false;
                missing.push(Reason {
                    code: "BRAIN_LEGACY_ENGINE_MANAGED",
                    fix: "crew",
                });
            }
            (_, Some(id), model) => {
                draft = false;
                match refs.integrations.get(id) {
                    None => unavailable.push(Reason {
                        code: "BRAIN_INTEGRATION_MISSING",
                        fix: "integrations",
                    }),
                    Some(b) if !b.enabled => unavailable.push(Reason {
                        code: "BRAIN_DISABLED",
                        fix: "integrations",
                    }),
                    Some(b) if b.status == "unavailable" => unavailable.push(Reason {
                        code: "BRAIN_UNAVAILABLE",
                        fix: "integrations",
                    }),
                    Some(b) if b.status != "connected" => missing.push(Reason {
                        code: "BRAIN_NOT_VERIFIED",
                        fix: "integrations",
                    }),
                    Some(_) => match model {
                        None => missing.push(Reason {
                            code: "BRAIN_MODEL_NOT_SELECTED",
                            fix: "crew",
                        }),
                        Some(mo) if !refs.model_known(id, mo) => {
                            unavailable.push(Reason {
                                code: "BRAIN_MODEL_REMOVED",
                                fix: "crew",
                            });
                        }
                        Some(_) => {}
                    },
                }
            }
            _ => missing.push(Reason {
                code: "BRAIN_NOT_ASSIGNED",
                fix: "crew",
            }),
        }
        if Self::compatibility(refs, m).is_some_and(|k| k.state == "incompatible") {
            missing.push(Reason {
                code: "ENGINE_BRAIN_INCOMPATIBLE",
                fix: "crew",
            });
        }
        if skills.iter().any(|s| !s.enabled) {
            unavailable.push(Reason {
                code: "SKILL_DISABLED",
                fix: "skills",
            });
        }
        if !unavailable.is_empty() {
            unavailable.extend(missing);
            return Readiness {
                state: "unavailable",
                reasons: unavailable,
            };
        }
        if missing.is_empty() {
            return Readiness {
                state: "ready",
                reasons: vec![],
            };
        }
        Readiness {
            state: if draft { "draft" } else { "incomplete" },
            reasons: missing,
        }
    }

    /// Registry verdict for every enabled Engine instance against every enabled Brain instance (the backend's
    /// authoritative answer; the form only presents it).
    ///
    /// # Errors
    /// Storage failures.
    pub async fn compatibility_matrix(pool: &SqlitePool) -> R<Vec<CompatRow>> {
        let rows: Vec<(String, String, bool, String)> = sqlx::query_as(
            "SELECT id,kind,enabled,config_json FROM integrations WHERE enabled=1 ORDER BY id",
        )
        .fetch_all(pool)
        .await?;
        let mut out = vec![];
        for (eid, ek, ..) in rows
            .iter()
            .filter(|r| !NON_ENGINE_KINDS.contains(&r.1.as_str()))
        {
            for (bid, bk, _, cfg) in rows.iter().filter(|r| BRAIN_KINDS.contains(&r.1.as_str())) {
                let c = crew_compat::evaluate(ek, crew_compat::protocol_of(bk, cfg), false);
                out.push(CompatRow {
                    engine_id: eid.clone(),
                    brain_id: bid.clone(),
                    state: c.state,
                    code: c.code,
                });
            }
        }
        Ok(out)
    }

    /// Compatibility of the primary Engine/Brain pair from the registry (documented/observed, not assumed).
    fn compatibility(refs: &Refs, m: &CrewMember) -> Option<crew_compat::Compat> {
        let engine = refs.integrations.get(m.engine_integration_id.as_ref()?)?;
        let brain = refs.integrations.get(m.brain_integration_id.as_ref()?)?;
        let proto = crew_compat::protocol_of(&brain.kind, &brain.config_json);
        Some(crew_compat::evaluate(&engine.kind, proto, false))
    }

    fn fallback_state(refs: &Refs, m: &CrewMember) -> FallbackState {
        const OFF: FallbackState = FallbackState {
            state: "off",
            code: None,
        };
        if !m.fallback_enabled {
            return OFF;
        }
        let bad = |code| FallbackState {
            state: "unavailable",
            code: Some(code),
        };
        let (Some(id), Some(model)) = (&m.fallback_brain_integration_id, &m.fallback_model) else {
            return bad("FALLBACK_INCOMPLETE");
        };
        let Some(b) = refs.integrations.get(id) else {
            return bad("FALLBACK_BRAIN_MISSING");
        };
        if !b.enabled || b.status != "connected" {
            return bad("FALLBACK_BRAIN_UNAVAILABLE");
        }
        if !refs.model_known(id, model) {
            return bad("FALLBACK_MODEL_REMOVED");
        }
        if let Some(e) = &m.engine_integration_id
            && let Some(engine) = refs.integrations.get(e)
            && crew_compat::evaluate(
                &engine.kind,
                crew_compat::protocol_of(&b.kind, &b.config_json),
                false,
            )
            .state
                == "incompatible"
        {
            return bad("FALLBACK_INCOMPATIBLE");
        }
        FallbackState {
            state: "ready",
            code: None,
        }
    }

    /// Derive the full view of several members with a fixed number of queries, however many members there are.
    async fn details_of(
        c: &mut sqlx::SqliteConnection,
        members: Vec<CrewMember>,
    ) -> R<Vec<CrewDetail>> {
        let ids = serde_json::Value::from(members.iter().map(|m| m.id.clone()).collect::<Vec<_>>())
            .to_string();
        let integrations: Vec<(String, String, bool, String, String, String)> = sqlx::query_as(
            "SELECT id,kind,enabled,status,config_json,details_json FROM integrations",
        )
        .fetch_all(&mut *c)
        .await?;
        let models: Vec<(String, String)> = sqlx::query_as(
            "SELECT DISTINCT im.integration_id,im.model_id FROM crew_members m
             JOIN integration_models im
               ON (im.integration_id=m.brain_integration_id AND im.model_id=m.brain_model)
               OR (im.integration_id=m.fallback_brain_integration_id AND im.model_id=m.fallback_model)
             WHERE m.id IN (SELECT value FROM json_each(?))",
        )
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?;
        let refs = Refs {
            integrations: integrations
                .into_iter()
                .map(|(id, kind, enabled, status, config_json, details_json)| {
                    (
                        id,
                        RefRow {
                            kind,
                            enabled,
                            status,
                            config_json,
                            details_json,
                        },
                    )
                })
                .collect(),
            models: models.into_iter().collect(),
        };
        let mut skills: HashMap<String, Vec<AssignedSkill>> = HashMap::new();
        let rows: Vec<SkillOf> = sqlx::query_as(
            "SELECT cs.crew_id,cs.skill_id,s.slug,r.title AS name,s.origin,s.enabled,cs.pinned_revision,cs.pinned_digest,
                    s.current_revision,(s.current_revision<>cs.pinned_revision) AS stale,cs.assigned_at
             FROM crew_member_skills cs JOIN skills s ON s.id=cs.skill_id
             JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision
             WHERE cs.crew_id IN (SELECT value FROM json_each(?)) ORDER BY r.title COLLATE NOCASE,s.id",
        )
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?;
        for row in rows {
            skills.entry(row.crew_id).or_default().push(row.skill);
        }
        let mut reports: HashMap<String, Vec<String>> = HashMap::new();
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT manager_id,id FROM crew_members WHERE manager_id IN (SELECT value FROM json_each(?))
             AND archived_at IS NULL ORDER BY name COLLATE NOCASE,id",
        )
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?;
        for (manager, id) in rows {
            reports.entry(manager).or_default().push(id);
        }
        Ok(members
            .into_iter()
            .map(|mut m| {
                m.avatar = initials(&m.name);
                let skills = skills.remove(&m.id).unwrap_or_default();
                CrewDetail {
                    direct_reports: reports.remove(&m.id).unwrap_or_default(),
                    readiness: Self::readiness(&refs, &m, &skills),
                    compatibility: Self::compatibility(&refs, &m),
                    fallback: Self::fallback_state(&refs, &m),
                    member: m,
                    skills,
                }
            })
            .collect())
    }

    /// Recorded events for one member from the shared append-only audit trail (newest first).
    ///
    /// # Errors
    /// Storage failures.
    pub async fn activity(pool: &SqlitePool, id: &str, limit: i64) -> R<Vec<Activity>> {
        Ok(sqlx::query_as(
            "SELECT id,actor_type,actor_id,action,result,safe_diff_json AS detail,occurred_at FROM audit_events
             WHERE scope='crew' AND target=? ORDER BY occurred_at DESC,id DESC LIMIT ?",
        )
        .bind(id)
        .bind(limit.clamp(1, 200))
        .fetch_all(pool)
        .await?)
    }

    /// # Errors
    /// Not found.
    pub async fn get(pool: &SqlitePool, id: &str) -> R<CrewDetail> {
        let mut c = pool.acquire().await?;
        let m = Self::load(&mut c, id).await?;
        Self::details_of(&mut c, vec![m])
            .await?
            .pop()
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    /// # Errors
    /// Storage failures.
    pub async fn list(pool: &SqlitePool, f: &Filter) -> R<Vec<CrewDetail>> {
        let mut c = pool.acquire().await?;
        let like =
            f.q.as_deref()
                .map(|q| format!("%{}%", q.replace(['%', '_'], "")));
        let rows: Vec<CrewMember> = sqlx::query_as(concat!(
            "SELECT ", cols!(), " FROM crew_members m WHERE ((?1 AND archived_at IS NOT NULL) OR (NOT ?1 AND archived_at IS NULL))
               AND (?2 IS NULL OR name LIKE ?2 OR role LIKE ?2 OR description LIKE ?2)
               AND (?3 IS NULL OR role = ?3 COLLATE NOCASE)
               AND (?4 IS NULL OR enabled = ?4)
               AND (?5 IS NULL OR engine_integration_id IN (SELECT id FROM integrations WHERE kind = ?5))
             ORDER BY name COLLATE NOCASE, id LIMIT 500"
        ))
        .bind(f.archived).bind(like).bind(&f.role).bind(f.enabled).bind(&f.engine_kind)
        .fetch_all(&mut *c).await?;
        Self::details_of(&mut c, rows).await
    }
}

#[cfg(test)]
#[allow(clippy::many_single_char_names)]
mod tests {
    use super::*;
    use crate::SkillRepository;
    use crate::Store;

    async fn store() -> (Store, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("t.db")).await.unwrap();
        (s, dir)
    }
    async fn ver(p: &SqlitePool, id: &str) -> i64 {
        CrewRepository::get(p, id).await.unwrap().member.row_version
    }
    async fn upd(p: &SqlitePool, id: &str, fields: Fields) -> R<CrewMember> {
        let v = ver(p, id).await;
        CrewRepository::update(p, Actor::OWNER, id, &fields, v).await
    }
    fn f(name: &str, role: &str) -> Fields {
        Fields {
            name: Some(name.into()),
            role: Some(role.into()),
            responsibilities: Some("Does the work.".into()),
            ..Fields::default()
        }
    }
    async fn integration(p: &SqlitePool, id: &str, kind: &str, status: &str, details: &str) {
        sqlx::query("INSERT INTO integrations(id,kind,name,enabled,status,details_json,created_at,updated_at) VALUES(?,?,?,1,?,?,1,1)")
            .bind(id).bind(kind).bind(id).bind(status).bind(details).execute(p).await.unwrap();
    }

    #[tokio::test]
    async fn identity_organisation_and_cycles() {
        let (s, _d) = store().await;
        let p = &s.pool;
        let a = CrewRepository::create(p, Actor::OWNER, &f("Ada", "CEO"), "human", None)
            .await
            .unwrap();
        let b = CrewRepository::create(
            p,
            Actor::OWNER,
            &Fields {
                manager_id: Some(a.id.clone()),
                ..f("Bo", "CTO")
            },
            "human",
            None,
        )
        .await
        .unwrap();
        let c = CrewRepository::create(
            p,
            Actor::OWNER,
            &Fields {
                manager_id: Some(b.id.clone()),
                ..f("Cy", "Dev")
            },
            "human",
            None,
        )
        .await
        .unwrap();
        assert_eq!(b.manager_id.as_deref(), Some(a.id.as_str()));
        // self, circular and unknown managers are all refused with distinct codes
        let e = |r: R<CrewMember>| r.unwrap_err().code();
        assert_eq!(
            e(CrewRepository::update(
                p,
                Actor::OWNER,
                &a.id,
                &Fields {
                    manager_id: Some(a.id.clone()),
                    ..Fields::default()
                },
                ver(p, &a.id).await
            )
            .await),
            "CREW_MANAGER_SELF"
        );
        assert_eq!(
            e(CrewRepository::update(
                p,
                Actor::OWNER,
                &a.id,
                &Fields {
                    manager_id: Some(c.id.clone()),
                    ..Fields::default()
                },
                ver(p, &a.id).await
            )
            .await),
            "CREW_MANAGER_CYCLE"
        );
        assert_eq!(
            e(CrewRepository::update(
                p,
                Actor::OWNER,
                &a.id,
                &Fields {
                    manager_id: Some("nobody".into()),
                    ..Fields::default()
                },
                ver(p, &a.id).await
            )
            .await),
            "CREW_MANAGER_INVALID"
        );
        assert_eq!(
            CrewRepository::update(p, Actor::OWNER, &a.id, &Fields::default(), 0)
                .await
                .unwrap_err()
                .code(),
            "CREW_VERSION_CONFLICT"
        );
        // the database refuses a cycle even for a direct write that bypasses the repository
        let raw = sqlx::query("UPDATE crew_members SET manager_id=? WHERE id=?")
            .bind(&c.id)
            .bind(&a.id)
            .execute(p)
            .await;
        assert!(
            raw.unwrap_err()
                .to_string()
                .contains("crew reporting cycle")
        );
        // manager reassignment and clearing; a manager with reports cannot be archived or removed
        assert_eq!(
            CrewRepository::set_archived(p, Actor::OWNER, &b.id, true)
                .await
                .unwrap_err()
                .code(),
            "CREW_IN_USE"
        );
        assert_eq!(
            CrewRepository::remove(p, Actor::OWNER, &b.id)
                .await
                .unwrap_err()
                .code(),
            "CREW_IN_USE"
        );
        let c2 = CrewRepository::update(
            p,
            Actor::OWNER,
            &c.id,
            &Fields {
                manager_id: Some(String::new()),
                ..Fields::default()
            },
            1,
        )
        .await
        .unwrap();
        assert!(c2.manager_id.is_none());
        assert_eq!(
            CrewRepository::get(p, &b.id)
                .await
                .unwrap()
                .direct_reports
                .len(),
            0
        );
        CrewRepository::set_archived(p, Actor::OWNER, &b.id, true)
            .await
            .unwrap();
        // Crew actors can never create or change members, and recruitment is not available yet
        let crew = Actor {
            kind: "crew",
            id: &a.id,
        };
        assert_eq!(
            CrewRepository::create(p, crew, &f("X", "Y"), "human", None)
                .await
                .unwrap_err()
                .code(),
            "CREW_ACTOR_NOT_AUTHORISED"
        );
        assert_eq!(
            CrewRepository::create(p, Actor::OWNER, &f("X", "Y"), "crew_recruited", None)
                .await
                .unwrap_err()
                .code(),
            "CREW_ACTOR_NOT_AUTHORISED"
        );
        assert_eq!(
            CrewRepository::set_enabled(p, crew, &a.id, false)
                .await
                .unwrap_err()
                .code(),
            "CREW_ACTOR_NOT_AUTHORISED"
        );
        assert_eq!(
            CrewRepository::create(
                p,
                Actor::OWNER,
                &Fields {
                    name: Some("  ".into()),
                    ..f("", "r")
                },
                "human",
                None
            )
            .await
            .unwrap_err()
            .code(),
            "CREW_FIELD_LENGTH"
        );
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_events WHERE scope='crew' AND action='crew.created'",
        )
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(n, 3);
    }

    #[tokio::test]
    async fn skills_are_assigned_pinned_and_protect_the_registry() {
        let (s, _d) = store().await;
        let p = &s.pool;
        SkillRepository::seed(p).await.unwrap();
        let a = CrewRepository::create(p, Actor::OWNER, &f("Ada", "Dev"), "human", None)
            .await
            .unwrap();
        let builtin: String =
            sqlx::query_scalar("SELECT id FROM skills WHERE origin='builtin' LIMIT 1")
                .fetch_one(p)
                .await
                .unwrap();
        let custom = SkillRepository::create_custom(
            p,
            "Crew Owned",
            "Crew test skill.",
            "general",
            "Do it.",
        )
        .await
        .unwrap()
        .id;
        CrewRepository::assign_skill(p, Actor::OWNER, &a.id, &builtin)
            .await
            .unwrap();
        CrewRepository::assign_skill(p, Actor::OWNER, &a.id, &custom)
            .await
            .unwrap();
        assert_eq!(
            CrewRepository::assign_skill(p, Actor::OWNER, &a.id, &custom)
                .await
                .unwrap_err()
                .code(),
            "CREW_SKILL_DUPLICATE"
        );
        assert_eq!(
            CrewRepository::assign_skill(p, Actor::OWNER, &a.id, "missing")
                .await
                .unwrap_err()
                .code(),
            "CREW_SKILL_NOT_FOUND"
        );
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert_eq!(d.skills.len(), 2);
        assert!(d.skills.iter().all(|k| !k.stale && k.pinned_revision == 1));
        // a Skill that a Crew Member uses cannot be deleted; unassigning releases it and never deletes the Skill
        assert_eq!(
            SkillRepository::remove(p, &custom)
                .await
                .unwrap_err()
                .code(),
            "SKILL_IN_USE"
        );
        let raw = sqlx::query("DELETE FROM skills WHERE id=?")
            .bind(&custom)
            .execute(p)
            .await;
        assert!(
            raw.is_err(),
            "ON DELETE RESTRICT also blocks a direct delete"
        );
        // duplicates copy assignments (pins included) and never the manager
        let copy = CrewRepository::duplicate(p, Actor::OWNER, &a.id)
            .await
            .unwrap();
        assert_eq!(copy.creation_source, "duplicated");
        assert_eq!(copy.duplicated_from.as_deref(), Some(a.id.as_str()));
        assert_eq!(
            CrewRepository::get(p, &copy.id).await.unwrap().skills.len(),
            2
        );
        CrewRepository::unassign_skill(p, Actor::OWNER, &a.id, &custom)
            .await
            .unwrap();
        assert_eq!(
            SkillRepository::remove(p, &custom)
                .await
                .unwrap_err()
                .code(),
            "SKILL_IN_USE"
        ); // still used by the copy
        CrewRepository::unassign_skill(p, Actor::OWNER, &copy.id, &custom)
            .await
            .unwrap();
        SkillRepository::remove(p, &custom).await.unwrap();
        // removing a Crew Member cascades only its assignments
        CrewRepository::remove(p, Actor::OWNER, &copy.id)
            .await
            .unwrap();
        assert!(
            SkillRepository::summary(p, &builtin)
                .await
                .unwrap()
                .is_some()
        );
    }

    /// The listing loads supporting rows once for all members; each member must come out exactly as when read alone.
    #[tokio::test]
    async fn listing_derives_the_same_view_as_reading_one_member() {
        let (s, _d) = store().await;
        let p = &s.pool;
        integration(
            p,
            "eng",
            "codex",
            "connected",
            r#"{"execution_ready":true}"#,
        )
        .await;
        integration(p, "brain", "openai", "connected", "{}").await;
        integration(p, "own", "openai", "connected", "{}").await;
        sqlx::query("UPDATE integrations SET config_json='{\"model\":\"typed\"}' WHERE id='own'")
            .execute(p)
            .await
            .unwrap();
        sqlx::query("INSERT INTO integration_models(integration_id,position,model_id) VALUES('brain',0,'gpt-x'),('brain',1,'gpt-y')").execute(p).await.unwrap();
        let lead = CrewRepository::create(p, Actor::OWNER, &f("Ada", "Lead"), "human", None)
            .await
            .unwrap();
        for (name, brain, model) in [("Bo", "brain", "gpt-x"), ("Cy", "own", "typed")] {
            let fields = Fields {
                manager_id: Some(lead.id.clone()),
                engine_integration_id: Some("eng".into()),
                brain_integration_id: Some(brain.into()),
                brain_model: Some(model.into()),
                fallback_enabled: Some(true),
                fallback_brain_integration_id: Some("brain".into()),
                fallback_model: Some("gpt-y".into()),
                ..f(name, "Dev")
            };
            CrewRepository::create(p, Actor::OWNER, &fields, "human", None)
                .await
                .unwrap();
        }
        // a Model that disappears later must show on both paths
        sqlx::query("UPDATE crew_members SET fallback_model='gone' WHERE name='Cy'")
            .execute(p)
            .await
            .unwrap();
        let listed = CrewRepository::list(p, &Filter::default()).await.unwrap();
        assert_eq!(listed.len(), 3);
        for d in &listed {
            let one = CrewRepository::get(p, &d.member.id).await.unwrap();
            assert_eq!(
                serde_json::to_value(d).unwrap(),
                serde_json::to_value(&one).unwrap()
            );
        }
        assert_eq!(listed[0].direct_reports.len(), 2);
        assert_eq!(listed[2].fallback.code, Some("FALLBACK_MODEL_REMOVED"));
    }

    #[tokio::test]
    async fn readiness_is_evidence_based() {
        let (s, _d) = store().await;
        let p = &s.pool;
        let st = |m: &CrewDetail| {
            (
                m.readiness.state,
                m.readiness
                    .reasons
                    .iter()
                    .map(|r| r.code)
                    .collect::<Vec<_>>(),
            )
        };
        let a = CrewRepository::create(p, Actor::OWNER, &f("Ada", "Dev"), "human", None)
            .await
            .unwrap();
        assert_eq!(st(&CrewRepository::get(p, &a.id).await.unwrap()).0, "draft");
        integration(
            p,
            "eng",
            "codex",
            "detected",
            r#"{"execution_ready":false}"#,
        )
        .await;
        integration(p, "brain", "openai", "connected", "{}").await;
        sqlx::query("INSERT INTO integration_models(integration_id,position,model_id) VALUES('brain',0,'gpt-x')").execute(p).await.unwrap();
        // an unknown model identifier is refused, never substituted; unrelated integration kinds are refused
        let bad = Fields {
            brain_integration_id: Some("brain".into()),
            brain_model: Some("nope".into()),
            ..Fields::default()
        };
        assert_eq!(
            upd(p, &a.id, bad).await.unwrap_err().code(),
            "CREW_MODEL_UNKNOWN"
        );
        assert_eq!(
            upd(
                p,
                &a.id,
                Fields {
                    engine_integration_id: Some("brain".into()),
                    ..Fields::default()
                }
            )
            .await
            .unwrap_err()
            .code(),
            "CREW_ENGINE_INVALID"
        );
        upd(
            p,
            &a.id,
            Fields {
                engine_integration_id: Some("eng".into()),
                brain_integration_id: Some("brain".into()),
                brain_model: Some("gpt-x".into()),
                ..Fields::default()
            },
        )
        .await
        .unwrap();
        // a detected CLI is not execution ready
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert_eq!(st(&d), ("incomplete", vec!["ENGINE_EXECUTION_UNVERIFIED"]));
        sqlx::query(
            "UPDATE integrations SET details_json='{\"execution_ready\":true}' WHERE id='eng'",
        )
        .execute(p)
        .await
        .unwrap();
        assert_eq!(
            st(&CrewRepository::get(p, &a.id).await.unwrap()),
            ("ready", vec![])
        );
        sqlx::query("UPDATE integrations SET status='unavailable' WHERE id='brain'")
            .execute(p)
            .await
            .unwrap();
        assert_eq!(
            st(&CrewRepository::get(p, &a.id).await.unwrap()),
            ("unavailable", vec!["BRAIN_UNAVAILABLE"])
        );
        sqlx::query("UPDATE integrations SET status='connected' WHERE id='brain'")
            .execute(p)
            .await
            .unwrap();
        // the engine integration disappearing leaves the member intact and unavailable
        sqlx::query("DELETE FROM integrations WHERE id='eng'")
            .execute(p)
            .await
            .unwrap();
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert_eq!(d.member.engine_integration_id, None);
        assert_eq!(st(&d).0, "incomplete");
        CrewRepository::set_enabled(p, Actor::OWNER, &a.id, false)
            .await
            .unwrap();
        assert_eq!(
            st(&CrewRepository::get(p, &a.id).await.unwrap()).0,
            "disabled"
        );
    }

    #[tokio::test]
    async fn role_is_optional_responsibilities_required_and_report_channel_is_validated() {
        let (s, _d) = store().await;
        let p = &s.pool;
        let no_role = Fields {
            name: Some("Ro".into()),
            responsibilities: Some("Reviews.".into()),
            ..Fields::default()
        };
        let m = CrewRepository::create(p, Actor::OWNER, &no_role, "human", None)
            .await
            .unwrap();
        assert_eq!(m.role, DEFAULT_ROLE);
        assert_eq!(m.report_channel_integration_id, None);
        let bare = Fields {
            name: Some("Bare".into()),
            ..Fields::default()
        };
        assert!(matches!(
            CrewRepository::create(p, Actor::OWNER, &bare, "human", None).await,
            Err(CrewError::Invalid {
                code: "CREW_RESPONSIBILITIES_REQUIRED",
                ..
            })
        ));
        let sets = |id: &str| Fields {
            report_channel_integration_id: Some(id.into()),
            ..Fields::default()
        };
        integration(p, "tg", "telegram", "connected", "{}").await;
        integration(p, "gh", "github", "connected", "{}").await;
        // not opted in for alerts, wrong kind, unknown
        for (id, code) in [
            ("tg", "CREW_REPORT_CHANNEL_UNAVAILABLE"),
            ("gh", "CREW_REPORT_CHANNEL_INVALID"),
            ("nope", "CREW_REPORT_CHANNEL_INVALID"),
        ] {
            let v = ver(p, &m.id).await;
            assert!(
                matches!(CrewRepository::update(p, Actor::OWNER, &m.id, &sets(id), v).await,
                    Err(CrewError::Invalid { code: c, .. }) if c == code),
                "{id}"
            );
        }
        sqlx::query("UPDATE integrations SET config_json='{\"notify_alerts\":true}' WHERE id='tg'")
            .execute(p)
            .await
            .unwrap();
        let v = ver(p, &m.id).await;
        let u = CrewRepository::update(p, Actor::OWNER, &m.id, &sets("tg"), v)
            .await
            .unwrap();
        assert_eq!(u.report_channel_integration_id.as_deref(), Some("tg"));
        // it is independent of the manager reference, survives the channel being disabled, and can return to In-app
        sqlx::query("UPDATE integrations SET enabled=0,status='disabled' WHERE id='tg'")
            .execute(p)
            .await
            .unwrap();
        let v = ver(p, &m.id).await;
        let u = CrewRepository::update(p, Actor::OWNER, &m.id, &sets("tg"), v)
            .await
            .unwrap();
        assert_eq!(u.report_channel_integration_id.as_deref(), Some("tg"));
        assert_eq!(u.manager_id, None);
        let v = ver(p, &m.id).await;
        let u = CrewRepository::update(p, Actor::OWNER, &m.id, &sets(""), v)
            .await
            .unwrap();
        assert_eq!(u.report_channel_integration_id, None);
    }

    #[test]
    fn avatar_initials_are_the_first_two_characters_uppercased() {
        for (name, want) in [
            ("Alexander", "AL"),
            ("CEO", "CE"),
            ("  Backend Engineer ", "BA"),
            ("qa Engineer", "QA"),
            ("Ada Lovelace", "AD"),
            ("x", "X"),
            ("   ", ""),
            ("élan", "ÉL"),
            ("日本語", "日本"),
        ] {
            assert_eq!(initials(name), want, "{name}");
        }
    }

    #[tokio::test]
    async fn brain_model_fallback_and_compatibility_rules() {
        let (s, _d) = store().await;
        let p = &s.pool;
        let a = CrewRepository::create(p, Actor::OWNER, &f("Fb", "Dev"), "human", None)
            .await
            .unwrap();
        integration(p, "oc", "open_code", "detected", "{}").await;
        integration(p, "cx", "codex", "detected", "{}").await;
        integration(p, "b1", "openai", "connected", "{}").await;
        integration(p, "b2", "anthropic", "connected", "{}").await;
        integration(p, "b3", "openai", "unknown", "{}").await;
        integration(p, "b4", "openai", "connected", "{}").await;
        sqlx::query("UPDATE integrations SET enabled=0,status='disabled' WHERE id='b4'")
            .execute(p)
            .await
            .unwrap();
        for (i, m) in [
            ("b1", "m1"),
            ("b1", "m2"),
            ("b2", "a1"),
            ("b3", "x"),
            ("b4", "x"),
        ] {
            sqlx::query(
                "INSERT INTO integration_models(integration_id,position,model_id) VALUES(?,?,?)",
            )
            .bind(i)
            .bind(m)
            .bind(m)
            .execute(p)
            .await
            .unwrap();
        }
        let code = |e: CrewError| e.code();
        let set = |brain: &str, model: &str| Fields {
            brain_integration_id: Some(brain.into()),
            brain_model: Some(model.into()),
            ..Fields::default()
        };
        // eligibility: only enabled + connected Brain instances can be newly chosen
        assert_eq!(
            code(upd(p, &a.id, set("b4", "x")).await.unwrap_err()),
            "CREW_BRAIN_UNAVAILABLE"
        );
        assert_eq!(
            code(upd(p, &a.id, set("b3", "x")).await.unwrap_err()),
            "CREW_BRAIN_UNAVAILABLE"
        );
        assert_eq!(
            code(upd(p, &a.id, set("oc", "x")).await.unwrap_err()),
            "CREW_BRAIN_INVALID"
        );
        // a Model is mandatory and must belong to the chosen Brain
        assert_eq!(
            code(upd(p, &a.id, set("b1", "")).await.unwrap_err()),
            "CREW_MODEL_REQUIRED"
        );
        assert_eq!(
            code(upd(p, &a.id, set("b1", "a1")).await.unwrap_err()),
            "CREW_MODEL_UNKNOWN"
        );
        // Engine ↔ Brain protocol compatibility
        upd(
            p,
            &a.id,
            Fields {
                engine_integration_id: Some("cx".into()),
                ..Fields::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            code(upd(p, &a.id, set("b2", "a1")).await.unwrap_err()),
            "CREW_ENGINE_BRAIN_INCOMPATIBLE"
        );
        let m = upd(p, &a.id, set("b1", "m1")).await.unwrap();
        assert_eq!(
            (m.brain_mode.as_str(), m.brain_model.as_deref()),
            ("integration", Some("m1"))
        );
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert_eq!(d.compatibility.unwrap().state, "unverified");
        // changing the Brain without a valid Model for it is refused, never carried over
        upd(
            p,
            &a.id,
            Fields {
                engine_integration_id: Some("oc".into()),
                ..Fields::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            code(
                upd(
                    p,
                    &a.id,
                    Fields {
                        brain_integration_id: Some("b2".into()),
                        ..Fields::default()
                    }
                )
                .await
                .unwrap_err()
            ),
            "CREW_MODEL_UNKNOWN"
        );
        // fallback: off by default, one explicit pair, never identical, validated against the same rules
        assert_eq!(
            CrewRepository::get(p, &a.id).await.unwrap().fallback.state,
            "off"
        );
        let fb = |en: Option<bool>, b: &str, m: &str| Fields {
            fallback_enabled: en,
            fallback_brain_integration_id: Some(b.into()),
            fallback_model: Some(m.into()),
            ..Fields::default()
        };
        let on = Fields {
            fallback_enabled: Some(true),
            ..Fields::default()
        };
        assert_eq!(
            code(upd(p, &a.id, on).await.unwrap_err()),
            "CREW_FALLBACK_BRAIN_REQUIRED"
        );
        assert_eq!(
            code(upd(p, &a.id, fb(Some(true), "b1", "m1")).await.unwrap_err()),
            "CREW_FALLBACK_IDENTICAL"
        );
        assert_eq!(
            code(upd(p, &a.id, fb(Some(true), "b1", "a1")).await.unwrap_err()),
            "CREW_MODEL_UNKNOWN"
        );
        assert_eq!(
            code(upd(p, &a.id, fb(Some(true), "b4", "x")).await.unwrap_err()),
            "CREW_BRAIN_UNAVAILABLE"
        );
        let m = upd(p, &a.id, fb(Some(true), "b1", "m2")).await.unwrap(); // same Brain, different Model
        assert!(m.fallback_enabled);
        assert_eq!(
            CrewRepository::get(p, &a.id).await.unwrap().fallback.state,
            "ready"
        );
        let m = upd(p, &a.id, fb(Some(true), "b2", "a1")).await.unwrap(); // alternative Brain
        assert_eq!(m.fallback_brain_integration_id.as_deref(), Some("b2"));
        // the primary pair is untouched by fallback configuration
        assert_eq!(
            (m.brain_integration_id.as_deref(), m.brain_model.as_deref()),
            (Some("b1"), Some("m1"))
        );
        // disabling keeps the saved pair but fallback is off
        let m = upd(
            p,
            &a.id,
            Fields {
                fallback_enabled: Some(false),
                ..Fields::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(
            (
                m.fallback_brain_integration_id.as_deref(),
                m.fallback_model.as_deref()
            ),
            (Some("b2"), Some("a1"))
        );
        assert_eq!(
            CrewRepository::get(p, &a.id).await.unwrap().fallback.state,
            "off"
        );
        upd(
            p,
            &a.id,
            Fields {
                fallback_enabled: Some(true),
                ..Fields::default()
            },
        )
        .await
        .unwrap();
        // fallback without a primary pair is refused; a lost fallback Brain is reported without touching the primary
        sqlx::query("UPDATE integrations SET status='unavailable' WHERE id='b2'")
            .execute(p)
            .await
            .unwrap();
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert_eq!(
            (d.fallback.state, d.fallback.code),
            ("unavailable", Some("FALLBACK_BRAIN_UNAVAILABLE"))
        );
        assert_eq!(d.member.brain_model.as_deref(), Some("m1"));
        sqlx::query("UPDATE integrations SET status='connected' WHERE id='b2'")
            .execute(p)
            .await
            .unwrap();
        // a model that disappears from the Brain catalog is reported and never replaced
        sqlx::query("DELETE FROM integration_models WHERE integration_id='b1' AND model_id='m1'")
            .execute(p)
            .await
            .unwrap();
        let d = CrewRepository::get(p, &a.id).await.unwrap();
        assert!(
            d.readiness
                .reasons
                .iter()
                .any(|r| r.code == "BRAIN_MODEL_REMOVED")
        );
        assert_eq!(d.member.brain_model.as_deref(), Some("m1"));
        // legacy engine-managed members stay intact but are not ready until a Brain and Model are chosen
        let l = CrewRepository::create(p, Actor::OWNER, &f("Legacy", "Dev"), "human", None)
            .await
            .unwrap();
        sqlx::query("UPDATE crew_members SET brain_mode='engine_managed',engine_integration_id='oc' WHERE id=?")
            .bind(&l.id).execute(p).await.unwrap();
        let d = CrewRepository::get(p, &l.id).await.unwrap();
        assert!(
            d.readiness
                .reasons
                .iter()
                .any(|r| r.code == "BRAIN_LEGACY_ENGINE_MANAGED")
        );
        assert_eq!(d.member.brain_mode, "engine_managed");
        let m = upd(p, &l.id, set("b1", "m2")).await.unwrap();
        assert_eq!(m.brain_mode, "integration");
    }
}
