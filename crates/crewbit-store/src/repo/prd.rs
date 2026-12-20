//! Project-scoped PRD documents with immutable JSON section snapshots.
use crate::error::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqliteConnection;

pub const PRD_SECTION_KEYS: [&str; 11] = [
    "problem",
    "users",
    "goals",
    "scope",
    "requirements",
    "non_goals",
    "flows",
    "data",
    "security",
    "quality",
    "rollout",
];

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct PrdDocument {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub status: String,
    pub current_version_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub row_version: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrdVersion {
    pub id: String,
    pub document_id: String,
    pub version_no: i64,
    pub sections: serde_json::Value,
    pub digest: String,
    pub source: String,
    pub approved_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PrdRepository;

impl PrdRepository {
    /// Get or create the single PRD document for a project.
    /// # Errors
    /// Returns storage errors or a missing project error.
    pub async fn get_or_create(
        &self,
        conn: &mut SqliteConnection,
        project_id: &str,
        title: &str,
        now: i64,
    ) -> Result<PrdDocument> {
        let id = format!("prd_{}", uuid::Uuid::new_v4().simple());
        sqlx::query("INSERT OR IGNORE INTO prd_documents(id,project_id,title,status,created_at,updated_at) VALUES(?1,?2,?3,'draft',?4,?4)")
            .bind(id).bind(project_id).bind(title).bind(now).execute(&mut *conn).await?;
        self.get(conn, project_id).await
    }
    /// # Errors
    /// Returns [`StoreError::NotFound`] when the project has no PRD.
    pub async fn get(&self, conn: &mut SqliteConnection, project_id: &str) -> Result<PrdDocument> {
        let row: PrdDocument = sqlx::query_as("SELECT id,project_id,title,status,current_version_id,created_at,updated_at,row_version FROM prd_documents WHERE project_id=?1")
            .bind(project_id).fetch_optional(&mut *conn).await?.ok_or_else(|| StoreError::NotFound("PRD".to_owned()))?;
        Ok(row)
    }
    /// Create an immutable draft version and advance the document pointer.
    /// # Errors
    /// Returns validation, conflict, or query errors.
    pub async fn create_version(
        &self,
        conn: &mut SqliteConnection,
        document_id: &str,
        sections: &serde_json::Value,
        source: &str,
        now: i64,
    ) -> Result<PrdVersion> {
        validate_sections(sections)?;
        let version_no: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version_no),0)+1 FROM prd_versions WHERE document_id=?1",
        )
        .bind(document_id)
        .fetch_one(&mut *conn)
        .await?;
        let raw = serde_json::to_vec(sections)
            .map_err(|e| StoreError::Invalid(format!("PRD sections: {e}")))?;
        let mut h = Sha256::new();
        h.update(&raw);
        let digest = format!("{:x}", h.finalize());
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO prd_versions(id,document_id,version_no,sections_json,digest,source,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)")
            .bind(&id).bind(document_id).bind(version_no).bind(String::from_utf8_lossy(&raw).to_string()).bind(&digest).bind(source).bind(now).execute(&mut *conn).await?;
        sqlx::query("UPDATE prd_documents SET current_version_id=?2,status='draft',updated_at=?3,row_version=row_version+1 WHERE id=?1").bind(document_id).bind(&id).bind(now).execute(&mut *conn).await?;
        Ok(PrdVersion {
            id,
            document_id: document_id.to_owned(),
            version_no,
            sections: sections.clone(),
            digest,
            source: source.to_owned(),
            approved_at: None,
            created_at: now,
        })
    }
    /// # Errors
    /// Returns not-found or conflict when the expected version is stale.
    pub async fn approve(
        &self,
        conn: &mut SqliteConnection,
        document_id: &str,
        version_id: &str,
        now: i64,
    ) -> Result<PrdVersion> {
        let changed = sqlx::query("UPDATE prd_versions SET approved_at=?3 WHERE id=?1 AND document_id=?2 AND approved_at IS NULL AND EXISTS (SELECT 1 FROM prd_documents WHERE id=?2 AND current_version_id=?1)").bind(version_id).bind(document_id).bind(now).execute(&mut *conn).await?;
        if changed.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "PRD version is stale or already approved".to_owned(),
            ));
        }
        sqlx::query("UPDATE prd_documents SET status='approved',current_version_id=?2,updated_at=?3,row_version=row_version+1 WHERE id=?1").bind(document_id).bind(version_id).bind(now).execute(&mut *conn).await?;
        self.get_version(conn, version_id).await
    }
    /// # Errors
    /// Returns a query error.
    pub async fn versions(
        &self,
        conn: &mut SqliteConnection,
        document_id: &str,
    ) -> Result<Vec<PrdVersion>> {
        let rows: Vec<PrdVersionRow> = sqlx::query_as("SELECT id,document_id,version_no,sections_json,digest,source,approved_at,created_at FROM prd_versions WHERE document_id=?1 ORDER BY version_no DESC").bind(document_id).fetch_all(&mut *conn).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
    async fn get_version(&self, conn: &mut SqliteConnection, id: &str) -> Result<PrdVersion> {
        let row: PrdVersionRow = sqlx::query_as("SELECT id,document_id,version_no,sections_json,digest,source,approved_at,created_at FROM prd_versions WHERE id=?1").bind(id).fetch_optional(&mut *conn).await?.ok_or_else(|| StoreError::NotFound("PRD version".to_owned()))?;
        Ok(row.into())
    }

    /// Read one immutable version by id.
    /// # Errors
    /// Returns [`StoreError::NotFound`] when absent.
    pub async fn get_version_by_id(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
    ) -> Result<PrdVersion> {
        self.get_version(conn, id).await
    }
}

