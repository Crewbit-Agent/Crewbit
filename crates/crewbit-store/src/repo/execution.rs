//! Durable execution queue primitives: leases, fencing, checkpoints, bounded
//! retries and replay-safe event deduplication.

use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;

use crate::error::{Result, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Paused,
}

impl JobState {
    fn from_db(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "paused" => Some(Self::Paused),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionJob {
    pub id: String,
    pub idempotency_key: String,
    pub kind: String,
    pub payload_json: serde_json::Value,
    pub state: JobState,
    pub attempts: i64,
    pub max_attempts: i64,
    pub next_attempt_at: Option<i64>,
    pub lease_owner: Option<String>,
    pub lease_expires_at: Option<i64>,
    pub fence: i64,
    pub checkpoint_json: serde_json::Value,
    pub deadline_at: Option<i64>,
    pub budget_units: Option<i64>,
    pub checkpoint_units: i64,
    /// Recorded token charges in millionths of `cost_currency`; unknown for incomplete or mixed costs.
    pub consumed_units: Option<i64>,
    pub cost_currency: Option<String>,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLease {
    pub id: String,
    pub idempotency_key: String,
    pub fence: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ExecutionRepository;

impl ExecutionRepository {
    /// Insert a job exactly once. Re-enqueueing the same idempotency key returns
    /// the original row and never schedules a duplicate side effect.
    ///
    /// # Errors
    /// Returns a query or validation error when the job cannot be persisted.
    #[allow(clippy::too_many_arguments)]
    pub async fn enqueue(
        &self,
        conn: &mut SqliteConnection,
        idempotency_key: &str,
        kind: &str,
        payload: &serde_json::Value,
        max_attempts: i64,
        deadline_at: Option<i64>,
        budget_units: Option<i64>,
        now_ms: i64,
    ) -> Result<ExecutionJob> {
        if !(1..=100).contains(&max_attempts) {
            return Err(StoreError::Invalid(
                "max_attempts must be between 1 and 100".to_owned(),
            ));
        }
        let payload = serde_json::to_string(payload)
            .map_err(|err| StoreError::Invalid(format!("job payload: {err}")))?;
        sqlx::query(
            "INSERT OR IGNORE INTO execution_jobs
             (id,idempotency_key,kind,payload_json,status,max_attempts,checkpoint_json,deadline_at,budget_units,created_at,updated_at)
             VALUES (?1,?2,?3,?4,'queued',?5,'{}',?6,?7,?8,?8)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(idempotency_key)
        .bind(kind)
        .bind(payload)
        .bind(max_attempts)
        .bind(deadline_at)
        .bind(budget_units)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        self.get_by_key(conn, idempotency_key).await
    }

    /// Bind a newly enqueued job inside the same enqueue transaction.
    /// Replays cannot reassign an existing binding or adopt a running job.
    /// # Errors
    /// Returns a conflict for a different scope or an already started unbound job.
    pub async fn bind_project(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        job_id: &str,
        project_id: &str,
    ) -> Result<()> {
        let result = sqlx::query(
            "UPDATE execution_jobs SET project_id=?2 WHERE id=?1 AND
            (project_id=?2 OR (project_id IS NULL AND status='queued' AND attempts=0))",
        )
        .bind(job_id)
        .bind(project_id)
        .execute(&mut **tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Conflict("job scope".into()));
        }
        Ok(())
    }

    /// Claim the oldest ready job. Expired leases are reclaimed with a new
    /// fence, so a worker that wakes after a crash cannot write any state.
    ///
    /// # Errors
    /// Returns a validation or query error when claiming cannot be completed.
    pub async fn claim_next(
        &self,
        conn: &mut SqliteConnection,
        kind: &str,
        owner: &str,
        now_ms: i64,
        lease_ms: i64,
    ) -> Result<Option<JobLease>> {
        if lease_ms <= 0 {
            return Err(StoreError::Invalid("lease_ms must be positive".to_owned()));
        }
        let candidate = sqlx::query_as::<_, (String, i64, String, i64)>(
            "SELECT id, fence, idempotency_key, attempts FROM execution_jobs
             WHERE kind = ?1 AND attempts < max_attempts
               AND (status = 'queued' OR (status = 'running' AND lease_expires_at <= ?2))
               AND (next_attempt_at IS NULL OR next_attempt_at <= ?2)
               AND (deadline_at IS NULL OR deadline_at > ?2)
             ORDER BY created_at ASC LIMIT 1",
        )
        .bind(kind)
        .bind(now_ms)
        .fetch_optional(&mut *conn)
        .await?;
        let Some((id, fence, operation_key, _attempts)) = candidate else {
            return Ok(None);
        };
        let updated = sqlx::query(
            "UPDATE execution_jobs SET status='running', lease_owner=?2,
             lease_expires_at=?3, fence=?4, attempts=attempts+1, updated_at=?5
             WHERE id=?1 AND attempts < max_attempts
             AND (status='queued' OR (status='running' AND lease_expires_at <= ?5))",
        )
        .bind(&id)
        .bind(owner)
        .bind(now_ms + lease_ms)
        .bind(fence + 1)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Ok(None);
        }
        Ok(Some(JobLease {
            id,
            idempotency_key: operation_key,
            fence: fence + 1,
        }))
    }

    /// # Errors
    /// Returns a conflict for a stale lease, a budget violation, or a query error.
    pub async fn checkpoint(
        &self,
        conn: &mut SqliteConnection,
        lease: &JobLease,
        checkpoint: &serde_json::Value,
        checkpoint_units: i64,
        now_ms: i64,
    ) -> Result<()> {
        if checkpoint_units < 0 {
            return Err(StoreError::Invalid(
                "checkpoint_units cannot be negative".to_owned(),
            ));
        }
        let checkpoint = serde_json::to_string(checkpoint)
            .map_err(|err| StoreError::Invalid(format!("checkpoint: {err}")))?;
        let updated = sqlx::query(
            "UPDATE execution_jobs SET checkpoint_json=?3, checkpoint_units=?4, updated_at=?5
             WHERE id=?1 AND fence=?2 AND status='running' AND lease_owner IS NOT NULL
             AND lease_expires_at > ?5
             AND (budget_units IS NULL OR ?4 <= budget_units)",
        )
        .bind(&lease.id)
        .bind(lease.fence)
        .bind(checkpoint)
        .bind(checkpoint_units)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "job lease is stale or budget exceeded".to_owned(),
            ));
        }
        Ok(())
    }

