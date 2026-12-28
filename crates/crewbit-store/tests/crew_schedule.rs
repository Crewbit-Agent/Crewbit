//! Crew schedule persistence (#207, Slice 1). Deterministic: no clock, no network, no execution.
#![allow(clippy::many_single_char_names)]
use crewbit_store::repo::crew_schedule::{
    CrewScheduleRepository as R, EVENT_RETENTION, ScheduleInput,
};
use crewbit_store::{CrewActor, CrewFields, CrewRepository, Store, StoreError};

async fn setup() -> (Store, String, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path().join("db.sqlite")).await.unwrap();
    let f = CrewFields {
        name: Some("Ada".into()),
        responsibilities: Some("Do the work.".into()),
        ..CrewFields::default()
    };
    let id = CrewRepository::create(&store.pool, CrewActor::OWNER, &f, "human", None)
        .await
        .unwrap()
        .id;
    (store, id, tmp)
}
fn input(mode: &str) -> ScheduleInput {
    ScheduleInput {
        mode: mode.into(),
        enabled: true,
        time_zone: "Asia/Jakarta".into(),
        all_day: false,
        days: 0b001_1111,
        start_minute: 540,
        end_minute: 1020,
        heartbeat_enabled: false,
        heartbeat_interval_s: 1_800,
    }
}
fn invalid(e: StoreError) -> String {
    match e {
        StoreError::Invalid(c) => c,
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[tokio::test]
async fn existing_and_new_crew_are_manual_without_any_row() {
    let (s, id, _t) = setup().await;
    let r = R::get(&s.pool, &id).await.unwrap();
    assert_eq!(
        (
            r.mode.as_str(),
            r.row_version,
            r.heartbeat_enabled,
            r.paused
        ),
        ("manual", 0, false, false)
    );
    assert!(!r.is_automatic());
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_schedules")
        .fetch_one(&s.pool)
        .await
        .unwrap();
    assert_eq!(n, 0, "reading never creates a schedule");
    assert!(matches!(
        R::get(&s.pool, "missing").await,
        Err(StoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn validation_rejects_unsafe_schedules_and_stores_nothing() {
    let (s, id, _t) = setup().await;
    let mut i = input("scheduled");
    i.time_zone = "Mars/Olympus".into();
    assert_eq!(
        invalid(R::save(&s.pool, &id, &i, 0, 1).await.unwrap_err()),
        "SCHEDULE_TIMEZONE_INVALID"
    );
    let mut i = input("scheduled");
    i.days = 0;
    assert_eq!(
        invalid(R::save(&s.pool, &id, &i, 0, 1).await.unwrap_err()),
        "SCHEDULE_DAYS_EMPTY"
    );
    let mut i = input("scheduled");
    i.end_minute = i.start_minute;
    assert_eq!(
        invalid(R::save(&s.pool, &id, &i, 0, 1).await.unwrap_err()),
        "SCHEDULE_WINDOW_EMPTY"
    );
    let mut i = input("scheduled");
    i.start_minute = 1_440;
    assert_eq!(
        invalid(R::save(&s.pool, &id, &i, 0, 1).await.unwrap_err()),
        "SCHEDULE_TIME_INVALID"
    );
    let mut i = input("scheduled");
    i.heartbeat_interval_s = 60; // too aggressive
    assert_eq!(
        invalid(R::save(&s.pool, &id, &i, 0, 1).await.unwrap_err()),
        "SCHEDULE_HEARTBEAT_INVALID"
    );
    assert_eq!(
        invalid(
            R::save(&s.pool, &id, &input("godmode"), 0, 1)
                .await
                .unwrap_err()
        ),
        "SCHEDULE_MODE_INVALID"
    );
    // 24/7 may have no working days or hours
    let mut i = input("scheduled");
    (i.all_day, i.days, i.end_minute) = (true, 0, i.start_minute);
    assert!(R::save(&s.pool, &id, &i, 0, 1).await.is_ok());
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM crew_schedule_events")
        .fetch_one(&s.pool)
        .await
        .unwrap();
    assert_eq!(n, 1, "only the accepted save is recorded");
}

#[tokio::test]
async fn database_constraints_hold_even_for_direct_writes() {
    let (s, id, _t) = setup().await;
    for bad in [
        "INSERT INTO crew_schedules(crew_id,mode,days,updated_at) VALUES(?,'scheduled',0,1)",
        "INSERT INTO crew_schedules(crew_id,mode,start_minute,end_minute,updated_at) VALUES(?,'scheduled',60,60,1)",
        "INSERT INTO crew_schedules(crew_id,mode,heartbeat_enabled,updated_at) VALUES(?,'manual',1,1)",
        "INSERT INTO crew_schedules(crew_id,mode,heartbeat_interval_s,updated_at) VALUES(?,'scheduled',10,1)",
        "INSERT INTO crew_schedules(crew_id,mode,updated_at) VALUES(?,'root',1)",
    ] {
        assert!(
            sqlx::query(bad).bind(&id).execute(&s.pool).await.is_err(),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn save_is_versioned_and_heartbeat_is_off_for_manual() {
    let (s, id, _t) = setup().await;
    let mut i = input("autonomous");
    i.heartbeat_enabled = true;
    let a = R::save(&s.pool, &id, &i, 0, 10).await.unwrap();
    assert_eq!(
        (
            a.mode.as_str(),
            a.row_version,
            a.heartbeat_enabled,
            a.heartbeat_interval_s
        ),
        ("autonomous", 1, true, 1_800)
    );
    // creating again, or saving with a stale version, is a conflict and changes nothing
    assert!(matches!(
        R::save(&s.pool, &id, &i, 0, 11).await,
        Err(StoreError::Conflict(_))
    ));
    assert!(matches!(
        R::save(&s.pool, &id, &i, 5, 11).await,
        Err(StoreError::Conflict(_))
    ));
    let mut m = input("manual");
    m.heartbeat_enabled = true; // ignored: Manual never keeps Heartbeat
    let b = R::save(&s.pool, &id, &m, 1, 12).await.unwrap();
    assert_eq!(
        (b.mode.as_str(), b.row_version, b.heartbeat_enabled),
        ("manual", 2, false)
    );
    // the schedule fields survive a switch to Manual, so switching back needs no re-entry
    assert_eq!((b.time_zone.as_str(), b.days), ("Asia/Jakarta", 0b001_1111));
}

#[tokio::test]
async fn pause_and_resume_are_versioned_and_never_apply_to_manual() {
    let (s, id, _t) = setup().await;
    // nothing to pause on an unconfigured or Manual member
    assert_eq!(
        invalid(R::set_paused(&s.pool, &id, true, 0, 1).await.unwrap_err()),
        "SCHEDULE_NOT_AUTOMATIC"
    );
    R::save(&s.pool, &id, &input("manual"), 0, 1).await.unwrap();
    assert_eq!(
        invalid(R::set_paused(&s.pool, &id, true, 1, 2).await.unwrap_err()),
        "SCHEDULE_NOT_AUTOMATIC"
    );
    let r = R::save(&s.pool, &id, &input("scheduled"), 1, 3)
        .await
        .unwrap();
    let p = R::set_paused(&s.pool, &id, true, r.row_version, 4)
        .await
        .unwrap();
    assert!(p.paused && p.paused_at == Some(4));
    // pausing twice or with a stale version conflicts
    assert!(matches!(
        R::set_paused(&s.pool, &id, true, p.row_version, 5).await,
        Err(StoreError::Conflict(_))
    ));
    assert!(matches!(
        R::set_paused(&s.pool, &id, false, r.row_version, 5).await,
        Err(StoreError::Conflict(_))
    ));
    let u = R::set_paused(&s.pool, &id, false, p.row_version, 6)
        .await
        .unwrap();
    assert!(!u.paused && u.paused_at.is_none());
    // switching to Manual while paused clears the pause
    let p = R::set_paused(&s.pool, &id, true, u.row_version, 7)
        .await
        .unwrap();
    let m = R::save(&s.pool, &id, &input("manual"), p.row_version, 8)
        .await
        .unwrap();
    assert!(!m.paused);
    let (ev, total) = R::events(&s.pool, &id, 0, 50).await.unwrap();
    let kinds: Vec<&str> = ev.iter().map(|e| e.kind.as_str()).collect();
    // newest first: manual save, pause, resume, pause, scheduled save, manual save
    assert_eq!(
        kinds,
        [
            "configured",
            "paused",
            "resumed",
            "paused",
            "configured",
            "configured"
        ]
    );
    assert_eq!(total, 6);
}

#[tokio::test]
async fn history_is_bounded_and_removed_with_the_crew_member() {
    let (s, id, _t) = setup().await;
    let mut v = R::save(&s.pool, &id, &input("scheduled"), 0, 1)
        .await
        .unwrap()
        .row_version;
    for t in 0..(EVENT_RETENTION + 20) {
        let mut i = input("scheduled");
        i.start_minute = u16::try_from(540 + (t % 2)).unwrap();
        v = R::save(&s.pool, &id, &i, v, 2 + t)
            .await
            .unwrap()
            .row_version;
    }
    let (page, total) = R::events(&s.pool, &id, 0, 10).await.unwrap();
    assert_eq!(total, EVENT_RETENTION);
    assert_eq!(page.len(), 10);
    assert!(page[0].id > page[9].id, "newest first");
    let (rest, _) = R::events(&s.pool, &id, 195, 100).await.unwrap();
    assert_eq!(
        rest.len(),
        5,
        "pagination is bounded by the retention window"
    );
    sqlx::query("PRAGMA foreign_keys=ON")
        .execute(&s.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM crew_members WHERE id=?")
        .bind(&id)
        .execute(&s.pool)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM crew_schedules)+(SELECT COUNT(*) FROM crew_schedule_events)",
    )
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}
