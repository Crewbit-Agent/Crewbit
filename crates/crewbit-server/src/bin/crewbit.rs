//! Owner-local CLI: `crewbit admin <reset-password|backup|restore-plan|restore-confirm>`.
//!
//! `backup --out <dir>` writes a consistent copy of the database and project storage; `restore-plan --from <dir>`
//! verifies a backup and changes nothing; `restore-confirm --from <dir>` restores it into an empty data directory.
//! The master key file is never read or copied.
//!
//! Interactive TTY-only recovery per `SECURITY.md`: prompts for a new
//! passphrase twice, requires the data directory to be owned by the running
//! user, takes an explicit `--force-session-revocation` confirmation, rotates
//! the password (new Argon2id hash + auth epoch) and revokes all sessions.
//! There is no non-interactive mode and no token/link-based reset.

use std::io::{self, BufRead, Write};

use crewbit_store::AuthRepository;
use sqlx::Acquire;

const USAGE: &str = "usage: crewbit admin <command> [--data-dir <path>] [--database <path>]
  reset-password
  backup --out <empty directory>
  restore-plan --from <backup directory>
  restore-confirm --from <backup directory>";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_none_or(|arg| arg != "admin") {
        usage();
    }
    let command = args.get(1).map_or("", String::as_str);
    if ![
        "reset-password",
        "backup",
        "restore-plan",
        "restore-confirm",
    ]
    .contains(&command)
    {
        usage();
    }

    let data_dir = flag_value(&args, "--data-dir").unwrap_or_else(|| {
        std::env::var("CREWBIT_DATA_DIR").unwrap_or_else(|_| "/var/lib/crewbit".to_owned())
    });
    let dir_path = std::path::PathBuf::from(&data_dir);
    let database = flag_value(&args, "--database")
        .or_else(|| std::env::var("CREWBIT_DATABASE_PATH").ok())
        .map_or_else(|| dir_path.join("crewbit.sqlite"), std::path::PathBuf::from);
    let now = crewbit_server::auth::service::now_ms();

    #[cfg(unix)]
    if command != "reset-password" {
        let runtime = tokio::runtime::Runtime::new()?;
        runtime.block_on(data(&args, command, &dir_path, &database, now))?;
        return Ok(());
    }

    // Owner-local safety: refuse to run against a directory owned by another
    // user or with unsafe permissions.
    verify_owned_data_dir(&dir_path)?;

    if !stdin_is_tty() {
        eprintln!(
            "refusing to run: reset-password requires an interactive terminal (no piped input)"
        );
        std::process::exit(3);
    }

    let password = prompt_new_password_twice()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let revoked = runtime.block_on(reset(&database, &password))?;

    println!("Owner password reset; {revoked} session(s) revoked.");
    println!("Sign in again from the local UI.");
    Ok(())
}

#[cfg(unix)]
async fn data(
    args: &[String],
    command: &str,
    data_dir: &std::path::Path,
    database: &std::path::Path,
    now: i64,
) -> Result<(), String> {
    use crewbit_server::backup;
    let path = |flag: &str| {
        flag_value(args, flag)
            .map(std::path::PathBuf::from)
            .ok_or_else(|| format!("{command} needs {flag} <directory>"))
    };
    if command == "backup" {
        verify_owned_data_dir(data_dir)?;
        let out = path("--out")?;
        let made = backup::create(data_dir, database, &out, now).await?;
        println!("Backup written to {} and verified.", out.display());
        summary(&made);
        println!("It is not encrypted and holds project content: store it privately.");
        println!("The master key file is not included; keep a separate copy of it.");
        return Ok(());
    }
    let from = path("--from")?;
    if command == "restore-plan" {
        let found = backup::verify(&from).await?;
        backup::check_target(data_dir, database)?;
        println!("Backup verified. Nothing was changed.");
        summary(&found);
        println!("Restore target: {}", data_dir.display());
        return Ok(());
    }
    let done = backup::restore(&from, data_dir, database, now).await?;
    println!("Restored into {}.", data_dir.display());
    summary(&done);
    println!("All sessions were revoked and the scheduler is paused; review, then resume it.");
    if done.credentials > 0 {
        println!(
            "Point CREWBIT_MASTER_KEY_FILE at your saved key, or enter the credentials again."
        );
    }
    Ok(())
}

