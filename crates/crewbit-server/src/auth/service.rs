//! Authentication service: session lifecycle, CSRF, bootstrap, change/reset.
//!
//! Combines the store [`AuthRepository`] with HTTP-facing behavior. It never
//! logs passwords, tokens, cookies or hashes; problems are returned as typed
//! errors mapped to stable `ErrorCode`s by the route layer.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use crewbit_core::{ErrorCode, FieldError, Problem};
use crewbit_store::repo::auth::csrf_matches;
use crewbit_store::{AuthRepository, StoreError};
use sqlx::Acquire;
use sqlx::SqlitePool;

use crate::auth::session::SessionContext;

/// The owner-only session cookie name (see SECURITY.md §2).
pub const SESSION_COOKIE: &str = "__Host-crewbit_session";
/// CSRF synchronizer token header checked on state-changing requests.
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Default rate-limit bucket for anonymous/logged-out failures.
const LOGIN_BUCKET: &str = "owner-login";

/// Current UTC time as integer milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Shared application state for authenticated routes.
#[derive(Debug, Clone)]
pub struct AuthState {
    pool: SqlitePool,
    session_idle_seconds: i64,
    session_absolute_seconds: i64,
    bootstrap_enabled: bool,
}

impl AuthState {
    /// Construct from a SQLite pool and validated session settings.
    #[must_use]
    pub const fn new(
        pool: SqlitePool,
        session_idle_seconds: i64,
        session_absolute_seconds: i64,
        bootstrap_enabled: bool,
    ) -> Self {
        Self {
            pool,
            session_idle_seconds,
            session_absolute_seconds,
            bootstrap_enabled,
        }
    }

    #[must_use]
    pub const fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    #[must_use]
    pub const fn idle_seconds(&self) -> i64 {
        self.session_idle_seconds
    }

    #[must_use]
    pub const fn absolute_seconds(&self) -> i64 {
        self.session_absolute_seconds
    }

    #[must_use]
    pub const fn bootstrap_enabled(&self) -> bool {
        self.bootstrap_enabled
    }

    /// Whether the owner password has been initialized.
    ///
    /// # Errors
    ///
    /// Returns `false` on storage failure (fail-closed for UI routing).
    pub async fn is_initialized(&self) -> bool {
        let Ok(mut conn) = self.pool.acquire().await else {
            return false;
        };
        let repo = AuthRepository;
        repo.owner_auth(&mut conn)
            .await
            .is_ok_and(|auth| auth.initialized)
    }
}

/// A problem response produced by the auth service layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthProblem {
    status: StatusCode,
    problem: Box<Problem>,
}

impl AuthProblem {
    #[must_use]
    pub fn new(code: ErrorCode, request_id: &str) -> Self {
        Self {
            status: code.status(),
            problem: Box::new(Problem::from_code(code, request_id)),
        }
    }

    #[must_use]
    pub fn with_retry_after(mut self, ms: u64) -> Self {
        self.problem = Box::new(self.problem.with_retry_after_ms(ms));
        self
    }

    #[must_use]
    pub fn with_field_errors(mut self, field_errors: Vec<FieldError>) -> Self {
        self.problem = Box::new(self.problem.with_field_errors(field_errors));
        self
    }

    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    #[must_use]
    pub fn into_problem(self) -> Problem {
        *self.problem
    }
}

/// Map a store error to a stable public problem. Never leaks internal detail
/// or secret material.
#[must_use]
pub const fn store_error_code(err: &StoreError) -> ErrorCode {
    match err {
        StoreError::NotFound(_) => ErrorCode::SetupRequired,
        StoreError::Conflict(_) => ErrorCode::Conflict,
        StoreError::Invalid(_) => ErrorCode::InvalidRequest,
        StoreError::Unauthorized(_) => ErrorCode::Unauthenticated,
        StoreError::Crypto(_)
        | StoreError::Config(_)
        | StoreError::Connect(_)
        | StoreError::Migrate { .. }
        | StoreError::Query(_) => ErrorCode::InternalError,
    }
}

