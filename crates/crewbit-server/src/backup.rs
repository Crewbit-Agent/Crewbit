//! Owner-local backup and restore (#23), used by `crewbit admin`.
//!
//! A backup is a plain directory: a consistent SQLite snapshot (`VACUUM INTO`), the project storage tree and a
//! checksum manifest. Only those two things are ever read (an allowlist), so the master key file, transient runtime
//! directories and anything else in the data directory cannot end up inside it. Restore writes only into an empty
//! directory; nothing existing is overwritten or deleted.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use crewbit_store::repo::crew_scheduler::CrewSchedulerRepository;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

const FORMAT: &str = "crewbit-backup";
const VERSION: u32 = 1;
const DATABASE: &str = "crewbit.sqlite";
const PROJECTS: &str = "projects";
const MANIFEST: &str = "backup-manifest.json";

/// One file of a backup.
#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    path: String,
    size: u64,
    sha256: String,
}

/// The checksum manifest written last, so a backup without one is incomplete.
#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    format: String,
    version: u32,
    /// Creation time, milliseconds since the epoch.
    pub created_at: i64,
    /// Crewbit version that wrote it.
    pub app_version: String,
    /// Newest applied database migration.
    pub schema_version: i64,
    /// Projects recorded in the database.
    pub projects: i64,
    /// Encrypted credentials recorded in the database; they need the separately kept master key.
    pub credentials: i64,
    /// Symbolic links found in project storage and left out.
    pub skipped_links: u64,
    dirs: Vec<String>,
    /// Every file, with size and checksum.
    pub files: Vec<Entry>,
}

type Result<T> = std::result::Result<T, String>;

fn io(what: &str, path: &Path) -> impl FnOnce(std::io::Error) -> String {
    let at = format!("{what} {}", path.display());
    move |e| format!("{at}: {e}")
}

fn db(e: impl std::fmt::Display) -> String {
    format!("database: {e}")
}

/// `true` when nothing is there, or an empty directory is.
fn vacant(path: &Path) -> Result<bool> {
    match std::fs::read_dir(path) {
        Ok(mut entries) => Ok(entries.next().is_none()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(format!("cannot use {}: {e}", path.display())),
    }
}

fn private_dir(path: &Path) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(io("cannot create", path))
}

/// Resolve a path that may not exist yet through its nearest existing ancestor.
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    for base in absolute.ancestors() {
        if let (Ok(real), Ok(rest)) = (std::fs::canonicalize(base), absolute.strip_prefix(base)) {
            return real.join(rest);
        }
    }
    absolute
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Copy one file and return the size and checksum of the bytes written.
fn copy_hashed(from: &Path, to: &Path) -> Result<(u64, String)> {
    let mut source = std::fs::File::open(from).map_err(io("cannot read", from))?;
    let mode = source
        .metadata()
        .map_err(io("cannot read", from))?
        .permissions()
        .mode()
        & 0o700;
    let mut target = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(io("cannot create", to))?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = source.read(&mut buf).map_err(io("cannot read", from))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        target
            .write_all(&buf[..n])
            .map_err(io("cannot write", to))?;
        size += n as u64;
    }
    // git keeps read-only objects and executable hooks: keep the owner's bits, drop group and world access
    target
        .set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(io("cannot set permissions on", to))?;
    target.sync_all().map_err(io("cannot write", to))?;
    Ok((size, hex(&hash.finalize())))
}

fn checksum(path: &Path) -> Result<(u64, String)> {
    let mut source = std::fs::File::open(path).map_err(io("cannot read", path))?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = source.read(&mut buf).map_err(io("cannot read", path))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        size += n as u64;
    }
    Ok((size, hex(&hash.finalize())))
}

/// Walk `root/rel` without following links, collecting relative directory and file names.
fn walk(
    root: &Path,
    rel: &str,
    dirs: &mut Vec<String>,
    files: &mut Vec<String>,
    links: &mut u64,
) -> Result<()> {
    let here = root.join(rel);
    let entries = match std::fs::read_dir(&here) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && rel == PROJECTS => return Ok(()),
        Err(e) => return Err(format!("cannot read {}: {e}", here.display())),
    };
    dirs.push(rel.to_owned());
    for entry in entries {
        let entry = entry.map_err(io("cannot read", &here))?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("a file name in {} is not UTF-8", here.display()))?;
        let child = format!("{rel}/{name}");
        let kind = entry
            .file_type()
            .map_err(io("cannot read", &entry.path()))?;
        if kind.is_symlink() {
            *links += 1;
        } else if kind.is_dir() {
            walk(root, &child, dirs, files, links)?;
        } else if kind.is_file() {
            files.push(child);
        }
    }
    Ok(())
}