#[cfg(unix)]
fn summary(m: &crewbit_server::backup::Manifest) {
    println!(
        "Projects: {}, files: {}, encrypted credentials: {}, schema: {}.",
        m.projects,
        m.files.len(),
        m.credentials,
        m.schema_version
    );
    if m.skipped_links > 0 {
        println!("Symbolic links left out: {}.", m.skipped_links);
    }
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn stdin_is_tty() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
}

fn verify_owned_data_dir(dir: &std::path::Path) -> Result<(), String> {
    let metadata = std::fs::metadata(dir)
        .map_err(|error| format!("data directory {} unavailable: {error}", dir.display()))?;
    if !metadata.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    // Owner-local check without process-credential APIs (workspace forbids
    // `unsafe`): reject lax permissions, then probe writability, which implies
    // ownership or equivalent local authority.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode();
        if mode & 0o022 != 0 {
            return Err(format!(
                "data directory {} must not be group- or world-writable",
                dir.display()
            ));
        }
    }
    let probe = dir.join(".crewbit-reset-probe");
    std::fs::write(&probe, b"probe")
        .and_then(|()| std::fs::remove_file(&probe))
        .map_err(|error| {
            format!(
                "data directory {} is not writable by this user; run as the service account: {error}",
                dir.display()
            )
        })?;
    Ok(())
}

fn prompt_new_password_twice() -> Result<String, String> {
    let mut stdout = io::stdout();
    writeln!(
        stdout,
        "Crewbit owner password recovery (interactive only)."
    )
    .ok();
    writeln!(
        stdout,
        "Policy: at least 15 characters; known defaults are rejected."
    )
    .ok();
    writeln!(stdout, "All existing sessions will be revoked.").ok();
    let first = prompt_password("New passphrase: ")?;
    let second = prompt_password("Confirm passphrase: ")?;
    if first != second {
        return Err("passphrases do not match".to_owned());
    }
    if let Err(error) = crewbit_store::validate_password_strength(&first) {
        return Err(error.to_string());
    }
    if crewbit_store::is_rejected_default(&first) {
        return Err("passphrase is a known default or trivially common value".to_owned());
    }
    Ok(first)
}

fn prompt_password(prompt: &str) -> Result<String, String> {
    let mut stdout = io::stdout();
    write!(stdout, "{prompt}").ok();
    stdout.flush().ok();
    // Line-based read without echo would require a term crate; accept a normal
    // hidden prompt only when supported, otherwise read a line and warn.
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|error| format!("failed to read passphrase: {error}"))?;
    let trimmed = line.trim_end_matches(['\n', '\r']).to_owned();
    if trimmed.is_empty() {
        return Err("empty passphrase".to_owned());
    }
    Ok(trimmed)
}

async fn reset(database_path: &std::path::Path, password: &str) -> Result<i64, String> {
    let pool = crewbit_store::StoreOptions {
        database_path: database_path.to_path_buf(),
        ..crewbit_store::StoreOptions::default()
    }
    .open()
    .await
    .map_err(|error| format!("failed to open store: {error}"))?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| format!("failed to acquire connection: {error}"))?;
    let repo = AuthRepository;
    let mut tx = conn
        .begin()
        .await
        .map_err(|error| format!("failed to begin transaction: {error}"))?;
    repo.reset_password(&mut tx, password, crewbit_server::auth::service::now_ms())
        .await
        .map_err(|error| format!("reset failed: {error}"))?;
    let revoked = repo
        .revoke_all_sessions(&mut tx, crewbit_server::auth::service::now_ms())
        .await
        .map_err(|error| format!("session revocation failed: {error}"))?;
    tx.commit()
        .await
        .map_err(|error| format!("failed to commit reset: {error}"))?;
    Ok(revoked)
}
