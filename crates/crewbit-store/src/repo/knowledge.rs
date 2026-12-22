//! Native knowledge foundation: versioned Markdown notes with immutable
//! versions and a scoped FTS5 index. Always available offline.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

/// Source of a note (native is always canonical; imported/obsidian are
/// explicit additional sources only when opted in).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Native SQLite/Markdown note.
    Native,
    /// Imported from an external source and validated.
    Imported,
    /// Synced from an opted-in Obsidian vault.
    Obsidian,
}

impl SourceKind {
    /// Stable DB representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Imported => "imported",
            Self::Obsidian => "obsidian",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "native" => Some(Self::Native),
            "imported" => Some(Self::Imported),
            "obsidian" => Some(Self::Obsidian),
            _ => None,
        }
    }
}

/// A native knowledge note with its current version pointer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeNote {
    /// Stable note id.
    pub id: String,
    /// Optional project scope (a nil scope is owner-global).
    pub project_id: Option<String>,
    /// Scope string (e.g. `owner` or `project:<id>`).
    pub scope: String,
    /// Source kind.
    pub source_kind: SourceKind,
    /// Optional relative path for imported/obsidian notes.
    pub relative_path: Option<String>,
    /// Human title (FTS-indexed).
    pub title: String,
    /// Note status.
    pub status: String,
    /// Version id of the current version.
    pub current_version_id: Option<String>,
    /// Last known sync digest for external sources.
    pub last_synced_hash: Option<String>,
    /// Conflict state (none when empty).
    pub conflict_state: Option<String>,
    /// Created time in UTC integer milliseconds.
    pub created_at: i64,
    /// Updated time in UTC integer milliseconds.
    pub updated_at: i64,
}

/// A knowledge note row for query results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeNoteRow {
    /// Stable note id.
    pub id: String,
    /// Title (FTS-indexed).
    pub title: String,
    /// Status.
    pub status: String,
    /// Current version id, if any.
    pub current_version_id: Option<String>,
    /// Last updated time in UTC integer milliseconds.
    pub updated_at: i64,
}

/// An immutable knowledge version row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeVersionRow {
    /// Version id.
    pub id: String,
    /// Parent note id.
    pub note_id: String,
    /// 1-based version number (unique per note).
    pub version_no: i64,
    /// Markdown body.
    pub markdown: String,
    /// SHA-256 hex digest of the canonical markdown.
    pub digest: String,
    /// Optional provenance JSON (redacted).
    pub provenance: Option<serde_json::Value>,
    /// Version creation time in UTC integer milliseconds.
    pub created_at: i64,
    /// Validation time in UTC integer milliseconds.
    pub validated_at: i64,
}

/// A full-text search hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeSearchHit {
    /// Note id.
    pub note_id: String,
    /// Version number that matched.
    pub version_no: i64,
    /// Note title.
    pub title: String,
}

/// Repository for native knowledge notes and versions.
#[derive(Debug, Clone, Copy, Default)]
pub struct KnowledgeRepository;

impl KnowledgeRepository {
    /// Create a note (scope-validated by caller) and return its row.
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_note(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        project_id: Option<&str>,
        scope: &str,
        source_kind: SourceKind,
        title: &str,
        status: &str,
        now_ms: i64,
    ) -> Result<KnowledgeNote> {
        sqlx::query(
            "INSERT INTO knowledge_notes
                (id, project_id, scope, source_kind, relative_path, title, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?7)",
        )
        .bind(id)
        .bind(project_id)
        .bind(scope)
        .bind(source_kind.as_str())
        .bind(title)
        .bind(status)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        self.get_note_by_id(conn, id).await
    }

