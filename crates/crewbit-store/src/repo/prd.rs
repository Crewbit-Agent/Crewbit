//! Project-scoped PRD documents with immutable JSON section snapshots.
use crate::error::{Result, StoreError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, sqlite::SqliteConnection};

pub const PRD_SECTION_KEYS: [&str; 11] = [
    "overview",
    "requirements",
    "core_features",
    "user_flow",
    "architecture",
    "database_schema",
    "tech_stack",
    "acceptance_criteria",
    "security_requirements",
    "performance_budget",
    "testing_strategy",
];

fn convert_sections(value: &serde_json::Value) -> Result<(serde_json::Value, serde_json::Value)> {
    let mut legacy = value
        .as_object()
        .cloned()
        .ok_or_else(|| StoreError::Invalid("invalid legacy snapshot".into()))?;
    let mut sections = serde_json::Map::new();
    for (old, new) in [
        ("problem", "overview"),
        ("requirements", "requirements"),
        ("flows", "user_flow"),
        ("security", "security_requirements"),
    ] {
        if let Some(text) = legacy.remove(old) {
            sections.insert(new.into(), text);
        }
    }
    Ok((sections.into(), legacy.into()))
}

/// Append one immutable schema-2 snapshot and move the document head; the caller owns the transaction.
async fn insert_version(
    conn: &mut SqliteConnection,
    document_id: &str,
    sections: serde_json::Value,
    legacy_id: Option<String>,
    preserved: serde_json::Value,
    source: &str,
    now: i64,
) -> Result<PrdVersion> {
    let version_no: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version_no),0)+1 FROM prd_versions WHERE document_id=?1",
    )
    .bind(document_id)
    .fetch_one(&mut *conn)
    .await?;
    let raw = serde_json::to_vec(&sections)
        .map_err(|e| StoreError::Invalid(format!("PRD sections: {e}")))?;
    let mut h = Sha256::new();
    h.update(b"crewbit:prd:v2:");
    h.update(&raw);
    h.update(preserved.to_string().as_bytes());
    let digest = format!("{:x}", h.finalize());
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO prd_versions(id,document_id,version_no,sections_json,digest,source,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)")
        .bind(&id).bind(document_id).bind(version_no).bind(String::from_utf8_lossy(&raw).to_string()).bind(&digest).bind(source).bind(now).execute(&mut *conn).await?;
    sqlx::query("INSERT INTO prd_version_schema(version_id,schema_version,legacy_id,preserved_json) VALUES(?,2,?,?)").bind(&id).bind(&legacy_id).bind(preserved.to_string()).execute(&mut *conn).await?;
    sqlx::query("UPDATE prd_documents SET current_version_id=?2,status='draft',updated_at=?3,row_version=row_version+1 WHERE id=?1").bind(document_id).bind(&id).bind(now).execute(&mut *conn).await?;
    Ok(PrdVersion {
        id,
        document_id: document_id.to_owned(),
        version_no,
        sections,
        schema_version: 2,
        legacy_id,
        preserved,
        digest,
        source: source.to_owned(),
        approved_at: None,
        created_at: now,
    })
}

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
    pub schema_version: i64,
    pub legacy_id: Option<String>,
    pub preserved: serde_json::Value,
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
        let head: Option<String> =
            sqlx::query_scalar("SELECT current_version_id FROM prd_documents WHERE id=?")
                .bind(document_id)
                .fetch_one(&mut *conn)
                .await?;
        self.save(
            conn,
            document_id,
            Some(sections),
            source,
            head.as_deref(),
            now,
        )
        .await
    }

    /// Create a schema-2 snapshot, or explicitly convert the exact legacy head.
    /// # Errors
    /// Returns a conflict for a stale head or an implicit schema change.
    pub async fn save(
        &self,
        conn: &mut SqliteConnection,
        document_id: &str,
        input: Option<&serde_json::Value>,
        source: &str,
        expected: Option<&str>,
        now: i64,
    ) -> Result<PrdVersion> {
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let conn = &mut *tx;
        let current: Option<String> =
            sqlx::query_scalar("SELECT current_version_id FROM prd_documents WHERE id=?")
                .bind(document_id)
                .fetch_one(&mut *conn)
                .await?;
        if expected != current.as_deref() {
            return Err(StoreError::Conflict("stale PRD version".into()));
        }
        let base = if let Some(id) = current {
            let v = self.get_version(conn, &id).await?;
            if v.document_id != document_id {
                return Err(StoreError::NotFound("PRD version".into()));
            }
            Some(v)
        } else {
            None
        };
        let (mut sections, legacy_id, preserved) = match (input, base) {
            (None, Some(v)) if v.schema_version == 1 && expected.is_some() => {
                let (content, extra) = convert_sections(&v.sections)?;
                (content, Some(v.id), extra)
            }
            (Some(content), Some(v)) if v.schema_version == 2 => {
                (content.clone(), v.legacy_id, v.preserved)
            }
            (Some(content), None) => (content.clone(), None, serde_json::json!({})),
            _ => {
                return Err(StoreError::Conflict(
                    "explicit legacy conversion required".into(),
                ));
            }
        };
        validate_sections(&sections)?;
        if let Some(fields) = sections.as_object_mut() {
            for key in PRD_SECTION_KEYS {
                fields
                    .entry(key)
                    .or_insert_with(|| serde_json::Value::String(String::new()));
            }
        }
        let version = insert_version(
            conn,
            document_id,
            sections,
            legacy_id,
            preserved,
            source,
            now,
        )
        .await?;
        tx.commit().await?;
        Ok(version)
    }

    /// Create the PRD of a new project with its first version, inside the caller's transaction.
    ///
    /// # Errors
    /// Validation, a conflict when the project already has a PRD, or query errors.
    pub async fn initialize(
        &self,
        conn: &mut SqliteConnection,
        project_id: &str,
        title: &str,
        sections: &serde_json::Value,
        source: &str,
        now: i64,
    ) -> Result<PrdVersion> {
        validate_sections(sections)?;
        let mut sections = sections.clone();
        if let Some(fields) = sections.as_object_mut() {
            for key in PRD_SECTION_KEYS {
                fields
                    .entry(key)
                    .or_insert_with(|| serde_json::Value::String(String::new()));
            }
        }
        let id = format!("prd_{}", uuid::Uuid::new_v4().simple());
        let made = sqlx::query("INSERT OR IGNORE INTO prd_documents(id,project_id,title,status,created_at,updated_at) VALUES(?1,?2,?3,'draft',?4,?4)")
            .bind(&id).bind(project_id).bind(title).bind(now).execute(&mut *conn).await?;
        if made.rows_affected() == 0 {
            return Err(StoreError::Conflict("PRD_ALREADY_EXISTS".into()));
        }
        insert_version(
            conn,
            &id,
            sections,
            None,
            serde_json::json!({}),
            source,
            now,
        )
        .await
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
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let conn = &mut *tx;
        let candidate = self.get_version(conn, version_id).await?;
        if candidate.document_id != document_id {
            return Err(StoreError::NotFound("PRD version".into()));
        }
        if candidate.schema_version == 2
            && PRD_SECTION_KEYS.iter().any(|key| {
                candidate.sections[*key]
                    .as_str()
                    .is_none_or(|s| s.trim().is_empty())
            })
        {
            return Err(StoreError::Invalid(
                "all eleven sections required for approval".into(),
            ));
        }
        let changed = sqlx::query("UPDATE prd_versions SET approved_at=?3 WHERE id=?1 AND document_id=?2 AND approved_at IS NULL AND EXISTS (SELECT 1 FROM prd_documents WHERE id=?2 AND current_version_id=?1)").bind(version_id).bind(document_id).bind(now).execute(&mut *conn).await?;
        if changed.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "PRD version is stale or already approved".to_owned(),
            ));
        }
        sqlx::query("UPDATE prd_documents SET status='approved',current_version_id=?2,updated_at=?3,row_version=row_version+1 WHERE id=?1").bind(document_id).bind(version_id).bind(now).execute(&mut *conn).await?;
        let approved = self.get_version(conn, version_id).await?;
        tx.commit().await?;
        Ok(approved)
    }
    /// # Errors
    /// Returns a query error.
    pub async fn versions(
        &self,
        conn: &mut SqliteConnection,
        document_id: &str,
    ) -> Result<Vec<PrdVersion>> {
        let rows: Vec<PrdVersionRow> = sqlx::query_as("SELECT id,document_id,version_no,sections_json,digest,source,approved_at,created_at,COALESCE(schema_version,1) AS schema_version,legacy_id,COALESCE(preserved_json,'{}') AS preserved_json FROM prd_versions LEFT JOIN prd_version_schema ON version_id=id WHERE document_id=?1 ORDER BY version_no DESC").bind(document_id).fetch_all(&mut *conn).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
    async fn get_version(&self, conn: &mut SqliteConnection, id: &str) -> Result<PrdVersion> {
        let row: PrdVersionRow = sqlx::query_as("SELECT id,document_id,version_no,sections_json,digest,source,approved_at,created_at,COALESCE(schema_version,1) AS schema_version,legacy_id,COALESCE(preserved_json,'{}') AS preserved_json FROM prd_versions LEFT JOIN prd_version_schema ON version_id=id WHERE id=?1").bind(id).fetch_optional(&mut *conn).await?.ok_or_else(|| StoreError::NotFound("PRD version".to_owned()))?;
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
    schema_version: i64,
    legacy_id: Option<String>,
    preserved_json: String,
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
            schema_version: r.schema_version,
            legacy_id: r.legacy_id,
            preserved: serde_json::from_str(&r.preserved_json).unwrap_or_default(),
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
        let complete: serde_json::Value = PRD_SECTION_KEYS
            .iter()
            .map(|key| ((*key).to_owned(), serde_json::json!(format!("Spec: {key}"))))
            .collect();
        let v1 = repo
            .create_version(&mut conn, &doc.id, &complete, "manual", 3)
            .await
            .unwrap();
        assert!(matches!(
            repo.save(&mut conn, &doc.id, Some(&complete), "manual", None, 4)
                .await,
            Err(StoreError::Conflict(_))
        ));
        let approved = repo.approve(&mut conn, &doc.id, &v1.id, 4).await.unwrap();
        assert_eq!(approved.approved_at, Some(4));
        assert!(repo.approve(&mut conn, &doc.id, &v1.id, 5).await.is_err());
        let v2 = repo
            .create_version(
                &mut conn,
                &doc.id,
                &serde_json::json!({"overview":"Revised"}),
                "revision",
                6,
            )
            .await
            .unwrap();
        assert_eq!(v2.version_no, 2);
        assert_eq!(repo.versions(&mut conn, &doc.id).await.unwrap().len(), 2);
    }

    async fn seed_documents(c: &mut SqliteConnection) {
        let repo = PrdRepository;
        for id in ["first", "second"] {
            ProjectRepository
                .create(
                    c,
                    id,
                    id,
                    id,
                    None,
                    ProjectStatus::Active,
                    None,
                    None,
                    id,
                    1,
                )
                .await
                .unwrap();
            repo.get_or_create(c, id, "PRD", 2).await.unwrap();
        }
    }
    async fn seed_legacy(
        c: &mut SqliteConnection,
        doc: &PrdDocument,
    ) -> (serde_json::Value, String) {
        let original = serde_json::json!({"problem":"Map","users":"Pilots","security":"Offline","flows":"Route","quality":"Keep this","data":"Not a database schema"});
        let raw = original.to_string();
        let digest = format!("{:x}", Sha256::digest(raw.as_bytes()));
        sqlx::query("INSERT INTO prd_versions(id,document_id,version_no,sections_json,digest,source,approved_at,created_at) VALUES('old',?,1,?,?,'manual',4,3)").bind(&doc.id).bind(&raw).bind(&digest).execute(&mut *c).await.unwrap();
        sqlx::query(
            "UPDATE prd_documents SET current_version_id='old',status='approved' WHERE id=?",
        )
        .bind(&doc.id)
        .execute(&mut *c)
        .await
        .unwrap();
        (original, digest)
    }

    #[tokio::test]
    async fn prd_upgrade_preserves_legacy_and_requires_explicit_conversion() {
        let dir = tempfile::tempdir().unwrap();
        let pool = StoreOptions {
            database_path: dir.path().join("upgrade.sqlite"),
            ..Default::default()
        }
        .open()
        .await
        .unwrap();
        let mut c = pool.acquire().await.unwrap();
        let repo = PrdRepository;
        seed_documents(&mut c).await;
        let doc = repo.get(&mut c, "first").await.unwrap();
        let other = repo.get(&mut c, "second").await.unwrap();
        let (original, digest) = seed_legacy(&mut c, &doc).await;
        for _ in 0..2 {
            sqlx::raw_sql(include_str!("../../migrations/0008_prd_schema.sql"))
                .execute(&mut *c)
                .await
                .unwrap();
        }
        assert!(
            repo.save(&mut c, &other.id, None, "revision", Some("old"), 5)
                .await
                .is_err()
        );
        assert!(
            repo.save(&mut c, &doc.id, None, "revision", None, 5)
                .await
                .is_err()
        );
        assert!(
            repo.create_version(&mut c, &doc.id, &serde_json::json!({}), "manual", 5)
                .await
                .is_err()
        );
        let draft = repo
            .save(&mut c, &doc.id, None, "revision", Some("old"), 6)
            .await
            .unwrap();
        assert_eq!(draft.schema_version, 2);
        assert_eq!(draft.sections.as_object().unwrap().len(), 11);
        assert_eq!(draft.sections["overview"], "Map");
        assert_eq!(draft.sections["security_requirements"], "Offline");
        assert_eq!(draft.sections["user_flow"], "Route");
        assert_eq!(draft.sections["database_schema"], "");
        assert_eq!(
            draft.preserved,
            serde_json::json!({"data":"Not a database schema","quality":"Keep this","users":"Pilots"})
        );
        assert_eq!(draft.legacy_id.as_deref(), Some("old"));
        assert_ne!(draft.digest, digest);
        assert!(draft.approved_at.is_none());
        assert!(repo.approve(&mut c, &doc.id, &draft.id, 7).await.is_err());
        assert!(
            repo.save(&mut c, &doc.id, None, "revision", Some("old"), 7)
                .await
                .is_err()
        );
        let full: serde_json::Value = PRD_SECTION_KEYS
            .iter()
            .map(|key| ((*key).to_owned(), serde_json::json!(key)))
            .collect();
        let revised = repo
            .save(&mut c, &doc.id, Some(&full), "revision", Some(&draft.id), 8)
            .await
            .unwrap();
        assert_eq!(revised.preserved, draft.preserved);
        assert!(
            repo.approve(&mut c, &other.id, &revised.id, 9)
                .await
                .is_err()
        );
        assert_eq!(
            repo.approve(&mut c, &doc.id, &revised.id, 10)
                .await
                .unwrap()
                .approved_at,
            Some(10)
        );
        let old = repo.get_version(&mut c, "old").await.unwrap();
        assert_eq!(
            (
                old.schema_version,
                old.sections,
                old.digest,
                old.created_at,
                old.approved_at
            ),
            (1, original, digest, 3, Some(4))
        );
        assert_eq!(repo.versions(&mut c, &doc.id).await.unwrap().len(), 3);
        assert!(repo.versions(&mut c, &other.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn prd_rejects_unknown_or_non_string_sections() {
        assert!(validate_sections(&serde_json::json!({"unknown":"x"})).is_err());
        assert!(validate_sections(&serde_json::json!({"overview": 42})).is_err());
    }
}