    /// # Errors
    /// Returns a conflict when the lease is no longer current.
    pub async fn complete(
        &self,
        conn: &mut SqliteConnection,
        lease: &JobLease,
        now_ms: i64,
    ) -> Result<()> {
        self.transition(conn, lease, "succeeded", None, None, now_ms)
            .await
    }

    /// Fail a job. Retry is bounded by `max_attempts` and the deadline; the
    /// caller supplies a backoff to keep provider failures from hot-looping.
    ///
    /// # Errors
    /// Returns a conflict for a stale lease or a query/validation error.
    pub async fn fail(
        &self,
        conn: &mut SqliteConnection,
        lease: &JobLease,
        error: &str,
        retryable: bool,
        backoff_ms: i64,
        now_ms: i64,
    ) -> Result<()> {
        if backoff_ms < 0 {
            return Err(StoreError::Invalid(
                "backoff_ms cannot be negative".to_owned(),
            ));
        }
        let updated = sqlx::query(
            "UPDATE execution_jobs SET status=CASE WHEN ?3=1 AND attempts < max_attempts
             AND (deadline_at IS NULL OR deadline_at > ?6) THEN 'queued' ELSE 'failed' END,
             next_attempt_at=CASE WHEN ?3=1 AND attempts < max_attempts
             AND (deadline_at IS NULL OR deadline_at > ?6) THEN ?6 + ?5 ELSE NULL END,
             lease_owner=NULL, lease_expires_at=NULL, last_error=?4, updated_at=?6
             WHERE id=?1 AND fence=?2 AND status='running' AND lease_expires_at > ?6",
        )
        .bind(&lease.id)
        .bind(lease.fence)
        .bind(i64::from(retryable))
        .bind(error)
        .bind(backoff_ms)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict("job lease is stale".to_owned()));
        }
        Ok(())
    }

    async fn transition(
        &self,
        conn: &mut SqliteConnection,
        lease: &JobLease,
        state: &str,
        _error: Option<&str>,
        _next: Option<i64>,
        now_ms: i64,
    ) -> Result<()> {
        let updated = sqlx::query("UPDATE execution_jobs SET status=?3, lease_owner=NULL, lease_expires_at=NULL, updated_at=?4 WHERE id=?1 AND fence=?2 AND status='running' AND lease_expires_at > ?4")
            .bind(&lease.id).bind(lease.fence).bind(state).bind(now_ms).execute(&mut *conn).await?;
        if updated.rows_affected() == 0 {
            return Err(StoreError::Conflict("job lease is stale".to_owned()));
        }
        Ok(())
    }

    /// Read a job by its idempotency key.
    ///
    /// # Errors
    /// Returns not-found when the key is unknown, or a query error.
    pub async fn get_by_key(&self, conn: &mut SqliteConnection, key: &str) -> Result<ExecutionJob> {
        let row: JobRow = sqlx::query_as("SELECT id,idempotency_key,kind,payload_json,status,attempts,max_attempts,next_attempt_at,lease_owner,lease_expires_at,fence,checkpoint_json,deadline_at,budget_units,checkpoint_units,consumed_units,cost_currency,last_error,created_at,updated_at FROM execution_jobs WHERE idempotency_key=?1")
            .bind(key).fetch_optional(&mut *conn).await?.ok_or_else(|| StoreError::NotFound(format!("job `{key}`")))?;
        Ok(row.into())
    }

    /// # Errors
    /// Returns a query error when the deduplication record cannot be written.
    /// Record an incoming webhook/event once. Duplicate delivery returns false.
    pub async fn record_event_once(
        &self,
        conn: &mut SqliteConnection,
        event_key: &str,
        job_id: Option<&str>,
        now_ms: i64,
    ) -> Result<bool> {
        let result = sqlx::query("INSERT OR IGNORE INTO execution_event_dedup(event_key,job_id,recorded_at) VALUES(?1,?2,?3)")
            .bind(event_key).bind(job_id).bind(now_ms).execute(&mut *conn).await?;
        Ok(result.rows_affected() == 1)
    }
}

