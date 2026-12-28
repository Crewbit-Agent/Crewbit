//! Persistence of per-Crew working schedules (#207, Slice 1). Configuration and owner decisions only: nothing in this
//! module starts, queues or dispatches an execution.
//!
//! A Crew Member without a row is Manual with no schedule. Rows are created by an explicit owner action; the
//! optimistic `row_version` prevents two editors from silently overwriting each other.

use serde::Serialize;
use sqlx::{Connection, SqlitePool};
use std::collections::HashMap;

use crate::error::{Result, StoreError};
use crate::schedule::{HEARTBEAT_DEFAULT_S, Schedule, WEEKDAYS, valid_heartbeat};

/// Newest owner decisions kept per Crew Member.
pub const EVENT_RETENTION: i64 = 200;
const MODES: [&str; 3] = ["manual", "scheduled", "autonomous"];

#[allow(clippy::struct_excessive_bools)] // a flat mirror of the table's independent flags
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScheduleRow {
    pub crew_id: String,
    pub mode: String,
    pub enabled: bool,
    pub paused: bool,
    pub paused_at: Option<i64>,
    pub time_zone: String,
    pub all_day: bool,
    pub days: u8,
    pub start_minute: u16,
    pub end_minute: u16,
    pub outside_behavior: String,
    pub heartbeat_enabled: bool,
    pub heartbeat_interval_s: i64,
    /// `0` means "no row yet": the Manual default.
    pub row_version: i64,
    pub updated_at: Option<i64>,
}

impl ScheduleRow {
    /// The implicit schedule of a Crew Member the owner never configured.
    #[must_use]
    pub fn manual_default(crew_id: &str) -> Self {
        Self {
            crew_id: crew_id.to_owned(),
            mode: "manual".into(),
            enabled: true,
            paused: false,
            paused_at: None,
            time_zone: "UTC".into(),
            all_day: false,
            days: WEEKDAYS,
            start_minute: 540,
            end_minute: 1020,
            outside_behavior: "finish_running".into(),
            heartbeat_enabled: false,
            heartbeat_interval_s: HEARTBEAT_DEFAULT_S,
            row_version: 0,
            updated_at: None,
        }
    }
    #[must_use]
    pub fn schedule(&self) -> Schedule {
        Schedule {
            time_zone: self.time_zone.clone(),
            all_day: self.all_day,
            days: self.days,
            start_minute: self.start_minute,
            end_minute: self.end_minute,
        }
    }
    #[must_use]
    pub fn is_automatic(&self) -> bool {
        self.mode != "manual"
    }
}

type Raw = (
    String,
    String,
    i64,
    i64,
    Option<i64>,
    String,
    i64,
    i64,
    i64,
    i64,
    String,
    i64,
    i64,
    i64,
    i64,
);
macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT crew_id,mode,enabled,paused,paused_at,time_zone,all_day,days,start_minute,end_minute,outside_behavior,heartbeat_enabled,heartbeat_interval_s,row_version,updated_at FROM crew_schedules",
            $tail
        )
    };
}

fn row(r: Raw) -> ScheduleRow {
    ScheduleRow {
        crew_id: r.0,
        mode: r.1,
        enabled: r.2 != 0,
        paused: r.3 != 0,
        paused_at: r.4,
        time_zone: r.5,
        all_day: r.6 != 0,
        days: u8::try_from(r.7).unwrap_or(0),
        start_minute: u16::try_from(r.8).unwrap_or(0),
        end_minute: u16::try_from(r.9).unwrap_or(0),
        outside_behavior: r.10,
        heartbeat_enabled: r.11 != 0,
        heartbeat_interval_s: r.12,
        row_version: r.13,
        updated_at: Some(r.14),
    }
}

/// What the owner may change. Anything else (Engine, Brain, Model, grants, budgets) is out of reach by construction.
#[derive(Debug, Clone)]
pub struct ScheduleInput {
    pub mode: String,
    pub enabled: bool,
    pub time_zone: String,
    pub all_day: bool,
    pub days: u8,
    pub start_minute: u16,
    pub end_minute: u16,
    pub heartbeat_enabled: bool,
    pub heartbeat_interval_s: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleEvent {
    pub id: i64,
    pub kind: String,
    pub detail: serde_json::Value,
    pub occurred_at: i64,
}

pub struct CrewScheduleRepository;

impl CrewScheduleRepository {
    /// The stored schedule or the Manual default.
    ///
    /// # Errors
    /// `NotFound` when the Crew Member does not exist.
    pub async fn get(pool: &SqlitePool, crew_id: &str) -> Result<ScheduleRow> {
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=?")
            .bind(crew_id)
            .fetch_optional(pool)
            .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("crew".into()));
        }
        let r: Option<Raw> = sqlx::query_as(select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_optional(pool)
            .await?;
        Ok(r.map_or_else(|| ScheduleRow::manual_default(crew_id), row))
    }