fn validate_sections(value: &serde_json::Value) -> Result<()> {
    let obj = value
        .as_object()
        .ok_or_else(|| StoreError::Invalid("PRD sections must be an object".to_owned()))?;
    if obj.len() > 11 {
        return Err(StoreError::Invalid("PRD has too many sections".to_owned()));
    }
    if obj.keys().any(|k| !PRD_SECTION_KEYS.contains(&k.as_str())) {
        return Err(StoreError::Invalid("unknown PRD section".to_owned()));
    }
    if obj
        .values()
        .any(|v| !v.is_string() || v.as_str().unwrap_or_default().len() > 100_000)
    {
        return Err(StoreError::Invalid(
            "PRD section content is invalid".to_owned(),
        ));
    }
    Ok(())
}
#[derive(Debug, sqlx::FromRow)]
struct PrdVersionRow {
    id: String,
    document_id: String,
    version_no: i64,
    sections_json: String,
    digest: String,
    source: String,
    approved_at: Option<i64>,
    created_at: i64,
}
impl From<PrdVersionRow> for PrdVersion {
    fn from(r: PrdVersionRow) -> Self {
        Self {
            id: r.id,
            document_id: r.document_id,
            version_no: r.version_no,
            sections: serde_json::from_str(&r.sections_json).unwrap_or_default(),
            digest: r.digest,
            source: r.source,
            approved_at: r.approved_at,
            created_at: r.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::project::{ProjectRepository, ProjectStatus};
    use crate::store::StoreOptions;

    #[tokio::test]
    async fn prd_versions_are_immutable_and_approval_is_version_bound() {
        let dir = tempfile::tempdir().unwrap();
        let pool = StoreOptions {
            database_path: dir.path().join("prd.sqlite"),
            ..Default::default()
        }
        .open()
        .await
        .unwrap();
        let mut conn = pool.acquire().await.unwrap();
        ProjectRepository
            .create(
                &mut conn,
                "p1",
                "prd-test",
                "PRD",
                None,
                ProjectStatus::Active,
                None,
                None,
                "projects/p1",
                1,
            )
            .await
            .unwrap();
        let repo = PrdRepository;
        let doc = repo
            .get_or_create(&mut conn, "p1", "Requirements", 2)
            .await
            .unwrap();
        let v1 = repo
            .create_version(
                &mut conn,
                &doc.id,
                &serde_json::json!({"problem":"Need a safe editor"}),
                "manual",
                3,
            )
            .await
            .unwrap();
        let approved = repo.approve(&mut conn, &doc.id, &v1.id, 4).await.unwrap();
        assert_eq!(approved.approved_at, Some(4));
        assert!(repo.approve(&mut conn, &doc.id, &v1.id, 5).await.is_err());
        let v2 = repo
            .create_version(
                &mut conn,
                &doc.id,
                &serde_json::json!({"problem":"Revised"}),
                "revision",
                6,
            )
            .await
            .unwrap();
        assert_eq!(v2.version_no, 2);
        assert_eq!(repo.versions(&mut conn, &doc.id).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn prd_rejects_unknown_or_non_string_sections() {
        assert!(validate_sections(&serde_json::json!({"unknown":"x"})).is_err());
        assert!(validate_sections(&serde_json::json!({"problem": 42})).is_err());
    }
}