/// Result of a login attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginOutcome {
    /// Success; carries the fresh session context to set as cookie.
    Authenticated(SessionContext),
    /// Failure due to wrong credentials (mapped to generic 401).
    InvalidCredentials,
    /// Failure because the rate-limit bucket is blocked; carries remaining ms.
    RateLimited(u64),
}

impl AuthState {
    /// Complete first-run setup: validate and store the owner password.
    ///
    /// Available only when bootstrap is enabled and the auth singleton has not
    /// been initialized; the route layer additionally guards the loopback-only
    /// transport before calling.
    ///
    /// # Errors
    ///
    /// Returns a problem mapping for storage/policy failures.
    pub async fn setup(&self, password: &str, request_id: &str) -> Result<(), AuthProblem> {
        if !self.bootstrap_enabled {
            return Err(AuthProblem::new(ErrorCode::Forbidden, request_id));
        }
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        let repo = AuthRepository;
        repo.initialize_password(&mut conn, password, now_ms())
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        Ok(())
    }

    /// Validate owner credentials and, on success, create a session.
    ///
    /// Always consumes a rate-limit check for the shared login bucket; on
    /// success the bucket is cleared.
    ///
    /// # Errors
    ///
    /// Returns a [`LoginOutcome`] for block/credential states (never leaks
    /// whether the owner exists); storage failures become `Err(problem)`.
    pub async fn login(
        &self,
        password: &str,
        request_id: &str,
    ) -> Result<LoginOutcome, AuthProblem> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        let repo = AuthRepository;

        // Global shared bucket enforces a hard cap on total attempts even with
        // varied client identities.
        let bucket = repo
            .login_limit(&mut conn, LOGIN_BUCKET, now_ms())
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        if let Some(blocked_until) = bucket.blocked_until {
            let remaining = blocked_until.saturating_sub(now_ms());
            let remaining = u64::try_from(remaining).unwrap_or(0);
            return Ok(LoginOutcome::RateLimited(remaining));
        }

        let auth = repo
            .owner_auth(&mut conn)
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        if !auth.initialized {
            return Err(AuthProblem::new(ErrorCode::SetupRequired, request_id));
        }

        let verified = repo
            .verify_owner_password(&mut conn, password)
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        if !verified {
            repo.record_failure(&mut conn, LOGIN_BUCKET, now_ms())
                .await
                .map_err(|err| Self::map_store_error(&err, request_id))?;
            return Ok(LoginOutcome::InvalidCredentials);
        }

        repo.record_success(&mut conn, LOGIN_BUCKET)
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;

        let (session_token, csrf_token) = repo
            .create_session(
                &mut conn,
                auth.auth_epoch,
                now_ms(),
                self.session_absolute_seconds,
            )
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        Ok(LoginOutcome::Authenticated(SessionContext::new(
            &session_token,
            &csrf_token,
            self.session_idle_seconds,
        )))
    }

    /// Validate the presented session; returns the validated context or a 401
    /// problem. Also refreshes the idle timeout (`touch`) when active.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorCode::Unauthenticated`] for missing/invalid sessions.
    pub async fn authenticate(
        &self,
        raw_token: &str,
        request_id: &str,
    ) -> Result<SessionContext, AuthProblem> {
        if raw_token.is_empty() {
            return Err(AuthProblem::new(ErrorCode::Unauthenticated, request_id));
        }
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        let repo = AuthRepository;
        let now = now_ms();
        let valid = repo
            .validate_session(&mut conn, raw_token, now, self.session_idle_seconds)
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        let Some(session) = valid else {
            return Err(AuthProblem::new(ErrorCode::Unauthenticated, request_id));
        };
        repo.touch_session(&mut conn, raw_token, now)
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        Ok(SessionContext::from_valid(session, raw_token.to_owned()))
    }

    /// Verify a CSRF synchronizer token against the active session.
    #[must_use]
    pub fn validate_csrf(session: &SessionContext, raw_csrf: &str) -> bool {
        csrf_matches(&session.as_valid(), raw_csrf)
    }

    /// Revoke the presented session (logout) and invalidate the client cookie.
    ///
    /// # Errors
    ///
    /// Returns a problem for storage failures.
    pub async fn logout(&self, raw_token: &str, request_id: &str) -> Result<(), AuthProblem> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        let repo = AuthRepository;
        repo.revoke_session(&mut conn, raw_token, now_ms())
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        Ok(())
    }

    /// Change the owner password and atomically revoke all sessions. The
    /// caller's current session is revoked too; the client must log in again.
    ///
    /// # Errors
    ///
    /// Returns a problem for wrong current password, policy violations, or
    /// storage failures.
    pub async fn change_password(
        &self,
        current_password: &str,
        new_password: &str,
        request_id: &str,
    ) -> Result<(), AuthProblem> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        let repo = AuthRepository;
        let mut tx = conn
            .begin()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        repo.change_password(&mut tx, current_password, new_password, now_ms())
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        repo.revoke_all_sessions(&mut tx, now_ms())
            .await
            .map_err(|err| Self::map_store_error(&err, request_id))?;
        tx.commit()
            .await
            .map_err(|_| AuthProblem::new(ErrorCode::InternalError, request_id))?;
        Ok(())
    }

    fn map_store_error(err: &StoreError, request_id: &str) -> AuthProblem {
        let code = store_error_code(err);
        AuthProblem::new(code, request_id)
    }
}

