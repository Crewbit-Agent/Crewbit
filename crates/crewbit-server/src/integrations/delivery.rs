//! Owner notification preferences (T21) applied to every external delivery: which channels hear about what, quiet
//! hours and digests. In-app notices are never affected. Preferences only narrow what the owner already allowed on a
//! channel; the defaults send exactly what was sent before. Errors are critical and ignore quiet hours and digests.
//!
//! Held messages wait in `notification_outbox`. The sender sleeps until the next one is due; with nothing waiting it
//! does nothing at all.

use super::notifications::{Alert, raise};
use super::{notify, now_ms, report_channel};
use crewbit_store::repo::crew_reports::CrewReportRepository;
use jiff::{Timestamp, ToSpan, Zoned, civil::Time};
use serde::{Deserialize, Serialize};
use sqlx::{SqlitePool, sqlite::SqliteConnection};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

pub const SETTINGS_KEY: &str = "notifications.preferences";
pub const CATEGORIES: [&str; 8] = [
    "approval",
    "agent",
    "recovery",
    "git",
    "budget",
    "resource",
    "integration",
    "project",
];
pub const CHANNELS: [&str; 4] = ["telegram", "discord", "email", "webhooks"];
/// Daily digests leave at this hour in the workspace time zone.
const DAILY_DIGEST_HOUR: i8 = 8;

static QUEUED: Notify = Notify::const_new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    #[default]
    Instant,
    Hourly,
    Daily,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeverityFilter {
    #[default]
    All,
    /// Warnings and errors only.
    Urgent,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
pub struct Preferences {
    pub frequency: Frequency,
    pub severity: SeverityFilter,
    pub quiet: bool,
    pub quiet_start: String,
    pub quiet_end: String,
    pub time_zone: String,
    /// Category -> channel kinds that must not receive it.
    pub muted: BTreeMap<String, BTreeSet<String>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            frequency: Frequency::Instant,
            severity: SeverityFilter::All,
            quiet: false,
            quiet_start: "22:00".into(),
            quiet_end: "07:00".into(),
            time_zone: "UTC".into(),
            muted: BTreeMap::new(),
        }
    }
}

fn clock(value: &str) -> Option<Time> {
    let (h, m) = value.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    Time::new(h.parse().ok()?, m.parse().ok()?, 0, 0).ok()
}

impl Preferences {
    /// # Errors
    /// The name of the first invalid field.
    pub fn validate(&self) -> Result<(), &'static str> {
        let start = clock(&self.quiet_start).ok_or("quiet_start")?;
        let end = clock(&self.quiet_end).ok_or("quiet_end")?;
        if self.quiet && start == end {
            return Err("quiet_end");
        }
        if jiff::tz::TimeZone::get(&self.time_zone).is_err() {
            return Err("time_zone");
        }
        let known = self.muted.iter().all(|(category, channels)| {
            CATEGORIES.contains(&category.as_str())
                && channels.iter().all(|c| CHANNELS.contains(&c.as_str()))
        });
        known.then_some(()).ok_or("muted")
    }
}

#[must_use]
pub fn category(kind: &str) -> &'static str {
    match kind {
        "crew.recruitment_requested" | "crew.task_review" | "crew.report_escalation" => "approval",
        "crew.recovery_required" | "crew.fallback_activated" => "recovery",
        "crew.budget_exceeded" | "crew.schedule_budget" | "crew.task_budget_exhausted" => "budget",
        k if k.starts_with("integration.") || k.starts_with("notification.") => "integration",
        k if k.starts_with("knowledge.") || k.starts_with("skill.") => "project",
        _ => "agent",
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Send,
    /// Wait until this time (ms since the epoch).
    Hold(i64),
    Skip,
}

/// The end of the quiet period containing `now`, if `now` is inside one.
fn quiet_until(p: &Preferences, now: &Zoned) -> Option<Zoned> {
    if !p.quiet {
        return None;
    }
    let (start, end, t) = (clock(&p.quiet_start)?, clock(&p.quiet_end)?, now.time());
    let inside = if start < end {
        t >= start && t < end
    } else {
        t >= start || t < end
    };
    if !inside {
        return None;
    }
    next_at(now, end)
}

/// The next local time of day `at` strictly after `now`.
fn next_at(now: &Zoned, at: Time) -> Option<Zoned> {
    let today = now
        .date()
        .to_datetime(at)
        .to_zoned(now.time_zone().clone())
        .ok()?;
    if today > *now {
        return Some(today);
    }
    let tomorrow = now.date().tomorrow().ok()?;
    tomorrow
        .to_datetime(at)
        .to_zoned(now.time_zone().clone())
        .ok()
}

