//! Optional integration registry (T20). Disabled integrations are never probed:
//! probe results are only accepted for an enabled row at the revision that was probed.
#![allow(clippy::missing_errors_doc)]
use crate::error::{Result, StoreError};
use serde::Serialize;
use sqlx::sqlite::SqliteConnection;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct IntegrationRow {
    pub id: String,
    pub kind: String,
    pub enabled: i64,
    pub status: String,
    pub config_revision: i64,
    pub observed_version: Option<String>,
    pub error_code: Option<String>,
    pub last_probe_at: Option<i64>,
    pub capabilities_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IntegrationRepository;

impl IntegrationRepository {
    pub async fn list(&self, c: &mut SqliteConnection) -> Result<Vec<IntegrationRow>> {
        Ok(
            sqlx::query_as("SELECT id,kind,enabled,status,config_revision,observed_version,error_code,last_probe_at,capabilities_json,updated_at FROM integrations ORDER BY kind")
                .fetch_all(c)
                .await?,
        )
    }
    pub async fn get(&self, c: &mut SqliteConnection, kind: &str) -> Result<IntegrationRow> {
        sqlx::query_as("SELECT id,kind,enabled,status,config_revision,observed_version,error_code,last_probe_at,capabilities_json,updated_at FROM integrations WHERE id=?1")
            .bind(kind)
            .fetch_optional(c)
            .await?
            .ok_or_else(|| StoreError::NotFound("integration".into()))
    }
    /// Create a disabled row. Conflict when the kind already exists.
    pub async fn create(
        &self,
        c: &mut SqliteConnection,
        kind: &str,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query(
            "INSERT OR IGNORE INTO integrations(id,kind,created_at,updated_at) VALUES(?1,?1,?2,?2)",
        )
        .bind(kind)
        .bind(now)
        .execute(&mut *c)
        .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict("integration exists".into()));
        }
        self.get(c, kind).await
    }
    /// Enable (status becomes `unknown` until probed) or disable; every change bumps the revision,
    /// which fences any probe still in flight for the previous state.
    pub async fn set_enabled(
        &self,
        c: &mut SqliteConnection,
        kind: &str,
        enabled: bool,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query(
            "UPDATE integrations SET enabled=?2,status=?3,error_code=NULL,observed_version=NULL,
 config_revision=config_revision+1,updated_at=?4 WHERE id=?1",
        )
        .bind(kind)
        .bind(i64::from(enabled))
        .bind(if enabled { "unknown" } else { "disabled" })
        .bind(now)
        .execute(&mut *c)
        .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound("integration".into()));
        }
        self.get(c, kind).await
    }
    /// Store a probe result only for an enabled row still at `revision`.
    #[allow(clippy::too_many_arguments)]
    pub async fn record_probe(
        &self,
        c: &mut SqliteConnection,
        kind: &str,
        revision: i64,
        status: &str,
        version: Option<&str>,
        error: Option<&str>,
        capabilities_json: &str,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query(
            "UPDATE integrations SET status=?3,observed_version=?4,error_code=?5,capabilities_json=?6,
 last_probe_at=?7,updated_at=?7 WHERE id=?1 AND enabled=1 AND config_revision=?2",
        )
        .bind(kind)
        .bind(revision)
        .bind(status)
        .bind(version)
        .bind(error)
        .bind(capabilities_json)
        .bind(now)
        .execute(&mut *c)
        .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "integration changed or disabled".into(),
            ));
        }
        self.get(c, kind).await
    }
    pub async fn delete(&self, c: &mut SqliteConnection, kind: &str) -> Result<()> {
        let done = sqlx::query("DELETE FROM integrations WHERE id=?1")
            .bind(kind)
            .execute(c)
            .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound("integration".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    #[tokio::test]
    async fn disabled_rows_reject_probe_results_and_revisions_fence_stale_probes() {
        let dir = tempfile::tempdir().unwrap();
        let pool = StoreOptions {
            database_path: dir.path().join("t.sqlite"),
            ..StoreOptions::default()
        }
        .open()
        .await
        .unwrap();
        let mut c = pool.acquire().await.unwrap();
        let r = IntegrationRepository;
        let row = r.create(&mut c, "codex", 1).await.unwrap();
        assert_eq!((row.enabled, row.status.as_str()), (0, "disabled"));
        assert!(matches!(
            r.create(&mut c, "codex", 2).await,
            Err(StoreError::Conflict(_))
        ));
        // never enabled -> a probe result must not be recorded
        assert!(
            r.record_probe(&mut c, "codex", 1, "connected", None, None, "[]", 3)
                .await
                .is_err()
        );
        let on = r.set_enabled(&mut c, "codex", true, 4).await.unwrap();
        assert_eq!((on.status.as_str(), on.config_revision), ("unknown", 2));
        let ok = r
            .record_probe(
                &mut c,
                "codex",
                2,
                "connected",
                Some("1.0"),
                None,
                "[\"cli_available\"]",
                5,
            )
            .await
            .unwrap();
        assert_eq!(ok.status, "connected");
        // disable fences the in-flight probe of revision 2
        r.set_enabled(&mut c, "codex", false, 6).await.unwrap();
        assert!(
            r.record_probe(&mut c, "codex", 2, "connected", None, None, "[]", 7)
                .await
                .is_err()
        );
        assert_eq!(r.get(&mut c, "codex").await.unwrap().status, "disabled");
        r.delete(&mut c, "codex").await.unwrap();
        assert!(matches!(
            r.get(&mut c, "codex").await,
            Err(StoreError::NotFound(_))
        ));
    }
}
