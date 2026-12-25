//! Integration tests for the T02 persistence foundation.
//!
//! These exercise a real on-disk SQLite database through the embedded
//! migrations and the typed repositories, with explicit transaction
//! rollback, cross-project scope denial, and durable SSE-replay coverage.

use std::path::Path;

use crewbit_store::repo::{
    EventsRepository, KnowledgeRepository, LocalStorageState, OutboxRepository, OutboxState,
    ProjectRepository, ProjectStatus, ScmState,
};
use crewbit_store::{Store, StoreError, StoreOptions};
use sqlx::sqlite::SqlitePool;

const NOW: i64 = 1_700_000_000_000;

/// Open a fresh store in a temporary directory, mirroring production
/// `StoreOptions` (WAL, `foreign_keys`, `busy_timeout`, pool 4).
async fn fresh_store() -> (Store, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let store = Store::open_with_options(StoreOptions {
        database_path: dir.path().join("crewbit.sqlite"),
        max_connections: Some(4),
        ..StoreOptions::default()
    })
    .await
    .expect("fresh store opens and migrates");
    (store, dir)
}

/// Apply the embedded migrations to an already-created database; verifies the
/// migration set is idempotent (no partial re-application) on upgrade.
async fn migrate_store(path: &Path) -> SqlitePool {
    StoreOptions {
        database_path: path.to_path_buf(),
        max_connections: Some(2),
        ..StoreOptions::default()
    }
    .open()
    .await
    .expect("migrated store opens")
}

/// Create a project row (FK target for notes/events) and return its row.
async fn seed_project(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
    slug: &str,
    status: ProjectStatus,
    now: i64,
) {
    ProjectRepository
        .create(
            conn,
            id,
            slug,
            id,
            None,
            status,
            None,
            None,
            &format!("projects/{id}"),
            now,
        )
        .await
        .expect("seed project");
}

#[tokio::test]
async fn fresh_migration_creates_all_t02_tables() {
    let (store, _dir) = fresh_store().await;
    let pool = store.pool;

    let tables: Vec<(String,)> = sqlx::query_as(
        "SELECT name FROM sqlite_master WHERE type IN ('table','view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .expect("list schema objects");

    let names: Vec<String> = tables.into_iter().map(|(n,)| n).collect();
    for expected in [
        "owner_auth",
        "sessions",
        "login_limits",
        "service_identities",
        "settings",
        "secret_refs",
        "audit_events",
        "events",
        "idempotency_keys",
        "projects",
        "repositories",
        "provision_operations",
        "outbox",
        "knowledge_notes",
        "knowledge_versions",
        "knowledge_fts",
        "history_entries",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "missing table/view {expected}"
        );
    }
    assert!(
        names.iter().any(|n| n == "_sqlx_migrations"),
        "SQLx migration table missing"
    );

    // WAL journal mode is active.
    let (journal_mode,): (String,) = sqlx::query_as("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await
        .expect("journal mode");
    assert_eq!(journal_mode, "wal");
}

#[tokio::test]
async fn upgrade_reopen_is_idempotent_and_preserves_data() {
    let (store, dir) = fresh_store().await;
    let pool = store.pool;

    // Create a durable project + outbox + knowledge entry.
    let mut conn = pool.acquire().await.expect("acquire");
    ProjectRepository
        .create(
            &mut conn,
            "proj_u",
            "upgrade-proj",
            "Upgrade",
            None,
            ProjectStatus::Active,
            None,
            None,
            "projects/proj_u",
            NOW,
        )
        .await
        .expect("create project");
    OutboxRepository
        .enqueue(
            &mut conn,
            "op-upgrade",
            "provision.repo",
            &serde_json::json!({"p": 1}),
            NOW,
        )
        .await
        .expect("enqueue");
    drop(conn);

    // Simulate a restart: reopen the same database through migrations again.
    let before_reopen: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .expect("initial applied count");
    let reopened = migrate_store(&dir.path().join("crewbit.sqlite")).await;

    // Applied migrations are unchanged after reopen (no re-run).
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&reopened)
        .await
        .expect("applied count");
    assert_eq!(
        applied, before_reopen,
        "migration set must not re-apply/mutate on reopen"
    );

    // Data survived the reopen.
    let mut conn = reopened.acquire().await.expect("acquire");
    let project = ProjectRepository
        .get_by_id(&mut conn, "proj_u")
        .await
        .expect("project survives");
    assert_eq!(project.slug, "upgrade-proj");
    let entry = OutboxRepository
        .get_by_key(&mut conn, "op-upgrade")
        .await
        .expect("outbox survives");
    assert_eq!(entry.state, OutboxState::Pending);
    // No partial state: counts are exactly as written.
    let note_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM knowledge_notes")
        .fetch_one(&mut *conn)
        .await
        .expect("count notes");
    assert_eq!(note_count, 0);
}