    /// Read a note by id, erroring when absent.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when absent.
    pub async fn get_note_by_id(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
    ) -> Result<KnowledgeNote> {
        let row: KnowledgeNoteRowRaw = sqlx::query_as(
            "SELECT id, project_id, scope, source_kind, relative_path, title, status,
                    current_version_id, last_synced_hash, conflict_state, created_at, updated_at
             FROM knowledge_notes WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("knowledge note `{id}`")))?;
        Ok(row.into())
    }

    /// Insert an immutable version and advance the note pointer atomically.
    /// Returns the created version row.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] when a concurrent insert produced the
    /// same version number for the note.
    pub async fn create_version(
        &self,
        conn: &mut SqliteConnection,
        note_id: &str,
        markdown: &str,
        digest: &str,
        provenance: Option<&serde_json::Value>,
        now_ms: i64,
    ) -> Result<KnowledgeVersionRow> {
        let version_no: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version_no), 0) + 1 FROM knowledge_versions WHERE note_id = ?1",
        )
        .bind(note_id)
        .fetch_one(&mut *conn)
        .await?;

        let id = uuid::Uuid::new_v4().to_string();
        let provenance_str = provenance
            .map(serde_json::to_string)
            .transpose()
            .map_err(|err| StoreError::Invalid(format!("provenance: {err}")))?;
        let result = sqlx::query(
            "INSERT INTO knowledge_versions
                (id, note_id, version_no, markdown, digest, provenance_json, created_at, validated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        )
        .bind(&id)
        .bind(note_id)
        .bind(version_no)
        .bind(markdown)
        .bind(digest)
        .bind(provenance_str)
        .bind(now_ms)
        .execute(&mut *conn)
        .await;
        match result {
            Ok(_) => {}
            Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
                return Err(StoreError::Conflict(format!(
                    "knowledge note {note_id} version {version_no} already exists"
                )));
            }
            Err(err) => return Err(err.into()),
        }

        sqlx::query(
            "UPDATE knowledge_notes SET current_version_id = ?2, updated_at = ?3 WHERE id = ?1",
        )
        .bind(note_id)
        .bind(&id)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;

        Ok(KnowledgeVersionRow {
            id,
            note_id: note_id.to_owned(),
            version_no,
            markdown: markdown.to_owned(),
            digest: digest.to_owned(),
            provenance: provenance.cloned(),
            created_at: now_ms,
            validated_at: now_ms,
        })
    }

    /// List the latest version rows for a note, newest first.
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures.
    pub async fn list_versions(
        &self,
        conn: &mut SqliteConnection,
        note_id: &str,
    ) -> Result<Vec<KnowledgeVersionRow>> {
        let rows: Vec<KnowledgeVersionRowRaw> = sqlx::query_as(
            "SELECT id, note_id, version_no, markdown, digest, provenance_json, created_at, validated_at
             FROM knowledge_versions WHERE note_id = ?1 ORDER BY version_no DESC",
        )
        .bind(note_id)
        .fetch_all(&mut *conn)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Paginated note listing scoped to a project, newest first.
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures.
    pub async fn list_notes(
        &self,
        conn: &mut SqliteConnection,
        project_id: &str,
        limit: i64,
    ) -> Result<Vec<KnowledgeNoteRow>> {
        let limit = limit.clamp(1, 200);
        let rows: Vec<(String, String, String, Option<String>, i64)> = sqlx::query_as(
            "SELECT id, title, status, current_version_id, updated_at
             FROM knowledge_notes WHERE project_id = ?1 AND scope != 'library'
             ORDER BY updated_at DESC LIMIT ?2",
        )
        .bind(project_id)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, title, status, current_version_id, updated_at)| KnowledgeNoteRow {
                    id,
                    title,
                    status,
                    current_version_id,
                    updated_at,
                },
            )
            .collect())
    }

    /// FTS5 full-text search over note titles/bodies, scoped to a project.
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures.
    pub async fn search(
        &self,
        conn: &mut SqliteConnection,
        project_id: &str,
        query: &str,
        limit: i64,
    ) -> Result<Vec<KnowledgeSearchHit>> {
        let limit = limit.clamp(1, 50);
        let rows: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT note_id, version_no, title
             FROM knowledge_fts
             WHERE note_id IN (SELECT id FROM knowledge_notes WHERE project_id = ?1 AND scope != 'library')
               AND knowledge_fts MATCH ?2
             ORDER BY rank LIMIT ?3",
        )
        .bind(project_id)
        .bind(query)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(note_id, version_no, title)| KnowledgeSearchHit {
                note_id,
                version_no,
                title,
            })
            .collect())
    }
}