#[must_use]
pub fn decide(p: &Preferences, kind: &str, severity: &str, channel: &str, now: i64) -> Decision {
    if p.muted
        .get(category(kind))
        .is_some_and(|c| c.contains(channel))
    {
        return Decision::Skip;
    }
    if severity == "error" {
        return Decision::Send;
    }
    if severity == "info" && p.severity == SeverityFilter::Urgent {
        return Decision::Skip;
    }
    let Some(local) = Timestamp::from_millisecond(now)
        .ok()
        .and_then(|t| t.in_tz(&p.time_zone).ok())
    else {
        return Decision::Send;
    };
    let digest = match p.frequency {
        Frequency::Instant => None,
        Frequency::Hourly => local.checked_add(1.hour()).ok().and_then(|next| {
            next.with()
                .minute(0)
                .second(0)
                .subsec_nanosecond(0)
                .build()
                .ok()
        }),
        Frequency::Daily => Time::new(DAILY_DIGEST_HOUR, 0, 0, 0)
            .ok()
            .and_then(|at| next_at(&local, at)),
    };
    // a digest that would leave during quiet hours waits for them to end
    let until = digest.map_or_else(
        || quiet_until(p, &local),
        |due| Some(quiet_until(p, &due).unwrap_or(due)),
    );
    until.map_or(Decision::Send, |z| {
        Decision::Hold(z.timestamp().as_millisecond())
    })
}

/// The stored preferences and their revision; revision 0 means none were saved.
pub async fn load(c: &mut SqliteConnection) -> (Preferences, i64) {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT json_value,revision FROM settings WHERE key=?1")
            .bind(SETTINGS_KEY)
            .fetch_optional(c)
            .await
            .unwrap_or_default();
    row.and_then(|(json, revision)| Some((serde_json::from_str(&json).ok()?, revision)))
        .unwrap_or_default()
}

/// Stores the preferences if `revision` is still current and lets the sender re-evaluate what is waiting.
/// `Ok(None)` is a revision conflict.
///
/// # Errors
/// Query errors.
pub async fn save(pool: &SqlitePool, p: &Preferences, revision: i64) -> sqlx::Result<Option<i64>> {
    let json = serde_json::to_string(p).unwrap_or_default();
    let next: Option<i64> = sqlx::query_scalar(
        "INSERT INTO settings(key,json_value,revision,updated_at)
         SELECT ?1,?2,1,?3 WHERE ?4=0 OR EXISTS(SELECT 1 FROM settings WHERE key=?1 AND revision=?4)
         ON CONFLICT(key) DO UPDATE SET json_value=excluded.json_value,revision=settings.revision+1,
         updated_at=excluded.updated_at WHERE settings.revision=?4 RETURNING revision",
    )
    .bind(SETTINGS_KEY)
    .bind(json)
    .bind(now_ms())
    .bind(revision)
    .fetch_optional(pool)
    .await?;
    if next.is_some() {
        release(&mut *pool.acquire().await?).await?;
        wake();
    }
    Ok(next)
}

/// Makes waiting messages due again so they are judged by the preferences now in force.
///
/// # Errors
/// Query errors.
pub async fn release(c: &mut SqliteConnection) -> sqlx::Result<()> {
    sqlx::query("UPDATE notification_outbox SET not_before=?1 WHERE state='pending'")
        .bind(now_ms())
        .execute(c)
        .await?;
    Ok(())
}

/// Tells the sender that something changed.
pub fn wake() {
    QUEUED.notify_waiters();
}

pub struct Message<'a> {
    pub channel_id: &'a str,
    pub channel_kind: &'a str,
    pub kind: &'a str,
    pub severity: &'a str,
    pub subject: &'a str,
    pub body: &'a str,
    pub report_id: Option<&'a str>,
}

