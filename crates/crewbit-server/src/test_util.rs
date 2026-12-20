//! Test-only helpers shared across server unit tests.

/// Open a throwaway SQLite pool with migrations applied.
///
/// # Panics
///
/// Panics when the store cannot be opened; tests require a working store.
///
/// # Errors
///
/// Never returns `Err` directly; panics instead so tests fail fast.
pub async fn test_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("temp dir");
    let options = crewbit_store::StoreOptions {
        database_path: dir.path().join("test.sqlite"),
        ..crewbit_store::StoreOptions::default()
    };
    let pool = options.open().await.expect("open test store");
    (pool, dir)
}