/// A manifest path may only name the database or something below `projects/`.
fn safe(path: &str) -> bool {
    let relative = Path::new(path)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    relative && (path == DATABASE || path == PROJECTS || path.starts_with("projects/"))
}

async fn connect(path: &Path, write: bool) -> Result<SqliteConnection> {
    SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(false)
            .read_only(!write)
            .busy_timeout(std::time::Duration::from_secs(10)),
    )
    .await
    .map_err(db)
}

/// Facts read from a snapshot, after it passed the integrity check and every project has its files.
async fn inspect(database: &Path, files: &BTreeSet<&str>) -> Result<(i64, i64, i64)> {
    let mut conn = connect(database, false).await?;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut conn)
        .await
        .map_err(db)?;
    if integrity != "ok" {
        return Err(format!(
            "the database failed its integrity check: {integrity}"
        ));
    }
    let schema: i64 =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success=1")
            .fetch_one(&mut conn)
            .await
            .map_err(db)?;
    let projects: Vec<String> = sqlx::query_scalar("SELECT storage_relpath FROM projects")
        .fetch_all(&mut conn)
        .await
        .map_err(db)?;
    for rel in &projects {
        if !files.contains(format!("{rel}/manifest.json").as_str()) {
            return Err(format!("project storage {rel} is missing or incomplete"));
        }
    }
    let credentials: i64 = sqlx::query_scalar("SELECT count(*) FROM secret_refs")
        .fetch_one(&mut conn)
        .await
        .map_err(db)?;
    conn.close().await.map_err(db)?;
    let count = i64::try_from(projects.len()).unwrap_or(i64::MAX);
    Ok((schema, count, credentials))
}

/// Back up `database` and the project storage of `data_dir` into the empty directory `out`.
///
/// # Errors
/// Refuses a non-empty or nested target and fails when the result would not be consistent.
pub async fn create(data_dir: &Path, database: &Path, out: &Path, now: i64) -> Result<Manifest> {
    if !database.is_file() {
        return Err(format!("no database at {}", database.display()));
    }
    if resolved(out).starts_with(resolved(data_dir)) {
        return Err("the backup must be written outside the data directory".to_owned());
    }
    if !vacant(out)? {
        return Err(format!("{} is not empty", out.display()));
    }
    private_dir(out)?;
    let snapshot = out.join(DATABASE);
    let target = snapshot
        .to_str()
        .ok_or("the backup path is not UTF-8")?
        .to_owned();
    let mut conn = connect(database, true).await?;
    sqlx::query("VACUUM INTO ?1")
        .bind(target)
        .execute(&mut conn)
        .await
        .map_err(db)?;
    conn.close().await.map_err(db)?;
    std::fs::set_permissions(&snapshot, std::fs::Permissions::from_mode(0o600))
        .map_err(io("cannot set permissions on", &snapshot))?;

    let (mut dirs, mut names, mut skipped_links) = (Vec::new(), Vec::new(), 0);
    walk(
        data_dir,
        PROJECTS,
        &mut dirs,
        &mut names,
        &mut skipped_links,
    )?;
    dirs.sort();
    names.sort();
    for dir in &dirs {
        private_dir(&out.join(dir))?;
    }
    let (size, sha256) = checksum(&snapshot)?;
    let mut files = vec![Entry {
        path: DATABASE.to_owned(),
        size,
        sha256,
    }];
    for path in names {
        let (size, sha256) = copy_hashed(&data_dir.join(&path), &out.join(&path))?;
        files.push(Entry { path, size, sha256 });
    }
    let listed = files.iter().map(|f| f.path.as_str()).collect();
    let (schema_version, projects, credentials) = inspect(&snapshot, &listed).await?;
    let manifest = Manifest {
        format: FORMAT.to_owned(),
        version: VERSION,
        created_at: now,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        schema_version,
        projects,
        credentials,
        skipped_links,
        dirs,
        files,
    };
    let text = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    let path = out.join(MANIFEST);
    std::fs::write(&path, text).map_err(io("cannot write", &path))?;
    Ok(manifest)
}

