//! Report processing (#216, Slice C): build the reports that are due from persisted rows, then apply the owner's
//! delivery policy once per report. No Engine, provider or inference is involved.
//!
//! The stored report is authoritative. An external channel is used only for reports that reach the owner, only the
//! one the owner configured on that member ("Send reports via"), and success is recorded only from the transport.

use crate::auth::service::now_ms;
use crate::crew_exec::{Hub, notify_pool};
use crate::integrations::delivery::{Decision, Message, gate};
use crate::integrations::report_channel;
use crewbit_store::repo::crew_auto::contains_secret;
use crewbit_store::repo::crew_reports::{CrewReportRepository as Repo, Report};

/// Builds due reports and routes every unrouted one. Safe to call repeatedly and concurrently.
pub async fn process(hub: &Hub) {
    if let Err(e) = Repo::sync_with(
        &hub.pool,
        now_ms(),
        !hub.settlement_off.load(std::sync::atomic::Ordering::SeqCst),
    )
    .await
    {
        // the source rows stay; the next pass builds what is missing
        tracing::warn!(error = %e, "crew report build failed");
    }
    let Ok(list) = Repo::unrouted(&hub.pool).await else {
        return;
    };
    for r in list {
        if Repo::claim_routing(&hub.pool, &r.id, now_ms())
            .await
            .unwrap_or(false)
        {
            route(hub, &r).await;
        }
    }
}

/// Restart: a send that was in flight is marked failed (never repeated), then anything missed is processed.
pub async fn startup(hub: &Hub) {
    let _ = Repo::fail_interrupted_deliveries(&hub.pool, now_ms()).await;
    process(hub).await;
}

fn headline(r: &Report) -> String {
    let kind = match r.report_type.as_str() {
        "completion" => "completion report",
        "shift_end" => "end-of-shift report",
        "blocker" => "blocker report",
        "approval_request" => "approval request",
        _ => "progress report",
    };
    if contains_secret(&r.title) {
        format!("{}: {kind}", r.author_name)
    } else {
        format!("{}: {kind} — {}", r.author_name, r.title)
    }
}

async fn route(hub: &Hub, r: &Report) {
    // In-app notices that no other part of Crewbit already raises (execution, budget, recovery and recruitment
    // events notify at their source, so they are not announced twice here).
    match r.routing.as_str() {
        "manager_unavailable_held" => {
            notify_pool(
                &hub.pool,
                "crew.report_escalation",
                "warning",
                &format!(
                    "report-held:{}",
                    r.recipient_crew_id.as_deref().unwrap_or("")
                ),
                format!(
                    "{} is unavailable. Reports sent to them are kept; nothing was rerouted.",
                    r.recipient_name.as_deref().unwrap_or("A manager")
                ),
            )
            .await;
        }
        "manager_unavailable_escalated" => {
            notify_pool(
                &hub.pool,
                "crew.report_escalation",
                "warning",
                &format!("report-escalated:{}", r.author_crew_id),
                format!(
                    "{}'s manager is unavailable, so its reports come to you as configured.",
                    r.author_name
                ),
            )
            .await;
        }
        _ => {}
    }
    let owner_bound = r.recipient_kind == "owner" || r.escalation.is_some();
    if r.source == "submitted" && owner_bound {
        let body = r.body();
        let severity = match r.severity.as_str() {
            "error" => "error",
            "warning" => "warning",
            _ => "info",
        };
        notify_pool(
            &hub.pool,
            "crew.report",
            severity,
            &r.id,
            format!(
                "{}: {} — {}",
                r.author_name,
                r.title.chars().take(60).collect::<String>(),
                body["summary"].as_str().unwrap_or("")
            ),
        )
        .await;
    }
    if owner_bound {
        // in the background: a slow or retried transport never holds up an execution or a tool call
        let channel = Channel {
            pool: hub.pool.clone(),
            net: hub.net.clone(),
            key_file: hub.key_file.clone(),
        };
        let r = r.clone();
        tokio::spawn(async move { external(&channel, &r).await });
    }
}

struct Channel {
    pool: sqlx::SqlitePool,
    net: std::sync::Arc<crate::outbound::Client>,
    key_file: std::path::PathBuf,
}

async fn external(hub: &Channel, r: &Report) {
    let channel: Option<Option<String>> =
        sqlx::query_scalar("SELECT report_channel_integration_id FROM crew_members WHERE id=?")
            .bind(&r.author_crew_id)
            .fetch_optional(&hub.pool)
            .await
            .unwrap_or(None);
    let Some(id) = channel.flatten() else {
        return;
    };
    let Ok(policy) = Repo::policy(&hub.pool, &r.author_crew_id).await else {
        return;
    };
    if !policy.delivers(r) {
        return;
    }
    let record = |transport: String, state: &'static str, error: Option<&'static str>| {
        let (pool, report, id) = (hub.pool.clone(), r.id.clone(), id.clone());
        async move {
            let _ =
                Repo::set_delivery(&pool, &report, &id, &transport, state, error, now_ms()).await;
        }
    };
    let channel = match report_channel::open(&hub.pool, &hub.net, &hub.key_file, &id).await {
        Ok(x) => x,
        Err((kind, code)) => {
            record(kind, "unavailable", Some(code)).await;
            return;
        }
    };
    let kind = channel.kind().to_owned();
    record(kind.clone(), "pending", None).await;
    let mut text = headline(r);
    if let Some(s) = r.body()["summary"].as_str().filter(|s| !contains_secret(s)) {
        text = format!("{text}\n{s}");
    }
    // the owner's preferences apply to reports too; a held report stays "pending" until it leaves
    if let Ok(mut c) = hub.pool.acquire().await {
        let notice = if r.report_type == "approval_request" {
            "crew.report_escalation"
        } else {
            "crew.report"
        };
        let held = Message {
            channel_id: &id,
            channel_kind: &kind,
            kind: notice,
            severity: match r.severity.as_str() {
                "error" => "error",
                "warning" => "warning",
                _ => "info",
            },
            subject: "Crewbit report",
            body: &text,
            report_id: Some(&r.id),
        };
        match gate(&mut c, &held).await {
            Decision::Send => {}
            Decision::Hold(_) => return,
            Decision::Skip => {
                record(kind, "unavailable", Some("MUTED_BY_PREFERENCES")).await;
                return;
            }
        }
    }
    match channel.send("Crewbit report", &text).await {
        Ok(()) => record(kind, "delivered", None).await,
        Err(code) => record(kind, "failed", Some(code)).await,
    }
}