#[tokio::test]
async fn transaction_rollback_leaves_no_partial_state() {
    let (store, _dir) = fresh_store().await;
    let pool = store.pool;
    let mut conn = pool.acquire().await.expect("acquire");

    // Seed a project so a note FK is satisfiable inside the transaction.
    seed_project(&mut conn, "proj_t", "tx-proj", ProjectStatus::Active, NOW).await;

    // Writes across four repositories inside one transaction, then rollback.
    write_and_rollback_tx(&pool).await;

    // None of the rolled-back rows may remain; the seed outside remains.
    assert!(
        matches!(
            ProjectRepository.get_by_id(&mut conn, "proj_tx").await,
            Err(StoreError::NotFound(_))
        ),
        "rolled-back project must not persist"
    );
    assert!(
        matches!(
            KnowledgeRepository
                .get_note_by_id(&mut conn, "note_tx")
                .await,
            Err(StoreError::NotFound(_))
        ),
        "rolled-back note must not persist"
    );
    assert!(
        matches!(
            OutboxRepository.get_by_key(&mut conn, "op-tx").await,
            Err(StoreError::NotFound(_))
        ),
        "rolled-back outbox row must not persist"
    );
    let event_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
        .fetch_one(&pool)
        .await
        .expect("count events");
    assert_eq!(event_count, 0, "rolled-back event must not persist");
    assert!(
        ProjectRepository
            .get_by_id(&mut conn, "proj_t")
            .await
            .is_ok()
    );
}

/// Insert across all four repositories inside a transaction, then roll back so
/// the caller can assert no partial state survives.
async fn write_and_rollback_tx(pool: &SqlitePool) {
    let mut tx = pool.begin().await.expect("begin");
    seed_project(
        &mut tx,
        "proj_tx",
        "tx-inner",
        ProjectStatus::Planned,
        NOW + 1,
    )
    .await;
    KnowledgeRepository
        .create_note(
            &mut tx,
            "note_tx",
            Some("proj_t"),
            "project:proj_t",
            crewbit_store::repo::knowledge::SourceKind::Native,
            "Tx note",
            "active",
            NOW + 1,
        )
        .await
        .expect("create note in tx");
    OutboxRepository
        .enqueue(
            &mut tx,
            "op-tx",
            "provision.branch",
            &serde_json::json!({}),
            NOW + 1,
        )
        .await
        .expect("enqueue in tx");
    EventsRepository
        .append(
            &mut tx,
            "project.created",
            Some("proj_tx"),
            "proj_tx",
            &serde_json::json!({}),
            NOW + 1,
        )
        .await
        .expect("append event in tx");
    tx.rollback().await.expect("rollback");
}

#[tokio::test]
async fn cross_project_scope_is_denied() {
    let (store, _dir) = fresh_store().await;
    let pool = store.pool;
    let mut conn = pool.acquire().await.expect("acquire");

    let now = NOW;
    ProjectRepository
        .create(
            &mut conn,
            "proj_x",
            "x",
            "X",
            None,
            ProjectStatus::Active,
            None,
            None,
            "projects/proj_x",
            now,
        )
        .await
        .expect("create x");
    ProjectRepository
        .create(
            &mut conn,
            "proj_y",
            "y",
            "Y",
            None,
            ProjectStatus::Active,
            None,
            None,
            "projects/proj_y",
            now,
        )
        .await
        .expect("create y");
    KnowledgeRepository
        .create_note(
            &mut conn,
            "n_x",
            Some("proj_x"),
            "project:proj_x",
            crewbit_store::repo::knowledge::SourceKind::Native,
            "X note",
            "active",
            now,
        )
        .await
        .expect("create note x");

    // A project-scoped listing for y must not expose x's note.
    let y_notes = KnowledgeRepository
        .list_notes(&mut conn, "proj_y", 50)
        .await
        .expect("list y");
    assert!(y_notes.is_empty(), "cross-project note must not leak");

    // FTS search scoped to y also returns nothing.
    let y_hits = KnowledgeRepository
        .search(&mut conn, "proj_y", "note", 10)
        .await
        .expect("search y");
    assert!(y_hits.is_empty(), "cross-project FTS hit must not leak");

    // A project for x resolves only within its own scope; there is no global
    // list in this T02 surface, so the durable history row is also scoped.
    let events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM knowledge_notes WHERE project_id = 'proj_x' AND id = 'n_x'",
    )
    .fetch_one(&mut *conn)
    .await
    .expect("scoped count");
    assert_eq!(events, 1);
}

