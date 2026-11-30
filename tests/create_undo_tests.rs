//! Issue #839: `stax create` must wrap both its branch-first and commit-first
//! flows in a single `Transaction` so the whole create — branch ref, its
//! metadata ref, `--insert` child reparenting, and `--below` reparenting — is
//! one undoable unit.

use crate::common;

use common::{OutputAssertions, TestRepo};

/// Helper: read the newest op receipt under `.git/stax/ops` as JSON.
fn latest_receipt(repo: &TestRepo) -> serde_json::Value {
    let ops_dir = repo.path().join(".git/stax/ops");
    let mut entries: Vec<_> = std::fs::read_dir(&ops_dir)
        .expect("read ops dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .collect();
    entries.sort_by_key(|e| {
        e.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    });
    let newest = entries.last().expect("expected at least one op receipt");
    let content = std::fs::read_to_string(newest.path()).expect("read receipt");
    serde_json::from_str(&content).expect("invalid receipt JSON")
}

#[cfg(unix)]
fn install_failing_pre_commit_hook(repo: &TestRepo) {
    use std::os::unix::fs::PermissionsExt;

    let hooks_dir = repo.path().join(".git").join("hooks");
    std::fs::create_dir_all(&hooks_dir).expect("create hooks dir");
    let hook = hooks_dir.join("pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho hook failed >&2\nexit 1\n").expect("write failing hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
        .expect("chmod failing hook");
}

#[test]
fn create_insert_records_child_metadata_in_the_op_receipt() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    let branches = repo.create_stack(&["ins-a", "ins-b"]);
    let ins_a = &branches[0];
    let ins_b = &branches[1];

    repo.run_stax(&["checkout", ins_a]).assert_success();
    repo.run_stax(&["create", "ins-mid", "--insert"])
        .assert_success();

    let receipt = latest_receipt(&repo);
    assert_eq!(receipt["kind"], "create");
    assert_eq!(receipt["status"], "success");

    let local_refs = receipt["local_refs"]
        .as_array()
        .expect("local_refs should be an array");

    let branch_entry = local_refs
        .iter()
        .find(|e| e["branch"].as_str() == Some("ins-mid"))
        .expect("expected ins-mid branch entry in receipt");
    assert!(branch_entry["oid_before"].is_null());
    assert!(branch_entry["oid_after"].is_string());

    let meta_entry = local_refs
        .iter()
        .find(|e| e["branch"].as_str() == Some("ins-mid@meta"))
        .expect("expected ins-mid@meta entry in receipt");
    assert!(meta_entry["oid_before"].is_null());
    assert!(meta_entry["oid_after"].is_string());

    let child_meta_entry = local_refs
        .iter()
        .find(|e| e["branch"].as_str() == Some(&format!("{}@meta", ins_b)))
        .unwrap_or_else(|| panic!("expected {}@meta entry in receipt", ins_b));
    assert!(child_meta_entry["oid_before"].is_string());
    assert!(child_meta_entry["oid_after"].is_string());
    assert_ne!(
        child_meta_entry["oid_before"], child_meta_entry["oid_after"],
        "child's metadata ref should have changed"
    );
}

#[test]
fn create_insert_undo_restores_the_childs_original_parent() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    let branches = repo.create_stack(&["ins-a", "ins-b"]);
    let ins_a = &branches[0];
    let ins_b = &branches[1];

    repo.run_stax(&["checkout", ins_a]).assert_success();
    repo.run_stax(&["create", "ins-mid", "--insert"])
        .assert_success();

    let undo_output = repo.run_stax(&["undo", "--yes"]);
    undo_output.assert_success();

    let branches_after = repo.list_branches();
    assert!(
        !branches_after.iter().any(|b| b == "ins-mid"),
        "ins-mid should be gone after undo, got branches: {:?}",
        branches_after
    );
    assert_eq!(repo.current_branch(), *ins_a);

    repo.run_stax(&["checkout", ins_b]).assert_success();
    let parent = repo.get_current_parent();
    assert!(
        parent.as_ref().is_some_and(|p| p.contains(ins_a)),
        "expected {}'s parent to be restored to {}, got: {:?}",
        ins_b,
        ins_a,
        parent
    );
}