/// Convenience alias for the shared pointer used by axum routers.
pub type SharedAuthState = Arc<AuthState>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util;

    async fn setup_state() -> (SharedAuthState, tempfile::TempDir) {
        let (pool, dir) = test_util::test_pool().await;
        let state = AuthState::new(pool, 900, 43_200, true);
        (Arc::new(state), dir)
    }

    #[tokio::test]
    async fn setup_then_login_rejects_bad_password_and_issues_session() {
        let (state, _dir) = setup_state().await;
        let req = "req-setup-1";
        state
            .setup("a-strong-passphrase-2026", req)
            .await
            .expect("setup");
        assert!(matches!(
            state.setup("a-strong-passphrase-2026", req).await,
            Err(p) if p.status() == StatusCode::CONFLICT
        ));

        let outcome = state.login("wrong-passphrase", req).await.expect("login");
        assert_eq!(outcome, LoginOutcome::InvalidCredentials);

        let outcome = state
            .login("a-strong-passphrase-2026", req)
            .await
            .expect("login ok");
        let LoginOutcome::Authenticated(session) = outcome else {
            panic!("expected success");
        };
        assert_ne!(session.raw_token(), "");
        assert!(session.csrf_token().len() >= 32);
    }

    #[tokio::test]
    async fn login_before_setup_returns_setup_required() {
        let (state, _dir) = setup_state().await;
        let outcome = state.login("whatever-strong-passphrase", "req-1").await;
        assert!(matches!(
            outcome,
            Err(p) if p.status() == StatusCode::SERVICE_UNAVAILABLE
        ));
    }

    #[tokio::test]
    async fn authenticate_roundtrip_and_csrf_verification() {
        let (state, _dir) = setup_state().await;
        let req = "req-auth-1";
        state
            .setup("roundtrip-strong-passphrase", req)
            .await
            .expect("setup");
        let LoginOutcome::Authenticated(session) = state
            .login("roundtrip-strong-passphrase", req)
            .await
            .expect("login")
        else {
            panic!("login");
        };
        let ctx = state
            .authenticate(session.raw_token(), req)
            .await
            .expect("authenticate");
        assert!(AuthState::validate_csrf(&ctx, session.csrf_token()));
        // Wrong CSRF must not validate.
        assert!(!AuthState::validate_csrf(&ctx, "wrong-csrf-value"));

        // Expired/revoked token is rejected.
        state
            .logout(session.raw_token(), req)
            .await
            .expect("logout");
        assert!(matches!(
            state.authenticate(session.raw_token(), req).await,
            Err(p) if p.status() == StatusCode::UNAUTHORIZED
        ));
    }
}
