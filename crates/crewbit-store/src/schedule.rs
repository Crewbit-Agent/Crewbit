//! Crew working-schedule arithmetic (#207).
//!
//! Pure and deterministic: every function takes the instant to evaluate as an argument (UTC milliseconds), never reads
//! a clock and never touches the database, so it is testable with controlled time and reusable by the shared scheduler.
//!
//! Rules (documented in ARCHITECTURE.md):
//! * A schedule is an IANA time zone, a set of working weekdays and one daily window `[start, end)` in **local** wall
//!   time. `end <= start` means the window runs overnight into the next local day and belongs to the day it *starts*
//!   on (a Friday 22:00-06:00 window is still on duty at Saturday 03:00 even when Saturday is not a working day).
//!   `end == 00:00` therefore means "until midnight". `start == end` is invalid, never "all day"; 24/7 is explicit.
//! * Local times are resolved with the `compatible` rule: a local time that does not exist (spring-forward gap) moves
//!   forward by the gap, and a local time that occurs twice (autumn fold) resolves to its first (earlier) occurrence.
//! * An invalid schedule is an error, never unrestricted availability.
//! * The time-zone database is the one bundled into the binary by `jiff` (`tzdb-bundle-always`); it does not depend on
//!   the host's `/usr/share/zoneinfo` and is updated by upgrading the `jiff-tzdb` crate.
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

/// Supported Heartbeat intervals in seconds: 5 min, 15 min, 30 min, 1 h, 2 h, 6 h, 12 h, 24 h.
pub const HEARTBEAT_PRESETS: [i64; 8] = [300, 900, 1_800, 3_600, 7_200, 21_600, 43_200, 86_400];
/// Suggested interval when the owner explicitly enables Heartbeat.
pub const HEARTBEAT_DEFAULT_S: i64 = 1_800;
/// Monday..Friday.
pub const WEEKDAYS: u8 = 0b001_1111;
const MAX_ZONE_LEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleError {
    InvalidTimeZone,
    NoWorkingDays,
    InvalidMinute,
    EmptyWindow,
    InvalidHeartbeat,
    Unresolvable,
}

impl ScheduleError {
    /// Stable field-level code returned by the API.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidTimeZone => "SCHEDULE_TIMEZONE_INVALID",
            Self::NoWorkingDays => "SCHEDULE_DAYS_EMPTY",
            Self::InvalidMinute => "SCHEDULE_TIME_INVALID",
            Self::EmptyWindow => "SCHEDULE_WINDOW_EMPTY",
            Self::InvalidHeartbeat => "SCHEDULE_HEARTBEAT_INVALID",
            Self::Unresolvable => "SCHEDULE_UNRESOLVABLE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub time_zone: String,
    pub all_day: bool,
    /// Bit 0 = Monday .. bit 6 = Sunday.
    pub days: u8,
    pub start_minute: u16,
    pub end_minute: u16,
}

/// The result of evaluating a schedule at one instant. All instants are UTC milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duty {
    pub on_duty: bool,
    /// The working window containing `now` (when on duty).
    pub window_start: Option<i64>,
    pub window_end: Option<i64>,
    /// The next instant at which availability changes (`None` for 24/7).
    pub next_change: Option<i64>,
}

/// A budget/accounting period: one working window, or one local calendar day for 24/7 schedules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub start: i64,
    pub end: i64,
}

#[must_use]
pub const fn valid_heartbeat(seconds: i64) -> bool {
    let mut i = 0;
    while i < HEARTBEAT_PRESETS.len() {
        if HEARTBEAT_PRESETS[i] == seconds {
            return true;
        }
        i += 1;
    }
    false
}