#[test]
fn create_below_undo_restores_the_original_parent() {
    let repo = TestRepo::new();
    repo.run_stax(&["status"]).assert_success();

    let branches = repo.create_stack(&["bel-p", "bel-c"]);
    let bel_p = &branches[0];
    let bel_c = &branches[1];

    repo.run_stax(&["checkout", bel_c]).assert_success();
    repo.run_stax(&["create", "bel-low", "--below"])
        .assert_success();

    let undo_output = repo.run_stax(&["undo", "--yes"]);
    undo_output.assert_success();

    let branches_after = repo.list_branches();
    assert!(
        !branches_after.iter().any(|b| b == "bel-low"),
        "bel-low should be gone after undo, got branches: {:?}",
        branches_after
    );
    assert_eq!(repo.current_branch(), *bel_c);

    let parent = repo.get_current_parent();
    assert!(
        parent.as_ref().is_some_and(|p| p.contains(bel_p)),
        "expected {}'s parent to be restored to {}, got: {:?}",
        bel_c,
        bel_p,
        parent
    );
}

#[test]
fn create_commit_first_undo_removes_the_branch() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.create_file("u.txt", "undo me content\n");
    let main_sha_before = repo.get_commit_sha("main");

    repo.run_stax(&["create", "-a", "-m", "undo me"])
        .assert_success();

    let undo_output = repo.run_stax(&["undo", "--yes"]);
    undo_output.assert_success();

    let branches_after = repo.list_branches();
    assert!(
        !branches_after.iter().any(|b| b.contains("undo-me")),
        "undo-me branch should be gone after undo, got branches: {:?}",
        branches_after
    );
    assert_eq!(repo.current_branch(), "main");
    assert_eq!(repo.get_commit_sha("main"), main_sha_before);
    assert!(
        repo.path().join("u.txt").exists(),
        "undo must not destroy the user's file"
    );
}

#[test]
fn undo_restores_auto_stashed_changes() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    repo.create_file("u.txt", "undo me content\n");
    repo.run_stax(&["create", "-a", "-m", "undo me"])
        .assert_success();
    repo.create_file("wip.txt", "uncommitted work\n");

    repo.run_stax(&["undo", "--yes"]).assert_success();

    assert!(
        repo.path().join("wip.txt").exists(),
        "undo must put auto-stashed changes back"
    );
    let stash = repo.git(&["stash", "list"]);
    assert!(
        TestRepo::stdout(&stash).trim().is_empty(),
        "auto-stash should have been popped"
    );
}

#[test]
fn redo_restores_auto_stashed_changes() {
    let repo = TestRepo::new();
    repo.run_stax(&["bc", "feature-redo"]);
    let feature = repo.current_branch();
    repo.create_file("feature.txt", "feature content");
    repo.commit("Feature commit");
    repo.run_stax(&["t"]);
    repo.create_file("main-update.txt", "main update");
    repo.commit("Main update");
    repo.run_stax(&["checkout", &feature]);
    repo.run_stax(&["restack", "--quiet"]).assert_success();
    repo.run_stax(&["undo", "--yes"]).assert_success();

    repo.create_file("wip.txt", "uncommitted work\n");
    repo.run_stax(&["redo", "--yes"]).assert_success();

    assert!(
        repo.path().join("wip.txt").exists(),
        "redo must put auto-stashed changes back"
    );
    assert!(
        TestRepo::stdout(&repo.git(&["stash", "list"]))
            .trim()
            .is_empty()
    );
}

#[test]
fn undo_keeps_the_stash_and_says_so_when_it_cannot_be_restored() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();

    // The new branch deletes a file that main tracks. Recreating it untracked
    // means the stash cannot be re-applied once undo is back on main.
    repo.create_file("m.txt", "tracked on main\n");
    repo.commit("Add m.txt");
    repo.git(&["rm", "-q", "m.txt"]).assert_success();
    repo.run_stax(&["create", "-a", "-m", "undo me"])
        .assert_success();
    repo.create_file("m.txt", "recreated, uncommitted\n");

    let out = repo.run_stax(&["undo", "--yes"]);
    out.assert_success();
    assert!(
        TestRepo::stderr(&out).contains("git stash pop"),
        "expected a recovery hint, got: {}",
        TestRepo::stderr(&out)
    );
    assert!(
        !TestRepo::stdout(&repo.git(&["stash", "list"]))
            .trim()
            .is_empty(),
        "the stash must survive a failed pop"
    );
}

