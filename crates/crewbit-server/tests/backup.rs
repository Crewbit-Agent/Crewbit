//! Backup and restore drill (#23) against disposable directories, including the real `crewbit` binary.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use crewbit_server::backup;
use crewbit_store::StoreOptions;

const NOW: i64 = 1_800_000_000_000;

async fn open(data: &Path) -> sqlx::SqlitePool {
    StoreOptions {
        database_path: data.join("crewbit.sqlite"),
        ..StoreOptions::default()
    }
    .open()
    .await
    .unwrap()
}

/// A data directory with one project, a live session, a held alert, and things a backup must leave out.
async fn fixture(root: &Path) -> (PathBuf, sqlx::SqlitePool) {
    let data = root.join("data");
    let pool = open(&data).await;
    let project = data.join("projects/proj_a");
    std::fs::create_dir_all(project.join(".git/refs/heads")).unwrap();
    std::fs::write(project.join("manifest.json"), "{}").unwrap();
    std::fs::write(project.join("notes.md"), "hello").unwrap();
    std::os::unix::fs::symlink("/etc/hosts", project.join("outside")).unwrap();
    std::fs::write(data.join("master.key"), "k".repeat(64)).unwrap();
    std::fs::create_dir_all(data.join("runtime/exec")).unwrap();
    std::fs::write(data.join("runtime/exec/scratch"), "temp").unwrap();
    for sql in [
        "INSERT INTO projects(id,slug,name,status,local_storage_state,storage_relpath,scm_state,created_at,updated_at) VALUES('proj_a','a','A','active','ready','projects/proj_a','not_configured',1,1)",
        "INSERT INTO settings(key,json_value,updated_at) VALUES('fixture.marker','\"kept\"',1)",
        "INSERT INTO notification_outbox(id,kind,severity,subject,body,not_before,created_at,state,channel_id) VALUES(1,'crew.report','info','s','b',1,1,'pending','c')",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    (data, pool)
}

async fn text(pool: &sqlx::SqlitePool, sql: &'static str) -> String {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn backup_taken_while_open_restores_consistently_into_an_empty_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, pool) = fixture(tmp.path()).await;
    let out = tmp.path().join("backup");
    let made = backup::create(&data, &data.join("crewbit.sqlite"), &out, NOW)
        .await
        .unwrap();
    assert_eq!((made.projects, made.skipped_links), (1, 1));
    // only the database and project storage: never the key, runtime scratch or links
    assert!(!out.join("master.key").exists());
    assert!(!out.join("runtime").exists());
    assert!(std::fs::symlink_metadata(out.join("projects/proj_a/outside")).is_err());
    pool.close().await;

    let target = tmp.path().join("restored");
    backup::restore(&out, &target, &target.join("crewbit.sqlite"), NOW)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(target.join("projects/proj_a/notes.md")).unwrap(),
        "hello"
    );
    assert!(target.join("projects/proj_a/.git/refs/heads").is_dir());
    let restored = open(&target).await;
    assert_eq!(
        text(
            &restored,
            "SELECT json_value FROM settings WHERE key='fixture.marker'"
        )
        .await,
        "\"kept\""
    );
    assert_eq!(
        text(&restored, "SELECT state FROM notification_outbox").await,
        "skipped"
    );
    assert_eq!(
        text(
            &restored,
            "SELECT CAST(paused AS TEXT) FROM scheduler_settings"
        )
        .await,
        "1"
    );
    // the backup itself is unchanged and can be used again
    backup::verify(&out).await.unwrap();
}

#[tokio::test]
async fn damaged_unsafe_or_occupied_targets_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, pool) = fixture(tmp.path()).await;
    let database = data.join("crewbit.sqlite");
    pool.close().await;
    assert!(
        backup::create(&data, &database, &data.join("inside"), NOW)
            .await
            .is_err()
    );
    let out = tmp.path().join("backup");
    backup::create(&data, &database, &out, NOW).await.unwrap();
    assert!(
        backup::create(&data, &database, &out, NOW).await.is_err(),
        "never overwrites a backup"
    );

    // restore never writes into a directory that already holds something
    assert!(backup::restore(&out, &data, &database, NOW).await.is_err());

    let target = tmp.path().join("restored");
    let refused = async |why: &str| {
        assert!(
            backup::restore(&out, &target, &target.join("crewbit.sqlite"), NOW)
                .await
                .is_err(),
            "{why}"
        );
        assert!(!target.exists(), "{why}: nothing is written");
    };
    let notes = out.join("projects/proj_a/notes.md");
    std::fs::write(&notes, "HELLO").unwrap();
    refused("changed file").await;
    std::fs::write(&notes, "hello").unwrap();
    std::fs::write(out.join("projects/proj_a/extra"), "x").unwrap();
    refused("unlisted file").await;
    std::fs::remove_file(out.join("projects/proj_a/extra")).unwrap();

    let manifest = out.join("backup-manifest.json");
    let original = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        original.replace("projects/proj_a/notes.md", "projects/../../escape"),
    )
    .unwrap();
    refused("path traversal").await;
    std::fs::write(
        &manifest,
        original.replace("\"schema_version\": ", "\"schema_version\": 9"),
    )
    .unwrap();
    refused("newer schema").await;
    std::fs::remove_file(&manifest).unwrap();
    refused("incomplete backup").await;

    // a project whose files are gone cannot produce a backup that looks fine
    std::fs::remove_file(data.join("projects/proj_a/manifest.json")).unwrap();
    assert!(
        backup::create(&data, &database, &tmp.path().join("partial"), NOW)
            .await
            .is_err()
    );
    assert!(!tmp.path().join("partial/backup-manifest.json").exists());
}

#[tokio::test]
async fn the_command_line_backs_up_plans_and_restores() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, pool) = fixture(tmp.path()).await;
    pool.close().await;
    let (out, target) = (tmp.path().join("backup"), tmp.path().join("restored"));
    let run = |args: &[&str], dir: &Path| {
        let done = Command::new(env!("CARGO_BIN_EXE_crewbit"))
            .arg("admin")
            .args(args)
            .arg("--data-dir")
            .arg(dir)
            .env_remove("CREWBIT_DATABASE_PATH")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stdout).into_owned()
            + &String::from_utf8_lossy(&done.stderr);
        (done.status.success(), said)
    };
    let out_s = out.to_str().unwrap();
    let (ok, said) = run(&["backup", "--out", out_s], &data);
    assert!(
        ok && said.contains("master key file is not included"),
        "{said}"
    );
    let (ok, said) = run(&["restore-plan", "--from", out_s], &target);
    assert!(ok && said.contains("Nothing was changed"), "{said}");
    assert!(!target.exists());
    let (ok, said) = run(&["restore-confirm", "--from", out_s], &target);
    assert!(ok && said.contains("scheduler is paused"), "{said}");
    assert!(target.join("crewbit.sqlite").is_file());
    let (ok, _) = run(&["restore-confirm", "--from", out_s], &target);
    assert!(!ok, "a second restore into the same directory is refused");
}
