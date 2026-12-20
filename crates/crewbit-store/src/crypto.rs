//! Cryptography primitives for authentication.
//!
//! - Passwords are hashed with **Argon2id** (PHC string format) using a fresh
//!   CSPRNG salt every time. Hash parameters follow `SECURITY.md`
//!   (`m = 19_456 KiB`, `t = 2`, `p = 1`), which is also the `argon2` crate
//!   default. `KiB` is the Argon2 memory unit in kibibytes per the crate API.
//! - Session and CSRF tokens are 32-byte (256-bit) CSPRNG values. Only their
//!   SHA-256 digests are ever stored server-side; the raw token is shown to
//!   the client exactly once.
//! - All comparisons of stored digests are performed in constant time.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Argon2, Params};
use rand::rngs::OsRng;
use rand_core::TryRngCore;
use sha2::{Digest, Sha256};

use crate::error::{Result, StoreError};

/// Argon2id memory cost in KiB (SECURITY.md minimum proposal).
const ARGON2_M_COST: u32 = 19_456;
/// Argon2id iteration cost (SECURITY.md).
const ARGON2_T_COST: u32 = 2;
/// Argon2id parallelism (SECURITY.md).
const ARGON2_P_COST: u32 = 1;
/// Versioned Argon2 algorithm used (Argon2id, v19).
const ARGON2_VERSION: argon2::Version = argon2::Version::V0x13;

/// Minimum accepted password length (`SECURITY.md`: at least 15 chars).
pub const MIN_PASSWORD_LEN: usize = 15;
/// Upper bound on password bytes to prevent hashing `DoS` (`SECURITY.md`).
/// `KiB` notation elsewhere uses the same conventions.
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// Number of random bytes in a session or CSRF token (256-bit).
pub const TOKEN_BYTES: usize = 32;
/// Number of random bytes in an Argon2 salt.
const SALT_BYTES: usize = 16;

/// A freshly generated opaque session or CSRF token plus a stable fingerprint.
///
/// Only [`SessionToken::digest`] may be persisted; the raw token must never
/// leave the response cookie/body except at issuance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionToken {
    raw: String,
    digest: [u8; 32],
}

impl SessionToken {
    /// Generate a cryptographically secure 256-bit token encoded as hex.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Crypto`] when the OS CSPRNG fails.
    pub fn generate() -> Result<Self> {
        let mut bytes = [0u8; TOKEN_BYTES];
        OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|err| StoreError::Crypto(format!("os rng: {err}")))?;
        Ok(Self::from_bytes(bytes))
    }

    /// Deterministically derived 64-char lowercase hex token from raw bytes.
    fn from_bytes(bytes: [u8; TOKEN_BYTES]) -> Self {
        let raw: String = to_hex(&bytes);
        let digest = Sha256::digest(raw.as_bytes());
        let mut digest_bytes = [0u8; 32];
        digest_bytes.copy_from_slice(&digest);
        Self {
            raw,
            digest: digest_bytes,
        }
    }

    /// The raw token value sent to the client exactly once.
    #[must_use]
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// Stable SHA-256 digest persisted server-side.
    #[must_use]
    pub const fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Hex-encoded digest for storage in `TEXT` columns.
    #[must_use]
    pub fn digest_hex(&self) -> String {
        to_hex(&self.digest)
    }
}

/// Lowercase hex encoding for a byte slice.
///
/// Avoids `format!`-per-byte and is allocation-friendly for the small fixed
/// sizes used (token digests).
#[must_use]
pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Hash a candidate value with SHA-256, returning the lowercase hex digest.
///
/// Used to derive stable bucket keys for rate limiting and (for symmetry)
/// any server-side value that must not store the raw input.
#[must_use]
pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    to_hex(&digest)
}

/// Compare two byte slices in constant time for a given byte count, masking
/// length mismatches so a length difference alone does not short-circuit.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        // Still consume both inputs to keep the function constant-shape.
        let _ = a
            .iter()
            .zip(b.iter())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y));
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Hash a password with Argon2id in PHC string format.
///
/// A fresh CSPRNG salt is generated on every call. No plaintext password is
/// ever stored or logged.
///
/// # Errors
///
/// Returns [`StoreError::Crypto`] when hashing fails.
pub fn hash_password(password: &str) -> Result<String> {
    let params = Params::new(ARGON2_M_COST, ARGON2_T_COST, ARGON2_P_COST, None)
        .map_err(|err| StoreError::Crypto(format!("argon2 params: {err}")))?;
    let argon2 = Argon2::new(argon2::Algorithm::Argon2id, ARGON2_VERSION, params);

    let mut salt_bytes = [0u8; SALT_BYTES];
    OsRng
        .try_fill_bytes(&mut salt_bytes)
        .map_err(|err| StoreError::Crypto(format!("os rng: {err}")))?;
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|err| StoreError::Crypto(format!("salt encoding: {err}")))?;

    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| StoreError::Crypto(format!("argon2 hashing: {err}")))
}