#[test]
fn undo_refuses_when_the_branch_gained_commits_since_the_operation() {
    let repo = TestRepo::new();
    repo.run_stax(&["bc", "feature-moved"]);
    let feature = repo.current_branch();
    repo.create_file("feature.txt", "feature content");
    repo.commit("Feature commit");
    repo.run_stax(&["t"]);
    repo.create_file("main-update.txt", "main update");
    repo.commit("Main update");
    repo.run_stax(&["checkout", &feature]);
    repo.run_stax(&["restack", "--quiet"]).assert_success();

    // Work done after the restack: undoing it would drop this commit.
    repo.create_file("later.txt", "later work");
    repo.commit("Later commit");
    let tip = repo.head_sha();

    let out = repo.run_stax(&["undo", "--yes"]);
    out.assert_failure();
    assert!(
        TestRepo::stderr(&out).contains("changed since this operation"),
        "got: {}",
        TestRepo::stderr(&out)
    );
    assert_eq!(repo.head_sha(), tip, "the branch must not move");
}

#[test]
fn undo_of_a_submit_restores_the_remote_branch_and_leaves_the_local_one() {
    let repo = TestRepo::new_with_remote();
    repo.configure_github_like_submit_remote();
    let remote = repo.remote_path().expect("remote path");
    let remote = remote.to_string_lossy().to_string();

    repo.run_stax(&["create", "pushed"]).assert_success();
    let branch = repo.current_branch();
    repo.create_file("one.txt", "one\n");
    repo.commit("First");
    let first = repo.head_sha();
    repo.run_stax(&["submit", "--no-pr", "--yes"])
        .assert_success();
    repo.create_file("two.txt", "two\n");
    repo.commit("Second");
    let second = repo.head_sha();
    repo.run_stax(&["submit", "--no-pr", "--yes"])
        .assert_success();

    // Undo the second submit by id: op ids have one-second resolution, so
    // "latest" is ambiguous when both submits land in the same second.
    let ops_dir = repo.path().join(".git/stax/ops");
    let op_id = std::fs::read_dir(&ops_dir)
        .expect("read ops dir")
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        .filter_map(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
        .find(|receipt| receipt["remote_refs"][0]["oid_after"] == second.as_str())
        .and_then(|receipt| receipt["op_id"].as_str().map(str::to_string))
        .expect("receipt of the second submit");

    // A submit only pushed: with --no-push there is nothing to undo.
    repo.run_stax(&["undo", &op_id, "--yes", "--no-push"])
        .assert_failure();

    repo.run_stax(&["undo", &op_id, "--yes"]).assert_success();
    let remote_tip = repo.git(&["ls-remote", &remote, &format!("refs/heads/{branch}")]);
    assert!(
        TestRepo::stdout(&remote_tip).starts_with(&first),
        "remote branch should be back at the first push, got: {}",
        TestRepo::stdout(&remote_tip)
    );
    assert_eq!(
        repo.get_commit_sha(&branch),
        second,
        "local branch must not move"
    );

    // `branch submit` records its (unchanged) local branch in the receipt; it
    // is still push-only, so --no-push has nothing to undo there either.
    repo.create_file("three.txt", "three\n");
    repo.commit("Third");
    let third = repo.head_sha();
    repo.run_stax(&["branch", "submit", "--no-pr", "--yes"])
        .assert_success();
    let branch_op_id = std::fs::read_dir(&ops_dir)
        .expect("read ops dir")
        .filter_map(|entry| std::fs::read_to_string(entry.ok()?.path()).ok())
        .filter_map(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
        .find(|receipt| receipt["remote_refs"][0]["oid_after"] == third.as_str())
        .and_then(|receipt| receipt["op_id"].as_str().map(str::to_string))
        .expect("receipt of the branch submit");
    repo.run_stax(&["undo", &branch_op_id, "--yes", "--no-push"])
        .assert_failure();
    repo.run_stax(&["undo", &branch_op_id, "--yes"])
        .assert_success();
    assert_eq!(
        repo.get_commit_sha(&branch),
        third,
        "local branch must not move"
    );
    let remote_tip = repo.git(&["ls-remote", &remote, &format!("refs/heads/{branch}")]);
    assert!(
        TestRepo::stdout(&remote_tip).starts_with(&first),
        "remote branch should be back at what it was before the branch submit, got: {}",
        TestRepo::stdout(&remote_tip)
    );
}

#[cfg(unix)]
#[test]
fn create_hook_failure_writes_no_receipt() {
    let repo = TestRepo::new();
    repo.run_stax(&["init"]).assert_success();
    install_failing_pre_commit_hook(&repo);

    repo.create_file("hook.txt", "hook fail content\n");

    let output = repo.run_stax(&["create", "-a", "-m", "hook fail"]);
    output.assert_failure();

    let ops_dir = repo.path().join(".git/stax/ops");
    let receipt_count = std::fs::read_dir(&ops_dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(
        receipt_count, 0,
        "a hook failure before the snapshot must not write a receipt"
    );
}
