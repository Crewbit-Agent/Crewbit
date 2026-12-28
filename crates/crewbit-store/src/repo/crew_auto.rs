//! Autonomous Crew operations (#186, Slice 3): the policy, grants and services behind the internal tools.
//!
//! Every function here derives the acting Crew Member, project and permission from the *execution record*
//! (`crew_executions`, which only the Execution Manager writes), never from caller-supplied identity, and every
//! mutation is deny-by-default, bounded, attributed and recorded once in `crew_operations`. There is deliberately **no**
//! delete, archive, disable or overwrite-with-less operation for Skills or Knowledge in this module: deletion exists
//! only in the owner-authorised services (`SkillRepository::remove` behind the owner session).
use super::crew::{CrewError, CrewMember, CrewRepository, Fields as CrewFields};
use super::knowledge::{KnowledgeRepository, SourceKind};
use super::skills::{SkillError, SkillRepository};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::collections::HashSet;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

/// Why an autonomous operation did not happen. `code()` is the stable machine-readable reason.
#[derive(Debug)]
pub enum AutoError {
    Denied(&'static str),
    Invalid(&'static str),
    NotFound(&'static str),
    Conflict(&'static str),
    Db(String),
}
impl AutoError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Denied(c) | Self::Invalid(c) | Self::NotFound(c) | Self::Conflict(c) => c,
            Self::Db(_) => "INTERNAL",
        }
    }
    #[must_use]
    pub const fn is_denial(&self) -> bool {
        matches!(self, Self::Denied(_))
    }
}
impl From<sqlx::Error> for AutoError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e.to_string())
    }
}
impl From<crate::StoreError> for AutoError {
    fn from(e: crate::StoreError) -> Self {
        match e {
            crate::StoreError::Conflict(_) => Self::Conflict("CONFLICT"),
            crate::StoreError::NotFound(_) => Self::NotFound("NOT_FOUND"),
            _ => Self::Invalid("STORE_ERROR"),
        }
    }
}
impl From<CrewError> for AutoError {
    fn from(e: CrewError) -> Self {
        match e {
            CrewError::Db(d) => Self::Db(d.to_string()),
            other => Self::Invalid(match other.code() {
                "CREW_ENGINE_BRAIN_INCOMPATIBLE" => "CREW_ENGINE_BRAIN_INCOMPATIBLE",
                "CREW_MODEL_UNKNOWN" => "CREW_MODEL_UNKNOWN",
                "CREW_ENGINE_INVALID" => "CREW_ENGINE_INVALID",
                "CREW_ENGINE_UNAVAILABLE" => "CREW_ENGINE_UNAVAILABLE",
                "CREW_BRAIN_INVALID" => "CREW_BRAIN_INVALID",
                "CREW_NAME_REQUIRED" => "CREW_NAME_REQUIRED",
                "CREW_RESPONSIBILITIES_REQUIRED" => "CREW_RESPONSIBILITIES_REQUIRED",
                _ => "CREW_INVALID",
            }),
        }
    }
}
impl From<SkillError> for AutoError {
    fn from(e: SkillError) -> Self {
        match e {
            SkillError::NotFound => Self::NotFound("SKILL_NOT_FOUND"),
            SkillError::ReadOnly | SkillError::Protected => Self::Denied("SKILL_PROTECTED"),
            SkillError::RevisionConflict => Self::Conflict("SKILL_REVISION_CONFLICT"),
            SkillError::NameTaken => Self::Conflict("SKILL_NAME_TAKEN"),
            SkillError::NameReserved => Self::Denied("SKILL_NAME_RESERVED"),
            SkillError::Invalid(_) => Self::Invalid("SKILL_INVALID"),
            _ => Self::Invalid("SKILL_ERROR"),
        }
    }
}
type R<T> = Result<T, AutoError>;

/// Workspace autonomy policy (owner-controlled; everything off / empty by default).
#[derive(Debug, Clone, Serialize)]
pub struct Policy {
    pub autonomy_enabled: bool,
    pub max_crew_members: i64,
    pub max_recruits_per_day: i64,
    pub max_depth: i64,
    pub allowed_engines: Vec<String>,
    pub allowed_brains: Vec<String>,
    pub allowed_models: Vec<String>,
    pub allowed_skills: Vec<String>,
    pub row_version: i64,
    pub updated_at: i64,
}
#[allow(clippy::struct_excessive_bools)]
/// Per-Crew capability grants. Never inherited; a recruit starts with none.
#[derive(Debug, Clone, Copy, Serialize, Default)]
pub struct Grants {
    pub recruit: bool,
    pub knowledge_write: bool,
    pub skill_write: bool,
    pub report: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Read,
    Recruit,
    KnowledgeWrite,
    SkillWrite,
    Report,
}
/// The identity of an autonomous operation. Constructed by the Execution Manager from its own state.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub execution_id: String,
    pub crew_id: String,
    pub project_id: String,
}

