//! Startup fails safely without a build or with invalid configuration.
use std::process::Command;

#[test]
fn missing_spa_fails_in_a_clean_zero_integration_environment() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_crewbit-server"))
        .env_clear()
        .env("CREWBIT_WEB_DIR", directory.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("built SPA not found")
    );
}

#[test]
fn invalid_origin_is_rejected_without_echoing_its_value() {
    let output = Command::new(env!("CARGO_BIN_EXE_crewbit-server"))
        .env_clear()
        .env(
            "CREWBIT_PUBLIC_ORIGIN",
            "https://fixture-user:fixture-value@example.invalid",
        )
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("CREWBIT_PUBLIC_ORIGIN"));
    assert!(!stderr.contains("fixture-value"));
}
