//! Durable key/value settings with optimistic-concurrency revisions.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

/// A stored setting row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// Setting key (primary key).
    pub key: String,
    /// JSON-validated value payload.
    pub json_value: serde_json::Value,
    /// Monotonic revision used for compare-and-swap updates.
    pub revision: i64,
    /// Last update time in UTC integer milliseconds.
    pub updated_at: i64,
}

/// Repository for the `settings` table.
#[derive(Debug, Clone, Copy, Default)]
pub struct SettingsRepository;

impl SettingsRepository {
    /// Read a setting by key. Returns `Err(NotFound)` when absent.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when the key is absent and a query
    /// error for storage failures.
    pub async fn get(&self, conn: &mut SqliteConnection, key: &str) -> Result<Setting> {
        let row = sqlx::query_as::<_, SettingRow>(
            "SELECT key, json_value, revision, updated_at FROM settings WHERE key = ?1",
        )
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("setting `{key}`")))?;
        Ok(row.into())
    }

    /// Upsert a setting. On insert the revision starts at 1; on update the
    /// revision is incremented from the provided expected revision (CAS).
    ///
    /// The value must be JSON-serializable; the database re-validates with
    /// `json_valid` for defense in depth.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] when `expected_revision` does not
    /// match the stored revision.
    pub async fn put(
        &self,
        conn: &mut SqliteConnection,
        key: &str,
        json_value: &serde_json::Value,
        expected_revision: Option<i64>,
        now_ms: i64,
    ) -> Result<Setting> {
        let existing = sqlx::query_scalar::<_, i64>("SELECT revision FROM settings WHERE key = ?1")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await?;

        let payload = serde_json::to_string(json_value)
            .map_err(|err| StoreError::Invalid(format!("setting `{key}` payload: {err}")))?;

        match existing {
            None => {
                if let Some(expected) = expected_revision
                    && expected != 0
                {
                    return Err(StoreError::Conflict(format!(
                        "setting `{key}` not present; cannot apply revision {expected}"
                    )));
                }
                sqlx::query(
                    "INSERT INTO settings (key, json_value, revision, updated_at)
                     VALUES (?1, ?2, ?3, ?4)",
                )
                .bind(key)
                .bind(payload)
                .bind(1_i64)
                .bind(now_ms)
                .execute(&mut *conn)
                .await?;
                Ok(Setting {
                    key: key.to_owned(),
                    json_value: json_value.clone(),
                    revision: 1,
                    updated_at: now_ms,
                })
            }
            Some(current) => {
                let expected = expected_revision.unwrap_or(current);
                if expected != current {
                    return Err(StoreError::Conflict(format!(
                        "setting `{key}` revision mismatch: expected {expected}, current {current}"
                    )));
                }
                let next = current + 1;
                let result = sqlx::query(
                    "UPDATE settings SET json_value = ?2, revision = ?3, updated_at = ?4
                     WHERE key = ?1 AND revision = ?5",
                )
                .bind(key)
                .bind(payload)
                .bind(next)
                .bind(now_ms)
                .bind(current)
                .execute(&mut *conn)
                .await?;
                if result.rows_affected() == 0 {
                    return Err(StoreError::Conflict(format!(
                        "setting `{key}` revision mismatch during update"
                    )));
                }
                Ok(Setting {
                    key: key.to_owned(),
                    json_value: json_value.clone(),
                    revision: next,
                    updated_at: now_ms,
                })
            }
        }
    }

    /// Remove a setting. Returns `false` when the key did not exist.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn delete(&self, conn: &mut SqliteConnection, key: &str) -> Result<bool> {
        let result = sqlx::query("DELETE FROM settings WHERE key = ?1")
            .bind(key)
            .execute(&mut *conn)
            .await?;
        Ok(result.rows_affected() > 0)
    }
}

/// Raw row shape used for decoding without sqlx `FromRow` derive ordering
/// surprises (sqlite column order is stable here).
#[derive(Debug, Clone, sqlx::FromRow)]
struct SettingRow {
    key: String,
    json_value: String,
    revision: i64,
    updated_at: i64,
}

impl From<SettingRow> for Setting {
    fn from(row: SettingRow) -> Self {
        let json_value = serde_json::from_str(&row.json_value).unwrap_or(serde_json::Value::Null);
        Self {
            key: row.key,
            json_value,
            revision: row.revision,
            updated_at: row.updated_at,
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

    #[tokio::test]
    async fn settings_upsert_cas_and_delete() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = SettingsRepository;
        let now = 1_700_000_000_000;

        let value = serde_json::json!({"theme": "dark"});
        let created = repo
            .put(&mut conn, "theme", &value, Some(0), now)
            .await
            .expect("insert");
        assert_eq!(created.revision, 1);

        let read = repo.get(&mut conn, "theme").await.expect("read");
        assert_eq!(read.json_value, value);

        // CAS conflict: expected stale revision (current is 1).
        let err = repo
            .put(
                &mut conn,
                "theme",
                &serde_json::json!({"theme": "light"}),
                Some(99),
                now + 1,
            )
            .await
            .expect_err("stale revision must conflict");
        assert!(matches!(err, StoreError::Conflict(_)));
        // Also inserting a fresh key with a non-zero expected revision conflicts.
        let err2 = repo
            .put(
                &mut conn,
                "fresh",
                &serde_json::json!({"v": 1}),
                Some(7),
                now + 1,
            )
            .await
            .expect_err("insert with non-zero expected revision must conflict");
        assert!(matches!(err2, StoreError::Conflict(_)));
        // Correct CAS increment with the real current revision.
        let updated = repo
            .put(
                &mut conn,
                "theme",
                &serde_json::json!({"theme": "light"}),
                Some(1),
                now + 1,
            )
            .await
            .expect("update");
        assert_eq!(updated.revision, 2);

        assert!(repo.delete(&mut conn, "theme").await.expect("delete"));
        assert!(matches!(
            repo.get(&mut conn, "theme").await,
            Err(StoreError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn absent_setting_is_not_found() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = SettingsRepository;
        assert!(matches!(
            repo.get(&mut conn, "missing").await,
            Err(StoreError::NotFound(_))
        ));
    }
}
