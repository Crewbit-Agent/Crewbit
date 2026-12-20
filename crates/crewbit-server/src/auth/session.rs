//! Session transport primitives: the owner cookie and CSRF token context.
//!
//! The cookie is a `__Host-` prefixed value so browsers pin it to the exact
//! origin with `Secure`, `HttpOnly` and `SameSite=Strict`. Raw tokens live
//! only in memory here; the store persists digests only.

use crewbit_store::repo::auth::ValidSession;

/// Idle timeout applied when refreshing from a validated store session.
type IdleSeconds = i64;

/// In-memory view of an authenticated owner session.
///
/// Holds the raw session and CSRF tokens for the current request (or a freshly
/// created session about to be set as a cookie) plus the idle window needed to
/// build cookie attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionContext {
    raw_token: String,
    csrf_hash_hex: String,
    /// Raw CSRF token only at issuance time (login/setup); `None` afterwards.
    csrf_raw: Option<String>,
    idle_seconds: IdleSeconds,
    auth_epoch: i64,
    expires_at: i64,
}

impl SessionContext {
    /// Build a context from freshly minted tokens at login/setup time.
    #[must_use]
    pub fn new(
        session_token: &crewbit_store::SessionToken,
        csrf_token: &crewbit_store::SessionToken,
        idle_seconds: IdleSeconds,
    ) -> Self {
        Self {
            raw_token: session_token.raw().to_owned(),
            csrf_hash_hex: crewbit_store::crypto::sha256_hex(csrf_token.raw()),
            csrf_raw: Some(csrf_token.raw().to_owned()),
            idle_seconds,
            auth_epoch: 0,
            expires_at: 0,
        }
    }

    /// Build a context from a store-validated session row.
    #[must_use]
    pub fn from_valid(session: ValidSession, raw_token: String) -> Self {
        Self {
            raw_token,
            csrf_hash_hex: session.csrf_hash_hex,
            csrf_raw: None,
            idle_seconds: 0,
            auth_epoch: session.auth_epoch,
            expires_at: session.expires_at,
        }
    }

    /// Raw session token; only ever used for the cookie value.
    #[must_use]
    pub fn raw_token(&self) -> &str {
        &self.raw_token
    }

    /// Raw CSRF token issued at login; empty for restored sessions because the
    /// server persists only its digest.
    ///
    /// # Panics
    ///
    /// Never panics; returns the stored issuance-time token only.
    #[must_use]
    pub fn csrf_token(&self) -> &str {
        self.csrf_raw.as_deref().unwrap_or("")
    }

    /// Session idle window in seconds, used for cookie `Max-Age`.
    #[must_use]
    pub const fn idle_seconds(&self) -> IdleSeconds {
        self.idle_seconds
    }

    /// Absolute expiry in UTC milliseconds (zero when unknown).
    #[must_use]
    pub const fn expires_at(&self) -> i64 {
        self.expires_at
    }

    /// Auth epoch this session is bound to (zero when freshly minted).
    #[must_use]
    pub const fn auth_epoch(&self) -> i64 {
        self.auth_epoch
    }

    /// View the backing validated session for CSRF comparison.
    #[must_use]
    pub fn as_valid(&self) -> ValidSession {
        ValidSession {
            token_hash_hex: crewbit_store::crypto::sha256_hex(&self.raw_token),
            csrf_hash_hex: self.csrf_hash_hex.clone(),
            auth_epoch: self.auth_epoch,
            last_seen_at: 0,
            expires_at: self.expires_at,
        }
    }
}
