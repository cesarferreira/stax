//! Sync on a local trunk that diverged from its remote: commits whose changes already
//! landed upstream (e.g. squash-merged) are reset away; real local work is kept.

use crate::common::TestRepo;

const RESET_NOTE: &str = "local commits were already upstream";

/// Local `main` gets a commit whose change the remote also has (as a different commit),
/// and the remote moves on by one more commit. Returns (local main, origin main) OIDs.
fn diverge_with_landed_commit(repo: &TestRepo) -> (String, String) {
    repo.create_file("landed.txt", "landed work");
    repo.commit("Local commit that landed upstream");
    repo.simulate_remote_commit("landed.txt", "landed work", "Squash-merged landed work");
    repo.simulate_remote_commit("other.txt", "unrelated", "Unrelated upstream work");
    repo.git(&["fetch", "origin"]);
    (
        repo.get_commit_sha("main"),
        repo.get_commit_sha("origin/main"),
    )
}

fn assert_sync_ok(output: &std::process::Output) -> String {
    assert!(
        output.status.success(),
        "sync failed: {}",
        TestRepo::stderr(output)
    );
    format!("{}{}", TestRepo::stdout(output), TestRepo::stderr(output))
}

#[test]
fn sync_on_trunk_resets_commits_already_upstream_and_undo_restores_them() {
    let repo = TestRepo::new_with_remote();
    let (local, remote) = diverge_with_landed_commit(&repo);

    let out = assert_sync_ok(&repo.run_stax(&["rs", "--force"]));
    assert!(out.contains(RESET_NOTE), "missing reset note:\n{out}");
    assert_eq!(repo.get_commit_sha("main"), remote);
    assert!(repo.path().join("other.txt").exists(), "worktree must move");

    let undo = repo.run_stax(&["undo", "--yes"]);
    assert!(undo.status.success(), "{}", TestRepo::stderr(&undo));
    assert_eq!(repo.get_commit_sha("main"), local, "undo restores trunk");
}

#[test]
fn sync_off_trunk_resets_commits_already_upstream() {
    let repo = TestRepo::new_with_remote();
    let (_, remote) = diverge_with_landed_commit(&repo);
    repo.run_stax(&["bc", "feature"]);

    let local = repo.get_commit_sha("main");

    let out = assert_sync_ok(&repo.run_stax(&["rs", "--force"]));
    assert!(out.contains(RESET_NOTE), "missing reset note:\n{out}");
    assert_eq!(repo.get_commit_sha("main"), remote);

    let undo = repo.run_stax(&["undo", "--yes"]);
    assert!(undo.status.success(), "{}", TestRepo::stderr(&undo));
    assert_eq!(repo.get_commit_sha("main"), local, "undo restores trunk");
}

/// Trunk checked out in a linked worktree: a clean one is reset; one with an untracked
/// file the reset would overwrite is left alone (`reset --keep` refuses).
#[test]
fn sync_resets_trunk_in_linked_worktree_unless_changes_block_it() {
    for dirty in [false, true] {
        let repo = TestRepo::new_with_remote();
        let (local, remote) = diverge_with_landed_commit(&repo);
        repo.run_stax(&["bc", "feature"]);
        let linked_parent = tempfile::tempdir().unwrap();
        let linked = linked_parent.path().join("trunk");
        let add = repo.git(&["worktree", "add", linked.to_str().unwrap(), "main"]);
        assert!(add.status.success(), "{}", TestRepo::stderr(&add));
        if dirty {
            std::fs::write(linked.join("other.txt"), "my uncommitted work").unwrap();
        }

        let out = assert_sync_ok(&repo.run_stax(&["rs", "--force"]));
        if dirty {
            assert!(!out.contains(RESET_NOTE), "reset must be refused:\n{out}");
            assert_eq!(repo.get_commit_sha("main"), local);
            assert_eq!(
                std::fs::read_to_string(linked.join("other.txt")).unwrap(),
                "my uncommitted work",
                "uncommitted work must survive"
            );
        } else {
            assert!(out.contains(RESET_NOTE), "missing reset note:\n{out}");
            assert_eq!(repo.get_commit_sha("main"), remote);
            assert!(
                linked.join("other.txt").exists(),
                "linked worktree must move"
            );
        }
    }
}

#[test]
fn sync_json_reports_reset_for_commits_already_upstream() {
    let repo = TestRepo::new_with_remote();
    diverge_with_landed_commit(&repo);

    let out = repo.run_stax(&["sync", "--json", "--force"]);
    assert!(out.status.success(), "{}", TestRepo::stderr(&out));
    let parsed: serde_json::Value = serde_json::from_str(&TestRepo::stdout(&out)).unwrap();
    assert_eq!(parsed["trunk"]["action"], "reset");
}

#[test]
fn sync_keeps_trunk_commits_that_are_not_upstream() {
    for on_trunk in [true, false] {
        let repo = TestRepo::new_with_remote();
        repo.create_file("mine.txt", "local only");
        repo.commit("Real local work");
        repo.simulate_remote_commit("other.txt", "unrelated", "Unrelated upstream work");
        let local = repo.get_commit_sha("main");
        if !on_trunk {
            repo.run_stax(&["bc", "feature"]);
        }

        let out = assert_sync_ok(&repo.run_stax(&["rs", "--force"]));
        assert_eq!(repo.get_commit_sha("main"), local, "on_trunk={on_trunk}");
        assert!(!out.contains(RESET_NOTE), "on_trunk={on_trunk}:\n{out}");
        assert!(
            out.contains("git pull --rebase"),
            "on_trunk={on_trunk}: missing recovery hint:\n{out}"
        );
        assert!(
            !out.contains("run 'stax trunk' to sync"),
            "stale hint:\n{out}"
        );
    }
}

#[test]
fn sync_safe_mode_keeps_commits_already_upstream() {
    let repo = TestRepo::new_with_remote();
    let (local, _) = diverge_with_landed_commit(&repo);

    let out = assert_sync_ok(&repo.run_stax(&["rs", "--force", "--safe"]));
    assert!(!out.contains(RESET_NOTE), "--safe must not reset:\n{out}");
    assert_eq!(repo.get_commit_sha("main"), local);
}

#[test]
fn sync_dry_run_predicts_reset_for_commits_already_upstream() {
    let repo = TestRepo::new_with_remote();
    let (local, _) = diverge_with_landed_commit(&repo);

    let out = assert_sync_ok(&repo.run_stax(&["sync", "--dry-run"]));
    assert!(
        out.contains("would reset"),
        "plan must predict reset:\n{out}"
    );
    assert!(!out.contains("diverged from remote"), "{out}");
    assert_eq!(
        repo.get_commit_sha("main"),
        local,
        "dry-run changes nothing"
    );
}