fn list(v: &str) -> Vec<String> {
    serde_json::from_str(v).unwrap_or_default()
}
fn clean_list(v: &[String]) -> Vec<String> {
    let mut out: Vec<String> = v
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .collect();
    out.sort();
    out.dedup();
    out.truncate(200);
    out
}

pub struct CrewAuto;

impl CrewAuto {
    /// # Errors
    /// Database failures.
    pub async fn policy(pool: &SqlitePool) -> R<Policy> {
        let r: (bool, i64, i64, i64, String, String, String, String, i64, i64) = sqlx::query_as(
            "SELECT autonomy_enabled,max_crew_members,max_recruits_per_day,max_depth,allowed_engines_json,allowed_brains_json,allowed_models_json,allowed_skills_json,row_version,updated_at FROM crew_policy WHERE id=1",
        )
        .fetch_one(pool)
        .await?;
        Ok(Policy {
            autonomy_enabled: r.0,
            max_crew_members: r.1,
            max_recruits_per_day: r.2,
            max_depth: r.3,
            allowed_engines: list(&r.4),
            allowed_brains: list(&r.5),
            allowed_models: list(&r.6),
            allowed_skills: list(&r.7),
            row_version: r.8,
            updated_at: r.9,
        })
    }

    /// Owner-only (the caller is the owner-session handler). Replaces the policy; optimistic concurrency.
    ///
    /// # Errors
    /// Validation or a stale `expected_version`.
    pub async fn set_policy(pool: &SqlitePool, p: &Policy, expected_version: i64) -> R<Policy> {
        if !(1..=500).contains(&p.max_crew_members)
            || !(0..=100).contains(&p.max_recruits_per_day)
            || !(0..=6).contains(&p.max_depth)
        {
            return Err(AutoError::Invalid("POLICY_INVALID"));
        }
        let r = sqlx::query("UPDATE crew_policy SET autonomy_enabled=?,max_crew_members=?,max_recruits_per_day=?,max_depth=?,allowed_engines_json=?,allowed_brains_json=?,allowed_models_json=?,allowed_skills_json=?,row_version=row_version+1,updated_at=? WHERE id=1 AND row_version=?")
            .bind(p.autonomy_enabled).bind(p.max_crew_members).bind(p.max_recruits_per_day).bind(p.max_depth)
            .bind(json!(clean_list(&p.allowed_engines)).to_string()).bind(json!(clean_list(&p.allowed_brains)).to_string())
            .bind(json!(clean_list(&p.allowed_models)).to_string()).bind(json!(clean_list(&p.allowed_skills)).to_string())
            .bind(now()).bind(expected_version).execute(pool).await?;
        if r.rows_affected() == 0 {
            return Err(AutoError::Conflict("POLICY_VERSION_CONFLICT"));
        }
        Self::policy(pool).await
    }

    /// # Errors
    /// Database failures.
    pub async fn grants(pool: &SqlitePool, crew_id: &str) -> R<Grants> {
        let r: Option<(bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT recruit,knowledge_write,skill_write,report FROM crew_grants WHERE crew_id=?",
        )
        .bind(crew_id)
        .fetch_optional(pool)
        .await?;
        Ok(r.map_or_else(Grants::default, |r| Grants {
            recruit: r.0,
            knowledge_write: r.1,
            skill_write: r.2,
            report: r.3,
        }))
    }

    /// Owner-only.
    ///
    /// # Errors
    /// Unknown Crew Member.
    pub async fn set_grants(pool: &SqlitePool, crew_id: &str, g: Grants) -> R<Grants> {
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=?")
            .bind(crew_id)
            .fetch_optional(pool)
            .await?;
        if exists.is_none() {
            return Err(AutoError::NotFound("CREW_NOT_FOUND"));
        }
        sqlx::query("INSERT INTO crew_grants(crew_id,recruit,knowledge_write,skill_write,report,updated_at) VALUES(?,?,?,?,?,?) ON CONFLICT(crew_id) DO UPDATE SET recruit=excluded.recruit,knowledge_write=excluded.knowledge_write,skill_write=excluded.skill_write,report=excluded.report,updated_at=excluded.updated_at")
            .bind(crew_id).bind(g.recruit).bind(g.knowledge_write).bind(g.skill_write).bind(g.report).bind(now()).execute(pool).await?;
        Self::grants(pool, crew_id).await
    }