/// Verify a password against a stored PHC hash.
///
/// Returns `false` (never an error) for a wrong password; malformed stored
/// hashes still fail closed with `false`.
#[must_use]
pub fn verify_password(password: &str, phc: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc) else {
        return false;
    };
    match Argon2::default().verify_password(password.as_bytes(), &parsed) {
        Ok(()) => true,
        Err(_) => false,
    }
}

/// Validate a new password against the `SECURITY.md` policy.
///
/// Rejects: fewer than [`MIN_PASSWORD_LEN`] characters, or more than
/// [`MAX_PASSWORD_BYTES`] UTF-8 bytes (to bound hashing cost). Passphrases and
/// Unicode are otherwise accepted; no composition rules are imposed. Password
/// strength (common/compromised lists) is evaluated separately by
/// [`is_rejected_default`].
///
/// # Errors
///
/// Returns [`StoreError::Invalid`] for a policy violation.
pub fn validate_password_strength(password: &str) -> Result<()> {
    let chars = password.chars().count();
    if chars < MIN_PASSWORD_LEN {
        return Err(StoreError::Invalid(format!(
            "password must be at least {MIN_PASSWORD_LEN} characters"
        )));
    }
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(StoreError::Invalid(format!(
            "password must not exceed {MAX_PASSWORD_BYTES} bytes"
        )));
    }
    Ok(())
}

/// Reject default and trivially common credentials. `Password123` (the
/// design's explicitly enabled first-run bootstrap token) must never be usable
/// as a production password.
///
/// The list is deliberately small and locale-independent; the greater defense
/// is the minimum length plus Argon2id cost. Yet the test suite must prove the
/// listed tokens are rejected.
#[must_use]
pub fn is_rejected_default(password: &str) -> bool {
    const REJECTED: &[&str] = &[
        "Password123",
        "password123",
        "password",
        "Passw0rd",
        "admin",
        "administrator",
        "letmein",
        "qwerty123",
    ];
    // Exact match on the known list, or a password that is a common default
    // with trailing digits appended (e.g. `Password123456`, `password12345`).
    if REJECTED.contains(&password) {
        return true;
    }
    let lower = password.to_ascii_lowercase();
    REJECTED.iter().any(|base| {
        lower.len() > base.len()
            && lower.starts_with(base)
            && lower[base.len()..].bytes().all(|b| b.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_phc_roundtrip_hashes_and_verifies() {
        let hash = hash_password("correct horse battery staple..").expect("hash");
        assert!(hash.starts_with("$argon2id$"), "PHC prefix: {hash}");
        assert!(verify_password("correct horse battery staple..", &hash));
        assert!(!verify_password("wrong-password-here", &hash));
    }

    #[test]
    fn hashes_are_unique_even_for_identical_passwords() {
        let a = hash_password("a-strong-passphrase-2026").expect("hash a");
        let b = hash_password("a-strong-passphrase-2026").expect("hash b");
        assert_ne!(a, b, "fresh salt must randomize output");
    }

    #[test]
    fn password_policy_enforces_min_and_max() {
        assert!(validate_password_strength("short-pass").is_err());
        // 15 chars exactly.
        assert!(validate_password_strength("123456789012345").is_ok());
        let huge = "a".repeat(MAX_PASSWORD_BYTES + 1);
        assert!(validate_password_strength(&huge).is_err());
        assert!(validate_password_strength(&"a".repeat(MAX_PASSWORD_BYTES)).is_ok());
        // Passphrases and Unicode are accepted.
        assert!(validate_password_strength("kucing melompat jauh sekali").is_ok());
    }

    #[test]
    fn rejected_default_tokens_are_flagged() {
        for bad in ["Password123", "password123", "letmein", "admin"] {
            assert!(is_rejected_default(bad), "{bad} must be rejected");
        }
        assert!(!is_rejected_default("a-unique-passphrase-2026"));
        // `Password123` exactly is rejected (production bootstrap excluded).
        assert!(is_rejected_default("Password123"));
        // Padded/trailing-digit variants of defaults are rejected too.
        assert!(is_rejected_default("Password123456"));
        assert!(is_rejected_default("password12345"));
        assert!(!is_rejected_default("Password123 with spaces and more"));
        assert!(!is_rejected_default("administrator-of-the-clearing"));
    }

    #[test]
    fn session_tokens_are_unique_and_digests_are_stable() {
        let a = SessionToken::generate().expect("token a");
        let b = SessionToken::generate().expect("token b");
        assert_ne!(a.raw(), b.raw());
        assert_ne!(a.digest_hex(), b.digest_hex());
        assert_eq!(a.raw().len(), TOKEN_BYTES * 2);
        assert_eq!(a.digest_hex().len(), 64);
        // Deterministic: digest is reproducible from the same raw value.
        let digest_again = sha256_hex(a.raw());
        assert_eq!(digest_again, a.digest_hex());
    }

    #[test]
    fn constant_time_eq_behaves_and_masks_length() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"abcdef", b"gfedcb"));
    }
}
