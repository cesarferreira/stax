use crate::common;

use common::github_mock::write_stax_config;
use common::{OutputAssertions, TestRepo};
use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Merge a branch into the current branch using git (fast-forward).
fn merge_branch(repo: &TestRepo, branch: &str) {
    let out = repo.git(&[
        "merge",
        "--no-ff",
        branch,
        "-m",
        &format!("Merge {}", branch),
    ]);
    assert!(
        out.status.success(),
        "Failed to merge branch {}: {}",
        branch,
        TestRepo::stderr(&out)
    );
}

fn write_branch_pr_metadata(repo: &TestRepo, branch: &str, parent_branch: &str, pr_number: u64) {
    write_branch_pr_metadata_with_state(repo, branch, parent_branch, pr_number, "OPEN");
}

fn write_branch_pr_metadata_with_state(
    repo: &TestRepo,
    branch: &str,
    parent_branch: &str,
    pr_number: u64,
    state: &str,
) {
    let metadata = serde_json::json!({
        "parentBranchName": parent_branch,
        "parentBranchRevision": repo.get_commit_sha(parent_branch),
        "prInfo": {
            "number": pr_number,
            "state": state
        }
    });

    let mut child = Command::new("git")
        .args(["hash-object", "-w", "--stdin"])
        .current_dir(repo.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("Failed to hash metadata blob");
    child
        .stdin
        .as_mut()
        .expect("metadata hash stdin")
        .write_all(metadata.to_string().as_bytes())
        .expect("Failed to write metadata JSON");
    let output = child.wait_with_output().expect("Failed to hash metadata");
    assert!(
        output.status.success(),
        "git hash-object failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let blob_hash = String::from_utf8(output.stdout)
        .expect("metadata hash UTF-8")
        .trim()
        .to_string();

    let update_ref = repo.git(&[
        "update-ref",
        &format!("refs/branch-metadata/{}", branch),
        &blob_hash,
    ]);
    assert!(
        update_ref.status.success(),
        "git update-ref failed: {}",
        TestRepo::stderr(&update_ref)
    );
}

// ---------------------------------------------------------------------------
// Phase 1 — read-only listing
// ---------------------------------------------------------------------------

#[test]
fn sweep_exits_zero_on_empty_branch_set() {
    // Just trunk + current (same branch) — nothing to classify.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();
    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
}

#[test]
fn sweep_classifies_merged_branch() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // Create a branch, add a commit, merge it into main
    repo.run_stax(&["bc", "feature-a"]).assert_success();
    repo.create_file("a.txt", "hello");
    repo.commit("add a");

    // Go back to main and merge
    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "feature-a");

    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("merged"),
        "Expected 'merged' bucket in output:\n{}",
        stdout
    );
    assert!(
        stdout.contains("feature-a"),
        "Expected 'feature-a' in merged output:\n{}",
        stdout
    );
}

#[test]
fn sweep_does_not_list_trunk_or_current() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // Create and immediately go back — current = main
    repo.run_stax(&["bc", "side"]).assert_success();
    repo.run_stax(&["t"]).assert_success();

    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    // main (trunk) should never appear as a candidate
    let lines_with_main: Vec<&str> = stdout
        .lines()
        .filter(|l| l.contains("main") && (l.contains("✓") || l.contains("⚑") || l.contains("○")))
        .collect();
    assert!(
        lines_with_main.is_empty(),
        "trunk 'main' should not appear as a deletable branch:\n{}",
        stdout
    );
}

#[test]
fn sweep_does_not_list_current_merged_branch_as_deletable() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "current-merged"]).assert_success();
    repo.create_file("current.txt", "current");
    repo.commit("current branch commit");

    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "current-merged");
    repo.git(&["checkout", "current-merged"]);

    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);

    let candidate_lines: Vec<&str> = stdout
        .lines()
        .filter(|l| {
            l.contains("current-merged") && (l.contains("✓") || l.contains("⚑") || l.contains("○"))
        })
        .collect();
    assert!(
        candidate_lines.is_empty(),
        "current branch must not appear as a sweep candidate:\n{}",
        stdout
    );
    assert!(
        !stdout.contains("delete 1 merged/gone branch"),
        "summary tip must not count the current branch as deletable:\n{}",
        stdout
    );
}

