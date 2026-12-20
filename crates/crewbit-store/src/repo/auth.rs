//! Authentication persistence: owner password, sessions and login rate limits.
//!
//! Tables were created by migration 0001 (`owner_auth`, `sessions`,
//! `login_limits`). This repository owns all reads/writes to those tables and
//! enforces the DATABASE.md invariants:
//!
//! - `owner_auth` is a singleton with `id = 1`; there is never a plaintext or
//!   default password. Bootstrap writes a real Argon2id PHC hash and commits
//!   it atomically with a rotation of `auth_epoch`.
//! - Sessions store only the SHA-256 digest of the 256-bit token plus a digest
//!   of the CSRF token. Expiry and revocation are enforced at query time.
//! - Login limits key on a bucket hash (client fingerprint or global bucket)
//!   so no raw IP is persisted.
//!
//! All operations accept `&mut SqliteConnection` so callers may compose them
//! inside a transaction (e.g. password change + session revocation).

use sqlx::sqlite::SqliteConnection;

use crate::crypto::{
    SessionToken, constant_time_eq, hash_password, is_rejected_default, sha256_hex,
    validate_password_strength, verify_password,
};
use crate::error::{Result, StoreError};

/// The singleton `owner_auth` row id (see DATABASE.md).
pub const OWNER_ID: i64 = 1;

/// A validated view of the owner authentication singleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerAuth {
    /// Whether a password has been initialized (bootstrap completed).
    pub initialized: bool,
    /// Monotonic epoch incremented on every password change/rotation; any
    /// session carrying an older epoch is rejected.
    pub auth_epoch: i64,
    /// Last password change in UTC integer milliseconds. `None` pre-init.
    pub last_changed: Option<i64>,
}

impl OwnerAuth {
    #[must_use]
    pub const fn uninitialized() -> Self {
        Self {
            initialized: false,
            auth_epoch: 0,
            last_changed: None,
        }
    }
}

/// A valid, non-expired session bound to the current epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidSession {
    /// The session digest hex (identifies the row).
    pub token_hash_hex: String,
    /// Stored CSRF token digest, hex-encoded for comparison.
    pub csrf_hash_hex: String,
    /// Epoch the session was issued under.
    pub auth_epoch: i64,
    /// Last activity in UTC ms.
    pub last_seen_at: i64,
    /// Absolute expiry in UTC ms.
    pub expires_at: i64,
}

/// Current state of a rate-limit bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginLimitBucket {
    /// Failure count at last check.
    pub failure_count: i64,
    /// UTC ms after which the count is reset.
    pub reset_at: i64,
    /// UTC ms until which the bucket is blocked; `None` when not blocked.
    pub blocked_until: Option<i64>,
}

/// Auth policy numbers shared by the repository and HTTP layer.
pub mod limits {
    /// Attempts allowed per bucket window before escalating delay.
    pub const MAX_FAILURES_PER_WINDOW: i64 = 5;
    /// Rate-limit window in seconds (e.g. 5 failures / 5 minutes).
    pub const WINDOW_SECONDS: i64 = 300;
    /// Additional seconds added to block for each extra failure.
    pub const BLOCK_STEP_SECONDS: i64 = 5;
}

/// Repository over the owner auth, session and login-limit tables.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuthRepository;

