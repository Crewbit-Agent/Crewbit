//! Durable append-only event store with cursored replay for SSE.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

/// A durable event ready for SSE delivery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Monotonic sequence assigned by the database.
    pub sequence: i64,
    /// Event topic/type used for client filtering.
    pub topic: String,
    /// Optional project scope identifier.
    pub project_id: Option<String>,
    /// Entity identifier the event refers to.
    pub entity_id: String,
    /// Redacted payload (never contains secrets).
    pub redacted_payload: serde_json::Value,
    /// Occurrence time in UTC integer milliseconds.
    pub occurred_at: i64,
}

/// Repository for the durable `events` table.
#[derive(Debug, Clone, Copy, Default)]
pub struct EventsRepository;

impl EventsRepository {
    /// Append one event inside the caller's transaction/pool context.
    /// The event is durable only when the surrounding transaction commits.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures or invalid JSON payloads.
    #[allow(clippy::too_many_arguments)]
    pub async fn append(
        &self,
        conn: &mut SqliteConnection,
        topic: &str,
        project_id: Option<&str>,
        entity_id: &str,
        redacted_payload: &serde_json::Value,
        occurred_at: i64,
    ) -> Result<Event> {
        let payload = serde_json::to_string(redacted_payload)
            .map_err(|err| StoreError::Invalid(format!("event payload for {topic}: {err}")))?;
        let row: EventRow = sqlx::query_as(
            "INSERT INTO events (topic, project_id, entity_id, redacted_payload_json, occurred_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             RETURNING sequence, topic, project_id, entity_id, redacted_payload_json, occurred_at",
        )
        .bind(topic)
        .bind(project_id)
        .bind(entity_id)
        .bind(payload)
        .bind(occurred_at)
        .fetch_one(&mut *conn)
        .await?;
        Ok(row.into())
    }

    /// Append an audit event (access-restricted, append-only).
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures or invalid JSON.
    #[allow(clippy::too_many_arguments)]
    pub async fn append_audit(
        &self,
        conn: &mut SqliteConnection,
        actor_type: &str,
        actor_id: &str,
        scope: &str,
        action: &str,
        target: Option<&str>,
        result: &str,
        safe_diff: Option<&serde_json::Value>,
        request_id: &str,
        occurred_at: i64,
    ) -> Result<()> {
        let safe_diff = safe_diff
            .map(serde_json::to_string)
            .transpose()
            .map_err(|err| StoreError::Invalid(format!("audit diff: {err}")))?;
        sqlx::query(
            "INSERT INTO audit_events
                (id, actor_type, actor_id, scope, action, target, result, safe_diff_json, request_id, occurred_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(actor_type)
        .bind(actor_id)
        .bind(scope)
        .bind(action)
        .bind(target)
        .bind(result)
        .bind(safe_diff)
        .bind(request_id)
        .bind(occurred_at)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Replay events starting strictly after `after_sequence`, applying
    /// `topic` filtering, returning at most `limit` events. Subscribers use
    /// `after_sequence` as their `Last-Event-ID`.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn replay(
        &self,
        conn: &mut SqliteConnection,
        after_sequence: i64,
        topic: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Event>> {
        let limit = limit.clamp(1, 1000);
        // Two fully static query variants (topic filter present or absent) — no
        // user data is ever concatenated; `topic` and `limit` are bound.
        let rows = if topic.is_some() {
            sqlx::query_as::<_, EventRow>(
                "SELECT sequence, topic, project_id, entity_id, redacted_payload_json, occurred_at
                 FROM events WHERE sequence > ?1 AND topic = ?2
                 ORDER BY sequence ASC LIMIT ?3",
            )
            .bind(after_sequence)
            .bind(topic)
            .bind(limit)
            .fetch_all(&mut *conn)
            .await?
        } else {
            sqlx::query_as::<_, EventRow>(
                "SELECT sequence, topic, project_id, entity_id, redacted_payload_json, occurred_at
                 FROM events WHERE sequence > ?1
                 ORDER BY sequence ASC LIMIT ?2",
            )
            .bind(after_sequence)
            .bind(limit)
            .fetch_all(&mut *conn)
            .await?
        };

        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Latest durable sequence, useful for `Last-Event-ID` initialization.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn latest_sequence(&self, conn: &mut SqliteConnection) -> Result<i64> {
        let sequence: Option<i64> = sqlx::query_scalar("SELECT MAX(sequence) FROM events")
            .fetch_optional(&mut *conn)
            .await?;
        Ok(sequence.unwrap_or(0))
    }
}

/// Raw row shape for the `events` table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct EventRow {
    sequence: i64,
    topic: String,
    project_id: Option<String>,
    entity_id: String,
    redacted_payload_json: String,
    occurred_at: i64,
}

impl From<EventRow> for Event {
    fn from(row: EventRow) -> Self {
        let redacted_payload =
            serde_json::from_str(&row.redacted_payload_json).unwrap_or(serde_json::Value::Null);
        Self {
            sequence: row.sequence,
            topic: row.topic,
            project_id: row.project_id,
            entity_id: row.entity_id,
            redacted_payload,
            occurred_at: row.occurred_at,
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

    fn payload(value: &str) -> serde_json::Value {
        serde_json::json!({ "kind": "test", "value": value })
    }

    #[tokio::test]
    async fn append_and_replay_are_ordered_and_cursored() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = EventsRepository;
        let now = 1_700_000_000_000;

        for i in 0..5 {
            repo.append(
                &mut conn,
                "task.updated",
                Some("proj_a"),
                "task_1",
                &payload(&format!("v{i}")),
                now + i,
            )
            .await
            .expect("append");
        }
        repo.append(
            &mut conn,
            "project.created",
            Some("proj_b"),
            "proj_b",
            &payload("p"),
            now + 10,
        )
        .await
        .expect("append");

        // Cursor over task events only.
        let first = repo
            .replay(&mut conn, 0, Some("task.updated"), 2)
            .await
            .expect("replay");
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].sequence, 1);
        assert_eq!(first[1].sequence, 2);

        let next = repo
            .replay(&mut conn, first[1].sequence, Some("task.updated"), 100)
            .await
            .expect("replay");
        assert_eq!(next.len(), 3);
        assert_eq!(next[0].sequence, 3);
        assert_eq!(next[2].sequence, 5);

        // All-topic replay resumes after the full window.
        let all = repo.replay(&mut conn, 0, None, 100).await.expect("replay");
        assert_eq!(all.len(), 6);
        assert!(all.iter().all(|e| e.occurred_at >= now));

        assert_eq!(repo.latest_sequence(&mut conn).await.expect("latest"), 6);
    }

    #[tokio::test]
    async fn audit_events_are_append_only_rows() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = EventsRepository;
        let now = 1_700_000_000_000;
        repo.append_audit(
            &mut conn,
            "owner",
            "owner-1",
            "settings",
            "update",
            Some("theme"),
            "ok",
            Some(&serde_json::json!({"before": 1, "after": 2})),
            "req-1",
            now,
        )
        .await
        .expect("audit append");
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_events")
            .fetch_one(&mut *conn)
            .await
            .expect("count");
        assert_eq!(count, 1);
    }
}