#[derive(Debug, sqlx::FromRow)]
struct JobRow {
    id: String,
    idempotency_key: String,
    kind: String,
    payload_json: String,
    status: String,
    attempts: i64,
    max_attempts: i64,
    next_attempt_at: Option<i64>,
    lease_owner: Option<String>,
    lease_expires_at: Option<i64>,
    fence: i64,
    checkpoint_json: String,
    deadline_at: Option<i64>,
    budget_units: Option<i64>,
    checkpoint_units: i64,
    consumed_units: Option<i64>,
    cost_currency: Option<String>,
    last_error: Option<String>,
    created_at: i64,
    updated_at: i64,
}
impl From<JobRow> for ExecutionJob {
    fn from(r: JobRow) -> Self {
        Self {
            id: r.id,
            idempotency_key: r.idempotency_key,
            kind: r.kind,
            payload_json: serde_json::from_str(&r.payload_json).unwrap_or_default(),
            state: JobState::from_db(&r.status).unwrap_or(JobState::Failed),
            attempts: r.attempts,
            max_attempts: r.max_attempts,
            next_attempt_at: r.next_attempt_at,
            lease_owner: r.lease_owner,
            lease_expires_at: r.lease_expires_at,
            fence: r.fence,
            checkpoint_json: serde_json::from_str(&r.checkpoint_json).unwrap_or_default(),
            deadline_at: r.deadline_at,
            budget_units: r.budget_units,
            checkpoint_units: r.checkpoint_units,
            consumed_units: r.consumed_units,
            cost_currency: r.cost_currency,
            last_error: r.last_error,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = StoreOptions {
            database_path: dir.path().join("db.sqlite"),
            ..Default::default()
        }
        .open()
        .await
        .unwrap();
        (pool, dir)
    }

    #[tokio::test]
    async fn checkpoint_does_not_replace_billed_cost() {
        let (pool, _dir) = pool().await;
        let repo = ExecutionRepository;
        let mut tx = pool.begin().await.unwrap();
        for id in ["a", "b"] {
            sqlx::query("INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at)
                VALUES(?1,?1,?1,'active','ready',?1,'not_configured',1,1)")
                .bind(id).execute(&mut *tx).await.unwrap();
        }
        let job = repo
            .enqueue(
                &mut tx,
                "metered",
                "model",
                &serde_json::json!({}),
                2,
                None,
                Some(10),
                10,
            )
            .await
            .unwrap();
        assert_eq!(job.consumed_units, None);
        repo.bind_project(&mut tx, &job.id, "a").await.unwrap();
        assert!(repo.bind_project(&mut tx, &job.id, "b").await.is_err());
        tx.commit().await.unwrap();
        let mut c = pool.acquire().await.unwrap();
        let lease = repo
            .claim_next(&mut c, "model", "worker", 11, 100)
            .await
            .unwrap()
            .unwrap();
        for (id, cost, expected) in [
            ("a", Some(17), Some(17)),
            ("b", None, None),
            ("c", Some(2), None),
        ] {
            sqlx::query("INSERT INTO usage_events(provider,request_id,project_id,job_id,model,input_tokens,output_tokens,cost_micros,currency,pricing_source,occurred_at)
                VALUES('fixture',?1,'a',?2,'fixture',1,1,?3,?4,'provider',12)")
                .bind(id).bind(&job.id).bind(cost).bind(cost.map(|_|"USD")).execute(&mut *c).await.unwrap();
            repo.checkpoint(&mut c, &lease, &serde_json::json!({}), 7, 15)
                .await
                .unwrap();
            let saved = repo.get_by_key(&mut c, "metered").await.unwrap();
            assert_eq!(saved.consumed_units, expected);
            assert_eq!(saved.checkpoint_units, 7);
        }
        assert!(
            repo.checkpoint(&mut c, &lease, &serde_json::json!({}), 11, 16)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn restart_reclaims_expired_lease_and_fences_old_worker() {
        let (pool, _dir) = pool().await;
        let mut c = pool.acquire().await.unwrap();
        let repo = ExecutionRepository;
        repo.enqueue(
            &mut c,
            "job-1",
            "provider",
            &serde_json::json!({"x":1}),
            2,
            None,
            None,
            100,
        )
        .await
        .unwrap();
        let old = repo
            .claim_next(&mut c, "provider", "worker-a", 100, 10)
            .await
            .unwrap()
            .unwrap();
        assert!(
            repo.checkpoint(&mut c, &old, &serde_json::json!({"step":0}), 0, 110)
                .await
                .is_err()
        );
        let new = repo
            .claim_next(&mut c, "provider", "worker-b", 111, 10)
            .await
            .unwrap()
            .unwrap();
        assert!(new.fence > old.fence);
        assert!(
            repo.checkpoint(&mut c, &old, &serde_json::json!({"step":1}), 0, 112)
                .await
                .is_err()
        );
        repo.checkpoint(&mut c, &new, &serde_json::json!({"step":2}), 0, 112)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn retries_are_bounded_and_event_delivery_is_deduplicated() {
        let (pool, _dir) = pool().await;
        let mut c = pool.acquire().await.unwrap();
        let repo = ExecutionRepository;
        repo.enqueue(
            &mut c,
            "job-2",
            "provider",
            &serde_json::json!({}),
            2,
            None,
            None,
            100,
        )
        .await
        .unwrap();
        assert!(
            repo.record_event_once(&mut c, "evt-1", None, 100)
                .await
                .unwrap()
        );
        assert!(
            !repo
                .record_event_once(&mut c, "evt-1", None, 101)
                .await
                .unwrap()
        );
        let first = repo
            .claim_next(&mut c, "provider", "w", 100, 10)
            .await
            .unwrap()
            .unwrap();
        repo.fail(&mut c, &first, "temporary", true, 5, 101)
            .await
            .unwrap();
        let second = repo
            .claim_next(&mut c, "provider", "w", 106, 10)
            .await
            .unwrap()
            .unwrap();
        repo.fail(&mut c, &second, "terminal", true, 5, 107)
            .await
            .unwrap();
        assert!(
            repo.claim_next(&mut c, "provider", "w", 200, 10)
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            repo.get_by_key(&mut c, "job-2").await.unwrap().state,
            JobState::Failed
        );
    }
}