#[test]
fn sweep_json_does_not_list_current_merged_branch() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "current-json-merged"])
        .assert_success();
    repo.create_file("current-json.txt", "current");
    repo.commit("current json branch commit");

    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "current-json-merged");
    repo.git(&["checkout", "current-json-merged"]);

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));
    let branches = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array");

    assert!(
        branches
            .iter()
            .all(|b| b["name"].as_str() != Some("current-json-merged")),
        "current branch must not appear in sweep JSON:\n{}",
        stdout
    );
}

#[test]
fn sweep_classifies_squash_merged_branch() {
    // A branch whose commits were applied to trunk via `git merge --squash`
    // (and then committed) is integrated even though its tip is not an ancestor
    // of trunk. sweep must classify it as merged, not active.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "feature-squashed"]).assert_success();
    repo.create_file("squashed.txt", "squashed contents");
    repo.commit("feature work to be squashed");

    // Squash-merge the feature into main, leaving the original branch in place.
    repo.run_stax(&["t"]).assert_success();
    let squash = repo.git(&["merge", "--squash", "feature-squashed"]);
    assert!(
        squash.status.success(),
        "git merge --squash failed: {}",
        TestRepo::stderr(&squash)
    );
    let commit = repo.git(&["commit", "-m", "Squash merge feature-squashed"]);
    assert!(
        commit.status.success(),
        "commit of squashed changes failed: {}",
        TestRepo::stderr(&commit)
    );

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));
    let branch = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array")
        .iter()
        .find(|b| b["name"].as_str() == Some("feature-squashed"))
        .expect("feature-squashed should appear in sweep JSON");
    assert_eq!(
        branch["status"].as_str(),
        Some("merged"),
        "squash-merged branch should be classified as merged, not active:\n{}",
        stdout
    );
}

#[test]
fn sweep_classifies_untracked_merged_branch() {
    // A branch created with plain git (not stax track) and then merged should
    // still be classified as merged by sweep.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // Create an untracked branch with raw git
    repo.git(&["checkout", "-b", "untracked-merged"]);
    repo.create_file("untracked.txt", "x");
    repo.commit("untracked commit");

    // Merge into main
    repo.git(&["checkout", "main"]);
    merge_branch(&repo, "untracked-merged");

    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("untracked-merged"),
        "Expected untracked merged branch in sweep output:\n{}",
        stdout
    );
    assert!(
        stdout.contains("merged"),
        "Expected 'merged' bucket:\n{}",
        stdout
    );
}

#[test]
fn sweep_classifies_stale_branch_with_custom_threshold() {
    // We can't fake old commit timestamps easily, but we can verify that a
    // branch with a very recent commit does NOT appear as stale with a 1-day
    // threshold (since it was just created).
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "fresh-branch"]).assert_success();
    repo.create_file("fresh.txt", "new");
    repo.commit("fresh commit");
    repo.run_stax(&["t"]).assert_success();

    let out = repo.run_stax(&["sweep", "--stale-days", "1"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);

    // A branch committed to right now must appear in the "active" bucket,
    // not in any "stale  (" bucket. We check specifically for the stale bucket
    // header rather than the word "stale" which also appears in the header line.
    assert!(
        !stdout.contains("stale  ("),
        "A just-created branch should not be in the stale bucket:\n{}",
        stdout
    );
    assert!(
        stdout.contains("active"),
        "fresh-branch should be in the active bucket:\n{}",
        stdout
    );
}

