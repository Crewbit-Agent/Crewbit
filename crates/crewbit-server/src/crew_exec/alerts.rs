//! Crew alerts to the owner's notification channels (#186). In-app notices are the record; a channel receives a copy
//! only when the owner switched on `notify_crew_alerts` for it. Nothing polls: the forwarder sleeps until a notice is
//! raised, and each notice is sent at most once (repeats that group into it are not sent again).

use crate::auth::service::now_ms;
use crate::integrations::delivery::{Decision, Message, gate};
use crate::integrations::report_channel;
use crewbit_store::repo::crew_auto::contains_secret;
use sqlx::SqlitePool;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Notify;

static RAISED: Notify = Notify::const_new();

/// Call after a Crew notice was committed.
pub(super) fn raised() {
    RAISED.notify_waiters();
}

pub(super) struct Source {
    pub pool: SqlitePool,
    pub net: Arc<crate::outbound::Client>,
    pub key_file: PathBuf,
}

/// Forward notices created from now on. Does nothing outside an async runtime.
pub(super) fn forward(source: Source) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let since = now_ms();
    runtime.spawn(async move {
        let mut seen = HashSet::new();
        while !source.pool.is_closed() {
            let wake = RAISED.notified();
            tokio::pin!(wake);
            // listen before reading, so a notice raised meanwhile is not lost
            wake.as_mut().enable();
            deliver(&source, since, &mut seen).await;
            wake.await;
        }
    });
}

/// Crew notices that need the owner: warnings and errors, recruitment approvals included. Crew reports have their own channel
/// setting and are not sent twice.
async fn deliver(source: &Source, since: i64, seen: &mut HashSet<String>) {
    let channels: Vec<(String, String)> = sqlx::query_as(
        "SELECT id,kind FROM integrations WHERE enabled=1 AND status='connected'
         AND kind IN ('telegram','discord','email','webhooks')
         AND json_extract(config_json,'$.notify_crew_alerts')=1",
    )
    .fetch_all(&source.pool)
    .await
    .unwrap_or_default();
    let notices: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT id,kind,summary,severity FROM notifications WHERE created_at>=?1 AND kind LIKE 'crew.%' AND kind<>'crew.report'
         AND severity<>'info' ORDER BY created_at,id",
    )
    .bind(since)
    .fetch_all(&source.pool)
    .await
    .unwrap_or_default();
    for (id, kind, summary, severity) in notices {
        if !seen.insert(id) || contains_secret(&summary) {
            continue;
        }
        for (channel, channel_kind) in &channels {
            let subject = format!("Crewbit: {kind}");
            // the owner's preferences: a muted channel is skipped, quiet hours and digests are queued
            let now = match source.pool.acquire().await {
                Ok(mut c) => {
                    gate(
                        &mut c,
                        &Message {
                            channel_id: channel,
                            channel_kind,
                            kind: &kind,
                            severity: &severity,
                            subject: &subject,
                            body: &summary,
                            report_id: None,
                        },
                    )
                    .await
                }
                Err(_) => Decision::Send,
            };
            if now != Decision::Send {
                continue;
            }
            let (pool, net, key_file) = (
                source.pool.clone(),
                source.net.clone(),
                source.key_file.clone(),
            );
            let (channel, text) = (channel.clone(), summary.clone());
            // in the background: a slow transport never delays the next notice
            tokio::spawn(async move {
                let sent = match report_channel::open(&pool, &net, &key_file, &channel).await {
                    Ok(c) => c.send(&subject, &text).await,
                    Err((_, code)) => Err(code),
                };
                if let Err(code) = sent {
                    failed(&pool, &channel, code).await;
                }
            });
        }
    }
}

/// A failed delivery is reported in-app only, never through another channel.
async fn failed(pool: &SqlitePool, channel: &str, code: &str) {
    if let Ok(mut c) = pool.acquire().await {
        let _ = crate::integrations::notifications::raise(
            &mut c,
            &crate::integrations::notifications::Alert {
                kind: "notification.delivery_failed",
                severity: "warning",
                entity_id: channel.to_owned(),
                summary: format!("Could not deliver a Crew alert ({code})."),
                route: false,
            },
            now_ms(),
        )
        .await;
    }
}
