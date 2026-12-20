//! Local project storage state, manifest reconciliation, and scoped CRUD.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

/// Project lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    /// Planning draft; no external effects yet.
    Planned,
    /// Provisioning.
    Provisioning,
    /// Active locally.
    Active,
    /// Archived (metadata retained).
    Archived,
}

impl ProjectStatus {
    /// Stable DB representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Provisioning => "provisioning",
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "planned" => Some(Self::Planned),
            "provisioning" => Some(Self::Provisioning),
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }
}

/// Local storage readiness state (DATABASE.md `local_storage_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalStorageState {
    /// Local directory/manifest creation in flight.
    Preparing,
    /// Local storage ready and manifest verified.
    Ready,
    /// A local FS failure blocked readiness; explicit retryable state.
    Blocked,
}

impl LocalStorageState {
    /// Stable DB representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Ready => "ready",
            Self::Blocked => "blocked",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "preparing" => Some(Self::Preparing),
            "ready" => Some(Self::Ready),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// SCM state; independent of local storage readiness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScmState {
    /// No repository connection configured.
    NotConfigured,
    /// External provisioning pending.
    Pending,
    /// Connected and last-verified.
    Connected,
    /// Degraded after an outage; last confirmed state retained.
    Degraded,
    /// Blocked by policy/scope; no coding dispatch.
    Blocked,
}

impl ScmState {
    /// Stable DB representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Pending => "pending",
            Self::Connected => "connected",
            Self::Degraded => "degraded",
            Self::Blocked => "blocked",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "not_configured" => Some(Self::NotConfigured),
            "pending" => Some(Self::Pending),
            "connected" => Some(Self::Connected),
            "degraded" => Some(Self::Degraded),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

/// A local project row with storage state and manifest digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    /// Stable opaque project id.
    pub id: String,
    /// Unique project slug.
    pub slug: String,
    /// Display name.
    pub name: String,
    /// Optional description.
    pub description: Option<String>,
    /// Lifecycle status.
    pub status: ProjectStatus,
    /// Output locale.
    pub output_locale: Option<String>,
    /// Template origin.
    pub template_origin: Option<String>,
    /// Archived timestamp, if archived.
    pub archived_at: Option<i64>,
    /// Local storage state.
    pub local_storage_state: LocalStorageState,
    /// Relative storage path under the data root (surfaced as `storage_relpath`).
    pub storage_relpath: String,
    /// Optional digest of the verified storage manifest.
    pub storage_manifest_digest: Option<String>,
    /// SCM state.
    pub scm_state: ScmState,
    /// Last SCM verification timestamp.
    pub scm_last_verified_at: Option<i64>,
    /// Created time in UTC integer milliseconds.
    pub created_at: i64,
    /// Updated time in UTC integer milliseconds.
    pub updated_at: i64,
    /// Optimistic-concurrency version.
    pub row_version: i64,
}

/// Repository for projects, local storage state and manifests.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectRepository;