/// Applies the preferences to one message. `Send` means the caller delivers it now; a held message is stored here.
pub async fn gate(c: &mut SqliteConnection, m: &Message<'_>) -> Decision {
    let (prefs, _) = load(c).await;
    let decision = decide(&prefs, m.kind, m.severity, m.channel_kind, now_ms());
    if let Decision::Hold(until) = decision {
        let stored = sqlx::query(
            "INSERT OR IGNORE INTO notification_outbox(channel_id,kind,severity,subject,body,report_id,not_before,created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        )
        .bind(m.channel_id)
        .bind(m.kind)
        .bind(m.severity)
        .bind(notify::plain(m.subject, 120))
        .bind(notify::plain(m.body, 1000))
        .bind(m.report_id)
        .bind(until)
        .bind(now_ms())
        .execute(&mut *c)
        .await;
        if stored.is_err() {
            // never lose an alert because it could not be queued
            return Decision::Send;
        }
        let _ = sqlx::query(
            "DELETE FROM notification_outbox WHERE id IN (SELECT id FROM notification_outbox ORDER BY id DESC LIMIT -1 OFFSET 500)",
        )
        .execute(&mut *c)
        .await;
        QUEUED.notify_waiters();
    }
    decision
}

pub struct Sender {
    pub pool: SqlitePool,
    pub net: Arc<crate::outbound::Client>,
    pub key_file: PathBuf,
}

/// Send held messages when they fall due. Does nothing outside an async runtime.
pub fn start(sender: Sender) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    runtime.spawn(async move {
        while !sender.pool.is_closed() {
            let wake = QUEUED.notified();
            tokio::pin!(wake);
            wake.as_mut().enable();
            let next: Option<i64> = sqlx::query_scalar(
                "SELECT MIN(not_before) FROM notification_outbox WHERE state='pending'",
            )
            .fetch_one(&sender.pool)
            .await
            .unwrap_or_default();
            match next {
                None => wake.await,
                Some(at) if at > now_ms() => {
                    // bounded, so a changed clock or a suspended host is noticed
                    let wait = u64::try_from(at - now_ms()).unwrap_or(0).min(300_000);
                    tokio::select! {
                        () = wake => {}
                        () = tokio::time::sleep(Duration::from_millis(wait)) => {}
                    }
                }
                Some(_) => flush(&sender).await,
            }
        }
    });
}

#[derive(sqlx::FromRow)]
struct Held {
    id: i64,
    channel_id: String,
    kind: String,
    severity: String,
    subject: String,
    body: String,
    report_id: Option<String>,
}

async fn finish(pool: &SqlitePool, id: i64, state: &str, code: Option<&str>) {
    let _ = sqlx::query("UPDATE notification_outbox SET state=?2, error_code=?3 WHERE id=?1")
        .bind(id)
        .bind(state)
        .bind(code)
        .execute(pool)
        .await;
}

/// One message per channel for everything that is due, after checking the current preferences again.
async fn flush(s: &Sender) {
    let due: Vec<Held> = sqlx::query_as(
        "SELECT id,channel_id,kind,severity,subject,body,report_id FROM notification_outbox
         WHERE state='pending' AND not_before<=?1 ORDER BY id LIMIT 500",
    )
    .bind(now_ms())
    .fetch_all(&s.pool)
    .await
    .unwrap_or_default();
    let prefs = match s.pool.acquire().await {
        Ok(mut c) => load(&mut c).await.0,
        Err(_) => return,
    };
    let mut ready: BTreeMap<String, Vec<Held>> = BTreeMap::new();
    for held in due {
        let kind: Option<String> = sqlx::query_scalar("SELECT kind FROM integrations WHERE id=?1")
            .bind(&held.channel_id)
            .fetch_optional(&s.pool)
            .await
            .unwrap_or_default();
        // the digest itself is due now: only muting, the severity filter and quiet hours can still apply
        let current = Preferences {
            frequency: Frequency::Instant,
            ..prefs.clone()
        };
        match decide(
            &current,
            &held.kind,
            &held.severity,
            kind.as_deref().unwrap_or(""),
            now_ms(),
        ) {
            Decision::Send => ready.entry(held.channel_id.clone()).or_default().push(held),
            Decision::Skip => finish(&s.pool, held.id, "skipped", None).await,
            Decision::Hold(until) => {
                let _ = sqlx::query("UPDATE notification_outbox SET not_before=?2 WHERE id=?1")
                    .bind(held.id)
                    .bind(until)
                    .execute(&s.pool)
                    .await;
            }
        }
    }
    for (channel, items) in ready {
        let (subject, body) = digest(&items);
        let (kind, sent) = match report_channel::open(&s.pool, &s.net, &s.key_file, &channel).await
        {
            Ok(c) => (c.kind().to_owned(), c.send(&subject, &body).await),
            Err((kind, code)) => (kind, Err(code)),
        };
        for held in &items {
            let (state, code) = match sent {
                Ok(()) => ("sent", None),
                Err(code) => ("failed", Some(code)),
            };
            finish(&s.pool, held.id, state, code).await;
            if let Some(report) = &held.report_id {
                let delivered = if sent.is_ok() { "delivered" } else { "failed" };
                let _ = CrewReportRepository::set_delivery(
                    &s.pool,
                    report,
                    &channel,
                    &kind,
                    delivered,
                    code,
                    now_ms(),
                )
                .await;
            }
        }
        if let Err(code) = sent {
            // in-app only: a failed delivery is never reported through another channel
            if let Ok(mut c) = s.pool.acquire().await {
                let _ = raise(
                    &mut c,
                    &Alert {
                        kind: "notification.delivery_failed",
                        severity: "warning",
                        entity_id: channel,
                        summary: format!("Could not deliver held alerts ({code})."),
                        route: false,
                    },
                    now_ms(),
                )
                .await;
            }
        }
    }
}