#[test]
fn sweep_shows_active_unmerged_branch() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "work-in-progress"]).assert_success();
    repo.create_file("wip.txt", "wip");
    repo.commit("wip");
    repo.run_stax(&["t"]).assert_success();

    let out = repo.run_stax(&["sweep"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    assert!(
        stdout.contains("active"),
        "Expected 'active' bucket for unmerged branch:\n{}",
        stdout
    );
    assert!(
        stdout.contains("work-in-progress"),
        "Expected work-in-progress in active bucket:\n{}",
        stdout
    );
}

#[test]
fn sweep_does_not_treat_upstream_gone_with_local_work_as_deletable() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();

    assert!(
        repo.git(&["checkout", "-b", "gone-with-local-work"])
            .status
            .success()
    );
    repo.create_file("pushed.txt", "pushed");
    repo.commit("pushed work");
    assert!(
        repo.git(&["push", "-u", "origin", "gone-with-local-work"])
            .status
            .success()
    );

    repo.create_file("local-only.txt", "local only");
    repo.commit("local-only work");

    assert!(repo.git(&["checkout", "main"]).status.success());
    assert!(
        repo.git(&["push", "origin", "--delete", "gone-with-local-work"])
            .status
            .success()
    );
    assert!(repo.git(&["fetch", "--prune", "origin"]).status.success());

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));
    let branch = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array")
        .iter()
        .find(|b| b["name"].as_str() == Some("gone-with-local-work"))
        .expect("gone-with-local-work should appear in sweep JSON");
    assert!(
        branch["status"].as_str() == Some("active"),
        "branch with local-only commits should be classified as active:\n{}",
        stdout
    );

    let delete_out = repo.run_stax(&["sweep", "--delete", "--force"]);
    delete_out.assert_success();

    let branches = repo.list_branches();
    assert!(
        branches.contains(&"gone-with-local-work".to_string()),
        "gone-with-local-work should survive sweep --delete --force:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_removes_gone_branch_without_unique_work() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();

    assert!(
        repo.git(&["checkout", "-b", "gone-without-local-work"])
            .status
            .success()
    );
    assert!(
        repo.git(&["push", "-u", "origin", "gone-without-local-work"])
            .status
            .success()
    );

    assert!(repo.git(&["checkout", "main"]).status.success());
    assert!(
        repo.git(&["push", "origin", "--delete", "gone-without-local-work"])
            .status
            .success()
    );
    assert!(repo.git(&["fetch", "--prune", "origin"]).status.success());

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));
    let branch = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array")
        .iter()
        .find(|b| b["name"].as_str() == Some("gone-without-local-work"))
        .expect("gone-without-local-work should appear in sweep JSON");
    assert_eq!(
        branch["status"].as_str(),
        Some("merged"),
        "branch without unique commits should remain a safe deletion candidate"
    );

    let delete_out = repo.run_stax(&["sweep", "--delete", "--force"]);
    delete_out.assert_success();

    let branches = repo.list_branches();
    assert!(
        !branches.contains(&"gone-without-local-work".to_string()),
        "gone-without-local-work should be deleted:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_removes_tracked_pr_branch_when_upstream_was_deleted() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "squash-merged-pr"]).assert_success();
    repo.create_file("squash-pr.txt", "merged via forge");
    repo.commit("squash merged pr work");
    repo.git(&["push", "-u", "origin", "squash-merged-pr"]);
    write_branch_pr_metadata(&repo, "squash-merged-pr", "main", 42);

    repo.run_stax(&["t"]).assert_success();
    let remote_path = repo.remote_path().expect("remote repo path");
    let delete_remote = Command::new("git")
        .args([
            "--git-dir",
            remote_path.to_str().expect("remote path UTF-8"),
            "update-ref",
            "-d",
            "refs/heads/squash-merged-pr",
        ])
        .output()
        .expect("failed to delete branch directly from bare remote");
    assert!(
        delete_remote.status.success(),
        "failed to delete remote branch: {}",
        String::from_utf8_lossy(&delete_remote.stderr)
    );
    let stale_remote_ref = repo.git(&[
        "show-ref",
        "--verify",
        "refs/remotes/origin/squash-merged-pr",
    ]);
    assert!(
        stale_remote_ref.status.success(),
        "test setup should leave stale local remote-tracking ref before sweep"
    );

    let out = repo.run_stax(&["sweep", "--delete", "--force"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        !branches.contains(&"squash-merged-pr".to_string()),
        "sweep --delete --force should delete a tracked PR branch whose upstream was deleted:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_removes_branch_with_merged_pr_metadata() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "metadata-merged-pr"])
        .assert_success();
    repo.create_file("metadata-pr.txt", "merged according to forge metadata");
    repo.commit("metadata merged pr work");
    write_branch_pr_metadata_with_state(&repo, "metadata-merged-pr", "main", 43, "MERGED");

    repo.run_stax(&["t"]).assert_success();
    let out = repo.run_stax(&["sweep", "--delete", "--force"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        !branches.contains(&"metadata-merged-pr".to_string()),
        "sweep --delete --force should delete a branch whose PR metadata is MERGED:\n{:?}",
        branches
    );
}

#[test]
fn sweep_closed_pr_requires_explicit_opt_in() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();
    repo.run_stax(&["bc", "abandoned-pr"]).assert_success();
    repo.create_file("abandoned.txt", "unmerged work");
    repo.commit("Unmerged work");
    repo.git(&["push", "-u", "origin", "abandoned-pr"]);
    write_branch_pr_metadata_with_state(&repo, "abandoned-pr", "main", 44, "CLOSED");
    repo.run_stax(&["t"]).assert_success();

    let output = repo.run_stax(&["sweep", "--json"]);
    output.assert_success();
    let rows: Value = serde_json::from_slice(&output.stdout).expect("valid sweep JSON");
    let branch = rows["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "abandoned-pr")
        .expect("closed branch should be visible");
    assert_eq!(branch["status"], "closed-pr");

    repo.run_stax(&["sweep", "--delete", "--force"])
        .assert_success();
    assert!(repo.list_branches().contains(&"abandoned-pr".to_string()));

    repo.run_stax(&["sweep", "--delete", "--include-closed", "--force"])
        .assert_success();
    assert!(!repo.list_branches().contains(&"abandoned-pr".to_string()));
}

#[test]
fn sweep_closed_pr_with_deleted_remote_is_not_merged_or_auto_deleted() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();
    repo.run_stax(&["bc", "closed-gone-pr"]).assert_success();
    repo.create_file("closed-gone.txt", "unmerged work");
    repo.commit("Unmerged work");
    repo.git(&["push", "-u", "origin", "closed-gone-pr"]);
    write_branch_pr_metadata_with_state(&repo, "closed-gone-pr", "main", 45, "CLOSED");
    repo.run_stax(&["t"]).assert_success();
    repo.git(&["push", "origin", "--delete", "closed-gone-pr"]);

    let output = repo.run_stax(&["sweep", "--json"]);
    output.assert_success();
    let rows: Value = serde_json::from_slice(&output.stdout).expect("valid sweep JSON");
    let branch = rows["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "closed-gone-pr")
        .expect("closed branch should be visible");
    assert_eq!(branch["status"], "closed-pr");

    repo.run_stax(&["sweep", "--delete", "--force"])
        .assert_success();
    assert!(repo.list_branches().contains(&"closed-gone-pr".to_string()));
}

// ---------------------------------------------------------------------------
// Phase 2 — opt-in deletion
// ---------------------------------------------------------------------------

#[test]
fn sweep_delete_removes_merged_branches() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "done-branch"]).assert_success();
    repo.create_file("done.txt", "done");
    repo.commit("done");
    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "done-branch");

    let out = repo.run_stax(&["sweep", "--delete", "--force"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        !branches.contains(&"done-branch".to_string()),
        "done-branch should have been deleted:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_requires_force_or_prompt() {
    // Without --force, the command should succeed (prompt) or require user input.
    // In tests we can't interact, but at minimum the dry-run (no --delete) must
    // not delete anything.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "keep-me"]).assert_success();
    repo.create_file("k.txt", "k");
    repo.commit("keep");
    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "keep-me");

    // sweep without --delete must not delete
    let out = repo.run_stax(&["sweep"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        branches.contains(&"keep-me".to_string()),
        "keep-me should still exist after read-only sweep:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_never_deletes_current_or_trunk() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // current = main, also the trunk
    let out = repo.run_stax(&["sweep", "--delete", "--force"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        branches.contains(&"main".to_string()),
        "trunk 'main' must never be deleted:\n{:?}",
        branches
    );
}

#[test]
fn sweep_delete_does_not_delete_stale_without_include_stale() {
    // A branch that is only stale (not merged or gone) must survive --delete
    // unless --include-stale is also given.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // Create an untracked non-merged branch
    repo.git(&["checkout", "-b", "old-wip"]);
    repo.create_file("old.txt", "old");
    repo.commit("old work");
    repo.git(&["checkout", "main"]);

    // With a 0-day stale threshold everything is "stale", but without
    // --include-stale, --delete should NOT touch it.
    let out = repo.run_stax(&["sweep", "--delete", "--force", "--stale-days", "0"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        branches.contains(&"old-wip".to_string()),
        "old-wip should survive --delete without --include-stale:\n{:?}",
        branches
    );
}

#[test]
fn sweep_include_stale_requires_delete_flag() {
    // clap should reject --include-stale without --delete
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    let out = repo.run_stax(&["sweep", "--include-stale"]);
    assert!(
        !out.status.success(),
        "sweep --include-stale without --delete should fail:\n{}",
        TestRepo::stderr(&out)
    );
}

// ---------------------------------------------------------------------------
// Phase 3 — JSON output
// ---------------------------------------------------------------------------

#[test]
fn sweep_json_outputs_valid_json() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "branch-a"]).assert_success();
    repo.create_file("a.txt", "a");
    repo.commit("commit a");
    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "branch-a");

    repo.run_stax(&["bc", "branch-b"]).assert_success();
    repo.create_file("b.txt", "b");
    repo.commit("commit b");
    repo.run_stax(&["t"]).assert_success();

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);

    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));

    let branches = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array");

    let branch_a = branches
        .iter()
        .find(|b| b["name"].as_str() == Some("branch-a"))
        .expect("branch-a should appear in JSON");
    assert_eq!(
        branch_a["status"].as_str(),
        Some("merged"),
        "branch-a should be merged"
    );

    let branch_b = branches
        .iter()
        .find(|b| b["name"].as_str() == Some("branch-b"))
        .expect("branch-b should appear in JSON");
    assert_eq!(
        branch_b["status"].as_str(),
        Some("active"),
        "branch-b should be active"
    );
}