impl ProjectRepository {
    /// List projects ordered by most recently updated, including archived rows
    /// only when explicitly requested.
    ///
    /// # Errors
    ///
    /// Returns a query error when SQLite cannot read the project rows.
    pub async fn list(
        &self,
        conn: &mut SqliteConnection,
        include_archived: bool,
    ) -> Result<Vec<Project>> {
        let rows: Vec<ProjectRow> = if include_archived {
            sqlx::query_as("SELECT id, slug, name, description, status, output_locale, template_origin, archived_at, local_storage_state, storage_relpath, storage_manifest_digest, scm_state, scm_last_verified_at, created_at, updated_at, row_version FROM projects ORDER BY updated_at DESC, id DESC")
                .fetch_all(&mut *conn).await?
        } else {
            sqlx::query_as("SELECT id, slug, name, description, status, output_locale, template_origin, archived_at, local_storage_state, storage_relpath, storage_manifest_digest, scm_state, scm_last_verified_at, created_at, updated_at, row_version FROM projects WHERE archived_at IS NULL ORDER BY updated_at DESC, id DESC")
                .fetch_all(&mut *conn).await?
        };
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Archive a project without deleting local data or history.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] for a stale version and
    /// [`StoreError::NotFound`] when the project does not exist.
    pub async fn archive(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        expected_row_version: i64,
        now_ms: i64,
    ) -> Result<Project> {
        let updated = sqlx::query("UPDATE projects SET status = 'archived', archived_at = ?2, updated_at = ?2, row_version = row_version + 1 WHERE id = ?1 AND row_version = ?3")
            .bind(id).bind(now_ms).bind(expected_row_version).execute(&mut *conn).await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict(format!(
                "project {id} row_version mismatch"
            )));
        }
        self.get_by_id(conn, id).await
    }
    /// Create a project in `preparing` local storage state. Scope is enforced
    /// by callers at the service boundary; this repository validates local
    /// invariants (unique slug/storage relpath) at the DB layer.
    ///
    /// `now_ms` is UTC integer milliseconds.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] when the slug or storage relpath
    /// already exists.
    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        slug: &str,
        name: &str,
        description: Option<&str>,
        status: ProjectStatus,
        output_locale: Option<&str>,
        template_origin: Option<&str>,
        storage_relpath: &str,
        now_ms: i64,
    ) -> Result<Project> {
        let result = sqlx::query(
            "INSERT INTO projects
                (id, slug, name, description, status, output_locale, template_origin,
                 local_storage_state, storage_relpath, scm_state, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'preparing', ?8, 'not_configured', ?9, ?9)",
        )
        .bind(id)
        .bind(slug)
        .bind(name)
        .bind(description)
        .bind(status.as_str())
        .bind(output_locale)
        .bind(template_origin)
        .bind(storage_relpath)
        .bind(now_ms)
        .execute(&mut *conn)
        .await;
        match result {
            Ok(_) => {}
            Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
                return Err(StoreError::Conflict(format!(
                    "project slug `{slug}` or storage relpath `{storage_relpath}` already exists"
                )));
            }
            Err(err) => return Err(err.into()),
        }
        self.get_by_id(conn, id).await
    }

    /// Transition local storage state. Includes atomic manifest digest
    /// verification: moving to `Ready` requires a non-empty manifest digest;
    /// moving to `Blocked` records the failure without ghost success.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Invalid`] when `Ready` is set without a manifest
    /// digest, and [`StoreError::Conflict`] on CAS failure.
    pub async fn set_local_storage(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        state: LocalStorageState,
        manifest_digest: Option<&str>,
        expected_row_version: i64,
        now_ms: i64,
    ) -> Result<Project> {
        if state == LocalStorageState::Ready && manifest_digest.is_none() {
            return Err(StoreError::Invalid(format!(
                "project {id} cannot be marked ready without a verified storage manifest digest"
            )));
        }
        let updated = sqlx::query(
            "UPDATE projects
             SET local_storage_state = ?2, storage_manifest_digest = ?3,
                 updated_at = ?4, row_version = row_version + 1
             WHERE id = ?1 AND row_version = ?5",
        )
        .bind(id)
        .bind(state.as_str())
        .bind(manifest_digest)
        .bind(now_ms)
        .bind(expected_row_version)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict(format!(
                "project {id} row_version mismatch (expected {expected_row_version}); refresh and retry"
            )));
        }
        self.get_by_id(conn, id).await
    }

    /// Reconcile after a crash: verify the on-disk manifest digest matches the
    /// recorded digest, else keep/flag `blocked`. This is the durable
    /// local-storage reconciliation entry point.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when the project is absent.
    pub async fn reconcile_local_storage(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        observed_manifest_digest: Option<&str>,
        now_ms: i64,
    ) -> Result<Project> {
        let project = self.get_by_id(conn, id).await?;
        let expected = project.storage_manifest_digest.clone();
        // The stored digest represents the last *verified* manifest. On a
        // mismatch the project is flagged blocked but the verified digest is
        // preserved so a later matching observation can restore readiness.
        let (state, stored_digest) = match (&expected, observed_manifest_digest) {
            (Some(expected_digest), Some(observed)) if expected_digest == observed => {
                (LocalStorageState::Ready, observed_manifest_digest)
            }
            (None, None) => (LocalStorageState::Preparing, None),
            _ => (LocalStorageState::Blocked, expected.as_deref()),
        };
        self.set_local_storage(conn, id, state, stored_digest, project.row_version, now_ms)
            .await
    }

    /// Read a project by id (scope-agnostic; caller enforces access).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when absent.
    pub async fn get_by_id(&self, conn: &mut SqliteConnection, id: &str) -> Result<Project> {
        let row: ProjectRow = sqlx::query_as(
            "SELECT id, slug, name, description, status, output_locale, template_origin, archived_at,
                    local_storage_state, storage_relpath, storage_manifest_digest, scm_state,
                    scm_last_verified_at, created_at, updated_at, row_version
             FROM projects WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("project `{id}`")))?;
        Ok(row.into())
    }

    /// Update the SCM state independently of local storage state.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] on CAS failure.
    pub async fn set_scm_state(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        scm_state: ScmState,
        expected_row_version: i64,
        now_ms: i64,
    ) -> Result<Project> {
        let updated = sqlx::query(
            "UPDATE projects
             SET scm_state = ?2, scm_last_verified_at = ?3, updated_at = ?4, row_version = row_version + 1
             WHERE id = ?1 AND row_version = ?5",
        )
        .bind(id)
        .bind(scm_state.as_str())
        .bind(now_ms)
        .bind(now_ms)
        .bind(expected_row_version)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict(format!(
                "project {id} row_version mismatch (expected {expected_row_version}); refresh and retry"
            )));
        }
        self.get_by_id(conn, id).await
    }
}

/// Raw project row shape.
#[derive(Debug, Clone, sqlx::FromRow)]
struct ProjectRow {
    id: String,
    slug: String,
    name: String,
    description: Option<String>,
    status: String,
    output_locale: Option<String>,
    template_origin: Option<String>,
    archived_at: Option<i64>,
    local_storage_state: String,
    storage_relpath: String,
    storage_manifest_digest: Option<String>,
    scm_state: String,
    scm_last_verified_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
    row_version: i64,
}

