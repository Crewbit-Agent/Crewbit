//! Optional integration instances (T20).
//!
//! Disabled integrations are never probed: probe results are only
//! stored for an enabled row at the revision that was probed, so configuration changes, disable and
//! reconnect fence any probe still in flight.
#![allow(clippy::missing_errors_doc, clippy::too_many_arguments)]
use crate::error::{Result, StoreError};
use serde::Serialize;
use sqlx::sqlite::SqliteConnection;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct IntegrationRow {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub config_json: String,
    pub secret_ref: Option<String>,
    pub enabled: i64,
    pub status: String,
    pub config_revision: i64,
    pub observed_version: Option<String>,
    pub error_code: Option<String>,
    pub last_probe_at: Option<i64>,
    pub capabilities_json: String,
    pub details_json: String,
    pub consecutive_failures: i64,
    pub next_retry_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct IntegrationRepository;

macro_rules! select {
    ($tail:literal) => {
        concat!("SELECT id,kind,name,config_json,secret_ref,enabled,status,config_revision,observed_version,error_code,last_probe_at,capabilities_json,details_json,consecutive_failures,next_retry_at,updated_at FROM integrations ", $tail)
    };
}

impl IntegrationRepository {
    pub async fn list(&self, c: &mut SqliteConnection) -> Result<Vec<IntegrationRow>> {
        Ok(sqlx::query_as(select!("ORDER BY kind,created_at,id"))
            .fetch_all(c)
            .await?)
    }
    pub async fn get(&self, c: &mut SqliteConnection, id: &str) -> Result<IntegrationRow> {
        sqlx::query_as(select!("WHERE id=?1"))
            .bind(id)
            .fetch_optional(c)
            .await?
            .ok_or_else(|| StoreError::NotFound("integration".into()))
    }
    pub async fn count_kind(&self, c: &mut SqliteConnection, kind: &str) -> Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT count(*) FROM integrations WHERE kind=?1")
                .bind(kind)
                .fetch_one(c)
                .await?,
        )
    }
    /// Create a disabled instance. Conflict on duplicate id.
    pub async fn create(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        kind: &str,
        name: &str,
        config_json: &str,
        secret_ref: Option<&str>,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query("INSERT OR IGNORE INTO integrations(id,kind,name,config_json,secret_ref,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)")
            .bind(id).bind(kind).bind(name).bind(config_json).bind(secret_ref).bind(now)
            .execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict("integration exists".into()));
        }
        self.get(c, id).await
    }
    /// Change name/config only at the expected revision; status falls back to unknown/disabled.
    pub async fn update_config(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        expected: i64,
        name: &str,
        config_json: &str,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query("UPDATE integrations SET name=?3,config_json=?4,status=CASE WHEN enabled=1 THEN 'unknown' ELSE 'disabled' END,error_code=NULL,observed_version=NULL,details_json=CASE WHEN json_type(details_json,'$.inference') IS NULL THEN '{}' ELSE json_object('inference',json(json_extract(details_json,'$.inference'))) END,capabilities_json='[]',consecutive_failures=0,next_retry_at=NULL,config_revision=config_revision+1,updated_at=?5 WHERE id=?1 AND config_revision=?2")
            .bind(id).bind(expected).bind(name).bind(config_json).bind(now)
            .execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            self.get(c, id).await?;
            return Err(StoreError::Conflict("integration changed".into()));
        }
        self.get(c, id).await
    }
    pub async fn set_secret_ref(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        secret_ref: Option<&str>,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query("UPDATE integrations SET secret_ref=?2,status=CASE WHEN enabled=1 THEN 'unknown' ELSE 'disabled' END,error_code=NULL,observed_version=NULL,details_json=CASE WHEN json_type(details_json,'$.inference') IS NULL THEN '{}' ELSE json_object('inference',json(json_extract(details_json,'$.inference'))) END,consecutive_failures=0,next_retry_at=NULL,config_revision=config_revision+1,updated_at=?3 WHERE id=?1")
            .bind(id).bind(secret_ref).bind(now).execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound("integration".into()));
        }
        self.get(c, id).await
    }
    /// Enable (status `unknown` until probed) or disable; every change bumps the revision.
    pub async fn set_enabled(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        enabled: bool,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query("UPDATE integrations SET enabled=?2,status=?3,error_code=NULL,observed_version=NULL,details_json=CASE WHEN json_type(details_json,'$.inference') IS NULL THEN '{}' ELSE json_object('inference',json(json_extract(details_json,'$.inference'))) END,capabilities_json='[]',consecutive_failures=0,next_retry_at=NULL,config_revision=config_revision+1,updated_at=?4 WHERE id=?1")
            .bind(id).bind(i64::from(enabled)).bind(if enabled { "unknown" } else { "disabled" }).bind(now)
            .execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::NotFound("integration".into()));
        }
        self.get(c, id).await
    }
    /// Start a new probe generation without touching the failure counters (so reconnect cannot dodge backoff).
    pub async fn restart(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        now: i64,
    ) -> Result<IntegrationRow> {
        let done = sqlx::query("UPDATE integrations SET status='unknown',error_code=NULL,config_revision=config_revision+1,updated_at=?2 WHERE id=?1 AND enabled=1")
            .bind(id).bind(now).execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict("integration disabled".into()));
        }
        self.get(c, id).await
    }
    /// Store a probe result only for an enabled row still at `revision`. Failures extend the retry window
    /// exponentially (`base_ms` · 2^(n-1), capped at `cap_ms`); success clears it.
    pub async fn record_probe(
        &self,
        c: &mut SqliteConnection,
        id: &str,
        revision: i64,
        status: &str,
        version: Option<&str>,
        error: Option<&str>,
        capabilities_json: &str,
        details_json: &str,
        backoff: (i64, i64),
        now: i64,
    ) -> Result<IntegrationRow> {
        let failed = error.is_some();
        let done = sqlx::query("UPDATE integrations SET status=?3,observed_version=?4,error_code=?5,capabilities_json=?6,details_json=?7,
 consecutive_failures=CASE WHEN ?8=1 THEN MIN(consecutive_failures+1,20) ELSE 0 END,
 next_retry_at=CASE WHEN ?8=1 THEN ?10 + MIN(?9 * (1 << MIN(consecutive_failures,12)), ?11) ELSE NULL END,
 last_probe_at=?10,updated_at=?10 WHERE id=?1 AND enabled=1 AND config_revision=?2")
            .bind(id).bind(revision).bind(status).bind(version).bind(error).bind(capabilities_json).bind(details_json)
            .bind(i64::from(failed)).bind(backoff.0).bind(now).bind(backoff.1)
            .execute(&mut *c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "integration changed or disabled".into(),
            ));
        }
        self.get(c, id).await
    }
    /// Delete the instance; returns its secret reference (the caller deletes the ciphertext).
    pub async fn delete(&self, c: &mut SqliteConnection, id: &str) -> Result<Option<String>> {
        let row = self.get(c, id).await?;
        sqlx::query("DELETE FROM integrations WHERE id=?1")
            .bind(id)
            .execute(c)
            .await?;
        Ok(row.secret_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn fencing_revisions_backoff_and_multiple_instances() {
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
        let a = r
            .create(
                &mut c,
                "int_a",
                "openai",
                "Local gateway",
                "{\"base_url\":\"http://127.0.0.1:1\"}",
                None,
                1,
            )
            .await
            .unwrap();
        r.create(&mut c, "int_b", "openai", "Second", "{}", None, 1)
            .await
            .unwrap(); // same kind, second instance
        assert_eq!(r.count_kind(&mut c, "openai").await.unwrap(), 2);
        assert!(matches!(
            r.create(&mut c, "int_a", "openai", "dup", "{}", None, 2)
                .await,
            Err(StoreError::Conflict(_))
        ));
        assert_eq!((a.enabled, a.status.as_str()), (0, "disabled"));
        // never enabled -> no probe result
        assert!(
            r.record_probe(
                &mut c,
                "int_a",
                1,
                "connected",
                None,
                None,
                "[]",
                "{}",
                (100, 1000),
                3
            )
            .await
            .is_err()
        );
        let on = r.set_enabled(&mut c, "int_a", true, 4).await.unwrap();
        assert_eq!((on.status.as_str(), on.config_revision), ("unknown", 2));
        // failures back off exponentially up to the cap
        let f1 = r
            .record_probe(
                &mut c,
                "int_a",
                2,
                "unavailable",
                None,
                Some("X"),
                "[]",
                "{}",
                (100, 1000),
                10,
            )
            .await
            .unwrap();
        assert_eq!((f1.consecutive_failures, f1.next_retry_at), (1, Some(110)));
        let f2 = r
            .record_probe(
                &mut c,
                "int_a",
                2,
                "unavailable",
                None,
                Some("X"),
                "[]",
                "{}",
                (100, 1000),
                20,
            )
            .await
            .unwrap();
        assert_eq!(f2.next_retry_at, Some(220));
        let f9 = {
            for t in 0..8 {
                r.record_probe(
                    &mut c,
                    "int_a",
                    2,
                    "unavailable",
                    None,
                    Some("X"),
                    "[]",
                    "{}",
                    (100, 1000),
                    30 + t,
                )
                .await
                .unwrap();
            }
            r.record_probe(
                &mut c,
                "int_a",
                2,
                "unavailable",
                None,
                Some("X"),
                "[]",
                "{}",
                (100, 1000),
                50,
            )
            .await
            .unwrap()
        };
        assert_eq!(f9.next_retry_at, Some(1050));
        let ok = r
            .record_probe(
                &mut c,
                "int_a",
                2,
                "connected",
                Some("1"),
                None,
                "[]",
                "{}",
                (100, 1000),
                60,
            )
            .await
            .unwrap();
        assert_eq!((ok.consecutive_failures, ok.next_retry_at), (0, None));
        // config change at a stale revision loses; a fresh one fences the in-flight probe
        assert!(matches!(
            r.update_config(&mut c, "int_a", 1, "x", "{}", 70).await,
            Err(StoreError::Conflict(_))
        ));
        let up = r
            .update_config(&mut c, "int_a", 2, "Renamed", "{}", 71)
            .await
            .unwrap();
        assert_eq!((up.status.as_str(), up.config_revision), ("unknown", 3));
        assert!(
            r.record_probe(
                &mut c,
                "int_a",
                2,
                "connected",
                None,
                None,
                "[]",
                "{}",
                (100, 1000),
                72
            )
            .await
            .is_err()
        );
        r.set_enabled(&mut c, "int_a", false, 80).await.unwrap();
        assert!(
            r.record_probe(
                &mut c,
                "int_a",
                4,
                "connected",
                None,
                None,
                "[]",
                "{}",
                (100, 1000),
                81
            )
            .await
            .is_err()
        );
        assert_eq!(r.delete(&mut c, "int_a").await.unwrap(), None);
        assert!(matches!(
            r.get(&mut c, "int_a").await,
            Err(StoreError::NotFound(_))
        ));
    }
}
