//! Transactional outbox for durable external effects with idempotent keys.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

/// Outbox row state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxState {
    /// Ready to be claimed.
    Pending,
    /// Claimed by a worker (fenced by generation).
    Claimed,
    /// External effect confirmed; terminal.
    Done,
    /// Terminally failed (owner-visible).
    Failed,
    /// Cancelled before an external effect occurred.
    Cancelled,
}

impl OutboxState {
    /// Stable wire/DB representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Claimed => "claimed",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "claimed" => Some(Self::Claimed),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// An outbox entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEntry {
    /// Stable opaque identifier (`UUIDv4`).
    pub id: String,
    /// Unique operation key for idempotency.
    pub operation_key: String,
    /// Kind of external effect (e.g. `provision.repo`).
    pub kind: String,
    /// Redacted payload JSON (never raw secrets).
    pub payload_json: serde_json::Value,
    /// Current state.
    pub state: OutboxState,
    /// Attempt counter.
    pub attempts: i64,
    /// Earliest time (ms) a pending entry may be claimed.
    pub next_attempt_at: Option<i64>,
    /// Leasing worker identity.
    pub lease_owner: Option<String>,
    /// Fence generation guarding claims against stale workers.
    pub fence: i64,
    /// External correlation identifier, when one exists.
    pub external_id: Option<String>,
    /// Created time in UTC integer milliseconds.
    pub created_at: i64,
    /// Last update time in UTC integer milliseconds.
    pub updated_at: i64,
}

/// Outbox operation guard returned by [`OutboxRepository::claim`]; the
/// caller must eventually resolve it to `done`/`failed` through a matching
/// generation to invalidate the lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxGuard {
    /// Id of the claimed entry.
    pub id: String,
    /// Fence generation for the claim.
    pub fence: i64,
    /// Operation key preserved for reconciliation.
    pub operation_key: String,
}

/// Repository for the transactional outbox.
#[derive(Debug, Clone, Copy, Default)]
pub struct OutboxRepository;

impl OutboxRepository {
    /// Enqueue an outbox effect with a unique operation key. Inserting the
    /// same `operation_key` again is a no-op returning the existing entry
    /// (idempotent external-effect ledger).
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures or invalid JSON.
    pub async fn enqueue(
        &self,
        conn: &mut SqliteConnection,
        operation_key: &str,
        kind: &str,
        payload: &serde_json::Value,
        now_ms: i64,
    ) -> Result<OutboxEntry> {
        let payload_str = serde_json::to_string(payload)
            .map_err(|err| StoreError::Invalid(format!("outbox payload: {err}")))?;
        // Honour INSERT OR IGNORE for duplicate operation keys, then read back.
        sqlx::query(
            "INSERT OR IGNORE INTO outbox
                (id, operation_key, kind, payload_json, state, attempts, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'pending', 0, ?5, ?5)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(operation_key)
        .bind(kind)
        .bind(payload_str)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;

        let row: OutboxRow = sqlx::query_as(
            "SELECT id, operation_key, kind, payload_json, state, attempts,
                    next_attempt_at, lease_owner, fence, external_id, created_at, updated_at
             FROM outbox WHERE operation_key = ?1",
        )
        .bind(operation_key)
        .fetch_one(&mut *conn)
        .await?;
        Ok(row.into())
    }

    /// Atomically claim the entry with the lowest `next_attempt_at` among
    /// claimable rows for a target kind. The claim is guarded by a monotonically
    /// incremented fence; a stale worker using an old guard cannot resolve the
    /// claim. Returns `None` when no row is currently claimable.
    ///
    /// # Errors
    ///
    /// Returns a query error on storage failures.
    pub async fn claim_next(
        &self,
        conn: &mut SqliteConnection,
        kind: &str,
        owner: &str,
        now_ms: i64,
    ) -> Result<Option<OutboxGuard>> {
        let candidate = sqlx::query_as::<_, (String, i64)>(
            "SELECT id, fence FROM outbox
             WHERE state = 'pending' AND kind = ?1
               AND (next_attempt_at IS NULL OR next_attempt_at <= ?2)
             ORDER BY next_attempt_at NULLS FIRST, created_at ASC
             LIMIT 1",
        )
        .bind(kind)
        .bind(now_ms)
        .fetch_optional(&mut *conn)
        .await?;

        let Some((id, current_fence)) = candidate else {
            return Ok(None);
        };

        let next_fence = current_fence + 1;
        let updated = sqlx::query(
            "UPDATE outbox
             SET state = 'claimed', lease_owner = ?2, fence = ?3, attempts = attempts + 1, updated_at = ?4
             WHERE id = ?1 AND state = 'pending'",
        )
        .bind(&id)
        .bind(owner)
        .bind(next_fence)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;

        if updated.rows_affected() == 0 {
            return Ok(None);
        }

        let operation_key: String =
            sqlx::query_scalar("SELECT operation_key FROM outbox WHERE id = ?1")
                .bind(&id)
                .fetch_one(&mut *conn)
                .await?;

        Ok(Some(OutboxGuard {
            id,
            fence: next_fence,
            operation_key,
        }))
    }

    /// Resolve a claimed entry to `failed`/`done` using its guard generation.
    /// A stale/mismatched fence is rejected to fence prior work.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] when the fence does not match.
    pub async fn resolve(
        &self,
        conn: &mut SqliteConnection,
        guard: &OutboxGuard,
        final_state: OutboxState,
        now_ms: i64,
    ) -> Result<()> {
        if !matches!(final_state, OutboxState::Done | OutboxState::Failed) {
            return Err(StoreError::Invalid(
                "only done or failed are valid final outbox states".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE outbox
             SET state = ?3, lease_owner = NULL, updated_at = ?4
             WHERE id = ?1 AND fence = ?2 AND state = 'claimed'",
        )
        .bind(&guard.id)
        .bind(guard.fence)
        .bind(final_state.as_str())
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict(format!(
                "outbox {} claim stale; fence {} no longer valid",
                guard.operation_key, guard.fence
            )));
        }
        Ok(())
    }

    /// Read a single entry by operation key.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when absent.
    pub async fn get_by_key(
        &self,
        conn: &mut SqliteConnection,
        operation_key: &str,
    ) -> Result<OutboxEntry> {
        let row: OutboxRow = sqlx::query_as(
            "SELECT id, operation_key, kind, payload_json, state, attempts,
                    next_attempt_at, lease_owner, fence, external_id, created_at, updated_at
             FROM outbox WHERE operation_key = ?1",
        )
        .bind(operation_key)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| StoreError::NotFound(format!("outbox `{operation_key}`")))?;
        Ok(row.into())
    }
}