impl From<ProjectRow> for Project {
    fn from(row: ProjectRow) -> Self {
        Self {
            id: row.id,
            slug: row.slug,
            name: row.name,
            description: row.description,
            status: ProjectStatus::from_db(&row.status).unwrap_or(ProjectStatus::Planned),
            output_locale: row.output_locale,
            template_origin: row.template_origin,
            archived_at: row.archived_at,
            local_storage_state: LocalStorageState::from_db(&row.local_storage_state)
                .unwrap_or(LocalStorageState::Blocked),
            storage_relpath: row.storage_relpath,
            storage_manifest_digest: row.storage_manifest_digest,
            scm_state: ScmState::from_db(&row.scm_state).unwrap_or(ScmState::NotConfigured),
            scm_last_verified_at: row.scm_last_verified_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
            row_version: row.row_version,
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

    #[tokio::test]
    async fn project_local_storage_transitions_with_cas() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = ProjectRepository;
        let now = 1_700_000_000_000;

        let created = repo
            .create(
                &mut conn,
                "proj_1",
                "my-project",
                "My Project",
                None,
                ProjectStatus::Planned,
                Some("en"),
                None,
                "projects/proj_1",
                now,
            )
            .await
            .expect("create");
        assert_eq!(created.local_storage_state, LocalStorageState::Preparing);
        assert_eq!(created.scm_state, ScmState::NotConfigured);

        // Ready requires a manifest digest.
        assert!(matches!(
            repo.set_local_storage(
                &mut conn,
                "proj_1",
                LocalStorageState::Ready,
                None,
                created.row_version,
                now + 1
            )
            .await,
            Err(StoreError::Invalid(_))
        ));

        // Correct transition to Ready.
        let digest = sha256_hex("manifest-v1");
        let ready = repo
            .set_local_storage(
                &mut conn,
                "proj_1",
                LocalStorageState::Ready,
                Some(&digest),
                created.row_version,
                now + 1,
            )
            .await
            .expect("ready");
        assert_eq!(ready.local_storage_state, LocalStorageState::Ready);
        assert_eq!(
            ready.storage_manifest_digest.as_deref(),
            Some(digest.as_str())
        );
        assert_eq!(ready.row_version, created.row_version + 1);

        // Stale row_version conflicts.
        assert!(matches!(
            repo.set_local_storage(
                &mut conn,
                "proj_1",
                LocalStorageState::Blocked,
                None,
                created.row_version,
                now + 2
            )
            .await,
            Err(StoreError::Conflict(_))
        ));

        // Independent SCM state update.
        let scm = repo
            .set_scm_state(
                &mut conn,
                "proj_1",
                ScmState::Pending,
                ready.row_version,
                now + 3,
            )
            .await
            .expect("scm update");
        assert_eq!(scm.scm_state, ScmState::Pending);
        assert_eq!(scm.local_storage_state, LocalStorageState::Ready);
    }

    #[tokio::test]
    async fn manifest_mismatch_flags_blocked_on_reconcile() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = ProjectRepository;
        let now = 1_700_000_000_000;

        let created = repo
            .create(
                &mut conn,
                "proj_r",
                "recon-project",
                "Recon",
                None,
                ProjectStatus::Active,
                None,
                None,
                "projects/proj_r",
                now,
            )
            .await
            .expect("create");
        let digest = sha256_hex("expected-manifest");
        repo.set_local_storage(
            &mut conn,
            "proj_r",
            LocalStorageState::Ready,
            Some(&digest),
            created.row_version,
            now + 1,
        )
        .await
        .expect("ready");

        // Observed digest changed (e.g. crash after partial write) => blocked.
        let reconciled = repo
            .reconcile_local_storage(&mut conn, "proj_r", Some("different-digest"), now + 2)
            .await
            .expect("reconcile");
        assert_eq!(reconciled.local_storage_state, LocalStorageState::Blocked);

        // Matching digest restores Ready.
        let restored = repo
            .reconcile_local_storage(&mut conn, "proj_r", Some(&digest), now + 3)
            .await
            .expect("reconcile restored");
        assert_eq!(restored.local_storage_state, LocalStorageState::Ready);
    }

    #[tokio::test]
    async fn duplicate_slug_conflicts() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = ProjectRepository;
        let now = 1_700_000_000_000;
        repo.create(
            &mut conn,
            "proj_x",
            "dup-slug",
            "One",
            None,
            ProjectStatus::Planned,
            None,
            None,
            "projects/proj_x",
            now,
        )
        .await
        .expect("first");
        assert!(matches!(
            repo.create(
                &mut conn,
                "proj_y",
                "dup-slug",
                "Two",
                None,
                ProjectStatus::Planned,
                None,
                None,
                "projects/proj_y",
                now + 1
            )
            .await,
            Err(StoreError::Conflict(_))
        ));
    }
}