    /// Every persisted schedule keyed by Crew id (Crew Members without a row are Manual defaults).
    ///
    /// # Errors
    /// A query error.
    pub async fn all(pool: &SqlitePool) -> Result<HashMap<String, ScheduleRow>> {
        let rows: Vec<Raw> = sqlx::query_as(select!("")).fetch_all(pool).await?;
        Ok(rows.into_iter().map(|r| (r.0.clone(), row(r))).collect())
    }

    /// # Errors
    /// `Invalid(code)` for a rule violation, `Conflict` for a stale `expected_version` (`0` = create), `NotFound`.
    pub async fn save(
        pool: &SqlitePool,
        crew_id: &str,
        input: &ScheduleInput,
        expected_version: i64,
        now: i64,
    ) -> Result<ScheduleRow> {
        if !MODES.contains(&input.mode.as_str()) {
            return Err(StoreError::Invalid("SCHEDULE_MODE_INVALID".into()));
        }
        let schedule = Schedule {
            time_zone: input.time_zone.clone(),
            all_day: input.all_day,
            days: input.days,
            start_minute: input.start_minute,
            end_minute: input.end_minute,
        };
        schedule
            .validate()
            .map_err(|e| StoreError::Invalid(e.code().into()))?;
        if !valid_heartbeat(input.heartbeat_interval_s) {
            return Err(StoreError::Invalid("SCHEDULE_HEARTBEAT_INVALID".into()));
        }
        // Heartbeat is only meaningful for an automatic mode; a Manual member never keeps it enabled.
        let heartbeat = input.heartbeat_enabled && input.mode != "manual";
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM crew_members WHERE id=?")
            .bind(crew_id)
            .fetch_optional(&mut *tx)
            .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound("crew".into()));
        }
        let current: Option<(i64, String, i64)> =
            sqlx::query_as("SELECT row_version,mode,paused FROM crew_schedules WHERE crew_id=?")
                .bind(crew_id)
                .fetch_optional(&mut *tx)
                .await?;
        let before_mode = current
            .as_ref()
            .map_or("manual", |c| c.1.as_str())
            .to_owned();
        match &current {
            None if expected_version == 0 => {
                sqlx::query(
                    "INSERT INTO crew_schedules(crew_id,mode,enabled,paused,time_zone,all_day,days,start_minute,end_minute,heartbeat_enabled,heartbeat_interval_s,row_version,updated_at)
                     VALUES(?,?,?,0,?,?,?,?,?,?,?,1,?)",
                )
                .bind(crew_id)
                .bind(&input.mode)
                .bind(i64::from(input.enabled))
                .bind(&input.time_zone)
                .bind(i64::from(input.all_day))
                .bind(i64::from(input.days))
                .bind(i64::from(input.start_minute))
                .bind(i64::from(input.end_minute))
                .bind(i64::from(heartbeat))
                .bind(input.heartbeat_interval_s)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
            Some((v, _, _)) if *v == expected_version => {
                // switching to Manual clears a pause: there is nothing left to pause
                sqlx::query(
                    "UPDATE crew_schedules SET mode=?,enabled=?,paused=CASE WHEN ?='manual' THEN 0 ELSE paused END,
                        paused_at=CASE WHEN ?='manual' THEN NULL ELSE paused_at END,time_zone=?,all_day=?,days=?,
                        start_minute=?,end_minute=?,heartbeat_enabled=?,heartbeat_interval_s=?,row_version=row_version+1,updated_at=?
                     WHERE crew_id=?",
                )
                .bind(&input.mode)
                .bind(i64::from(input.enabled))
                .bind(&input.mode)
                .bind(&input.mode)
                .bind(&input.time_zone)
                .bind(i64::from(input.all_day))
                .bind(i64::from(input.days))
                .bind(i64::from(input.start_minute))
                .bind(i64::from(input.end_minute))
                .bind(i64::from(heartbeat))
                .bind(input.heartbeat_interval_s)
                .bind(now)
                .bind(crew_id)
                .execute(&mut *tx)
                .await?;
            }
            _ => return Err(StoreError::Conflict("schedule row_version".into())),
        }
        let detail = serde_json::json!({
            "from_mode": before_mode, "mode": input.mode, "enabled": input.enabled, "time_zone": input.time_zone,
            "all_day": input.all_day, "days": input.days, "start_minute": input.start_minute,
            "end_minute": input.end_minute, "heartbeat_enabled": heartbeat,
            "heartbeat_interval_s": input.heartbeat_interval_s,
        });
        Self::event(&mut tx, crew_id, "configured", &detail, now).await?;
        let r: Raw = sqlx::query_as(select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row(r))
    }

    /// Pause or resume automatic operation. A pause never touches a running execution.
    ///
    /// # Errors
    /// `Invalid("SCHEDULE_NOT_AUTOMATIC")` for a Manual or unconfigured member, `Conflict` for a stale version.
    pub async fn set_paused(
        pool: &SqlitePool,
        crew_id: &str,
        paused: bool,
        expected_version: i64,
        now: i64,
    ) -> Result<ScheduleRow> {
        let mut conn = pool.acquire().await?;
        let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
        let current: Option<(i64, String, i64)> =
            sqlx::query_as("SELECT row_version,mode,paused FROM crew_schedules WHERE crew_id=?")
                .bind(crew_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((version, mode, was)) = current else {
            return Err(StoreError::Invalid("SCHEDULE_NOT_AUTOMATIC".into()));
        };
        if mode == "manual" {
            return Err(StoreError::Invalid("SCHEDULE_NOT_AUTOMATIC".into()));
        }
        if version != expected_version {
            return Err(StoreError::Conflict("schedule row_version".into()));
        }
        if (was != 0) == paused {
            return Err(StoreError::Conflict(
                "schedule already in that state".into(),
            ));
        }
        sqlx::query(
            "UPDATE crew_schedules SET paused=?,paused_at=?,row_version=row_version+1,updated_at=? WHERE crew_id=?",
        )
        .bind(i64::from(paused))
        .bind(paused.then_some(now))
        .bind(now)
        .bind(crew_id)
        .execute(&mut *tx)
        .await?;
        Self::event(
            &mut tx,
            crew_id,
            if paused { "paused" } else { "resumed" },
            &serde_json::json!({"mode": mode}),
            now,
        )
        .await?;
        let r: Raw = sqlx::query_as(select!(" WHERE crew_id=?"))
            .bind(crew_id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(row(r))
    }

    async fn event(
        tx: &mut sqlx::SqliteConnection,
        crew_id: &str,
        kind: &str,
        detail: &serde_json::Value,
        now: i64,
    ) -> Result<()> {
        sqlx::query("INSERT INTO crew_schedule_events(crew_id,kind,detail_json,occurred_at) VALUES(?,?,?,?)")
            .bind(crew_id)
            .bind(kind)
            .bind(detail.to_string())
            .bind(now)
            .execute(&mut *tx)
            .await?;
        // bounded retention: keep only the newest EVENT_RETENTION decisions per Crew Member
        sqlx::query(
            "DELETE FROM crew_schedule_events WHERE crew_id=? AND id NOT IN
               (SELECT id FROM crew_schedule_events WHERE crew_id=? ORDER BY id DESC LIMIT ?)",
        )
        .bind(crew_id)
        .bind(crew_id)
        .bind(EVENT_RETENTION)
        .execute(&mut *tx)
        .await?;
        Ok(())
    }

    /// Newest-first owner decisions, bounded.
    ///
    /// # Errors
    /// A query error.
    pub async fn events(
        pool: &SqlitePool,
        crew_id: &str,
        offset: i64,
        limit: i64,
    ) -> Result<(Vec<ScheduleEvent>, i64)> {
        let rows: Vec<(i64, String, String, i64)> = sqlx::query_as(
            "SELECT id,kind,detail_json,occurred_at FROM crew_schedule_events WHERE crew_id=? ORDER BY id DESC LIMIT ? OFFSET ?",
        )
        .bind(crew_id)
        .bind(limit.clamp(1, 100))
        .bind(offset.max(0))
        .fetch_all(pool)
        .await?;
        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM crew_schedule_events WHERE crew_id=?")
                .bind(crew_id)
                .fetch_one(pool)
                .await?;
        Ok((
            rows.into_iter()
                .map(|(id, kind, d, at)| ScheduleEvent {
                    id,
                    kind,
                    detail: serde_json::from_str(&d).unwrap_or_default(),
                    occurred_at: at,
                })
                .collect(),
            total,
        ))
    }
}