/// Raw row shape for the outbox table.
#[derive(Debug, Clone, sqlx::FromRow)]
struct OutboxRow {
    id: String,
    operation_key: String,
    kind: String,
    payload_json: String,
    state: String,
    attempts: i64,
    next_attempt_at: Option<i64>,
    lease_owner: Option<String>,
    fence: i64,
    external_id: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl From<OutboxRow> for OutboxEntry {
    fn from(row: OutboxRow) -> Self {
        let payload_json =
            serde_json::from_str(&row.payload_json).unwrap_or(serde_json::Value::Null);
        Self {
            id: row.id,
            operation_key: row.operation_key,
            kind: row.kind,
            payload_json,
            state: OutboxState::from_db(&row.state).unwrap_or(OutboxState::Failed),
            attempts: row.attempts,
            next_attempt_at: row.next_attempt_at,
            lease_owner: row.lease_owner,
            fence: row.fence,
            external_id: row.external_id,
            created_at: row.created_at,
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
    async fn enqueue_is_idempotent_by_operation_key() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = OutboxRepository;
        let now = 1_700_000_000_000;
        let payload = serde_json::json!({"path": "projects/p_1"});

        let first = repo
            .enqueue(
                &mut conn,
                "op-key-1",
                "provision.local_storage",
                &payload,
                now,
            )
            .await
            .expect("enqueue");
        let second = repo
            .enqueue(
                &mut conn,
                "op-key-1",
                "provision.local_storage",
                &payload,
                now,
            )
            .await
            .expect("enqueue duplicate is no-op");
        assert_eq!(first.id, second.id);
        assert_eq!(first.state, OutboxState::Pending);

        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM outbox WHERE operation_key = 'op-key-1'")
                .fetch_one(&mut *conn)
                .await
                .expect("count");
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn claim_and_resolve_require_matching_fence() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = OutboxRepository;
        let now = 1_700_000_000_000;

        repo.enqueue(
            &mut conn,
            "op-claim",
            "provision.repo",
            &serde_json::json!({}),
            now,
        )
        .await
        .expect("enqueue");

        let guard = repo
            .claim_next(&mut conn, "provision.repo", "worker-1", now)
            .await
            .expect("claim")
            .expect("guard");
        assert_eq!(guard.operation_key, "op-claim");
        assert_eq!(guard.fence, 1);

        // A second claim sees nothing pending.
        let again = repo
            .claim_next(&mut conn, "provision.repo", "worker-2", now)
            .await
            .expect("claim");
        assert!(again.is_none());

        // Stale guard is rejected.
        let stale = OutboxGuard {
            id: guard.id.clone(),
            fence: 0,
            operation_key: guard.operation_key.clone(),
        };
        assert!(matches!(
            repo.resolve(&mut conn, &stale, OutboxState::Done, now)
                .await,
            Err(StoreError::Conflict(_))
        ));

        // Correct fence resolves.
        repo.resolve(&mut conn, &guard, OutboxState::Done, now + 1)
            .await
            .expect("resolve");
        let entry = repo.get_by_key(&mut conn, "op-claim").await.expect("entry");
        assert_eq!(entry.state, OutboxState::Done);
        assert!(entry.lease_owner.is_none());
    }

    #[tokio::test]
    async fn different_kind_is_not_claimed() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let repo = OutboxRepository;
        let now = 1_700_000_000_000;
        repo.enqueue(
            &mut conn,
            "op-k1",
            "provision.repo",
            &serde_json::json!({}),
            now,
        )
        .await
        .expect("enqueue");
        let guard = repo
            .claim_next(&mut conn, "provision.branch", "worker-1", now)
            .await
            .expect("claim");
        assert!(guard.is_none());
    }
}