    /// The single authorisation decision for every autonomous operation. Identity comes from the execution record:
    /// the execution must be `running`, belong to exactly this Crew Member and project, and the Crew Member must be
    /// enabled and not archived. A permission is then required from policy AND grants (both default to none).
    ///
    /// # Errors
    /// [`AutoError::Denied`] with the reason.
    pub async fn authorize(c: &mut SqliteConnection, ctx: &Ctx, cap: Cap) -> R<Policy> {
        let ex: Option<(String, String, String)> =
            sqlx::query_as("SELECT crew_id,project_id,state FROM crew_executions WHERE id=?")
                .bind(&ctx.execution_id)
                .fetch_optional(&mut *c)
                .await?;
        match ex {
            Some((crew, project, state))
                if crew == ctx.crew_id && project == ctx.project_id && state == "running" => {}
            _ => return Err(AutoError::Denied("EXECUTION_NOT_ACTIVE")),
        }
        let live: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM crew_members WHERE id=? AND enabled=1 AND archived_at IS NULL",
        )
        .bind(&ctx.crew_id)
        .fetch_optional(&mut *c)
        .await?;
        if live.is_none() {
            return Err(AutoError::Denied("CREW_NOT_ACTIVE"));
        }
        let r: (bool, i64, i64, i64, String, String, String, String, i64, i64) = sqlx::query_as(
            "SELECT autonomy_enabled,max_crew_members,max_recruits_per_day,max_depth,allowed_engines_json,allowed_brains_json,allowed_models_json,allowed_skills_json,row_version,updated_at FROM crew_policy WHERE id=1",
        ).fetch_one(&mut *c).await?;
        let policy = Policy {
            autonomy_enabled: r.0,
            max_crew_members: r.1,
            max_recruits_per_day: r.2,
            max_depth: r.3,
            allowed_engines: list(&r.4),
            allowed_brains: list(&r.5),
            allowed_models: list(&r.6),
            allowed_skills: list(&r.7),
            row_version: r.8,
            updated_at: r.9,
        };
        if cap == Cap::Read {
            return Ok(policy);
        }
        if !policy.autonomy_enabled {
            return Err(AutoError::Denied("AUTONOMY_DISABLED"));
        }
        let g: Option<(bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT recruit,knowledge_write,skill_write,report FROM crew_grants WHERE crew_id=?",
        )
        .bind(&ctx.crew_id)
        .fetch_optional(&mut *c)
        .await?;
        let g = g.unwrap_or_default();
        let ok = match cap {
            Cap::Read => true,
            Cap::Recruit => g.0,
            Cap::KnowledgeWrite => g.1,
            Cap::SkillWrite => g.2,
            Cap::Report => g.3,
        };
        if ok {
            Ok(policy)
        } else {
            Err(AutoError::Denied(match cap {
                Cap::Recruit => "RECRUIT_NOT_GRANTED",
                Cap::KnowledgeWrite => "KNOWLEDGE_WRITE_NOT_GRANTED",
                Cap::SkillWrite => "SKILL_WRITE_NOT_GRANTED",
                _ => "REPORT_NOT_GRANTED",
            }))
        }
    }

    /// Reserve the operation key. `Ok(Some(v))` replays the stored result of a completed identical operation;
    /// an unfinished (`pending`/`failed`) one is refused rather than blindly replayed (the side effect may have happened).
    async fn begin(c: &mut SqliteConnection, ctx: &Ctx, key: &str, op: &str) -> R<Option<Value>> {
        if key.is_empty() || key.len() > 100 {
            return Err(AutoError::Invalid("OP_KEY_INVALID"));
        }
        let prev: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT op,outcome,result_json FROM crew_operations WHERE execution_id=? AND op_key=?",
        )
        .bind(&ctx.execution_id)
        .bind(key)
        .fetch_optional(&mut *c)
        .await?;
        if let Some((pop, outcome, result)) = prev {
            if pop != op {
                return Err(AutoError::Conflict("OP_KEY_REUSED"));
            }
            return match (outcome.as_str(), result) {
                ("ok", Some(r)) => Ok(Some(serde_json::from_str(&r).unwrap_or(Value::Null))),
                _ => Err(AutoError::Conflict("OPERATION_STATE_AMBIGUOUS")),
            };
        }
        sqlx::query("INSERT INTO crew_operations(id,execution_id,crew_id,project_id,op_key,op,outcome,created_at) VALUES(?,?,?,?,?,?,'pending',?)")
            .bind(uuid::Uuid::new_v4().to_string()).bind(&ctx.execution_id).bind(&ctx.crew_id).bind(&ctx.project_id).bind(key).bind(op).bind(now()).execute(&mut *c).await?;
        Ok(None)
    }
    async fn finish(
        c: &mut SqliteConnection,
        ctx: &Ctx,
        key: &str,
        ttype: &str,
        tid: &str,
        rev: Option<String>,
        result: &Value,
    ) -> R<()> {
        sqlx::query("UPDATE crew_operations SET outcome='ok',target_type=?,target_id=?,revision=?,result_json=? WHERE execution_id=? AND op_key=?")
            .bind(ttype).bind(tid).bind(rev).bind(result.to_string()).bind(&ctx.execution_id).bind(key).execute(&mut *c).await?;
        Ok(())
    }
    async fn fail(pool: &SqlitePool, ctx: &Ctx, key: &str, code: &str) {
        let _ = sqlx::query("UPDATE crew_operations SET outcome='failed',code=? WHERE execution_id=? AND op_key=? AND outcome='pending'").bind(code).bind(&ctx.execution_id).bind(key).execute(pool).await;
    }

    // ---------------------------------------------------------------- recruitment

    async fn depth_of(c: &mut SqliteConnection, id: &str) -> R<i64> {
        let mut d = 0;
        let mut cur = Some(id.to_owned());
        while let Some(x) = cur {
            cur = sqlx::query_scalar("SELECT recruited_by FROM crew_members WHERE id=?")
                .bind(&x)
                .fetch_optional(&mut *c)
                .await?
                .flatten();
            if cur.is_some() {
                d += 1;
            }
            if d > 12 {
                break;
            }
        }
        Ok(d)
    }
    async fn within(c: &mut SqliteConnection, ancestor: &str, node: &str) -> R<bool> {
        let mut cur = Some(node.to_owned());
        for _ in 0..64 {
            let Some(x) = cur else { return Ok(false) };
            if x == ancestor {
                return Ok(true);
            }
            cur = sqlx::query_scalar("SELECT manager_id FROM crew_members WHERE id=?")
                .bind(&x)
                .fetch_optional(&mut *c)
                .await?
                .flatten();
        }
        Ok(false)
    }

    /// Recruit a Crew Member through the official service. All checks and the insert happen in one `BEGIN IMMEDIATE`
    /// transaction, so quotas cannot be raced. The recruit gets **no** grants, is not executed, and its avatar is
    /// generated from its name by the same code as owner-created members.
    ///
    /// # Errors
    /// Denials (policy/grants), conflicts (duplicate/limits) and validation failures.
    #[allow(clippy::too_many_lines)]
    pub async fn recruit(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        f: &CrewFields,
        skill_ids: &[String],
        justification: &str,
    ) -> R<Value> {
        if justification.trim().len() < 10 || justification.len() > 2000 {
            return Err(AutoError::Invalid("JUSTIFICATION_REQUIRED"));
        }
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let policy = Self::authorize(&mut tx, ctx, Cap::Recruit).await?;
        if let Some(v) = Self::begin(&mut tx, ctx, key, "recruit").await? {
            tx.commit().await?;
            return Ok(v);
        }
        let live: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM crew_members WHERE archived_at IS NULL")
                .fetch_one(&mut *tx)
                .await?;
        if live >= policy.max_crew_members {
            return Err(AutoError::Denied("CREW_LIMIT_REACHED"));
        }
        let day: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_operations WHERE op='recruit' AND outcome='ok' AND created_at>?").bind(now() - 86_400_000).fetch_one(&mut *tx).await?;
        if day >= policy.max_recruits_per_day {
            return Err(AutoError::Denied("RECRUIT_RATE_LIMIT"));
        }
        if Self::depth_of(&mut tx, &ctx.crew_id).await? + 1 > policy.max_depth {
            return Err(AutoError::Denied("RECRUIT_DEPTH_EXCEEDED"));
        }
        let allowed = |v: &Option<String>, set: &[String], code: &'static str| -> R<()> {
            match v.as_deref() {
                Some(x) if !x.is_empty() && !set.iter().any(|s| s == x) => {
                    Err(AutoError::Denied(code))
                }
                _ => Ok(()),
            }
        };
        allowed(
            &f.engine_integration_id,
            &policy.allowed_engines,
            "ENGINE_NOT_ALLOWED",
        )?;
        allowed(
            &f.brain_integration_id,
            &policy.allowed_brains,
            "BRAIN_NOT_ALLOWED",
        )?;
        allowed(
            &f.fallback_brain_integration_id,
            &policy.allowed_brains,
            "BRAIN_NOT_ALLOWED",
        )?;
        allowed(&f.brain_model, &policy.allowed_models, "MODEL_NOT_ALLOWED")?;
        allowed(
            &f.fallback_model,
            &policy.allowed_models,
            "MODEL_NOT_ALLOWED",
        )?;
        if f.engine_integration_id.as_deref().is_none_or(str::is_empty) {
            return Err(AutoError::Invalid("ENGINE_REQUIRED"));
        }
        for s in skill_ids {
            if !policy.allowed_skills.contains(s) {
                return Err(AutoError::Denied("SKILL_NOT_ALLOWED"));
            }
        }
        // Reporting line: inside the recruiter's own subtree (default: the recruiter), so no privilege or hierarchy escape.
        let mut fields = f.clone();
        let manager = match f.manager_id.as_deref() {
            Some(m) if !m.is_empty() => m.to_owned(),
            _ => ctx.crew_id.clone(),
        };
        if !Self::within(&mut tx, &ctx.crew_id, &manager).await? {
            return Err(AutoError::Denied("MANAGER_OUT_OF_SCOPE"));
        }
        fields.manager_id = Some(manager);
        // Never "enabled -> executing": the recruit is only created; running it is a separate, owner-authorised act.
        let name = f.name.clone().unwrap_or_default().trim().to_lowercase();
        let dup: Option<String> = sqlx::query_scalar(
            "SELECT id FROM crew_members WHERE archived_at IS NULL AND lower(name)=?",
        )
        .bind(&name)
        .fetch_optional(&mut *tx)
        .await?;
        if dup.is_some() {
            return Err(AutoError::Conflict("DUPLICATE_CREW_MEMBER"));
        }
        let norm = normalize(f.responsibilities.as_deref().unwrap_or_default());
        let same: Vec<(String,)> = sqlx::query_as("SELECT responsibilities FROM crew_members WHERE archived_at IS NULL AND manager_id IS ?").bind(&fields.manager_id).fetch_all(&mut *tx).await?;
        if !norm.is_empty() && same.iter().any(|(r,)| normalize(r) == norm) {
            return Err(AutoError::Conflict("DUPLICATE_RESPONSIBILITIES"));
        }
        let m: CrewMember =
            CrewRepository::insert_recruited(&mut tx, &ctx.crew_id, &fields).await?;
        for s in skill_ids {
            let pin: Option<(i64, String)> = sqlx::query_as("SELECT s.current_revision, r.digest FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision WHERE s.id=? AND s.enabled=1").bind(s).fetch_optional(&mut *tx).await?;
            let Some((rev, digest)) = pin else {
                return Err(AutoError::NotFound("SKILL_NOT_FOUND"));
            };
            sqlx::query("INSERT OR IGNORE INTO crew_member_skills(crew_id,skill_id,pinned_revision,pinned_digest,assigned_by_kind,assigned_by_id,assigned_at) VALUES (?,?,?,?, 'crew', ?, ?)")
                .bind(&m.id).bind(s).bind(rev).bind(digest).bind(&ctx.crew_id).bind(now()).execute(&mut *tx).await?;
        }
        sqlx::query("INSERT INTO crew_grants(crew_id,updated_at) VALUES(?,?)")
            .bind(&m.id)
            .bind(now())
            .execute(&mut *tx)
            .await?;
        let result = json!({"crew_id": m.id, "name": m.name, "avatar": m.avatar, "manager_id": m.manager_id, "creation_source": m.creation_source, "skills": skill_ids, "executed": false});
        Self::finish(&mut tx, ctx, key, "crew_member", &m.id, None, &result).await?;
        crate::EventsRepository.append_audit(&mut tx, "crew", &ctx.crew_id, "crew", "crew.recruited", Some(&m.id), "success",
            Some(&json!({"execution_id": ctx.execution_id, "justification_digest": sha_hex(justification)})), "crew", now()).await.map_err(CrewError::Db)?;
        tx.commit().await?;
        Ok(result)
    }

    // ---------------------------------------------------------------- knowledge

    fn provenance(ctx: &Ctx, key: &str, source: Option<&str>) -> Value {
        json!({"author": {"kind": "crew", "crew_id": ctx.crew_id, "execution_id": ctx.execution_id}, "op_key": key, "source": source})
    }

    /// # Errors
    /// Denials, validation (size, empty, embedded credentials), conflicts.
    pub async fn knowledge_create(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        title: &str,
        markdown: &str,
        source: Option<&str>,
        imported: bool,
    ) -> R<Value> {
        check_content(title, markdown)?;
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        Self::authorize(&mut tx, ctx, Cap::KnowledgeWrite).await?;
        if let Some(v) = Self::begin(&mut tx, ctx, key, "knowledge.create").await? {
            tx.commit().await?;
            return Ok(v);
        }
        let id = format!("wiki_{}", uuid::Uuid::new_v4().simple());
        let kind = if imported {
            SourceKind::Imported
        } else {
            SourceKind::Native
        };
        KnowledgeRepository
            .create_note(
                &mut tx,
                &id,
                Some(&ctx.project_id),
                &format!("project:{}", ctx.project_id),
                kind,
                title.trim(),
                "draft",
                now(),
            )
            .await?;
        let digest = sha_hex(markdown);
        let prov = Self::provenance(ctx, key, source);
        let v = KnowledgeRepository
            .create_version(&mut tx, &id, markdown, &digest, Some(&prov), now())
            .await?;
        let result = json!({"note_id": id, "version_no": v.version_no, "digest": digest});
        Self::finish(
            &mut tx,
            ctx,
            key,
            "knowledge_note",
            &id,
            Some(v.version_no.to_string()),
            &result,
        )
        .await?;
        tx.commit().await?;
        Ok(result)
    }

    /// Appends a new immutable version (the previous one stays). A stale base version, empty content or an overwrite
    /// that throws away most of the existing text is refused: those would be deletion by another name.
    ///
    /// # Errors
    /// Denials, validation, conflicts.
    pub async fn knowledge_update(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        note_id: &str,
        base_version_no: i64,
        markdown: &str,
    ) -> R<Value> {
        check_content("x", markdown)?;
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        Self::authorize(&mut tx, ctx, Cap::KnowledgeWrite).await?;
        if let Some(v) = Self::begin(&mut tx, ctx, key, "knowledge.update").await? {
            tx.commit().await?;
            return Ok(v);
        }
        let note = KnowledgeRepository
            .get_note_by_id(&mut tx, note_id)
            .await
            .map_err(|_| AutoError::NotFound("NOTE_NOT_FOUND"))?;
        if note.project_id.as_deref() != Some(ctx.project_id.as_str()) || note.scope == "library" {
            return Err(AutoError::Denied("CROSS_PROJECT_DENIED"));
        }
        if note.source_kind == SourceKind::Obsidian {
            return Err(AutoError::Denied("EXTERNAL_WRITE_NOT_SUPPORTED"));
        }
        let cur: Option<(i64, String)> = sqlx::query_as("SELECT version_no, markdown FROM knowledge_versions WHERE note_id=? ORDER BY version_no DESC LIMIT 1").bind(note_id).fetch_optional(&mut *tx).await?;
        let (cur_no, cur_md) = cur.ok_or(AutoError::NotFound("NOTE_NOT_FOUND"))?;
        if cur_no != base_version_no {
            return Err(AutoError::Conflict("KNOWLEDGE_VERSION_CONFLICT"));
        }
        if cur_md.len() >= 200 && markdown.len() * 5 < cur_md.len() {
            return Err(AutoError::Denied("DESTRUCTIVE_OVERWRITE_REJECTED"));
        }
        let digest = sha_hex(markdown);
        let v = KnowledgeRepository
            .create_version(
                &mut tx,
                note_id,
                markdown,
                &digest,
                Some(&Self::provenance(ctx, key, None)),
                now(),
            )
            .await?;
        let result = json!({"note_id": note_id, "version_no": v.version_no, "previous_version_no": cur_no, "digest": digest});
        Self::finish(
            &mut tx,
            ctx,
            key,
            "knowledge_note",
            note_id,
            Some(v.version_no.to_string()),
            &result,
        )
        .await?;
        tx.commit().await?;
        Ok(result)
    }

    // ---------------------------------------------------------------- skills

    /// Create a custom Skill (never assigned to anyone, no permissions).
    ///
    /// # Errors
    /// Denials, validation, name conflicts.
    pub async fn skill_create(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        title: &str,
        description: &str,
        category: &str,
        body: &str,
    ) -> R<Value> {
        check_content(title, body)?;
        if contains_secret(description) {
            return Err(AutoError::Invalid("EMBEDDED_CREDENTIAL_REJECTED"));
        }
        if let Some(v) = Self::reserve(pool, ctx, key, "skill.create", Cap::SkillWrite).await? {
            return Ok(v);
        }
        match SkillRepository::create_custom(pool, title, description, category, body).await {
            Ok(s) => Self::complete(pool, ctx, key, "skill", &s.id, Some(s.revision.to_string()), json!({"skill_id": s.id, "slug": s.slug, "revision": s.revision, "origin": "custom", "assigned": false})).await,
            Err(e) => {
                let e = AutoError::from(e);
                Self::fail(pool, ctx, key, e.code()).await;
                Err(e)
            }
        }
    }

    /// Update an eligible (custom) Skill as a new revision. A Built-in or Imported Skill is never modified: a custom
    /// derivative is created instead and returned (`derived_from`).
    ///
    /// # Errors
    /// Denials, validation, revision conflicts.
    #[allow(clippy::too_many_arguments)]
    pub async fn skill_update(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        skill_id: &str,
        base_revision: i64,
        title: &str,
        description: &str,
        category: &str,
        body: &str,
    ) -> R<Value> {
        check_content(title, body)?;
        if contains_secret(description) {
            return Err(AutoError::Invalid("EMBEDDED_CREDENTIAL_REJECTED"));
        }
        if let Some(v) = Self::reserve(pool, ctx, key, "skill.update", Cap::SkillWrite).await? {
            return Ok(v);
        }
        let origin: Option<String> = sqlx::query_scalar("SELECT origin FROM skills WHERE id=?")
            .bind(skill_id)
            .fetch_optional(pool)
            .await?;
        let Some(origin) = origin else {
            Self::fail(pool, ctx, key, "SKILL_NOT_FOUND").await;
            return Err(AutoError::NotFound("SKILL_NOT_FOUND"));
        };
        let r = if origin == "custom" {
            SkillRepository::edit_custom(
                pool,
                skill_id,
                base_revision,
                title,
                description,
                category,
                body,
            )
            .await
            .map(|s| (s, None))
        } else {
            match SkillRepository::duplicate(pool, skill_id, Some(title)).await {
                Ok(d) => SkillRepository::edit_custom(
                    pool,
                    &d.id,
                    d.revision,
                    title,
                    description,
                    category,
                    body,
                )
                .await
                .map(|s| (s, Some(skill_id.to_owned()))),
                Err(e) => Err(e),
            }
        };
        match r {
            Ok((s, from)) => Self::complete(pool, ctx, key, "skill", &s.id, Some(s.revision.to_string()), json!({"skill_id": s.id, "revision": s.revision, "derived_from": from, "assigned": false})).await,
            Err(e) => {
                let e = AutoError::from(e);
                Self::fail(pool, ctx, key, e.code()).await;
                Err(e)
            }
        }
    }

    async fn reserve(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        op: &str,
        cap: Cap,
    ) -> R<Option<Value>> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        Self::authorize(&mut tx, ctx, cap).await?;
        let r = Self::begin(&mut tx, ctx, key, op).await?;
        tx.commit().await?;
        Ok(r)
    }
    async fn complete(
        pool: &SqlitePool,
        ctx: &Ctx,
        key: &str,
        ttype: &str,
        tid: &str,
        rev: Option<String>,
        result: Value,
    ) -> R<Value> {
        let mut c = pool.acquire().await?;
        Self::finish(&mut c, ctx, key, ttype, tid, rev, &result).await?;
        Ok(result)
    }

    // ---------------------------------------------------------------- redundancy (read-only)

    /// Exact / normalised-exact / bounded-overlap comparison of the project's Knowledge. Nothing is changed.
    ///
    /// # Errors
    /// Denials, database failures.
    pub async fn redundant_knowledge(pool: &SqlitePool, ctx: &Ctx) -> R<Value> {
        let mut c = pool.acquire().await?;
        Self::authorize(&mut c, ctx, Cap::Read).await?;
        let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(
            "SELECT n.id, n.title, n.source_kind, v.version_no, v.markdown FROM knowledge_notes n JOIN knowledge_versions v ON v.id=n.current_version_id
             WHERE n.project_id=? AND n.scope!='library' ORDER BY n.updated_at DESC LIMIT 200",
        ).bind(&ctx.project_id).fetch_all(&mut *c).await?;
        let docs: Vec<Doc> = rows
            .into_iter()
            .map(|(id, title, kind, rev, text)| Doc::new(id, title, kind, rev.to_string(), &text))
            .collect();
        Ok(compare(&docs, "knowledge"))
    }

    /// Same comparison for Skills (name equality alone is never evidence).
    ///
    /// # Errors
    /// Denials, database failures.
    pub async fn redundant_skills(pool: &SqlitePool, ctx: &Ctx) -> R<Value> {
        let mut c = pool.acquire().await?;
        Self::authorize(&mut c, ctx, Cap::Read).await?;
        let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(
            "SELECT s.id, r.title, s.origin, s.current_revision, r.skill_md FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision ORDER BY s.slug LIMIT 200",
        ).fetch_all(&mut *c).await?;
        let docs: Vec<Doc> = rows
            .into_iter()
            .map(|(id, title, kind, rev, text)| Doc::new(id, title, kind, rev.to_string(), &text))
            .collect();
        Ok(compare(&docs, "skill"))
    }
}

