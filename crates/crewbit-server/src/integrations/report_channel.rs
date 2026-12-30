//! The notification channel a Crew Member's "Send reports via" points at (#216, Slice C), opened for one delivery.
//! It is the configured instance or nothing: there is no fallback to another channel.

use super::probe;
use super::{catalog, notify};
use crate::outbound;
use crewbit_store::IntegrationRepository;
use crewbit_store::vault::{MasterKey, VaultRepository};
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::Path;
use std::sync::Arc;

pub struct ReportChannel(probe::Input);

impl ReportChannel {
    pub fn kind(&self) -> &str {
        &self.0.kind
    }
    /// Bounded retry for transient failures; `Ok` only when the transport accepted the message.
    pub async fn send(&self, subject: &str, text: &str) -> Result<(), &'static str> {
        notify::deliver_with_retry(&self.0, subject, text).await
    }
}

/// The configured channel with its credential, or why it cannot be used right now (never another channel).
pub async fn open(
    pool: &SqlitePool,
    net: &Arc<outbound::Client>,
    key_file: &Path,
    id: &str,
) -> Result<ReportChannel, (String, &'static str)> {
    let gone = |kind: &str, code| (kind.to_owned(), code);
    let mut c = pool
        .acquire()
        .await
        .map_err(|_| gone("unknown", "INTERNAL"))?;
    let row = IntegrationRepository
        .get(&mut c, id)
        .await
        .map_err(|_| gone("unknown", "CHANNEL_REMOVED"))?;
    let kind = row.kind.clone();
    let Some(def) = catalog::find(&kind).filter(|d| d.kind == row.kind.as_str()) else {
        return Err(gone(&kind, "CHANNEL_UNSUPPORTED"));
    };
    if row.enabled == 0 || row.status != "connected" {
        return Err(gone(&kind, "CHANNEL_NOT_CONNECTED"));
    }
    let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    let secret = match &row.secret_ref {
        None if catalog::requires_secret(def, &config) => {
            return Err(gone(&kind, "CREDENTIAL_REQUIRED"));
        }
        None => None,
        Some(sid) => {
            let key = MasterKey::load(key_file).map_err(|_| gone(&kind, "VAULT_UNAVAILABLE"))?;
            Some(
                VaultRepository
                    .open(&mut c, &key, sid)
                    .await
                    .map_err(|_| gone(&kind, "VAULT_UNAVAILABLE"))?,
            )
        }
    };
    Ok(ReportChannel(probe::Input {
        net: net.clone(),
        kind,
        class: def.class,
        config,
        secret,
        search_path: None,
    }))
}
