//! Unified Skill Registry: Built-in, Imported and Custom skills in one model (#184).
//!
//! Metadata and content live in SQLite; revisions are immutable (`skill_id`, `revision`, `digest`) so a future
//! execution can record exactly which content it used. A skill is reusable instruction text plus resources; it
//! carries no permission, credential or tool grant, and nothing here executes skill content.

use crate::error::{Result, StoreError};
use crate::skill_package::{self as pkg, CATEGORIES, MAX_TITLE, Package, PackageError, sha256_hex};
use serde::Serialize;
use sqlx::{Connection, SqliteConnection, SqlitePool};
use std::time::{SystemTime, UNIX_EPOCH};

pub use super::builtin_skills::BUILTINS;

pub struct BuiltinDef {
    pub slug: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub version: i64,
    pub skill_md: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

#[derive(Debug)]
pub enum SkillError {
    NotFound,
    /// Built-in originals cannot be removed.
    Protected,
    /// Built-in and imported content is not edited in place (duplicate it first).
    ReadOnly,
    /// The skill changed since the caller read it.
    RevisionConflict,
    NameTaken,
    NameReserved,
    /// A Crew Member still references the skill.
    InUse,
    Invalid(PackageError),
    Db(StoreError),
}
impl SkillError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "SKILL_NOT_FOUND",
            Self::Protected => "SKILL_PROTECTED",
            Self::ReadOnly => "SKILL_READ_ONLY",
            Self::RevisionConflict => "SKILL_REVISION_CONFLICT",
            Self::NameTaken => "SKILL_NAME_TAKEN",
            Self::NameReserved => "SKILL_NAME_RESERVED",
            Self::InUse => "SKILL_IN_USE",
            Self::Invalid(e) => e.code,
            Self::Db(_) => "INTERNAL_ERROR",
        }
    }
    #[must_use]
    pub const fn field(&self) -> &'static str {
        match self {
            Self::NameTaken | Self::NameReserved => "name",
            Self::Invalid(e) => e.field,
            _ => "skill",
        }
    }
}
impl From<sqlx::Error> for SkillError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e.into())
    }
}
impl From<StoreError> for SkillError {
    fn from(e: StoreError) -> Self {
        Self::Db(e)
    }
}
impl From<PackageError> for SkillError {
    fn from(e: PackageError) -> Self {
        Self::Invalid(e)
    }
}
type R<T> = std::result::Result<T, SkillError>;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SkillSummary {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub origin: String,
    pub enabled: bool,
    pub revision: i64,
    pub digest: String,
    pub has_scripts: bool,
    pub file_count: i64,
    pub total_bytes: i64,
    pub source_kind: Option<String>,
    pub source_ref: Option<String>,
    pub source_revision: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct FileInfo {
    pub path: String,
    pub size: i64,
    pub sha256: String,
    pub is_script: bool,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RevisionInfo {
    pub revision: i64,
    pub digest: String,
    pub created_at: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct SkillDetail {
    #[serde(flatten)]
    pub summary: SkillSummary,
    pub skill_md: String,
    pub files: Vec<FileInfo>,
    pub revisions: Vec<RevisionInfo>,
}
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Counts {
    pub total: i64,
    pub builtin: i64,
    pub imported: i64,
    pub custom: i64,
    pub enabled: i64,
}
#[derive(Debug, Default)]
pub struct Filter {
    pub q: Option<String>,
    pub origin: Option<String>,
    pub category: Option<String>,
    pub enabled: Option<bool>,
    pub limit: Option<i64>,
}
/// Where an imported skill came from. `reference` never holds credentials, query strings or full local paths.
#[derive(Debug, Clone)]
pub struct Source {
    pub kind: &'static str,
    pub reference: String,
    pub revision: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Created,
    Updated,
    Unchanged,
}
#[derive(Debug, Serialize)]
pub struct ResolvedFile {
    pub path: String,
    pub sha256: String,
    pub is_script: bool,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}
/// Exact content of an enabled skill for a future execution adapter. Includes the revision and digest to record.
#[derive(Debug, Serialize)]
pub struct ResolvedSkill {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub revision: i64,
    pub digest: String,
    pub skill_md: String,
    pub files: Vec<ResolvedFile>,
}
#[derive(Debug, Serialize)]
pub struct Unavailable {
    pub id: String,
    pub reason: &'static str,
}
#[derive(Debug, Serialize)]
pub struct Resolved {
    pub skills: Vec<ResolvedSkill>,
    pub unavailable: Vec<Unavailable>,
}
#[derive(Debug, Default, Serialize)]
pub struct SeedReport {
    pub installed: usize,
    pub upgraded: usize,
    pub skipped: usize,
    pub migrated_drafts: usize,
}

macro_rules! select {
    () => {
        "SELECT s.id, s.slug, r.title AS name, r.description, s.category, s.origin, s.enabled,
 s.current_revision AS revision, r.digest, r.has_scripts, r.file_count, r.total_bytes, s.source_kind, s.source_ref,
 r.source_revision, s.created_at, s.updated_at
 FROM skills s JOIN skill_revisions r ON r.skill_id=s.id AND r.revision=s.current_revision"
    };
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}
fn reserved(slug: &str) -> bool {
    BUILTINS.iter().any(|b| b.slug == slug)
}
fn valid_title(title: &str) -> R<String> {
    let t = title.trim();
    if t.is_empty() || t.chars().count() > MAX_TITLE || t.chars().any(char::is_control) {
        return Err(PackageError {
            field: "name",
            code: "NAME_INVALID",
        }
        .into());
    }
    Ok(t.to_owned())
}
fn valid_category(c: &str) -> R<()> {
    if CATEGORIES.contains(&c) {
        Ok(())
    } else {
        Err(PackageError {
            field: "category",
            code: "CATEGORY_INVALID",
        }
        .into())
    }
}
fn like(q: &str) -> String {
    let mut out = String::from("%");
    for c in q.trim().chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

async fn insert_revision(
    tx: &mut SqliteConnection,
    id: &str,
    revision: i64,
    title: &str,
    p: &Package,
    source_revision: Option<&str>,
    at: i64,
) -> R<()> {
    sqlx::query("INSERT INTO skill_revisions(skill_id,revision,title,description,skill_md,digest,has_scripts,file_count,total_bytes,source_revision,created_at) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(id).bind(revision).bind(title).bind(&p.front.description).bind(&p.skill_md).bind(p.digest())
        .bind(p.has_scripts()).bind(i64::try_from(p.files.len()).unwrap_or(0))
        .bind(i64::try_from(p.total_bytes()).unwrap_or(0)).bind(source_revision).bind(at)
        .execute(&mut *tx).await?;
    for f in &p.files {
        sqlx::query("INSERT INTO skill_files(skill_id,revision,path,size,sha256,is_script,content) VALUES(?,?,?,?,?,?,?)")
            .bind(id).bind(revision).bind(&f.path).bind(i64::try_from(f.bytes.len()).unwrap_or(0))
            .bind(sha256_hex(&f.bytes)).bind(f.is_script).bind(&f.bytes)
            .execute(&mut *tx).await?;
    }
    Ok(())
}

async fn load_package(c: &mut SqliteConnection, id: &str, revision: i64) -> R<(String, Package)> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT title, skill_md FROM skill_revisions WHERE skill_id=? AND revision=?",
    )
    .bind(id)
    .bind(revision)
    .fetch_optional(&mut *c)
    .await?;
    let (title, md) = row.ok_or(SkillError::NotFound)?;
    let files: Vec<(String, Vec<u8>, bool)> = sqlx::query_as(
        "SELECT path, content, is_script FROM skill_files WHERE skill_id=? AND revision=? ORDER BY path",
    )
    .bind(id)
    .bind(revision)
    .fetch_all(&mut *c)
    .await?;
    let mut all = vec![("SKILL.md".to_owned(), md.into_bytes(), false)];
    all.extend(files);
    let mut p = Package::from_files(all)?;
    // Stored script flags are authoritative (an owner-reviewed import keeps its classification).
    p.files
        .iter_mut()
        .for_each(|f| f.is_script = f.is_script || pkg::is_script(&f.path, &f.bytes, false));
    Ok((title, p))
}

pub struct SkillRepository;

impl SkillRepository {
    /// Lightweight metadata listing: no `SKILL.md` or file content is loaded.
    ///
    /// # Errors
    /// Database failures.
    pub async fn list(pool: &SqlitePool, f: &Filter) -> Result<Vec<SkillSummary>> {
        let q = f.q.as_deref().filter(|q| !q.trim().is_empty()).map(like);
        let sql = concat!(select!(), " WHERE (?1 IS NULL OR s.origin=?1) AND (?2 IS NULL OR s.category=?2) AND (?3 IS NULL OR s.enabled=?3)
             AND (?4 IS NULL OR r.title LIKE ?4 ESCAPE '\\' OR s.slug LIKE ?4 ESCAPE '\\' OR r.description LIKE ?4 ESCAPE '\\'
                  OR s.category LIKE ?4 ESCAPE '\\' OR s.origin LIKE ?4 ESCAPE '\\')
             ORDER BY r.title COLLATE NOCASE, s.id LIMIT ?5");
        Ok(sqlx::query_as::<_, SkillSummary>(sql)
            .bind(f.origin.as_deref())
            .bind(f.category.as_deref())
            .bind(f.enabled.map(i64::from))
            .bind(q)
            .bind(f.limit.unwrap_or(500).clamp(1, 500))
            .fetch_all(pool)
            .await?)
    }

    /// # Errors
    /// Database failures.
    pub async fn counts(pool: &SqlitePool) -> Result<Counts> {
        Ok(sqlx::query_as::<_, Counts>(
            "SELECT COUNT(*) total, COALESCE(SUM(origin='builtin'),0) builtin, COALESCE(SUM(origin='imported'),0) imported,
             COALESCE(SUM(origin='custom'),0) custom, COALESCE(SUM(enabled),0) enabled FROM skills",
        )
        .fetch_one(pool)
        .await?)
    }

    /// # Errors
    /// Database failures.
    pub async fn summary(pool: &SqlitePool, id: &str) -> Result<Option<SkillSummary>> {
        Ok(
            sqlx::query_as::<_, SkillSummary>(concat!(select!(), " WHERE s.id=?"))
                .bind(id)
                .fetch_optional(pool)
                .await?,
        )
    }

    /// # Errors
    /// Database failures.
    pub async fn get(pool: &SqlitePool, id: &str) -> Result<Option<SkillDetail>> {
        let Some(summary) = Self::summary(pool, id).await? else {
            return Ok(None);
        };
        let skill_md: String = sqlx::query_scalar(
            "SELECT skill_md FROM skill_revisions WHERE skill_id=? AND revision=?",
        )
        .bind(id)
        .bind(summary.revision)
        .fetch_one(pool)
        .await?;
        let files = sqlx::query_as::<_, FileInfo>(
            "SELECT path,size,sha256,is_script FROM skill_files WHERE skill_id=? AND revision=? ORDER BY path",
        )
        .bind(id)
        .bind(summary.revision)
        .fetch_all(pool)
        .await?;
        let revisions = sqlx::query_as::<_, RevisionInfo>(
            "SELECT revision,digest,created_at FROM skill_revisions WHERE skill_id=? ORDER BY revision DESC LIMIT 50",
        )
        .bind(id)
        .fetch_all(pool)
        .await?;
        Ok(Some(SkillDetail {
            summary,
            skill_md,
            files,
            revisions,
        }))
    }

    /// Lazily load one supporting file of the current (or a given) revision.
    ///
    /// # Errors
    /// Database failures.
    pub async fn file(
        pool: &SqlitePool,
        id: &str,
        revision: Option<i64>,
        path: &str,
    ) -> Result<Option<Vec<u8>>> {
        Ok(sqlx::query_scalar::<_, Vec<u8>>(
            "SELECT f.content FROM skill_files f JOIN skills s ON s.id=f.skill_id
             WHERE f.skill_id=? AND f.revision=COALESCE(?, s.current_revision) AND f.path=?",
        )
        .bind(id)
        .bind(revision)
        .bind(path)
        .fetch_optional(pool)
        .await?)
    }

    /// Export entries (`SKILL.md` first) of the current revision.
    ///
    /// # Errors
    /// [`SkillError::NotFound`] or database failures.
    pub async fn export(pool: &SqlitePool, id: &str) -> R<(String, Vec<(String, Vec<u8>)>)> {
        let mut c = pool.acquire().await?;
        let row: Option<(String, i64)> =
            sqlx::query_as("SELECT slug, current_revision FROM skills WHERE id=?")
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
        let (slug, rev) = row.ok_or(SkillError::NotFound)?;
        let (_, p) = load_package(&mut c, id, rev).await?;
        let mut out = vec![("SKILL.md".to_owned(), p.skill_md.into_bytes())];
        out.extend(p.files.into_iter().map(|f| (f.path, f.bytes)));
        Ok((slug, out))
    }

    /// # Errors
    /// Validation failures ([`SkillError::Invalid`], [`SkillError::NameTaken`], [`SkillError::NameReserved`]).
    pub async fn create_custom(
        pool: &SqlitePool,
        title: &str,
        description: &str,
        category: &str,
        body: &str,
    ) -> R<SkillSummary> {
        let title = valid_title(title)?;
        valid_category(category)?;
        let slug = pkg::slugify(&title).ok_or(PackageError {
            field: "name",
            code: "NAME_INVALID",
        })?;
        let md = pkg::compose(None, &slug, description, body)?;
        let p = Package::from_files(vec![("SKILL.md".into(), md.into_bytes(), false)])?;
        Self::insert_new(
            pool, &slug, "custom", category, &title, &p, None, None, true, None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn insert_new(
        pool: &SqlitePool,
        slug: &str,
        origin: &str,
        category: &str,
        title: &str,
        p: &Package,
        source: Option<(&str, &str)>,
        source_revision: Option<&str>,
        enabled: bool,
        id: Option<String>,
    ) -> R<SkillSummary> {
        if origin != "builtin" && reserved(slug) {
            return Err(SkillError::NameReserved);
        }
        let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut c = pool.acquire().await?;
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let taken: Option<i64> = sqlx::query_scalar("SELECT 1 FROM skills WHERE slug=?")
            .bind(slug)
            .fetch_optional(&mut *tx)
            .await?;
        if taken.is_some() {
            return Err(SkillError::NameTaken);
        }
        let at = now();
        sqlx::query("INSERT INTO skills(id,slug,origin,category,enabled,current_revision,source_kind,source_ref,created_at,updated_at) VALUES(?,?,?,?,?,1,?,?,?,?)")
            .bind(&id).bind(slug).bind(origin).bind(category).bind(enabled)
            .bind(source.map(|s| s.0)).bind(source.map(|s| s.1)).bind(at).bind(at)
            .execute(&mut *tx).await?;
        insert_revision(&mut tx, &id, 1, title, p, source_revision, at).await?;
        tx.commit().await?;
        drop(c);
        Self::summary(pool, &id).await?.ok_or(SkillError::NotFound)
    }

    /// Edit a Custom skill in place as a new immutable revision.
    ///
    /// # Errors
    /// [`SkillError::ReadOnly`] for Built-in/Imported skills, [`SkillError::RevisionConflict`] when stale.
    pub async fn edit_custom(
        pool: &SqlitePool,
        id: &str,
        base_revision: i64,
        title: &str,
        description: &str,
        category: &str,
        body: &str,
    ) -> R<SkillSummary> {
        let title = valid_title(title)?;
        valid_category(category)?;
        let mut c = pool.acquire().await?;
        let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
        let row: Option<(String, String, i64, String)> = sqlx::query_as(
            "SELECT slug, origin, current_revision, category FROM skills WHERE id=?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let (slug, origin, current, old_category) = row.ok_or(SkillError::NotFound)?;
        if origin != "custom" {
            return Err(SkillError::ReadOnly);
        }
        if current != base_revision {
            return Err(SkillError::RevisionConflict);
        }
        let (old_title, old) = load_package(&mut tx, id, current).await?;
        let md = pkg::compose(Some(&old.skill_md), &slug, description, body)?;
        let mut files = vec![("SKILL.md".to_owned(), md.into_bytes(), false)];
        files.extend(
            old.files
                .iter()
                .map(|f| (f.path.clone(), f.bytes.clone(), f.is_script)),
        );
        let mut p = Package::from_files(files)?;
        for (n, o) in p.files.iter_mut().zip(old.files.iter()) {
            n.is_script = o.is_script;
        }
        let at = now();
        if p.digest() == old.digest() && title == old_title {
            if category != old_category {
                sqlx::query("UPDATE skills SET category=?, updated_at=? WHERE id=?")
                    .bind(category)
                    .bind(at)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
        } else {
            let next = current + 1;
            insert_revision(&mut tx, id, next, &title, &p, None, at).await?;
            sqlx::query(
                "UPDATE skills SET current_revision=?, category=?, updated_at=? WHERE id=?",
            )
            .bind(next)
            .bind(category)
            .bind(at)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        drop(c);
        Self::summary(pool, id).await?.ok_or(SkillError::NotFound)
    }

    /// # Errors
    /// [`SkillError::NotFound`] or database failures.
    pub async fn set_enabled(pool: &SqlitePool, id: &str, enabled: bool) -> R<SkillSummary> {
        let n = sqlx::query("UPDATE skills SET enabled=?, updated_at=? WHERE id=?")
            .bind(enabled)
            .bind(now())
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(SkillError::NotFound);
        }
        Self::summary(pool, id).await?.ok_or(SkillError::NotFound)
    }

    /// Copy any skill into a new Custom skill (the original is untouched).
    ///
    /// # Errors
    /// [`SkillError::NameTaken`] when an explicit title collides.
    pub async fn duplicate(pool: &SqlitePool, id: &str, title: Option<&str>) -> R<SkillSummary> {
        let mut c = pool.acquire().await?;
        let row: Option<(String, String, i64)> =
            sqlx::query_as("SELECT slug, category, current_revision FROM skills WHERE id=?")
                .bind(id)
                .fetch_optional(&mut *c)
                .await?;
        let (slug, category, rev) = row.ok_or(SkillError::NotFound)?;
        let (src_title, src) = load_package(&mut c, id, rev).await?;
        drop(c);
        let explicit = title.is_some();
        let new_title = if let Some(t) = title {
            valid_title(t)?
        } else {
            format!("{src_title} (copy)")
                .chars()
                .take(MAX_TITLE)
                .collect()
        };
        let base = pkg::slugify(&new_title).unwrap_or_else(|| format!("{slug}-copy"));
        let mut attempt = 0;
        loop {
            let candidate = if attempt == 0 {
                base.clone()
            } else {
                let suffix = format!("-{}", attempt + 1);
                format!(
                    "{}{suffix}",
                    base.chars()
                        .take(pkg::MAX_NAME - suffix.len())
                        .collect::<String>()
                        .trim_end_matches('-')
                )
            };
            let md = pkg::compose(
                Some(&src.skill_md),
                &candidate,
                &src.front.description,
                &src.front.body,
            )?;
            let mut files = vec![("SKILL.md".to_owned(), md.into_bytes(), false)];
            files.extend(
                src.files
                    .iter()
                    .map(|f| (f.path.clone(), f.bytes.clone(), f.is_script)),
            );
            let mut p = Package::from_files(files)?;
            for (n, o) in p.files.iter_mut().zip(src.files.iter()) {
                n.is_script = o.is_script;
            }
            match Self::insert_new(
                pool,
                &candidate,
                "custom",
                &category,
                &new_title,
                &p,
                Some(("duplicate", id)),
                None,
                true,
                None,
            )
            .await
            {
                Err(SkillError::NameTaken | SkillError::NameReserved)
                    if !explicit && attempt < 50 =>
                {
                    attempt += 1;
                }
                other => return other,
            }
        }
    }

    /// Remove a Custom or Imported skill. Built-in originals are protected. When Crew assignments exist
    /// (Functional Crew Management) a referenced skill must be refused here (`ON DELETE RESTRICT`).
    ///
    /// # Errors
    /// [`SkillError::Protected`] for Built-in skills.
    pub async fn remove(pool: &SqlitePool, id: &str) -> R<()> {
        let origin: Option<String> = sqlx::query_scalar("SELECT origin FROM skills WHERE id=?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        match origin.as_deref() {
            None => Err(SkillError::NotFound),
            Some("builtin") => Err(SkillError::Protected),
            Some(_) => {
                let used: i64 =
                    sqlx::query_scalar("SELECT COUNT(*) FROM crew_member_skills WHERE skill_id=?")
                        .bind(id)
                        .fetch_one(pool)
                        .await?;
                if used > 0 {
                    return Err(SkillError::InUse);
                }
                sqlx::query("DELETE FROM skills WHERE id=? AND origin<>'builtin'")
                    .bind(id)
                    .execute(pool)
                    .await?;
                Ok(())
            }
        }
    }

    /// Persist an owner-reviewed import. Existing Imported skills are only replaced when `replace` is set.
    ///
    /// # Errors
    /// Name collisions and validation failures.
    pub async fn install_imported(
        pool: &SqlitePool,
        p: &Package,
        category: &str,
        source: &Source,
        enabled: bool,
        replace: bool,
    ) -> R<(SkillSummary, Outcome)> {
        valid_category(category)?;
        let slug = p.front.name.clone();
        let title = pkg::title_from_slug(&slug);
        let existing: Option<(String, String, i64, Option<String>)> = {
            let row: Option<(String, String, i64)> =
                sqlx::query_as("SELECT id, origin, current_revision FROM skills WHERE slug=?")
                    .bind(&slug)
                    .fetch_optional(pool)
                    .await?;
            match row {
                Some((id, origin, rev)) => {
                    let digest: Option<String> = sqlx::query_scalar(
                        "SELECT digest FROM skill_revisions WHERE skill_id=? AND revision=?",
                    )
                    .bind(&id)
                    .bind(rev)
                    .fetch_optional(pool)
                    .await?;
                    Some((id, origin, rev, digest))
                }
                None => None,
            }
        };
        match existing {
            None => {
                let s = Self::insert_new(
                    pool,
                    &slug,
                    "imported",
                    category,
                    &title,
                    p,
                    Some((source.kind, &source.reference)),
                    source.revision.as_deref(),
                    enabled,
                    None,
                )
                .await?;
                Ok((s, Outcome::Created))
            }
            Some((id, origin, rev, digest)) if replace && origin == "imported" => {
                if digest.as_deref() == Some(&p.digest()) {
                    let s = Self::summary(pool, &id)
                        .await?
                        .ok_or(SkillError::NotFound)?;
                    return Ok((s, Outcome::Unchanged));
                }
                let mut c = pool.acquire().await?;
                let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
                let current: i64 =
                    sqlx::query_scalar("SELECT current_revision FROM skills WHERE id=?")
                        .bind(&id)
                        .fetch_one(&mut *tx)
                        .await?;
                if current != rev {
                    return Err(SkillError::RevisionConflict);
                }
                let at = now();
                insert_revision(
                    &mut tx,
                    &id,
                    rev + 1,
                    &title,
                    p,
                    source.revision.as_deref(),
                    at,
                )
                .await?;
                sqlx::query("UPDATE skills SET current_revision=?, source_kind=?, source_ref=?, updated_at=? WHERE id=?")
                    .bind(rev + 1).bind(source.kind).bind(&source.reference).bind(at).bind(&id)
                    .execute(&mut *tx).await?;
                tx.commit().await?;
                drop(c);
                let s = Self::summary(pool, &id)
                    .await?
                    .ok_or(SkillError::NotFound)?;
                Ok((s, Outcome::Updated))
            }
            Some((_, origin, _, _)) => Err(if origin == "builtin" {
                SkillError::NameReserved
            } else {
                SkillError::NameTaken
            }),
        }
    }

    /// Resolve the exact content of the given skills for execution. Disabled and missing skills are reported,
    /// never returned. Bounded to 32 ids; callers must pass only the skills assigned to the Crew Member.
    ///
    /// # Errors
    /// Database failures.
    pub async fn resolve(pool: &SqlitePool, ids: &[String]) -> R<Resolved> {
        let mut c = pool.acquire().await?;
        let mut out = Resolved {
            skills: Vec::new(),
            unavailable: Vec::new(),
        };
        for id in ids.iter().take(32) {
            let row: Option<(String, bool, i64, String)> = sqlx::query_as(
                "SELECT slug, enabled, current_revision, origin FROM skills WHERE id=?",
            )
            .bind(id)
            .fetch_optional(&mut *c)
            .await?;
            let Some((slug, enabled, rev, _)) = row else {
                out.unavailable.push(Unavailable {
                    id: id.clone(),
                    reason: "not_found",
                });
                continue;
            };
            if !enabled {
                out.unavailable.push(Unavailable {
                    id: id.clone(),
                    reason: "disabled",
                });
                continue;
            }
            let (title, p) = load_package(&mut c, id, rev).await?;
            out.skills.push(ResolvedSkill {
                id: id.clone(),
                slug,
                name: title,
                revision: rev,
                digest: p.digest(),
                skill_md: p.skill_md.clone(),
                files: p
                    .files
                    .into_iter()
                    .map(|f| ResolvedFile {
                        sha256: sha256_hex(&f.bytes),
                        path: f.path,
                        is_script: f.is_script,
                        bytes: f.bytes,
                    })
                    .collect(),
            });
        }
        Ok(out)
    }

    /// Idempotent installation of the embedded Built-in skills and one-time carry-over of old drafts. Safe to
    /// run at every start: existing rows (and the owner's enabled/disabled choice) are kept; a newer embedded
    /// revision is appended; a user skill occupying a built-in name is never overwritten.
    ///
    /// # Errors
    /// Database failures.
    pub async fn seed(pool: &SqlitePool) -> R<SeedReport> {
        let mut report = SeedReport::default();
        for b in &BUILTINS {
            let mut files = vec![("SKILL.md".to_owned(), b.skill_md.as_bytes().to_vec(), false)];
            files.extend(
                b.files
                    .iter()
                    .map(|(p, c)| ((*p).to_owned(), c.as_bytes().to_vec(), false)),
            );
            let p = match Package::from_files(files) {
                Ok(p) if p.front.name == b.slug => p,
                _ => {
                    tracing::error!(slug = b.slug, "embedded built-in skill is invalid; skipped");
                    report.skipped += 1;
                    continue;
                }
            };
            let id = format!("builtin-{}", b.slug);
            let row: Option<(i64, Option<i64>)> = sqlx::query_as(
                "SELECT current_revision, builtin_version FROM skills WHERE id=? AND origin='builtin'",
            )
            .bind(&id)
            .fetch_optional(pool)
            .await?;
            match row {
                None => match Self::insert_new(
                    pool,
                    b.slug,
                    "builtin",
                    b.category,
                    b.title,
                    &p,
                    Some(("builtin", b.slug)),
                    None,
                    true,
                    Some(id.clone()),
                )
                .await
                {
                    Ok(_) => {
                        sqlx::query("UPDATE skills SET builtin_version=? WHERE id=?")
                            .bind(b.version)
                            .bind(&id)
                            .execute(pool)
                            .await?;
                        report.installed += 1;
                    }
                    Err(SkillError::NameTaken) => {
                        tracing::warn!(
                            slug = b.slug,
                            "a user skill already uses this built-in name; built-in not installed"
                        );
                        report.skipped += 1;
                    }
                    Err(e) => return Err(e),
                },
                Some((rev, ver)) if ver.unwrap_or(0) < b.version => {
                    let mut c = pool.acquire().await?;
                    let mut tx = c.begin_with("BEGIN IMMEDIATE").await?;
                    let at = now();
                    insert_revision(&mut tx, &id, rev + 1, b.title, &p, None, at).await?;
                    sqlx::query("UPDATE skills SET current_revision=?, builtin_version=?, category=?, updated_at=? WHERE id=?")
                        .bind(rev + 1).bind(b.version).bind(b.category).bind(at).bind(&id)
                        .execute(&mut *tx).await?;
                    tx.commit().await?;
                    report.upgraded += 1;
                }
                Some(_) => {}
            }
        }
        report.migrated_drafts = Self::migrate_legacy_drafts(pool).await?;
        Ok(report)
    }

    async fn migrate_legacy_drafts(pool: &SqlitePool) -> R<usize> {
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT d.id, v.name, v.category, v.content FROM automation_drafts d
             JOIN automation_revisions v ON v.draft_id=d.id AND v.revision=d.row_version
             WHERE d.kind='skills' AND d.id NOT IN (SELECT draft_id FROM skill_legacy_migrations) ORDER BY d.created_at",
        )
        .fetch_all(pool)
        .await?;
        let mut n = 0;
        for (draft, name, category, content) in rows {
            let title: String = name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_TITLE)
                .collect();
            let title = if title.is_empty() {
                "Migrated skill".to_owned()
            } else {
                title
            };
            let category = if CATEGORIES.contains(&category.as_str()) {
                category
            } else {
                "general".to_owned()
            };
            let (description, body) = match pkg::parse(&content) {
                Ok(f) if !f.body.trim().is_empty() => (f.description, f.body),
                _ => {
                    let first = content
                        .lines()
                        .map(|l| l.trim().trim_start_matches('#').trim())
                        .find(|l| !l.is_empty())
                        .unwrap_or(&title);
                    (first.chars().take(200).collect::<String>(), content.clone())
                }
            };
            let base = pkg::slugify(&title).unwrap_or_else(|| "migrated-skill".to_owned());
            let mut created = None;
            for attempt in 0..50 {
                let slug = match attempt {
                    0 if !reserved(&base) => base.clone(),
                    0 | 1 => format!(
                        "{}-draft",
                        base.chars()
                            .take(56)
                            .collect::<String>()
                            .trim_end_matches('-')
                    ),
                    k => format!(
                        "{}-draft-{k}",
                        base.chars()
                            .take(50)
                            .collect::<String>()
                            .trim_end_matches('-')
                    ),
                };
                let Ok(md) = pkg::compose(None, &slug, &description, &body) else {
                    break;
                };
                let Ok(p) = Package::from_files(vec![("SKILL.md".into(), md.into_bytes(), false)])
                else {
                    break;
                };
                match Self::insert_new(
                    pool,
                    &slug,
                    "custom",
                    &category,
                    &title,
                    &p,
                    Some(("legacy-draft", &draft)),
                    None,
                    true,
                    None,
                )
                .await
                {
                    Ok(s) => {
                        created = Some(s.id);
                        break;
                    }
                    Err(SkillError::NameTaken | SkillError::NameReserved) => {}
                    Err(e) => return Err(e),
                }
            }
            if let Some(skill_id) = created {
                sqlx::query("INSERT INTO skill_legacy_migrations(draft_id,skill_id) VALUES(?,?)")
                    .bind(&draft)
                    .bind(skill_id)
                    .execute(pool)
                    .await?;
                n += 1;
            } else {
                tracing::warn!("legacy skill draft could not be migrated and was left in place");
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
#[allow(clippy::many_single_char_names, clippy::manual_assert_eq)]
mod tests {
    use super::*;
    use crate::Store;

    async fn store() -> (Store, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(dir.path().join("t.db")).await.unwrap();
        (s, dir)
    }
    fn package(name: &str, extra: &[(&str, &str)]) -> Package {
        let mut files = vec![(
            "SKILL.md".to_owned(),
            format!("---\nname: {name}\ndescription: Imported test skill.\n---\n\nDo the thing.\n")
                .into_bytes(),
            false,
        )];
        files.extend(
            extra
                .iter()
                .map(|(p, c)| ((*p).to_owned(), c.as_bytes().to_vec(), false)),
        );
        Package::from_files(files).unwrap()
    }
    fn src() -> Source {
        Source {
            kind: "upload",
            reference: "test".into(),
            revision: None,
        }
    }

    #[tokio::test]
    async fn seeds_all_complete_builtins_once_across_restarts() {
        let (s, dir) = store().await;
        let list = SkillRepository::list(&s.pool, &Filter::default())
            .await
            .unwrap();
        assert_eq!(list.len(), 26);
        assert!(
            list.iter()
                .all(|k| k.origin == "builtin" && k.enabled && k.revision == 1)
        );
        for k in &list {
            let d = SkillRepository::get(&s.pool, &k.id).await.unwrap().unwrap();
            for h in [
                "## Purpose",
                "## When to use",
                "## Required inputs",
                "## Procedure",
                "## Expected deliverables",
                "## Quality criteria",
                "## Constraints",
                "## Escalate or stop when",
            ] {
                assert!(d.skill_md.contains(h), "{} lacks {h}", k.slug);
            }
            assert!(d.skill_md.len() > 1500, "{} is too thin", k.slug);
        }
        for slug in [
            "design-architecture-qa",
            "knowledge-management",
            "knowledge-quality-control",
            "crew-recruitment",
            "skill-management",
            "skill-quality-control",
        ] {
            let d = SkillRepository::get(&s.pool, &format!("builtin-{slug}"))
                .await
                .unwrap()
                .unwrap();
            for h in [
                "## Failure conditions",
                "## Required capabilities and permission boundaries",
            ] {
                assert!(d.skill_md.contains(h), "{slug} lacks {h}");
            }
        }
        let cats: std::collections::BTreeMap<_, _> =
            list.iter()
                .fold(std::collections::BTreeMap::default(), |mut m, k| {
                    *m.entry(k.category.clone()).or_insert(0) += 1;
                    m
                });
        assert_eq!(cats["workforce"], 3);
        assert_eq!(cats["knowledge"], 3);
        assert_eq!(cats["design"], 6);
        s.pool.close().await;
        let again = Store::open(dir.path().join("t.db")).await.unwrap();
        let counts = SkillRepository::counts(&again.pool).await.unwrap();
        assert_eq!((counts.total, counts.builtin), (26, 26));
        let rev: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_revisions")
            .fetch_one(&again.pool)
            .await
            .unwrap();
        assert_eq!(rev, 26);
        let sec = SkillRepository::get(&again.pool, "builtin-security-review")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sec.files.len(), 1);
    }

    #[tokio::test]
    async fn builtins_are_protected_but_toggle_and_duplicate() {
        let (s, _d) = store().await;
        let id = "builtin-code-review";
        assert!(matches!(
            SkillRepository::remove(&s.pool, id).await,
            Err(SkillError::Protected)
        ));
        assert!(matches!(
            SkillRepository::edit_custom(&s.pool, id, 1, "X", "d", "quality", "b").await,
            Err(SkillError::ReadOnly)
        ));
        assert!(
            !SkillRepository::set_enabled(&s.pool, id, false)
                .await
                .unwrap()
                .enabled
        );
        // a restart keeps the owner's choice
        SkillRepository::seed(&s.pool).await.unwrap();
        assert!(
            !SkillRepository::summary(&s.pool, id)
                .await
                .unwrap()
                .unwrap()
                .enabled
        );
        let copy = SkillRepository::duplicate(&s.pool, id, None).await.unwrap();
        assert_eq!(
            (copy.origin.as_str(), copy.slug.as_str()),
            ("custom", "code-review-copy")
        );
        let copy2 = SkillRepository::duplicate(&s.pool, id, None).await.unwrap();
        assert_eq!(copy2.slug, "code-review-copy-2");
        let orig = SkillRepository::get(&s.pool, id).await.unwrap().unwrap();
        assert_eq!(orig.summary.revision, 1);
        let d = SkillRepository::get(&s.pool, &copy.id)
            .await
            .unwrap()
            .unwrap();
        assert!(d.skill_md.contains("name: code-review-copy\n"));
        assert!(matches!(
            SkillRepository::duplicate(&s.pool, id, Some("Code Review")).await,
            Err(SkillError::NameReserved)
        ));
    }

    #[tokio::test]
    async fn custom_lifecycle_with_revisions_and_conflicts() {
        let (s, _d) = store().await;
        let c = SkillRepository::create_custom(
            &s.pool,
            "My Release Notes",
            "Draft release notes.",
            "writing",
            "Step one.",
        )
        .await
        .unwrap();
        assert_eq!(
            (c.slug.as_str(), c.revision, c.origin.as_str()),
            ("my-release-notes", 1, "custom")
        );
        assert!(matches!(
            SkillRepository::create_custom(&s.pool, "my release notes", "d", "writing", "b").await,
            Err(SkillError::NameTaken)
        ));
        assert!(matches!(
            SkillRepository::create_custom(&s.pool, "Code Review", "d", "quality", "b").await,
            Err(SkillError::NameReserved)
        ));
        assert!(
            SkillRepository::create_custom(&s.pool, "***", "d", "writing", "b")
                .await
                .is_err()
        );
        assert!(
            SkillRepository::create_custom(&s.pool, "Ok", "d", "nope", "b")
                .await
                .is_err()
        );
        assert!(
            SkillRepository::create_custom(&s.pool, "Ok", "", "writing", "b")
                .await
                .is_err()
        );
        let e = SkillRepository::edit_custom(
            &s.pool,
            &c.id,
            1,
            "My Release Notes",
            "Changed.",
            "writing",
            "Step two.",
        )
        .await
        .unwrap();
        assert_eq!(e.revision, 2);
        assert!(matches!(
            SkillRepository::edit_custom(
                &s.pool,
                &c.id,
                1,
                "My Release Notes",
                "Again.",
                "writing",
                "x"
            )
            .await,
            Err(SkillError::RevisionConflict)
        ));
        let same = SkillRepository::edit_custom(
            &s.pool,
            &c.id,
            2,
            "My Release Notes",
            "Changed.",
            "knowledge",
            "Step two.",
        )
        .await
        .unwrap();
        assert_eq!((same.revision, same.category.as_str()), (2, "knowledge"));
        let d = SkillRepository::get(&s.pool, &c.id).await.unwrap().unwrap();
        assert!(d.skill_md.contains("Step two.") && d.revisions.len() == 2);
        // old revisions remain retrievable by digest and are immutable
        assert!(
            sqlx::query("UPDATE skill_revisions SET title='x'")
                .execute(&s.pool)
                .await
                .is_err()
        );
        SkillRepository::remove(&s.pool, &c.id).await.unwrap();
        assert!(
            SkillRepository::get(&s.pool, &c.id)
                .await
                .unwrap()
                .is_none()
        );
        let files: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM skill_revisions WHERE skill_id=?")
                .bind(&c.id)
                .fetch_one(&s.pool)
                .await
                .unwrap();
        assert_eq!(files, 0);
        assert_eq!(SkillRepository::counts(&s.pool).await.unwrap().builtin, 26);
    }

    #[tokio::test]
    async fn import_keeps_content_and_never_replaces_silently() {
        let (s, _d) = store().await;
        let p = package(
            "pdf-tools",
            &[("scripts/run.sh", "echo hi"), ("references/a.md", "ref")],
        );
        let (i, o) =
            SkillRepository::install_imported(&s.pool, &p, "general", &src(), false, false)
                .await
                .unwrap();
        assert_eq!(o, Outcome::Created);
        assert!((i.has_scripts, i.file_count, i.enabled) == (true, 2, false));
        let d = SkillRepository::get(&s.pool, &i.id).await.unwrap().unwrap();
        assert_eq!(
            d.skill_md, p.skill_md,
            "imported SKILL.md is stored verbatim"
        );
        assert!(
            d.files
                .iter()
                .any(|f| f.path == "scripts/run.sh" && f.is_script)
        );
        assert_eq!(
            SkillRepository::file(&s.pool, &i.id, None, "references/a.md")
                .await
                .unwrap()
                .unwrap(),
            b"ref"
        );
        assert!(
            SkillRepository::file(&s.pool, &i.id, None, "../x")
                .await
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            SkillRepository::install_imported(&s.pool, &p, "general", &src(), true, false).await,
            Err(SkillError::NameTaken)
        ));
        assert_eq!(
            SkillRepository::install_imported(&s.pool, &p, "general", &src(), true, true)
                .await
                .unwrap()
                .1,
            Outcome::Unchanged
        );
        let p2 = package("pdf-tools", &[]);
        let (u, o) = SkillRepository::install_imported(&s.pool, &p2, "general", &src(), true, true)
            .await
            .unwrap();
        assert_eq!((o, u.revision, u.file_count), (Outcome::Updated, 2, 0));
        assert!(matches!(
            SkillRepository::edit_custom(&s.pool, &i.id, 2, "x", "d", "general", "b").await,
            Err(SkillError::ReadOnly)
        ));
        let clash = package("code-review", &[]);
        assert!(matches!(
            SkillRepository::install_imported(&s.pool, &clash, "general", &src(), true, true).await,
            Err(SkillError::NameReserved)
        ));
        SkillRepository::remove(&s.pool, &i.id).await.unwrap();
    }

    #[tokio::test]
    async fn search_filters_and_resolve() {
        let (s, _d) = store().await;
        let c = SkillRepository::create_custom(
            &s.pool,
            "Zebra Care",
            "Feeding stripes.",
            "data",
            "Feed.",
        )
        .await
        .unwrap();
        let f = |q: Option<&str>, o: Option<&str>, cat: Option<&str>, e: Option<bool>| Filter {
            q: q.map(Into::into),
            origin: o.map(Into::into),
            category: cat.map(Into::into),
            enabled: e,
            limit: None,
        };
        assert_eq!(
            SkillRepository::list(&s.pool, &f(Some("stripes"), None, None, None))
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            SkillRepository::list(&s.pool, &f(Some("security"), None, None, None))
                .await
                .unwrap()
                .iter()
                .filter(|k| k.slug == "security-review")
                .count(),
            1
        );
        assert_eq!(
            SkillRepository::list(&s.pool, &f(Some("100%"), None, None, None))
                .await
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            SkillRepository::list(&s.pool, &f(None, Some("custom"), None, None))
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            SkillRepository::list(&s.pool, &f(None, Some("builtin"), Some("operations"), None))
                .await
                .unwrap()
                .len(),
            2
        );
        SkillRepository::set_enabled(&s.pool, &c.id, false)
            .await
            .unwrap();
        assert_eq!(
            SkillRepository::list(&s.pool, &f(None, None, None, Some(false)))
                .await
                .unwrap()
                .len(),
            1
        );
        let r = SkillRepository::resolve(
            &s.pool,
            &[c.id.clone(), "builtin-debugging".into(), "missing".into()],
        )
        .await
        .unwrap();
        assert_eq!(r.skills.len(), 1);
        assert_eq!((r.skills[0].revision, r.skills[0].digest.len()), (1, 64));
        assert_eq!(
            r.unavailable.iter().map(|u| u.reason).collect::<Vec<_>>(),
            ["disabled", "not_found"]
        );
    }

    #[tokio::test]
    async fn legacy_drafts_become_custom_skills_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let s = Store::open(&path).await.unwrap();
        sqlx::query("INSERT INTO automation_drafts(id,kind,row_version,created_at,updated_at) VALUES('d1','skills',1,1,1)").execute(&s.pool).await.unwrap();
        sqlx::query("INSERT INTO automation_revisions(draft_id,revision,name,category,content,created_at) VALUES('d1',1,'Code Review','quality','# Old draft\nBody text',1)").execute(&s.pool).await.unwrap();
        let r = SkillRepository::seed(&s.pool).await.unwrap();
        assert_eq!(r.migrated_drafts, 1);
        assert_eq!(
            SkillRepository::seed(&s.pool)
                .await
                .unwrap()
                .migrated_drafts,
            0
        );
        let m = SkillRepository::list(
            &s.pool,
            &Filter {
                origin: Some("custom".into()),
                ..Filter::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].slug, "code-review-draft");
        assert_eq!(m[0].source_kind.as_deref(), Some("legacy-draft"));
    }
}