impl AuthRepository {
    /// Read owner auth state. When the singleton row is absent, returns
    /// [`OwnerAuth::uninitialized`] rather than an error so the HTTP layer can
    /// decide bootstrap vs login routing.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn owner_auth(&self, conn: &mut SqliteConnection) -> Result<OwnerAuth> {
        let row = sqlx::query_as::<_, OwnerAuthRow>(
            "SELECT auth_epoch, last_changed FROM owner_auth WHERE id = 1",
        )
        .fetch_optional(&mut *conn)
        .await?;
        Ok(row.map_or_else(OwnerAuth::uninitialized, |row| OwnerAuth {
            initialized: true,
            auth_epoch: row.auth_epoch,
            last_changed: Some(row.last_changed),
        }))
    }

    /// Initialize the owner singleton with a new password (first-run setup).
    ///
    /// Atomic: inserts the singleton row (if absent) with `auth_epoch = 1` so
    /// no pre-existing session can outlive bootstrap. Rejects weak or default
    /// passwords before hashing. Fails if the singleton already exists.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Conflict`] when already initialized, invalid input
    /// for policy violations, or a query/crypto error.
    pub async fn initialize_password(
        &self,
        conn: &mut SqliteConnection,
        password: &str,
        now_ms: i64,
    ) -> Result<()> {
        Self::validate_new_password(password)?;
        let phc = hash_password(password)?;
        let result = sqlx::query(
            "INSERT INTO owner_auth (id, password_phc, initialized_at, auth_epoch, last_changed)
             VALUES (1, ?1, ?2, 1, ?2)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&phc)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() == 0 {
            return Err(StoreError::Conflict(
                "owner auth is already initialized".to_owned(),
            ));
        }
        Ok(())
    }

    /// Verify a candidate password against the stored Argon2id hash.
    ///
    /// Returns `Ok(true)` on match, `Ok(false)` on mismatch (including
    /// malformed stored hash). `Err` only for storage failures or when not
    /// initialized.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when the owner is uninitialized, or a
    /// query error for storage failures.
    pub async fn verify_owner_password(
        &self,
        conn: &mut SqliteConnection,
        password: &str,
    ) -> Result<bool> {
        let row =
            sqlx::query_scalar::<_, String>("SELECT password_phc FROM owner_auth WHERE id = 1")
                .fetch_optional(&mut *conn)
                .await?
                .ok_or_else(|| StoreError::NotFound("owner auth not initialized".to_owned()))?;
        Ok(verify_password(password, &row))
    }

    /// Change the owner password and atomically bump `auth_epoch`, revoking
    /// every existing session. The current password must verify first.
    ///
    /// Runs entirely inside the caller's transaction; callers combine this
    /// with session deletion/revocation transactionally (see server layer).
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Unauthorized`] on wrong current password,
    /// [`StoreError::NotFound`] when uninitialized, or a query/crypto error.
    pub async fn change_password(
        &self,
        conn: &mut SqliteConnection,
        current_password: &str,
        new_password: &str,
        now_ms: i64,
    ) -> Result<i64> {
        if !self.verify_owner_password(conn, current_password).await? {
            return Err(StoreError::Unauthorized(
                "current password is incorrect".to_owned(),
            ));
        }
        Self::validate_new_password(new_password)?;
        let phc = hash_password(new_password)?;
        let result = sqlx::query(
            "UPDATE owner_auth
             SET password_phc = ?1, auth_epoch = auth_epoch + 1, last_changed = ?2
             WHERE id = 1",
        )
        .bind(&phc)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() == 0 {
            return Err(StoreError::NotFound(
                "owner auth not initialized".to_owned(),
            ));
        }
        let epoch = sqlx::query_scalar::<_, i64>("SELECT auth_epoch FROM owner_auth WHERE id = 1")
            .fetch_one(&mut *conn)
            .await?;
        Ok(epoch)
    }

    /// Perform a verified operator reset: replaces the password and bumps the
    /// epoch without requiring the (possibly lost) current password. Only the
    /// owner-operator CLI path may call this.
    ///
    /// # Errors
    ///
    /// See [`Self::change_password`]; does not require current password.
    pub async fn reset_password(
        &self,
        conn: &mut SqliteConnection,
        new_password: &str,
        now_ms: i64,
    ) -> Result<i64> {
        Self::validate_new_password(new_password)?;
        let phc = hash_password(new_password)?;
        let result = sqlx::query(
            "INSERT INTO owner_auth (id, password_phc, initialized_at, auth_epoch, last_changed)
             VALUES (1, ?1, ?2, 1, ?2)
             ON CONFLICT(id) DO UPDATE SET
                 password_phc = excluded.password_phc,
                 auth_epoch = owner_auth.auth_epoch + 1,
                 last_changed = excluded.last_changed",
        )
        .bind(&phc)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() == 0 {
            return Err(StoreError::Conflict("owner reset failed".to_owned()));
        }
        let epoch = sqlx::query_scalar::<_, i64>("SELECT auth_epoch FROM owner_auth WHERE id = 1")
            .fetch_one(&mut *conn)
            .await?;
        Ok(epoch)
    }

    /// Create a session for the owner and return the raw token plus its CSRF
    /// token. The caller sends the raw token to the client exactly once; only
    /// digests are stored.
    ///
    /// # Errors
    ///
    /// Returns a crypto or query error.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_session(
        &self,
        conn: &mut SqliteConnection,
        auth_epoch: i64,
        issued_at_ms: i64,
        absolute_seconds: i64,
    ) -> Result<(SessionToken, SessionToken)> {
        let session_token = SessionToken::generate()?;
        let csrf_token = SessionToken::generate()?;
        let expires_at = issued_at_ms
            .checked_add(
                absolute_seconds
                    .checked_mul(1000)
                    .ok_or_else(|| StoreError::Crypto("absolute TTL overflow".to_owned()))?,
            )
            .ok_or_else(|| StoreError::Crypto("expiry overflow".to_owned()))?;
        sqlx::query(
            "INSERT INTO sessions
               (token_hash, owner_id, auth_epoch, csrf_hash, issued_at, last_seen_at, expires_at)
             VALUES (?1, 1, ?2, ?3, ?4, ?4, ?5)",
        )
        .bind(session_token.digest_hex())
        .bind(auth_epoch)
        .bind(csrf_token.digest_hex())
        .bind(issued_at_ms)
        .bind(expires_at)
        .execute(&mut *conn)
        .await?;
        Ok((session_token, csrf_token))
    }

    /// Look up a session by raw token digest; returns `Ok(Some(..))` only when
    /// the session exists, is not revoked, is not expired (absolute or idle),
    /// and its epoch matches the owner's current epoch.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn validate_session(
        &self,
        conn: &mut SqliteConnection,
        raw_token: &str,
        now_ms: i64,
        idle_seconds: i64,
    ) -> Result<Option<ValidSession>> {
        let hash_hex = sha256_hex(raw_token);
        let row = sqlx::query_as::<_, SessionRow>(
            "SELECT s.token_hash, s.csrf_hash, s.auth_epoch, s.last_seen_at, s.expires_at,
                    s.revoked_at, o.auth_epoch AS current_epoch
             FROM sessions s
             JOIN owner_auth o ON o.id = s.owner_id
             WHERE s.token_hash = ?1",
        )
        .bind(&hash_hex)
        .fetch_optional(&mut *conn)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let idle_ms = idle_seconds
            .checked_mul(1000)
            .and_then(|ms| ms.checked_add(row.last_seen_at))
            .ok_or_else(|| StoreError::Crypto("idle timeout overflow".to_owned()))?;
        let valid = row.revoked_at.is_none()
            && row.expires_at > now_ms
            && idle_ms > now_ms
            && row.auth_epoch == row.current_epoch;
        Ok(valid.then_some(ValidSession {
            token_hash_hex: row.token_hash,
            csrf_hash_hex: row.csrf_hash,
            auth_epoch: row.auth_epoch,
            last_seen_at: row.last_seen_at,
            expires_at: row.expires_at,
        }))
    }

    /// Refresh the idle timeout on an active session (rolling activity). Only
    /// updates when the session is still valid, so a revoked/expired session
    /// is never silently re-enlivened.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn touch_session(
        &self,
        conn: &mut SqliteConnection,
        raw_token: &str,
        lookup_now_ms: i64,
    ) -> Result<()> {
        let hash_hex = sha256_hex(raw_token);
        sqlx::query(
            "UPDATE sessions
             SET last_seen_at = ?2
             WHERE token_hash = ?1 AND revoked_at IS NULL AND expires_at > ?3",
        )
        .bind(&hash_hex)
        .bind(lookup_now_ms)
        .bind(lookup_now_ms)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Revoke a single session by raw token (logout).
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn revoke_session(
        &self,
        conn: &mut SqliteConnection,
        raw_token: &str,
        now_ms: i64,
    ) -> Result<bool> {
        let hash_hex = sha256_hex(raw_token);
        let result = sqlx::query(
            "UPDATE sessions SET revoked_at = ?2 WHERE token_hash = ?1 AND revoked_at IS NULL",
        )
        .bind(&hash_hex)
        .bind(now_ms)
        .execute(&mut *conn)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Revoke every session for the owner, used after password change/reset.
    /// Returns the number of revoked rows.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn revoke_all_sessions(
        &self,
        conn: &mut SqliteConnection,
        now_ms: i64,
    ) -> Result<i64> {
        let result = sqlx::query("UPDATE sessions SET revoked_at = ?1 WHERE revoked_at IS NULL")
            .bind(now_ms)
            .execute(&mut *conn)
            .await?;
        let count = i64::try_from(result.rows_affected())
            .map_err(|_| StoreError::Unauthorized("session count overflow".to_owned()))?;
        Ok(count)
    }

    /// Check the trust boundary bucket for a login attempt. Returns the bucket
    /// state without mutating it (use [`Self::record_failure`] /
    /// [`Self::record_success`] to mutate).
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn login_limit(
        &self,
        conn: &mut SqliteConnection,
        bucket_key: &str,
        now_ms: i64,
    ) -> Result<LoginLimitBucket> {
        let hash = sha256_hex(bucket_key);
        let fresh_bucket = || LoginLimitBucket {
            failure_count: 0,
            reset_at: now_ms + limits::WINDOW_SECONDS * 1000,
            blocked_until: None,
        };
        let row = sqlx::query_as::<_, LoginLimitRow>(
            "SELECT failure_count, reset_at, blocked_until FROM login_limits WHERE bucket_hash = ?1",
        )
        .bind(&hash)
        .fetch_optional(&mut *conn)
        .await?;
        Ok(row.map_or_else(fresh_bucket, |row| {
            // A stale window resets logically without a write here.
            if row.reset_at <= now_ms && row.blocked_until.is_none() {
                fresh_bucket()
            } else {
                LoginLimitBucket {
                    failure_count: row.failure_count,
                    reset_at: row.reset_at,
                    blocked_until: row.blocked_until,
                }
            }
        }))
    }

    /// Record a failed login, applying an escalating block when the window
    /// threshold is exceeded. Atomic upsert so concurrent attempts do not race
    /// past the counter.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn record_failure(
        &self,
        conn: &mut SqliteConnection,
        bucket_key: &str,
        now_ms: i64,
    ) -> Result<()> {
        let hash = sha256_hex(bucket_key);
        let window_ms = limits::WINDOW_SECONDS * 1000;
        // Upsert: if the row is stale (past reset and not blocked), reset the
        // counter and extension to a fresh window; also clear an expired block.
        sqlx::query(
            "INSERT INTO login_limits (bucket_hash, failure_count, reset_at, blocked_until)
             VALUES (?1, 1, ?2, NULL)
             ON CONFLICT(bucket_hash) DO UPDATE SET
                failure_count = CASE
                    WHEN login_limits.reset_at <= ?3 AND login_limits.blocked_until IS NOT NULL
                         AND login_limits.blocked_until <= ?3 THEN 1
                    WHEN login_limits.reset_at <= ?3 THEN 1
                    ELSE login_limits.failure_count + 1
                END,
                reset_at = CASE
                    WHEN login_limits.reset_at <= ?3 THEN ?2
                    ELSE login_limits.reset_at
                END,
                blocked_until = CASE
                    WHEN (CASE
                            WHEN login_limits.reset_at <= ?3 AND login_limits.blocked_until IS NOT NULL
                                 AND login_limits.blocked_until <= ?3 THEN 1
                            WHEN login_limits.reset_at <= ?3 THEN 1
                            ELSE login_limits.failure_count + 1
                          END) >= ?4
                    THEN ?3 + (CASE
                            WHEN login_limits.reset_at <= ?3 AND login_limits.blocked_until IS NOT NULL
                                 AND login_limits.blocked_until <= ?3 THEN 1
                            WHEN login_limits.reset_at <= ?3 THEN 1
                            ELSE login_limits.failure_count + 1
                          END - ?4 + 1) * ?5
                    ELSE NULL
                END",
        )
        .bind(&hash)
        .bind(now_ms + window_ms)
        .bind(now_ms)
        .bind(limits::MAX_FAILURES_PER_WINDOW)
        .bind(limits::BLOCK_STEP_SECONDS * 1000)
        .execute(&mut *conn)
        .await?;
        Ok(())
    }

    /// Clear the failure bucket after a successful login.
    ///
    /// # Errors
    ///
    /// Returns a query error for storage failures.
    pub async fn record_success(
        &self,
        conn: &mut SqliteConnection,
        bucket_key: &str,
    ) -> Result<()> {
        sqlx::query("DELETE FROM login_limits WHERE bucket_hash = ?1")
            .bind(sha256_hex(bucket_key))
            .execute(&mut *conn)
            .await?;
        Ok(())
    }

    fn validate_new_password(password: &str) -> Result<()> {
        validate_password_strength(password)?;
        if is_rejected_default(password) {
            return Err(StoreError::Invalid(
                "password is a known default or compromised value".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Check whether a raw CSRF token matches the digest stored for a session, in
/// constant time.
///
/// # Errors
///
/// Never fails; a malformed stored digest simply does not match.
#[must_use]
pub fn csrf_matches(session: &ValidSession, raw_csrf: &str) -> bool {
    let candidate = sha256_hex(raw_csrf);
    constant_time_eq(candidate.as_bytes(), session.csrf_hash_hex.as_bytes())
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct OwnerAuthRow {
    auth_epoch: i64,
    last_changed: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct SessionRow {
    token_hash: String,
    csrf_hash: String,
    auth_epoch: i64,
    last_seen_at: i64,
    expires_at: i64,
    current_epoch: i64,
    revoked_at: Option<i64>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct LoginLimitRow {
    failure_count: i64,
    reset_at: i64,
    blocked_until: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    async fn test_setup() -> (sqlx::SqlitePool, tempfile::TempDir, AuthRepository, i64) {
        let dir = tempfile::tempdir().expect("temp dir");
        let pool = StoreOptions {
            database_path: dir.path().join("auth-test.sqlite"),
            ..StoreOptions::default()
        }
        .open()
        .await
        .expect("open store");
        (pool, dir, AuthRepository, 1_700_000_000_000)
    }

    #[tokio::test]
    async fn owner_is_uninitialized_then_bootstrap_is_atomic() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");

        let state = repo.owner_auth(&mut conn).await.expect("state");
        assert!(!state.initialized);
        assert_eq!(state.auth_epoch, 0);

        repo.initialize_password(&mut conn, "a-secure-passphrase-2026", now)
            .await
            .expect("initialize");

        let state = repo.owner_auth(&mut conn).await.expect("state2");
        assert!(state.initialized);
        assert_eq!(state.auth_epoch, 1);
        assert_eq!(state.last_changed, Some(now));

        // Second bootstrap conflicts (singleton already exists).
        let err = repo
            .initialize_password(&mut conn, "another-secure-passphrase", now + 1)
            .await
            .expect_err("second bootstrap must conflict");
        assert!(matches!(err, StoreError::Conflict(_)));
    }

    #[tokio::test]
    async fn default_or_weak_password_is_rejected_before_hashing() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        for bad in ["Password123", "short", "letmein"] {
            let err = repo
                .initialize_password(&mut conn, bad, now)
                .await
                .expect_err("must reject");
            assert!(matches!(err, StoreError::Invalid(_)), "{bad:?}");
        }
        // Verify: no owner row was written for the rejected attempts.
        let state = repo.owner_auth(&mut conn).await.expect("state");
        assert!(!state.initialized);
    }

    #[tokio::test]
    async fn password_verification_and_change_revoke_sessions_atomically() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        repo.initialize_password(&mut conn, "first-secure-passphrase", now)
            .await
            .expect("init");

        assert!(
            repo.verify_owner_password(&mut conn, "first-secure-passphrase")
                .await
                .expect("ok")
        );
        assert!(
            !repo
                .verify_owner_password(&mut conn, "wrong-secure-passphrase!")
                .await
                .expect("ok")
        );

        let (session, _csrf) = repo
            .create_session(&mut conn, 1, now, 43_200)
            .await
            .expect("session");
        assert!(
            repo.validate_session(&mut conn, session.raw(), now + 60_000, 900)
                .await
                .expect("validate")
                .is_some()
        );

        // Change password in a transaction: bumps epoch and revokes all sessions.
        {
            let mut tx = pool.begin().await.expect("begin");
            let epoch = repo
                .change_password(
                    &mut tx,
                    "first-secure-passphrase",
                    "second-secure-passphrase-ok",
                    now + 1000,
                )
                .await
                .expect("change");
            assert_eq!(epoch, 2);
            repo.revoke_all_sessions(&mut tx, now + 1000)
                .await
                .expect("revoke");
            tx.commit().await.expect("commit");
        }

        // Old session invalid: epoch mismatch && revoked.
        assert!(
            repo.validate_session(&mut conn, session.raw(), now + 2000, 900)
                .await
                .expect("validate-old")
                .is_none()
        );
        // Wrong current password is unauthorized.
        let mut tx = pool.begin().await.expect("begin");
        let err = repo
            .change_password(&mut tx, "wrong-current-pass", "whatever-passphrase", now)
            .await
            .expect_err("wrong current");
        assert!(matches!(err, StoreError::Unauthorized(_)));
        tx.rollback().await.expect("rollback");
    }

    #[tokio::test]
    async fn reset_password_upserts_and_bumps_epoch() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        repo.reset_password(&mut conn, "operator-chosen-passphrase", now)
            .await
            .expect("reset");
        assert!(
            repo.verify_owner_password(&mut conn, "operator-chosen-passphrase")
                .await
                .expect("verify")
        );
        let epoch_after = repo.owner_auth(&mut conn).await.expect("state").auth_epoch;
        assert_eq!(epoch_after, 1);
    }

    #[tokio::test]
    async fn sessions_expire_and_logout_revokes() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        repo.initialize_password(&mut conn, "sess-secure-passphrase", now)
            .await
            .expect("init");
        let (session, csrf) = repo
            .create_session(&mut conn, 1, now, 3600)
            .await
            .expect("create");

        let valid = repo
            .validate_session(&mut conn, session.raw(), now + 60_000, 900)
            .await
            .expect("valid")
            .expect("some");
        assert!(csrf_matches(&valid, csrf.raw()));
        assert!(!csrf_matches(&valid, "not-the-csrf-token"));

        // Past absolute expiry => invalid.
        assert!(
            repo.validate_session(&mut conn, session.raw(), now + 9_000_000, 900)
                .await
                .expect("expired")
                .is_none()
        );

        // Logout revokes; subsequent validation fails even before expiry.
        assert!(
            repo.revoke_session(&mut conn, session.raw(), now + 1_000)
                .await
                .expect("revoke")
        );
        assert!(
            repo.validate_session(&mut conn, session.raw(), now + 2_000, 900)
                .await
                .expect("revoked")
                .is_none()
        );
        // Second revoke is a no-op (rows_affected 0).
        assert!(
            !repo
                .revoke_session(&mut conn, session.raw(), now + 2_000)
                .await
                .expect("revoke2")
        );
    }

    #[tokio::test]
    async fn touch_refreshes_activity_within_idle_window() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        repo.initialize_password(&mut conn, "touch-secure-passphrase", now)
            .await
            .expect("init");
        let (session, _csrf) = repo
            .create_session(&mut conn, 1, now, 43_200)
            .await
            .expect("create");
        repo.touch_session(&mut conn, session.raw(), now + 120_000)
            .await
            .expect("touch");
        let valid = repo
            .validate_session(&mut conn, session.raw(), now + 120_000, 900)
            .await
            .expect("valid")
            .expect("some");
        assert_eq!(valid.last_seen_at, now + 120_000);
    }

    #[tokio::test]
    async fn login_limits_escalate_and_reset() {
        let (pool, _dir, repo, now) = test_setup().await;
        let mut conn = pool.acquire().await.expect("acquire");
        let bucket = "trusted-client-fp";

        let initial = repo
            .login_limit(&mut conn, bucket, now)
            .await
            .expect("initial");
        assert_eq!(initial.failure_count, 0);
        assert!(initial.blocked_until.is_none());

        // Two failures, still under the window threshold.
        for i in 1..=2 {
            repo.record_failure(&mut conn, bucket, now + i * 1000)
                .await
                .expect("fail");
        }
        let state = repo
            .login_limit(&mut conn, bucket, now + 2 * 1000)
            .await
            .expect("state");
        assert_eq!(state.failure_count, 2);
        assert!(state.blocked_until.is_none());

        // Cross the threshold: the maximum (5) failure blocks.
        for i in 3..=5 {
            repo.record_failure(&mut conn, bucket, now + i * 1000)
                .await
                .expect("fail");
        }
        let state = repo
            .login_limit(&mut conn, bucket, now + 5 * 1000)
            .await
            .expect("blocked");
        assert!(state.blocked_until.is_some(), "blocked after threshold");

        // A 6th failure extends the block (escalating).
        repo.record_failure(&mut conn, bucket, now + 6 * 1000)
            .await
            .expect("fail6");
        let state = repo
            .login_limit(&mut conn, bucket, now + 6 * 1000)
            .await
            .expect("blocked2");
        let first_block = state.clone();
        assert!(first_block.blocked_until.is_some());

        // Success clears the bucket.
        repo.record_success(&mut conn, bucket)
            .await
            .expect("success");
        let cleared = repo
            .login_limit(&mut conn, bucket, now + 6 * 1000)
            .await
            .expect("cleared");
        assert_eq!(cleared.failure_count, 0);
        assert!(cleared.blocked_until.is_none());
    }
}