/// Check a backup without changing anything: manifest, every checksum, database integrity and project storage.
///
/// # Errors
/// Fails on any missing, altered, unexpected or unsafe entry, or a backup from a newer Crewbit.
pub async fn verify(from: &Path) -> Result<Manifest> {
    let path = from.join(MANIFEST);
    let text = std::fs::read(&path).map_err(io("not a complete backup, cannot read", &path))?;
    let manifest: Manifest =
        serde_json::from_slice(&text).map_err(|e| format!("invalid manifest: {e}"))?;
    if manifest.format != FORMAT || manifest.version != VERSION {
        return Err("unsupported backup format".to_owned());
    }
    let newest = crewbit_store::MIGRATOR.iter().map(|m| m.version).max();
    if newest.is_none_or(|n| manifest.schema_version > n) {
        return Err("this backup was made by a newer Crewbit; upgrade before restoring".to_owned());
    }
    let names: BTreeSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    if !names.contains(DATABASE)
        || names.len() != manifest.files.len()
        || !names.iter().all(|p| safe(p))
        || !manifest.dirs.iter().all(|p| safe(p))
    {
        return Err("the manifest lists an unsafe, duplicate or missing entry".to_owned());
    }
    // what is on disk must be exactly what is listed; a link could otherwise redirect a checked path
    let (mut dirs, mut found, mut links) = (Vec::new(), Vec::new(), 0);
    walk(from, PROJECTS, &mut dirs, &mut found, &mut links)?;
    found.push(DATABASE.to_owned());
    if links > 0 || found.iter().map(String::as_str).collect::<BTreeSet<_>>() != names {
        return Err("the backup contents differ from its manifest".to_owned());
    }
    for entry in &manifest.files {
        let path = from.join(&entry.path);
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(format!("{} is not a regular file", entry.path));
        }
        let (size, sha256) = checksum(&path)?;
        if size != entry.size || sha256 != entry.sha256 {
            return Err(format!("{} is damaged or was changed", entry.path));
        }
    }
    inspect(&from.join(DATABASE), &names).await?;
    Ok(manifest)
}

/// Check that `data_dir` and `database` can receive a restore.
///
/// # Errors
/// Fails when either already holds anything.
pub fn check_target(data_dir: &Path, database: &Path) -> Result<()> {
    if !vacant(data_dir)? {
        return Err(format!(
            "{} is not empty; restore only writes into a new or empty directory",
            data_dir.display()
        ));
    }
    if database.exists() {
        return Err(format!("{} already exists", database.display()));
    }
    Ok(())
}

/// Restore a verified backup into an empty data directory.
///
/// The database is moved into place last, so an interrupted
/// restore never looks like a complete installation. Sessions are revoked, the scheduler is paused and alerts held
/// for later are dropped, so the restored instance does not act on its own before the owner has looked at it.
///
/// # Errors
/// Fails before writing when the backup or target is unfit.
pub async fn restore(from: &Path, data_dir: &Path, database: &Path, now: i64) -> Result<Manifest> {
    check_target(data_dir, database)?;
    let manifest = verify(from).await?;
    private_dir(data_dir)?;
    for dir in &manifest.dirs {
        private_dir(&data_dir.join(dir))?;
    }
    if let Some(parent) = database.parent() {
        private_dir(parent)?;
    }
    let mut staged = database.as_os_str().to_owned();
    staged.push(".restoring");
    let staged = PathBuf::from(staged);
    for entry in &manifest.files {
        let to = if entry.path == DATABASE {
            staged.clone()
        } else {
            data_dir.join(&entry.path)
        };
        let (size, sha256) = copy_hashed(&from.join(&entry.path), &to)?;
        if size != entry.size || sha256 != entry.sha256 {
            return Err(format!(
                "{} changed while restoring; empty the target and try again",
                entry.path
            ));
        }
    }
    let pool = crewbit_store::StoreOptions {
        database_path: staged.clone(),
        max_connections: Some(1),
        wal: false,
    }
    .open()
    .await
    .map_err(|e| format!("cannot open the restored database: {e}"))?;
    let mut conn = pool.acquire().await.map_err(db)?;
    crewbit_store::AuthRepository
        .revoke_all_sessions(&mut conn, now)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("UPDATE notification_outbox SET state='skipped' WHERE state='pending'")
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    drop(conn);
    CrewSchedulerRepository::set_global_paused(&pool, true, now)
        .await
        .map_err(|e| e.to_string())?;
    pool.close().await;
    std::fs::rename(&staged, database).map_err(io("cannot finish", database))?;
    Ok(manifest)
}