// -------------------------------------------------------------------- content helpers

fn sha_hex(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    h.finalize().iter().fold(String::new(), |mut a, b| {
        use std::fmt::Write;
        let _ = write!(a, "{b:02x}");
        a
    })
}

/// Lower-case, punctuation-free, whitespace-collapsed text.
#[must_use]
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Conservative scan for embedded credentials; content that matches is refused, never stored.
#[must_use]
pub fn contains_secret(s: &str) -> bool {
    if s.contains("-----BEGIN ") && s.contains("PRIVATE KEY") {
        return true;
    }
    let tok = |prefix: &str, min: usize| -> bool {
        s.match_indices(prefix).any(|(i, _)| {
            s[i + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .count()
                >= min
        })
    };
    if tok("sk-", 20)
        || tok("ghp_", 30)
        || tok("gho_", 30)
        || tok("github_pat_", 30)
        || tok("xoxb-", 20)
        || tok("xoxp-", 20)
        || tok("AKIA", 16)
        || tok("cbx_", 32)
    {
        return true;
    }
    let l = s.to_lowercase();
    ["api_key", "apikey", "secret", "password", "token"]
        .iter()
        .any(|k| {
            l.match_indices(k).any(|(i, _)| {
                let rest = l[i + k.len()..].trim_start_matches(['"', '\'', ' ']);
                rest.strip_prefix([':', '=']).is_some_and(|r| {
                    r.trim_start_matches([' ', '"', '\''])
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || "-_./+".contains(*c))
                        .count()
                        >= 20
                })
            })
        })
}

