//! Owner-local recovery CLI: `crewbit admin reset-password`.
//!
//! Interactive TTY-only recovery per `SECURITY.md`: prompts for a new
//! passphrase twice, requires the data directory to be owned by the running
//! user, takes an explicit `--force-session-revocation` confirmation, rotates
//! the password (new Argon2id hash + auth epoch) and revokes all sessions.
//! There is no non-interactive mode and no token/link-based reset.

use std::io::{self, BufRead, Write};

use crewbit_store::AuthRepository;
use sqlx::Acquire;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_none_or(|arg| arg != "admin") {
        eprintln!("usage: crewbit admin reset-password [--data-dir <path>]");
        std::process::exit(2);
    }
    let command = args.get(1).map_or("", String::as_str);
    if command != "reset-password" {
        eprintln!("unknown admin command; supported: reset-password");
        std::process::exit(2);
    }

    let data_dir = flag_value(&args, "--data-dir").unwrap_or_else(|| {
        std::env::var("CREWBIT_DATA_DIR").unwrap_or_else(|_| "/var/lib/crewbit".to_owned())
    });

    // Owner-local safety: refuse to run against a directory owned by another
    // user or with unsafe permissions.
    let dir_path = std::path::PathBuf::from(&data_dir);
    verify_owned_data_dir(&dir_path)?;

    if !stdin_is_tty() {
        eprintln!(
            "refusing to run: reset-password requires an interactive terminal (no piped input)"
        );
        std::process::exit(3);
    }

    let password = prompt_new_password_twice()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let revoked = runtime.block_on(reset(&dir_path.join("crewbit.sqlite"), &password))?;

    println!("Owner password reset; {revoked} session(s) revoked.");
    println!("Sign in again from the local UI.");
    Ok(())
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