#[tokio::test]
async fn durable_sse_replay_recovers_after_reopen() {
    let (store, dir) = fresh_store().await;
    let pool = store.pool;
    let mut conn = pool.acquire().await.expect("acquire");

    for i in 0..3 {
        EventsRepository
            .append(
                &mut conn,
                "task.updated",
                Some("proj_s"),
                "task_s",
                &serde_json::json!({"i": i}),
                NOW + i,
            )
            .await
            .expect("append");
    }
    drop(conn);

    // Reopen (durable events) and replay from a subscriber cursor using the
    // same Last-Event-ID semantics across a restart boundary.
    let reopened = migrate_store(&dir.path().join("crewbit.sqlite")).await;
    let mut conn = reopened.acquire().await.expect("acquire");
    let latest = EventsRepository
        .latest_sequence(&mut conn)
        .await
        .expect("latest");
    assert_eq!(latest, 3);

    // Client already saw seq 2 (Last-Event-ID=2); replay should deliver seq 3 only.
    let delta = EventsRepository
        .replay(&mut conn, 2, Some("task.updated"), 10)
        .await
        .expect("replay after reopen");
    assert_eq!(delta.len(), 1);
    assert_eq!(delta[0].sequence, 3);
    assert_eq!(delta[0].redacted_payload["i"], 2);
}

#[tokio::test]
async fn local_storage_state_blocks_until_manifest_verified() {
    let (store, _dir) = fresh_store().await;
    let pool = store.pool;
    let mut conn = pool.acquire().await.expect("acquire");

    let project = ProjectRepository
        .create(
            &mut conn,
            "proj_l",
            "local-proj",
            "Local",
            None,
            ProjectStatus::Planned,
            None,
            None,
            "projects/proj_l",
            NOW,
        )
        .await
        .expect("create");
    assert_eq!(project.local_storage_state, LocalStorageState::Preparing);

    // A ready transition without a manifest digest is rejected.
    assert!(matches!(
        ProjectRepository
            .set_local_storage(
                &mut conn,
                "proj_l",
                LocalStorageState::Ready,
                None,
                project.row_version,
                NOW + 1
            )
            .await,
        Err(StoreError::Invalid(_))
    ));

    // Blocked is a valid explicit state (e.g. local FS failure).
    let blocked = ProjectRepository
        .set_local_storage(
            &mut conn,
            "proj_l",
            LocalStorageState::Blocked,
            None,
            project.row_version,
            NOW + 1,
        )
        .await
        .expect("blocked");
    assert_eq!(blocked.local_storage_state, LocalStorageState::Blocked);
    // SCM is independent and still not_configured.
    assert_eq!(blocked.scm_state, ScmState::NotConfigured);
}

type MigratedRow = (
    String,
    String,
    i64,
    String,
    i64,
    Option<String>,
    String,
    i64,
);

/// Migration 0017 rebuilds `integrations` into instance rows; a database created at 0016 keeps its data.
#[tokio::test]
async fn migration_0017_preserves_integration_rows_from_0016() {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("crewbit.sqlite");
    let old = sqlx::migrate::Migrator {
        migrations: std::borrow::Cow::Owned(
            crewbit_store::MIGRATOR
                .migrations
                .iter()
                .filter(|m| m.version <= 16)
                .cloned()
                .collect(),
        ),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .expect("open");
    old.run(&pool).await.expect("migrate to 0016");
    sqlx::query("INSERT INTO integrations(id,kind,enabled,status,config_revision,observed_version,capabilities_json,created_at,updated_at) VALUES('codex','codex',1,'connected',3,'codex-cli 1.0','[\"cli\"]',10,20)")
        .execute(&pool)
        .await
        .expect("seed 0016 row");
    sqlx::query("INSERT INTO integrations(id,kind,enabled,status,created_at,updated_at) VALUES('open_code','open_code',0,'disabled',11,21)")
        .execute(&pool)
        .await
        .expect("seed disabled row");
    pool.close().await;

    let pool = migrate_store(&path).await;
    let rows: Vec<MigratedRow> = sqlx::query_as(
        "SELECT id,kind,enabled,status,config_revision,observed_version,capabilities_json,created_at FROM integrations ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .expect("rows");
    assert_eq!(rows.len(), 2);
    // A CLI that merely answered --version is "detected", never "connected", after the tiering change.
    assert_eq!(rows[0].0, "codex");
    assert_eq!(
        (rows[0].2, rows[0].3.as_str(), rows[0].4),
        (1, "detected", 3)
    );
    assert_eq!(rows[0].5.as_deref(), Some("codex-cli 1.0"));
    assert_eq!(rows[0].6, "[\"cli\"]");
    assert_eq!(rows[0].7, 10);
    assert_eq!(
        (rows[1].0.as_str(), rows[1].2, rows[1].3.as_str()),
        ("open_code", 0, "disabled")
    );
    let secret_ref: Option<String> =
        sqlx::query_scalar("SELECT secret_ref FROM integrations WHERE id='codex'")
            .fetch_one(&pool)
            .await
            .expect("secret_ref column");
    assert!(secret_ref.is_none());
}