fn check_content(title: &str, body: &str) -> R<()> {
    if title.trim().is_empty() || title.len() > 300 {
        return Err(AutoError::Invalid("TITLE_INVALID"));
    }
    if body.trim().is_empty() {
        return Err(AutoError::Invalid("CONTENT_EMPTY"));
    }
    if body.len() > 256 * 1024 {
        return Err(AutoError::Invalid("CONTENT_TOO_LARGE"));
    }
    if body.contains('\0') {
        return Err(AutoError::Invalid("CONTENT_INVALID"));
    }
    if contains_secret(body) || contains_secret(title) {
        return Err(AutoError::Invalid("EMBEDDED_CREDENTIAL_REJECTED"));
    }
    Ok(())
}

struct Doc {
    id: String,
    title: String,
    kind: String,
    revision: String,
    exact: String,
    norm: String,
    grams: HashSet<u64>,
}
impl Doc {
    fn new(id: String, title: String, kind: String, revision: String, text: &str) -> Self {
        let text: String = text.chars().take(32 * 1024).collect();
        let norm = normalize(&text);
        let words: Vec<&str> = norm.split(' ').take(4000).collect();
        let grams = words
            .windows(3)
            .map(|w| {
                let mut h = Sha256::new();
                h.update(w.join(" ").as_bytes());
                u64::from_be_bytes(h.finalize()[..8].try_into().unwrap_or([0; 8]))
            })
            .collect();
        Self {
            id,
            title,
            kind,
            revision,
            exact: sha_hex(&text),
            norm: sha_hex(&norm),
            grams,
        }
    }
}

