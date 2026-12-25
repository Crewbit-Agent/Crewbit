//! Local credential vault (T20): XChaCha20-Poly1305 with a random 24-byte nonce per write.
//!
//! * The 32-byte master key lives in a separate file (hex, mode 0600), never in SQLite.
//! * Rows hold `format(1) || ciphertext+tag` and the nonce; the AEAD associated data binds the
//!   ciphertext to its secret id and row version, so rows cannot be swapped or rolled back.
//! * A missing/invalid/too-permissive key file fails closed. A key is generated only when the vault is
//!   empty; if encrypted credentials already exist a missing key is an error, never a silent replacement.
//! * Losing the key file makes stored credentials unrecoverable (back it up separately from the database).
#![allow(clippy::missing_errors_doc)]
use crate::error::{Result, StoreError};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::rngs::OsRng;
use rand_core::TryRngCore;
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqliteConnection;
use std::io::Write;
use std::path::Path;

const FORMAT_V1: u8 = 1;
const KEY_VERSION: &str = "1";
const NONCE_LEN: usize = 24;
/// Largest credential accepted (API keys and tokens are far smaller).
pub const MAX_SECRET_BYTES: usize = 4096;

pub struct MasterKey([u8; 32]);
impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(<redacted>)")
    }
}
fn crypto(msg: &str) -> StoreError {
    StoreError::Crypto(msg.into())
}
impl MasterKey {
    /// Read an existing key file; it must be a regular file, owner-only on Unix, 64 hex characters.
    pub fn load(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(path).map_err(|_| crypto("master key unavailable"))?;
            if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 {
                return Err(crypto("master key file must be a regular owner-only file"));
            }
        }
        let text = std::fs::read_to_string(path).map_err(|_| crypto("master key unreadable"))?;
        let text = text.trim();
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(crypto("master key file is invalid"));
        }
        let mut key = [0u8; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16)
                .map_err(|_| crypto("master key file is invalid"))?;
        }
        Ok(Self(key))
    }
    /// Create a new random key file (exclusive create, mode 0600). Fails if the file exists.
    pub fn create(path: &Path) -> Result<Self> {
        let mut key = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut key)
            .map_err(|_| crypto("os rng failed"))?;
        let hex = hex_encode(&key);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(path)
            .map_err(|_| crypto("master key cannot be created"))?;
        file.write_all(hex.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|_| crypto("master key cannot be written"))?;
        Ok(Self(key))
    }
    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&self.0).into())
    }
}

fn aad(id: &str, version: i64) -> Vec<u8> {
    let mut a = vec![FORMAT_V1];
    a.extend_from_slice(id.as_bytes());
    a.push(0);
    a.extend_from_slice(&version.to_be_bytes());
    a
}
/// Non-reversible display fingerprint (first 8 hex of SHA-256 over the secret); the only thing ever shown.
#[must_use]
pub fn fingerprint(secret: &str) -> String {
    hex_encode(&Sha256::digest(secret.as_bytes())[..4])
}
fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct VaultRepository;

impl VaultRepository {
    /// True when any encrypted credential exists.
    pub async fn has_secrets(&self, c: &mut SqliteConnection) -> Result<bool> {
        Ok(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM secret_refs")
                .fetch_one(c)
                .await?
                > 0,
        )
    }
    /// Resolve the key: load it if present; create it only while the vault is empty.
    pub async fn key(&self, c: &mut SqliteConnection, path: &Path) -> Result<MasterKey> {
        if path.exists() {
            return MasterKey::load(path);
        }
        if self.has_secrets(c).await? {
            return Err(crypto(
                "master key missing while encrypted credentials exist",
            ));
        }
        MasterKey::create(path)
    }
    /// Insert a new secret (revision 1).
    pub async fn put(
        &self,
        c: &mut SqliteConnection,
        key: &MasterKey,
        id: &str,
        kind: &str,
        secret: &str,
        now: i64,
    ) -> Result<()> {
        if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
            return Err(StoreError::Invalid("secret length".into()));
        }
        let (blob, nonce) = seal(key, id, 1, secret)?;
        sqlx::query("INSERT INTO secret_refs(id,kind,ciphertext,nonce,key_version,last_rotated_at,created_at,updated_at,row_version) VALUES(?1,?2,?3,?4,?5,?6,?6,?6,1)")
            .bind(id).bind(kind).bind(blob).bind(nonce.to_vec()).bind(KEY_VERSION).bind(now)
            .execute(c).await?;
        Ok(())
    }
    /// Replace/rotate a secret only if `expected` is still the current version (stale writers lose).
    pub async fn replace(
        &self,
        c: &mut SqliteConnection,
        key: &MasterKey,
        id: &str,
        expected: i64,
        secret: &str,
        now: i64,
    ) -> Result<i64> {
        if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
            return Err(StoreError::Invalid("secret length".into()));
        }
        let next = expected + 1;
        let (blob, nonce) = seal(key, id, next, secret)?;
        let done = sqlx::query("UPDATE secret_refs SET ciphertext=?3,nonce=?4,key_version=?5,last_rotated_at=?6,updated_at=?6,row_version=?2 WHERE id=?1 AND row_version=?7")
            .bind(id).bind(next).bind(blob).bind(nonce.to_vec()).bind(KEY_VERSION).bind(now).bind(expected)
            .execute(c).await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Conflict("secret changed".into()));
        }
        Ok(next)
    }
    pub async fn version(&self, c: &mut SqliteConnection, id: &str) -> Result<i64> {
        sqlx::query_scalar("SELECT row_version FROM secret_refs WHERE id=?1")
            .bind(id)
            .fetch_optional(c)
            .await?
            .ok_or_else(|| StoreError::NotFound("secret".into()))
    }
    /// Decrypt for internal use only (probe clients). Never exposed by any route.
    pub async fn open(
        &self,
        c: &mut SqliteConnection,
        key: &MasterKey,
        id: &str,
    ) -> Result<String> {
        let (blob, nonce, version): (Vec<u8>, Vec<u8>, i64) =
            sqlx::query_as("SELECT ciphertext,nonce,row_version FROM secret_refs WHERE id=?1")
                .bind(id)
                .fetch_optional(c)
                .await?
                .ok_or_else(|| StoreError::NotFound("secret".into()))?;
        if blob.first() != Some(&FORMAT_V1) || nonce.len() != NONCE_LEN {
            return Err(crypto("unsupported credential format"));
        }
        let nonce = XNonce::try_from(nonce.as_slice())
            .map_err(|_| crypto("unsupported credential format"))?;
        let plain = key
            .cipher()
            .decrypt(
                &nonce,
                Payload {
                    msg: &blob[1..],
                    aad: &aad(id, version),
                },
            )
            .map_err(|_| crypto("credential cannot be decrypted"))?;
        String::from_utf8(plain).map_err(|_| crypto("credential cannot be decrypted"))
    }
    pub async fn delete(&self, c: &mut SqliteConnection, id: &str) -> Result<()> {
        sqlx::query("DELETE FROM secret_refs WHERE id=?1")
            .bind(id)
            .execute(c)
            .await?;
        Ok(())
    }
}

