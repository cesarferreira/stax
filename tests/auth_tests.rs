//! Tests for `stax auth` command flags and behavior.

use crate::common;
use common::{OutputAssertions, TestRepo};

#[test]
fn test_auth_help_includes_from_gh_flag() {
    let repo = TestRepo::new();
    let output = repo.run_stax(&["auth", "--help"]);
    output.assert_success();

    let stdout = TestRepo::stdout(&output);
    assert!(
        stdout.contains("--from-gh"),
        "Expected --from-gh in help output, got: {}",
        stdout
    );
}

#[test]
fn test_auth_token_conflicts_with_from_gh() {
    let repo = TestRepo::new();
    let output = repo.run_stax(&["auth", "--token", "abc123", "--from-gh"]);
    output.assert_failure();

    let stderr = TestRepo::stderr(&output);
    assert!(
        stderr.contains("cannot be used with") || stderr.contains("conflicts with"),
        "Expected clap conflict error, got: {}",
        stderr
    );
}

#[test]
fn test_auth_status_command() {
    let repo = TestRepo::new();
    let output = repo.run_stax(&["auth", "status"]);
    output.assert_success();

    let stdout = TestRepo::stdout(&output);
    assert!(
        stdout.contains("Auth status"),
        "Expected auth status header, got: {}",
        stdout
    );
    assert!(
        stdout.contains("Resolution order"),
        "Expected resolution order in status output, got: {}",
        stdout
    );
}

#[cfg(unix)]
#[test]
fn test_auth_token_writes_credentials_with_0600_mode() {
    use std::os::unix::fs::PermissionsExt;

    let repo = TestRepo::new();
    let config_dir = tempfile::TempDir::new().unwrap();
    let config_dir_str = config_dir.path().to_str().unwrap();
    let creds_path = config_dir.path().join(".credentials");

    repo.run_stax_with_env(
        &["auth", "--token", "ghp_initial_token"],
        &[("STAX_CONFIG_DIR", config_dir_str)],
    )
    .assert_success();

    let mode = std::fs::metadata(&creds_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "new credentials file should have mode 0600");

    // Simulate a pre-existing file with overly permissive mode and verify it is tightened.
    std::fs::set_permissions(&creds_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    repo.run_stax_with_env(
        &["auth", "--token", "ghp_updated_token"],
        &[("STAX_CONFIG_DIR", config_dir_str)],
    )
    .assert_success();

    let mode_after = std::fs::metadata(&creds_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode_after, 0o600,
        "existing credentials file should be tightened to mode 0600"
    );
    assert_eq!(
        std::fs::read_to_string(&creds_path).unwrap(),
        "ghp_updated_token"
    );
}