/// Raw note row shape.
#[derive(Debug, Clone, sqlx::FromRow)]
struct KnowledgeNoteRowRaw {
    id: String,
    project_id: Option<String>,
    scope: String,
    source_kind: String,
    relative_path: Option<String>,
    title: String,
    status: String,
    current_version_id: Option<String>,
    last_synced_hash: Option<String>,
    conflict_state: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl From<KnowledgeNoteRowRaw> for KnowledgeNote {
    fn from(row: KnowledgeNoteRowRaw) -> Self {
        Self {
            id: row.id,
            project_id: row.project_id,
            scope: row.scope,
            source_kind: SourceKind::from_db(&row.source_kind).unwrap_or(SourceKind::Native),
            relative_path: row.relative_path,
            title: row.title,
            status: row.status,
            current_version_id: row.current_version_id,
            last_synced_hash: row.last_synced_hash,
            conflict_state: row.conflict_state,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Raw version row shape.
#[derive(Debug, Clone, sqlx::FromRow)]
struct KnowledgeVersionRowRaw {
    id: String,
    note_id: String,
    version_no: i64,
    markdown: String,
    digest: String,
    provenance_json: Option<String>,
    created_at: i64,
    validated_at: i64,
}

impl From<KnowledgeVersionRowRaw> for KnowledgeVersionRow {
    fn from(row: KnowledgeVersionRowRaw) -> Self {
        let provenance = row
            .provenance_json
            .and_then(|raw| serde_json::from_str(&raw).ok());
        Self {
            id: row.id,
            note_id: row.note_id,
            version_no: row.version_no,
            markdown: row.markdown,
            digest: row.digest,
            provenance,
            created_at: row.created_at,
            validated_at: row.validated_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    async fn test_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("temp dir");
        let pool = StoreOptions {
            database_path: dir.path().join("test.sqlite"),
            ..StoreOptions::default()
        }
        .open()
        .await
        .expect("open store");
        (pool, dir)
    }

    fn sha256_hex(input: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(input.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    async fn seed_project(conn: &mut SqliteConnection, id: &str, slug: &str, now: i64) {
        use crate::repo::project::{ProjectRepository, ProjectStatus};
        ProjectRepository
            .create(
                conn,
                id,
                slug,
                slug,
                None,
                ProjectStatus::Active,
                None,
                None,
                &format!("projects/{id}"),
                now,
            )
            .await
            .expect("seed project");
    }

    #[tokio::test]
    async fn notes_version_immutably_and_search_is_scoped() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = KnowledgeRepository;
        let now = 1_700_000_000_000;
        seed_project(&mut conn, "proj_a", "proj-a", now).await;

        repo.create_note(
            &mut conn,
            "note_a",
            Some("proj_a"),
            "project:proj_a",
            SourceKind::Native,
            "Alpha note",
            "active",
            now,
        )
        .await
        .expect("create note");

        let v1 = repo
            .create_version(
                &mut conn,
                "note_a",
                "# Alpha\n\nplanning markdown content",
                &sha256_hex("# Alpha\n\nplanning markdown content"),
                None,
                now,
            )
            .await
            .expect("version 1");
        assert_eq!(v1.version_no, 1);

        let v2 = repo
            .create_version(
                &mut conn,
                "note_a",
                "# Alpha revised\n\nupdated planning body",
                &sha256_hex("# Alpha revised\n\nupdated planning body"),
                Some(&serde_json::json!({"source": "owner"})),
                now + 1,
            )
            .await
            .expect("version 2");
        assert_eq!(v2.version_no, 2);

        let note = repo
            .get_note_by_id(&mut conn, "note_a")
            .await
            .expect("note");
        assert_eq!(note.current_version_id.as_deref(), Some(v2.id.as_str()));

        let versions = repo
            .list_versions(&mut conn, "note_a")
            .await
            .expect("versions");
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].version_no, 2);
        assert_eq!(versions[1].version_no, 1);
        assert!(versions.iter().all(|v| !v.markdown.is_empty()));

        // Search within project_a (FTS5) — match on the latest body.
        let hits = repo
            .search(&mut conn, "proj_a", "updated planning body", 10)
            .await
            .expect("search");
        assert!(
            hits.iter().any(|h| h.note_id == "note_a"),
            "expected at least one hit, got {hits:?}"
        );

        // A different project must not see the note.
        let other = repo
            .search(&mut conn, "proj_b", "planning", 10)
            .await
            .expect("search scoped");
        assert!(other.is_empty(), "cross-project FTS hit must not leak");
    }

    #[tokio::test]
    async fn notes_are_scoped_per_project_listing() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = KnowledgeRepository;
        let now = 1_700_000_000_000;
        seed_project(&mut conn, "proj_a", "proj-a-2", now).await;
        seed_project(&mut conn, "proj_b", "proj-b", now + 1).await;
        repo.create_note(
            &mut conn,
            "n1",
            Some("proj_a"),
            "project:proj_a",
            SourceKind::Native,
            "One",
            "active",
            now,
        )
        .await
        .expect("create");
        repo.create_note(
            &mut conn,
            "n2",
            Some("proj_b"),
            "project:proj_b",
            SourceKind::Native,
            "Two",
            "active",
            now + 1,
        )
        .await
        .expect("create");

        let a = repo
            .list_notes(&mut conn, "proj_a", 10)
            .await
            .expect("list a");
        let b = repo
            .list_notes(&mut conn, "proj_b", 10)
            .await
            .expect("list b");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, "n1");
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].id, "n2");
    }
}