fn seal(
    key: &MasterKey,
    id: &str,
    version: i64,
    secret: &str,
) -> Result<(Vec<u8>, [u8; NONCE_LEN])> {
    let mut nonce = [0u8; NONCE_LEN];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| crypto("os rng failed"))?;
    let ct = key
        .cipher()
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: secret.as_bytes(),
                aad: &aad(id, version),
            },
        )
        .map_err(|_| crypto("encryption failed"))?;
    let mut blob = Vec::with_capacity(ct.len() + 1);
    blob.push(FORMAT_V1);
    blob.extend_from_slice(&ct);
    Ok((blob, nonce))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::StoreOptions;

    async fn pool(dir: &Path) -> sqlx::SqlitePool {
        StoreOptions {
            database_path: dir.join("v.sqlite"),
            ..StoreOptions::default()
        }
        .open()
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn round_trip_rotation_staleness_tamper_and_missing_key() {
        let dir = tempfile::tempdir().unwrap();
        let pool = pool(dir.path()).await;
        let mut c = pool.acquire().await.unwrap();
        let keyfile = dir.path().join("master");
        let v = VaultRepository;
        let key = v.key(&mut c, &keyfile).await.unwrap(); // empty vault: key is created
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&keyfile).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        v.put(&mut c, &key, "s1", "api_key", "sk-test-123", 1)
            .await
            .unwrap();
        // plaintext never reaches the database
        let raw: Vec<u8> = sqlx::query_scalar("SELECT ciphertext FROM secret_refs WHERE id='s1'")
            .fetch_one(&mut *c)
            .await
            .unwrap();
        assert!(!raw.windows(11).any(|w| w == b"sk-test-123"));
        assert_eq!(v.open(&mut c, &key, "s1").await.unwrap(), "sk-test-123");
        // rotation: nonce changes, stale writer loses
        let before: Vec<u8> = sqlx::query_scalar("SELECT nonce FROM secret_refs WHERE id='s1'")
            .fetch_one(&mut *c)
            .await
            .unwrap();
        assert_eq!(
            v.replace(&mut c, &key, "s1", 1, "sk-test-456", 2)
                .await
                .unwrap(),
            2
        );
        let after: Vec<u8> = sqlx::query_scalar("SELECT nonce FROM secret_refs WHERE id='s1'")
            .fetch_one(&mut *c)
            .await
            .unwrap();
        assert_ne!(before, after);
        assert!(matches!(
            v.replace(&mut c, &key, "s1", 1, "stale", 3).await,
            Err(StoreError::Conflict(_))
        ));
        assert_eq!(v.open(&mut c, &key, "s1").await.unwrap(), "sk-test-456");
        // ciphertext swapped between ids / rolled back does not decrypt
        v.put(&mut c, &key, "s2", "api_key", "other", 4)
            .await
            .unwrap();
        sqlx::query("UPDATE secret_refs SET ciphertext=(SELECT ciphertext FROM secret_refs WHERE id='s2'),nonce=(SELECT nonce FROM secret_refs WHERE id='s2') WHERE id='s1'").execute(&mut *c).await.unwrap();
        assert!(v.open(&mut c, &key, "s1").await.is_err());
        // wrong key fails closed
        let other = MasterKey::create(&dir.path().join("other")).unwrap();
        assert!(v.open(&mut c, &other, "s2").await.is_err());
        // missing key with existing credentials is an error and nothing is regenerated
        std::fs::remove_file(&keyfile).unwrap();
        assert!(v.key(&mut c, &keyfile).await.is_err());
        assert!(!keyfile.exists());
        v.delete(&mut c, "s2").await.unwrap();
        assert!(matches!(
            v.version(&mut c, "s2").await,
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn key_file_validation_is_strict_and_debug_is_redacted() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("k");
        std::fs::write(&p, "not-hex").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(MasterKey::load(&p).is_err());
        let k = MasterKey::create(&dir.path().join("good")).unwrap();
        assert_eq!(format!("{k:?}"), "MasterKey(<redacted>)");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let q = dir.path().join("good");
            std::fs::set_permissions(&q, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(
                MasterKey::load(&q).is_err(),
                "group/world readable key is refused"
            );
        }
        assert!(
            MasterKey::create(&dir.path().join("good")).is_err(),
            "never overwrite an existing key"
        );
        assert_eq!(fingerprint("abc").len(), 8);
    }
}