/// Parse an `HH:MM` wall time into minutes after midnight.
#[must_use]
pub fn parse_hhmm(v: &str) -> Option<u16> {
    let (h, m) = v.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

#[must_use]
pub fn format_hhmm(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn zone(name: &str) -> Result<TimeZone, ScheduleError> {
    if name.is_empty() || name.len() > MAX_ZONE_LEN || !name.is_ascii() {
        return Err(ScheduleError::InvalidTimeZone);
    }
    TimeZone::get(name).map_err(|_| ScheduleError::InvalidTimeZone)
}

fn at(date: Date, minute: u16, tz: &TimeZone) -> Result<i64, ScheduleError> {
    let h = i8::try_from(minute / 60).map_err(|_| ScheduleError::InvalidMinute)?;
    let m = i8::try_from(minute % 60).map_err(|_| ScheduleError::InvalidMinute)?;
    date.at(h, m, 0, 0)
        .to_zoned(tz.clone())
        .map(|z| z.timestamp().as_millisecond())
        .map_err(|_| ScheduleError::Unresolvable)
}

fn weekday_bit(d: Weekday) -> u8 {
    1 << u8::try_from(d.to_monday_zero_offset()).unwrap_or(0)
}

impl Schedule {
    /// # Errors
    /// The first violated rule: unknown time zone, no working day (unless 24/7), out-of-range minute or an empty window.
    pub fn validate(&self) -> Result<(), ScheduleError> {
        zone(&self.time_zone)?;
        if self.start_minute >= 1_440 || self.end_minute >= 1_440 {
            return Err(ScheduleError::InvalidMinute);
        }
        if self.days > 0b111_1111 {
            return Err(ScheduleError::NoWorkingDays);
        }
        if !self.all_day {
            if self.days == 0 {
                return Err(ScheduleError::NoWorkingDays);
            }
            if self.start_minute == self.end_minute {
                return Err(ScheduleError::EmptyWindow);
            }
        }
        Ok(())
    }

    /// Every window that starts within `[-1, +8]` local days around `now`, as `(start, end)` UTC milliseconds.
    fn windows(&self, now: i64) -> Result<Vec<(i64, i64)>, ScheduleError> {
        let tz = zone(&self.time_zone)?;
        let today = Timestamp::from_millisecond(now)
            .map_err(|_| ScheduleError::Unresolvable)?
            .to_zoned(tz.clone())
            .date();
        let mut out = Vec::with_capacity(10);
        for offset in -1_i64..=8 {
            let day = today
                .checked_add(Span::new().days(offset))
                .map_err(|_| ScheduleError::Unresolvable)?;
            if self.days & weekday_bit(day.weekday()) == 0 {
                continue;
            }
            let start = at(day, self.start_minute, &tz)?;
            let end_day = if self.end_minute > self.start_minute {
                day
            } else {
                day.checked_add(Span::new().days(1))
                    .map_err(|_| ScheduleError::Unresolvable)?
            };
            let end = at(end_day, self.end_minute, &tz)?;
            if end > start {
                out.push((start, end));
            }
        }
        Ok(out)
    }

    /// Availability at `now`.
    ///
    /// # Errors
    /// An invalid schedule; callers must treat that as *not available*, never as unrestricted.
    pub fn duty_at(&self, now: i64) -> Result<Duty, ScheduleError> {
        self.validate()?;
        if self.all_day {
            return Ok(Duty {
                on_duty: true,
                window_start: None,
                window_end: None,
                next_change: None,
            });
        }
        let windows = self.windows(now)?;
        let current = windows.iter().find(|(s, e)| *s <= now && now < *e);
        let next_change = windows
            .iter()
            .flat_map(|(s, e)| [*s, *e])
            .filter(|t| *t > now)
            .min();
        Ok(Duty {
            on_duty: current.is_some(),
            window_start: current.map(|w| w.0),
            window_end: current.map(|w| w.1),
            next_change,
        })
    }

    /// The next instant strictly after `now` at which a working window opens (`None` for 24/7).
    ///
    /// # Errors
    /// An invalid schedule.
    pub fn next_start(&self, now: i64) -> Result<Option<i64>, ScheduleError> {
        self.validate()?;
        if self.all_day {
            return Ok(None);
        }
        Ok(self
            .windows(now)?
            .iter()
            .map(|w| w.0)
            .filter(|t| *t > now)
            .min())
    }

    /// The accounting period `now` belongs to: the working window while on duty, otherwise `None`; for 24/7 schedules
    /// the local calendar day. Budgets reset when the period changes, never because an execution is retried.
    ///
    /// # Errors
    /// An invalid schedule.
    pub fn period_at(&self, now: i64) -> Result<Option<Period>, ScheduleError> {
        self.validate()?;
        if self.all_day {
            let tz = zone(&self.time_zone)?;
            let local = Timestamp::from_millisecond(now)
                .map_err(|_| ScheduleError::Unresolvable)?
                .to_zoned(tz);
            let start = local
                .start_of_day()
                .map_err(|_| ScheduleError::Unresolvable)?;
            let end = start
                .date()
                .checked_add(Span::new().days(1))
                .map_err(|_| ScheduleError::Unresolvable)?
                .to_zoned(start.time_zone().clone())
                .map_err(|_| ScheduleError::Unresolvable)?;
            return Ok(Some(Period {
                start: start.timestamp().as_millisecond(),
                end: end.timestamp().as_millisecond(),
            }));
        }
        let d = self.duty_at(now)?;
        Ok(match (d.window_start, d.window_end) {
            (Some(start), Some(end)) => Some(Period { start, end }),
            _ => None,
        })
    }
}

#[cfg(test)]
#[allow(clippy::many_single_char_names)]
mod tests {
    use super::*;

    fn ms(v: &str) -> i64 {
        v.parse::<Timestamp>().unwrap().as_millisecond()
    }
    fn sched(tz: &str, days: u8, start: &str, end: &str) -> Schedule {
        Schedule {
            time_zone: tz.into(),
            all_day: false,
            days,
            start_minute: parse_hhmm(start).unwrap(),
            end_minute: parse_hhmm(end).unwrap(),
        }
    }
    fn on(s: &Schedule, at: &str) -> bool {
        s.duty_at(ms(at)).unwrap().on_duty
    }

    #[test]
    #[allow(clippy::redundant_clone)] // each case starts from the same valid schedule
    fn validation_rejects_everything_that_could_mean_unrestricted() {
        let ok = sched("Asia/Jakarta", WEEKDAYS, "09:00", "17:00");
        assert_eq!(ok.validate(), Ok(()));
        assert_eq!(
            Schedule {
                time_zone: "Mars/Olympus".into(),
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::InvalidTimeZone)
        );
        assert_eq!(
            Schedule {
                time_zone: String::new(),
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::InvalidTimeZone)
        );
        assert_eq!(
            Schedule {
                days: 0,
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::NoWorkingDays)
        );
        assert_eq!(
            Schedule {
                days: 0b1000_0000,
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::NoWorkingDays)
        );
        assert_eq!(
            Schedule {
                end_minute: 540,
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::EmptyWindow)
        );
        assert_eq!(
            Schedule {
                start_minute: 1_440,
                ..ok.clone()
            }
            .validate(),
            Err(ScheduleError::InvalidMinute)
        );
        // an invalid schedule is an error, not "always on duty"
        assert!(Schedule { days: 0, ..ok }.duty_at(0).is_err());
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("9:00"), None);
        assert_eq!(parse_hhmm("09:60"), None);
        assert!(valid_heartbeat(1_800) && !valid_heartbeat(60) && !valid_heartbeat(0));
    }

    #[test]
    fn standard_daytime_schedule_in_jakarta_singapore_and_utc() {
        // 2026-03-09 is a Monday
        let jakarta = sched("Asia/Jakarta", WEEKDAYS, "09:00", "17:00");
        assert!(!on(&jakarta, "2026-03-09T08:59:59+07:00"));
        assert!(on(&jakarta, "2026-03-09T09:00:00+07:00"));
        assert!(on(&jakarta, "2026-03-09T16:59:59+07:00"));
        assert!(!on(&jakarta, "2026-03-09T17:00:00+07:00"));
        // weekend
        assert!(!on(&jakarta, "2026-03-14T10:00:00+07:00"));
        assert!(!on(&jakarta, "2026-03-15T10:00:00+07:00"));
        // time-zone conversion: the same instant is working time in Jakarta, outside it in Singapore (+8 -> 11:00 is on)
        let singapore = sched("Asia/Singapore", WEEKDAYS, "09:00", "17:00");
        assert!(on(&jakarta, "2026-03-09T02:30:00Z")); // 09:30 Jakarta
        assert!(on(&singapore, "2026-03-09T02:30:00Z")); // 10:30 Singapore
        assert!(!on(&singapore, "2026-03-09T00:30:00Z")); // 08:30 Singapore, 07:30 Jakarta (both off)
        assert!(!on(&jakarta, "2026-03-09T00:30:00Z"));
        // 01:30Z is 08:30 in Jakarta (off) but 09:30 in Singapore (on): same instant, different local time
        assert!(!on(&jakarta, "2026-03-09T01:30:00Z"));
        assert!(on(&singapore, "2026-03-09T01:30:00Z"));
        let utc = sched("UTC", WEEKDAYS, "09:00", "17:00");
        assert!(on(&utc, "2026-03-09T09:00:00Z"));
        assert!(!on(&utc, "2026-03-09T17:00:00Z"));
    }

    #[test]
    fn next_change_and_next_start_are_exact() {
        let s = sched("Asia/Jakarta", WEEKDAYS, "09:00", "17:00");
        let d = s.duty_at(ms("2026-03-09T12:00:00+07:00")).unwrap();
        assert_eq!(d.window_start, Some(ms("2026-03-09T09:00:00+07:00")));
        assert_eq!(d.window_end, Some(ms("2026-03-09T17:00:00+07:00")));
        assert_eq!(d.next_change, Some(ms("2026-03-09T17:00:00+07:00")));
        // Friday evening: next opening is Monday 09:00
        let fri = ms("2026-03-13T18:00:00+07:00");
        assert_eq!(
            s.next_start(fri).unwrap(),
            Some(ms("2026-03-16T09:00:00+07:00"))
        );
        assert_eq!(
            s.duty_at(fri).unwrap().next_change,
            Some(ms("2026-03-16T09:00:00+07:00"))
        );
        // exactly at a boundary the next change is strictly in the future
        assert_eq!(
            s.next_start(ms("2026-03-09T09:00:00+07:00")).unwrap(),
            Some(ms("2026-03-10T09:00:00+07:00"))
        );
    }

    #[test]
    fn overnight_windows_belong_to_the_day_they_start() {
        // Friday-only 22:00 -> 06:00
        let s = sched("UTC", 1 << 4, "22:00", "06:00");
        assert!(!on(&s, "2026-03-13T21:59:59Z"));
        assert!(on(&s, "2026-03-13T22:00:00Z"));
        assert!(on(&s, "2026-03-14T03:00:00Z")); // Saturday morning, still Friday's shift
        assert!(!on(&s, "2026-03-14T06:00:00Z"));
        assert!(!on(&s, "2026-03-14T23:00:00Z")); // Saturday is not a working day
        let d = s.duty_at(ms("2026-03-14T03:00:00Z")).unwrap();
        assert_eq!(d.window_start, Some(ms("2026-03-13T22:00:00Z")));
        assert_eq!(d.window_end, Some(ms("2026-03-14T06:00:00Z")));
        // "until midnight"
        let m = sched("UTC", WEEKDAYS, "18:00", "00:00");
        assert!(on(&m, "2026-03-09T23:59:59Z"));
        assert!(!on(&m, "2026-03-10T00:00:00Z")); // the end is exclusive
    }

    #[test]
    fn twenty_four_seven_is_explicit_and_has_no_change() {
        let s = Schedule {
            time_zone: "Asia/Jakarta".into(),
            all_day: true,
            days: 0,
            start_minute: 0,
            end_minute: 0,
        };
        let d = s.duty_at(ms("2026-03-14T03:00:00Z")).unwrap();
        assert!(d.on_duty);
        assert_eq!(d.next_change, None);
        assert_eq!(s.next_start(0).unwrap(), None);
        // the accounting period is the local calendar day (Jakarta midnight = 17:00Z)
        let p = s.period_at(ms("2026-03-14T03:00:00Z")).unwrap().unwrap();
        assert_eq!(p.start, ms("2026-03-13T17:00:00Z"));
        assert_eq!(p.end, ms("2026-03-14T17:00:00Z"));
    }

    #[test]
    fn spring_forward_gap_moves_a_nonexistent_start_forward() {
        // America/New_York 2026-03-08 (Sunday): 02:00 EST jumps to 03:00 EDT. A 02:30-04:00 window starts at 03:30 EDT.
        let s = sched("America/New_York", 1 << 6, "02:30", "04:00");
        assert!(!on(&s, "2026-03-08T03:15:00-04:00"));
        assert!(on(&s, "2026-03-08T03:30:00-04:00"));
        assert!(on(&s, "2026-03-08T03:59:59-04:00"));
        assert!(!on(&s, "2026-03-08T04:00:00-04:00"));
        // a normal day keeps the 02:30 start
        let sat = sched("America/New_York", 1 << 5, "02:30", "04:00");
        assert!(on(&sat, "2026-03-07T02:30:00-05:00"));
    }

    #[test]
    fn autumn_fold_resolves_to_the_first_occurrence() {
        // America/New_York 2026-11-01: 01:30 happens twice (EDT then EST). Window 01:30-03:00 starts at the EDT 01:30.
        let s = sched("America/New_York", 1 << 6, "01:30", "03:00");
        assert!(on(&s, "2026-11-01T01:30:00-04:00"));
        let d = s.duty_at(ms("2026-11-01T01:45:00-05:00")).unwrap(); // second 01:45, EST
        assert!(d.on_duty);
        assert_eq!(d.window_start, Some(ms("2026-11-01T01:30:00-04:00")));
        assert_eq!(d.window_end, Some(ms("2026-11-01T03:00:00-05:00")));
        assert!(!on(&s, "2026-11-01T03:00:00-05:00"));
    }

    #[test]
    fn london_transitions_and_period_boundaries() {
        // Europe/London 2026-03-29: 01:00 GMT jumps to 02:00 BST; 2026-10-25: 02:00 BST falls back to 01:00 GMT.
        let s = sched("Europe/London", 1 << 6, "01:30", "03:00");
        assert!(!on(&s, "2026-03-29T02:15:00+01:00"));
        assert!(on(&s, "2026-03-29T02:30:00+01:00"));
        let fall = sched("Europe/London", 1 << 6, "00:30", "02:30");
        let d = fall.duty_at(ms("2026-10-25T01:10:00+00:00")).unwrap(); // second 01:10 (GMT)
        assert!(d.on_duty);
        assert_eq!(d.window_end, Some(ms("2026-10-25T02:30:00+00:00")));
        // the working period of an on-duty instant is exactly its window; off duty has none
        let w = sched("Europe/London", WEEKDAYS, "09:00", "17:00");
        let p = w
            .period_at(ms("2026-03-30T12:00:00+01:00"))
            .unwrap()
            .unwrap();
        assert_eq!(
            (p.start, p.end),
            (
                ms("2026-03-30T09:00:00+01:00"),
                ms("2026-03-30T17:00:00+01:00")
            )
        );
        assert_eq!(w.period_at(ms("2026-03-30T18:00:00+01:00")).unwrap(), None);
        // consecutive shifts are different periods (budgets reset between them)
        let q = w
            .period_at(ms("2026-03-31T10:00:00+01:00"))
            .unwrap()
            .unwrap();
        assert_ne!(p, q);
    }
}