fn digest(items: &[Held]) -> (String, String) {
    if let [one] = items {
        return (one.subject.clone(), one.body.clone());
    }
    let mut body = format!("{} Crewbit alerts", items.len());
    for (n, item) in items.iter().enumerate() {
        // channels take one bounded line: stop early and say how many are left
        if body.chars().count() + item.body.chars().count() > 940 {
            let _ = std::fmt::Write::write_fmt(
                &mut body,
                format_args!(" · and {} more in Crewbit", items.len() - n),
            );
            break;
        }
        body.push_str(" · ");
        body.push_str(&item.body);
    }
    ("Crewbit: alert digest".into(), body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rfc3339: &str) -> i64 {
        rfc3339.parse::<Timestamp>().unwrap().as_millisecond()
    }

    fn quiet() -> Preferences {
        Preferences {
            quiet: true,
            time_zone: "Asia/Jakarta".into(),
            ..Preferences::default()
        }
    }

    #[test]
    fn defaults_send_everything_immediately() {
        let p = Preferences::default();
        for severity in ["info", "warning", "error"] {
            assert_eq!(
                decide(&p, "crew.execution_failed", severity, "telegram", 0),
                Decision::Send
            );
        }
    }

    #[test]
    fn quiet_hours_wrap_midnight_in_the_workspace_zone_and_never_hold_errors() {
        let p = quiet();
        // 23:00 in Jakarta (16:00 UTC) is quiet until 07:00 the next day (00:00 UTC)
        let night = at("2027-01-02T16:00:00Z");
        let end = at("2027-01-03T00:00:00Z");
        assert_eq!(
            decide(&p, "crew.execution_failed", "warning", "email", night),
            Decision::Hold(end)
        );
        // 02:00 in Jakarta belongs to the period that started the evening before
        assert_eq!(
            decide(
                &p,
                "crew.execution_failed",
                "warning",
                "email",
                at("2027-01-02T19:00:00Z")
            ),
            Decision::Hold(end)
        );
        assert_eq!(
            decide(&p, "crew.execution_failed", "warning", "email", end),
            Decision::Send
        );
        assert_eq!(
            decide(&p, "crew.execution_failed", "error", "email", night),
            Decision::Send
        );
    }

    #[test]
    fn muting_severity_and_digests_are_applied() {
        let mut p = Preferences {
            severity: SeverityFilter::Urgent,
            frequency: Frequency::Hourly,
            ..Preferences::default()
        };
        p.muted
            .insert("budget".into(), ["telegram".to_owned()].into());
        let now = at("2027-01-02T10:20:00Z");
        assert_eq!(
            decide(&p, "crew.budget_exceeded", "error", "telegram", now),
            Decision::Skip
        );
        assert_eq!(
            decide(&p, "crew.budget_exceeded", "error", "email", now),
            Decision::Send
        );
        assert_eq!(
            decide(&p, "integration.recovered", "info", "email", now),
            Decision::Skip
        );
        assert_eq!(
            decide(&p, "crew.recovery_required", "warning", "email", now),
            Decision::Hold(at("2027-01-02T11:00:00Z"))
        );
        p.frequency = Frequency::Daily;
        assert_eq!(
            decide(&p, "crew.recovery_required", "warning", "email", now),
            Decision::Hold(at("2027-01-03T08:00:00Z"))
        );
        // a digest due inside quiet hours waits until they end
        p.frequency = Frequency::Hourly;
        p.quiet = true;
        p.quiet_start = "10:30".into();
        p.quiet_end = "12:00".into();
        assert_eq!(
            decide(&p, "crew.recovery_required", "warning", "email", now),
            Decision::Hold(at("2027-01-02T12:00:00Z"))
        );
    }

    #[test]
    fn invalid_preferences_are_named() {
        let mut p = quiet();
        assert_eq!(p.validate(), Ok(()));
        p.quiet_end = p.quiet_start.clone();
        assert_eq!(p.validate(), Err("quiet_end"));
        p.quiet_end = "7:00".into();
        assert_eq!(p.validate(), Err("quiet_end"));
        p = quiet();
        p.time_zone = "Mars/Base".into();
        assert_eq!(p.validate(), Err("time_zone"));
        p = quiet();
        p.muted.insert("nope".into(), BTreeSet::new());
        assert_eq!(p.validate(), Err("muted"));
    }
}