fn compare(docs: &[Doc], what: &str) -> Value {
    let mut findings = Vec::new();
    for (i, a) in docs.iter().enumerate() {
        for b in &docs[i + 1..] {
            let (class, sim): (&str, f64) = if a.exact == b.exact {
                ("exact_duplicate", 1.0)
            } else if a.norm == b.norm {
                ("normalized_duplicate", 1.0)
            } else {
                let inter = a.grams.intersection(&b.grams).count();
                let uni = a.grams.len() + b.grams.len() - inter;
                let j = if uni == 0 || a.grams.len() < 5 || b.grams.len() < 5 {
                    0.0
                } else {
                    f64::from(u32::try_from(inter).unwrap_or(u32::MAX))
                        / f64::from(u32::try_from(uni).unwrap_or(u32::MAX))
                };
                if j < 0.6 {
                    continue;
                }
                ("substantial_overlap", j)
            };
            findings.push(json!({
                "class": class,
                "similarity": (sim * 1000.0_f64).round() / 1000.0,
                "evidence": match class { "exact_duplicate" => "identical content hash", "normalized_duplicate" => "identical after case/whitespace/punctuation normalisation", _ => "word 3-gram Jaccard overlap (lexical, not a semantic claim)" },
                "items": [{"id": a.id, "title": a.title, "kind": a.kind, "revision": a.revision}, {"id": b.id, "title": b.title, "kind": b.kind, "revision": b.revision}],
                "suggested_owner_action": "review both and decide whether to keep, merge or remove one; Crewbit never changes either automatically",
            }));
            if findings.len() >= 50 {
                return json!({"subject": what, "compared": docs.len(), "findings": findings, "truncated": true});
            }
        }
    }
    json!({"subject": what, "compared": docs.len(), "findings": findings, "truncated": false})
}
