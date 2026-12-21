//! Tests for `st create <name> -m "message"`.
//!
//! Regression: when a positional branch name was supplied, the `-m` commit
//! message was silently dropped (only staging happened), leaving an empty
//! branch. The message must be committed while the branch keeps the explicit
//! name.

use crate::common;

use common::{OutputAssertions, TestRepo};

#[test]
fn test_create_with_name_and_message_commits_with_that_message() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    let trunk_head = repo.get_commit_sha("HEAD");

    repo.create_file("feature.txt", "feature work\n");

    let output = repo.run_stax(&["create", "my-feature", "-a", "-m", "Add my feature"]);
    output.assert_success();

    // The branch keeps the explicit name, not the commit message.
    let branch = repo.current_branch();
    assert!(
        branch.contains("my-feature"),
        "Expected branch named after positional name, got: {}",
        branch
    );

    // The message must actually be committed.
    let subject = repo.git(&["log", "-1", "--pretty=%s"]);
    assert!(subject.status.success(), "{}", TestRepo::stderr(&subject));
    assert_eq!(TestRepo::stdout(&subject).trim(), "Add my feature");

    // HEAD advanced past trunk (i.e. the branch is not empty).
    let head = repo.get_commit_sha("HEAD");
    assert_ne!(
        head, trunk_head,
        "create <name> -m should produce a new commit, not an empty branch"
    );

    // The committed file is present in the tree.
    let show = repo.git(&["show", "HEAD:feature.txt"]);
    assert!(
        show.status.success(),
        "committed change should be in HEAD tree: {}",
        TestRepo::stderr(&show)
    );
}

#[test]
fn test_create_with_message_lowercases_branch_but_not_commit_message() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    repo.create_file("fastlane.txt", "gem 'fastlane'\n");
    repo.run_stax(&["create", "-a", "-m", "Bump Fastlane Version"])
        .assert_success();

    assert_eq!(repo.current_branch(), "bump-fastlane-version");

    let subject = repo.git(&["log", "-1", "--pretty=%s"]);
    assert_eq!(TestRepo::stdout(&subject).trim(), "Bump Fastlane Version");
}

#[test]
fn test_create_lowercases_explicit_branch_name() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    repo.run_stax(&["create", "My-Feature"]).assert_success();

    assert_eq!(repo.current_branch(), "my-feature");
}

#[test]
fn test_create_preserves_case_when_lowercase_disabled() {
    let repo = TestRepo::new();
    let home = std::path::PathBuf::from(repo.clean_home());
    std::fs::write(
        home.join(".config").join("stax").join("config.toml"),
        "[branch]\nlowercase = false\n",
    )
    .expect("write stax config");
    repo.run_stax(&["status"]).assert_success();

    repo.create_file("fastlane.txt", "gem 'fastlane'\n");
    repo.run_stax(&["create", "-a", "-m", "Bump Fastlane Version"])
        .assert_success();

    assert_eq!(repo.current_branch(), "Bump-Fastlane-Version");
}

#[test]
fn create_from_staged_changes_in_sha256_repository() {
    let repo = TestRepo::new();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let git = |args: &[&str]| {
        let output = repo.git_in(path, args);
        output.assert_success();
        TestRepo::stdout(&output).trim().to_owned()
    };
    git(&["init", "-b", "main", "--object-format=sha256"]);
    git(&["config", "user.name", "Test User"]);
    git(&["config", "user.email", "test@example.org"]);
    git(&["commit", "--allow-empty", "-m", "base"]);
    let base = git(&["rev-parse", "HEAD"]);
    assert_eq!(base.len(), 64);
    std::fs::write(path.join("sample"), "example").unwrap();
    git(&["add", "sample"]);

    repo.run_stax_in(path, &["wt", "ls"])
        .assert_success()
        .assert_stdout_contains("main");
    repo.run_stax_in(path, &["create", "-m", "Add sample"])
        .assert_success();

    assert_eq!(git(&["branch", "--show-current"]), "add-sample");
    assert_eq!(git(&["rev-parse", "main"]), base);
    assert_eq!(git(&["rev-parse", "HEAD^"]), base);
    assert_eq!(git(&["show", "HEAD:sample"]), "example");
    repo.run_stax_in(path, &["validate"]).assert_success();
}