#[test]
fn sweep_json_conflicts_with_delete() {
    // --json and --delete are mutually exclusive
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    let out = repo.run_stax(&["sweep", "--json", "--delete"]);
    assert!(
        !out.status.success(),
        "sweep --json --delete should fail (conflicting flags):\n{}",
        TestRepo::stderr(&out)
    );
}

#[test]
fn sweep_reparents_tracked_children_on_delete() {
    // When a tracked branch is deleted via sweep, its stax-tracked child
    // should be reparented to trunk so `stax status` doesn't error out.
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // Create parent branch (tracked)
    repo.run_stax(&["bc", "parent-merged"]).assert_success();
    repo.create_file("parent.txt", "p");
    repo.commit("parent commit");

    // Create child branch stacked on top (tracked)
    repo.run_stax(&["bc", "child-active"]).assert_success();
    repo.create_file("child.txt", "c");
    repo.commit("child commit");

    // Go back to main and merge the parent
    repo.run_stax(&["t"]).assert_success();
    merge_branch(&repo, "parent-merged");

    // sweep --delete should delete parent-merged and reparent child-active to main
    let out = repo.run_stax(&["sweep", "--delete", "--force"]);
    out.assert_success();

    let branches = repo.list_branches();
    assert!(
        !branches.contains(&"parent-merged".to_string()),
        "parent-merged should be deleted"
    );
    assert!(
        branches.contains(&"child-active".to_string()),
        "child-active should still exist"
    );

    // stax status should succeed (no orphan metadata errors)
    let status_out = repo.run_stax(&["status"]);
    status_out.assert_success();
}

#[test]
fn sweep_ignores_worktree_checkout_marker() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.run_stax(&["bc", "side"]).assert_success();
    repo.create_file("side.txt", "side");
    repo.commit("side commit");

    let worktree_path = repo.path().join("wt-main");
    let out = repo.git(&[
        "worktree",
        "add",
        worktree_path.to_str().expect("worktree path"),
        "main",
    ]);
    assert!(
        out.status.success(),
        "failed to add worktree: {}",
        TestRepo::stderr(&out)
    );

    let out = repo.run_stax(&["sweep", "--json"]);
    out.assert_success();
    let stdout = TestRepo::stdout(&out);
    let parsed: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("sweep --json should output valid JSON: {}\n{}", e, stdout));

    let names: Vec<&str> = parsed["branches"]
        .as_array()
        .expect("JSON should have branches array")
        .iter()
        .filter_map(|b| b["name"].as_str())
        .collect();

    assert!(
        !names.iter().any(|n| n.starts_with('+') || *n == "main"),
        "trunk checked out in another worktree must not be swept: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// Forge PR state (squash merges are invisible to git ancestry / patch-ids)
// ---------------------------------------------------------------------------

fn forge_pr_json(number: u64, head: &str, sha: &str, state: &str, merged: bool) -> Value {
    serde_json::json!({
        "url": format!("https://api.github.com/repos/test-owner/test-repo/pulls/{number}"),
        "id": number,
        "number": number,
        "state": state,
        "title": head,
        "body": "",
        "draft": false,
        "merged_at": if merged { Value::from("2024-01-01T00:00:00Z") } else { Value::Null },
        "head": { "ref": head, "sha": sha, "label": format!("test-owner:{head}") },
        "base": { "ref": "main", "sha": "bbbb" },
        "html_url": format!("https://github.com/test-owner/test-repo/pull/{number}")
    })
}

/// Repo with a GitHub-like origin, a mock forge, and an unmerged (never
/// squashed into trunk locally) tracked branch checked out of the way on main.
async fn forge_fixture(branch: &str) -> (TestRepo, MockServer, String) {
    let server = MockServer::start().await;
    let repo = TestRepo::new_with_remote();
    write_stax_config(Path::new(&repo.clean_home()), &server.uri(), "");
    repo.configure_github_like_submit_remote();
    repo.run_stax(&["bc", branch]).assert_success();
    repo.create_file(&format!("{branch}.txt"), "squash-merged upstream");
    repo.commit("work");
    let tip = repo.get_commit_sha(branch);
    repo.run_stax(&["t"]).assert_success();
    (repo, server, tip)
}

fn sweep_json_statuses(repo: &TestRepo) -> Vec<(String, String)> {
    let out = repo.run_stax_with_env(&["sweep", "--json"], &[("STAX_GITHUB_TOKEN", "test-token")]);
    out.assert_success();
    let doc: Value = serde_json::from_str(&TestRepo::stdout(&out)).expect("valid sweep json");
    doc["branches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_string(),
                b["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn sweep_finds_squash_merged_pr_for_branch_without_stored_pr_link() {
    let (repo, server, tip) = forge_fixture("no-link-merged").await;
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls"))
        .and(query_param("head", "test-owner:no-link-merged"))
        .and(query_param("state", "all"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([forge_pr_json(
                5,
                "no-link-merged",
                &tip,
                "closed",
                true
            )])),
        )
        .mount(&server)
        .await;

    let statuses = sweep_json_statuses(&repo);
    assert!(
        statuses.contains(&("no-link-merged".into(), "merged".into())),
        "{statuses:?}"
    );
}

#[tokio::test]
async fn sweep_ignores_pr_whose_head_differs_from_local_tip() {
    let (repo, server, _tip) = forge_fixture("reused-name").await;
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls"))
        .and(query_param("head", "test-owner:reused-name"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([forge_pr_json(
                5,
                "reused-name",
                "0000000000000000000000000000000000000000",
                "closed",
                true
            )])),
        )
        .mount(&server)
        .await;

    let statuses = sweep_json_statuses(&repo);
    assert!(
        statuses.contains(&("reused-name".into(), "active".into())),
        "{statuses:?}"
    );
}

#[tokio::test]
async fn sweep_refreshes_stale_open_pr_state_from_forge() {
    let (repo, server, tip) = forge_fixture("stale-open").await;
    write_branch_pr_metadata_with_state(&repo, "stale-open", "main", 7, "OPEN");
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(forge_pr_json(
            7,
            "stale-open",
            &tip,
            "closed",
            false,
        )))
        .mount(&server)
        .await;

    let statuses = sweep_json_statuses(&repo);
    assert!(
        statuses.contains(&("stale-open".into(), "closed-pr".into())),
        "{statuses:?}"
    );
}

#[tokio::test]
async fn sync_dry_run_offers_squash_merged_branch_without_stored_pr_link() {
    let (repo, server, tip) = forge_fixture("dry-run-merged").await;
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls"))
        .and(query_param("head", "test-owner:dry-run-merged"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!([forge_pr_json(
                9,
                "dry-run-merged",
                &tip,
                "closed",
                true
            )])),
        )
        .mount(&server)
        .await;

    let out = repo.run_stax_with_env(
        &["sync", "--dry-run", "--json"],
        &[("STAX_GITHUB_TOKEN", "test-token")],
    );
    out.assert_success();
    let doc: Value = serde_json::from_str(&TestRepo::stdout(&out)).expect("valid plan json");
    let merged = doc["merged_candidates"].to_string();
    assert!(merged.contains("dry-run-merged"), "{doc}");
}

async fn mount_head_lookup(server: &MockServer, branch: &str, pr: Value) {
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls"))
        .and(query_param("head", format!("test-owner:{branch}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([pr])))
        .mount(server)
        .await;
}

fn metadata_ref_exists(repo: &TestRepo, branch: &str) -> bool {
    repo.git(&[
        "show-ref",
        "--verify",
        "--quiet",
        &format!("refs/branch-metadata/{branch}"),
    ])
    .status
    .success()
}

#[tokio::test]
async fn sync_deletes_unlinked_squash_merged_branch_and_undo_restores_it() {
    let (repo, server, tip) = forge_fixture("sync-unlinked-merged").await;
    mount_head_lookup(
        &server,
        "sync-unlinked-merged",
        forge_pr_json(11, "sync-unlinked-merged", &tip, "closed", true),
    )
    .await;

    let out = repo.run_stax_with_env(
        &["sync", "--json", "--force"],
        &[("STAX_GITHUB_TOKEN", "test-token")],
    );
    out.assert_success();
    assert!(
        !repo
            .list_branches()
            .contains(&"sync-unlinked-merged".to_string()),
        "real sync should delete the unlinked squash-merged branch"
    );
    assert!(!metadata_ref_exists(&repo, "sync-unlinked-merged"));

    repo.run_stax_with_env(&["undo", "--yes"], &[("STAX_GITHUB_TOKEN", "test-token")])
        .assert_success();
    assert!(
        repo.list_branches()
            .contains(&"sync-unlinked-merged".to_string()),
        "undo should restore the branch"
    );
    assert!(
        metadata_ref_exists(&repo, "sync-unlinked-merged"),
        "undo should restore the metadata ref"
    );
}

#[tokio::test]
async fn unlinked_closed_pr_is_reported_by_sweep_and_kept_and_linked_by_sync() {
    let (repo, server, tip) = forge_fixture("unlinked-closed").await;
    mount_head_lookup(
        &server,
        "unlinked-closed",
        forge_pr_json(12, "unlinked-closed", &tip, "closed", false),
    )
    .await;
    let env = [("STAX_GITHUB_TOKEN", "test-token")];

    let statuses = sweep_json_statuses(&repo);
    assert!(
        statuses.contains(&("unlinked-closed".into(), "closed-pr".into())),
        "{statuses:?}"
    );

    let out = repo.run_stax_with_env(&["sync", "--json", "--force"], &env);
    out.assert_success();
    let doc: Value = serde_json::from_str(&TestRepo::stdout(&out)).expect("valid sync json");
    assert!(
        doc["closed_prs"].to_string().contains("unlinked-closed"),
        "{doc}"
    );
    assert!(
        repo.list_branches()
            .contains(&"unlinked-closed".to_string())
    );

    let meta = repo.git(&["cat-file", "-p", "refs/branch-metadata/unlinked-closed"]);
    let meta = TestRepo::stdout(&meta);
    assert!(
        meta.contains("\"number\":12") || meta.contains("\"number\": 12"),
        "{meta}"
    );
    assert!(meta.contains("CLOSED"), "{meta}");
}

#[tokio::test]
async fn unlinked_branch_with_open_pr_stays_active_and_unlinked() {
    let (repo, server, tip) = forge_fixture("unlinked-open").await;
    mount_head_lookup(
        &server,
        "unlinked-open",
        forge_pr_json(13, "unlinked-open", &tip, "open", false),
    )
    .await;

    let statuses = sweep_json_statuses(&repo);
    assert!(
        statuses.contains(&("unlinked-open".into(), "active".into())),
        "{statuses:?}"
    );
    repo.run_stax_with_env(
        &["sync", "--json", "--force"],
        &[("STAX_GITHUB_TOKEN", "test-token")],
    )
    .assert_success();
    assert!(repo.list_branches().contains(&"unlinked-open".to_string()));
    let meta =
        TestRepo::stdout(&repo.git(&["cat-file", "-p", "refs/branch-metadata/unlinked-open"]));
    assert!(!meta.contains("prInfo"), "{meta}");
}

#[test]
fn sweep_keeps_merged_pr_branch_with_commits_added_after_last_push() {
    let repo = TestRepo::new_with_remote();
    repo.run_stax(&["init"]).assert_success();
    repo.run_stax(&["bc", "merged-then-extended"])
        .assert_success();
    repo.create_file("pushed.txt", "pushed before merge");
    repo.commit("Pushed work");
    repo.git(&["push", "-u", "origin", "merged-then-extended"])
        .assert_success();
    repo.create_file("after-merge.txt", "local work after the PR merged");
    repo.commit("Unpublished follow-up");
    write_branch_pr_metadata_with_state(&repo, "merged-then-extended", "main", 45, "MERGED");
    repo.run_stax(&["t"]).assert_success();

    let output = repo.run_stax(&["sweep", "--json"]);
    output.assert_success();
    let rows: Value = serde_json::from_slice(&output.stdout).expect("valid sweep JSON");
    let branch = rows["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "merged-then-extended")
        .expect("branch should be listed");
    assert_ne!(
        branch["status"], "merged",
        "unpublished local commits must not be swept as merged"
    );

    repo.run_stax(&["sweep", "--delete", "--force"])
        .assert_success();
    assert!(
        repo.list_branches()
            .contains(&"merged-then-extended".to_string())
    );
}

async fn head_lookup_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| {
            r.url.path() == "/repos/test-owner/test-repo/pulls" && r.method.as_str() == "GET"
        })
        .count()
}

#[tokio::test]
async fn unlinked_branch_without_terminal_pr_is_not_requeried_until_it_moves() {
    let (repo, server, tip) = forge_fixture("cached-miss").await;
    mount_head_lookup(
        &server,
        "cached-miss",
        forge_pr_json(21, "cached-miss", &tip, "open", false),
    )
    .await;

    sweep_json_statuses(&repo);
    assert_eq!(head_lookup_count(&server).await, 1);
    sweep_json_statuses(&repo);
    assert_eq!(
        head_lookup_count(&server).await,
        1,
        "second run should be served from the miss cache"
    );

    // A new commit moves the tip, so the cached miss no longer applies.
    repo.run_stax(&["co", "cached-miss"]).assert_success();
    repo.create_file("more.txt", "new work");
    repo.commit("more work");
    repo.run_stax(&["t"]).assert_success();
    sweep_json_statuses(&repo);
    assert_eq!(head_lookup_count(&server).await, 2);
}

#[tokio::test]
async fn failed_head_lookup_is_not_cached() {
    let (repo, server, _tip) = forge_fixture("flaky-lookup").await;
    Mock::given(method("GET"))
        .and(path("/repos/test-owner/test-repo/pulls"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    sweep_json_statuses(&repo);
    let after_first = head_lookup_count(&server).await;
    assert!(after_first >= 1);
    sweep_json_statuses(&repo);
    assert!(
        head_lookup_count(&server).await > after_first,
        "an outage must be retried on the next run"
    );
}
