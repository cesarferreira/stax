use crate::common::{OutputAssertions, TestRepo};

#[test]
fn diff_batches_renames_empty_edges_and_repeated_heads() {
    let repo = TestRepo::new();
    repo.create_file("original.txt", "one\ntwo\nthree\n");
    repo.commit("base");
    repo.run_stax(&["bc", "rename"]).assert_success();
    repo.git(&["mv", "original.txt", "moved.txt"])
        .assert_success();
    repo.commit("rename");
    repo.run_stax(&["bc", "empty"]).assert_success();
    repo.create_stack(&["tip"]);
    repo.git(&["config", "diff.colorMoved", "default"])
        .assert_success();
    let batch = repo.run_stax(&["--trace", "diff"]);
    batch.assert_success();
    let trace = TestRepo::stderr(&batch);
    assert_eq!(trace.matches("git diff-tree --stdin").count(), 1, "{trace}");
    assert!(!trace.contains("git diff --stat"), "{trace}");
    assert!(TestRepo::stdout(&batch).contains("(no changes)"));
    for (setting, value) in [("diff.algorithm", "patience"), ("diff.renames", "true")] {
        repo.git(&["config", setting, value]).assert_success();
        let individual = repo.run_stax(&["--trace", "diff"]);
        individual.assert_success();
        assert_eq!(
            TestRepo::stderr(&individual)
                .matches("git diff --stat")
                .count(),
            4
        );
        assert_eq!(batch.stdout, individual.stdout);
        repo.git(&["config", "--unset", setting]).assert_success();
    }
}

#[test]
fn staged_amend_skips_status_and_leaves_unstaged_edits_alone() {
    let repo = TestRepo::new();
    repo.create_stack(&["amend-target"]);
    repo.create_file("change.txt", "staged");
    repo.git(&["add", "change.txt"]).assert_success();
    repo.create_file("change.txt", "unstaged");
    let out = repo.run_stax(&["--trace", "m"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert!(!trace.contains("git status"), "{trace}");
    assert_eq!(
        trace.matches("git diff --cached --quiet").count(),
        1,
        "{trace}"
    );
    assert_eq!(
        TestRepo::stdout(&repo.git(&["show", "HEAD:change.txt"])),
        "staged"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("change.txt")).unwrap(),
        "unstaged"
    );
}

#[test]
fn trace_reports_commit_time_without_the_message() {
    let repo = TestRepo::new();
    repo.create_stack(&["trace-commit"]);
    repo.create_file("change", "staged");
    repo.git(&["add", "change"]).assert_success();
    let out = repo.run_stax(&["--trace", "m", "-m", "private commit subject"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert!(
        trace.contains("git commit --amend -m <redacted>"),
        "{trace}"
    );
    assert!(!trace.contains("private commit subject"));
    assert!(!TestRepo::stdout(&out).contains("[trace]"));
}

#[test]
fn trace_reports_git_subprocess_count_and_total_time() {
    let repo = TestRepo::new();
    repo.create_stack(&["trace-a", "trace-b"]);
    repo.git(&["remote", "add", "origin", "."]).assert_success();

    let output = repo.run_stax(&["--trace", "status", "--json"]);
    output.assert_success();

    let stderr = TestRepo::stderr(&output);
    assert!(stderr.contains("[trace] git #"), "stderr:\n{stderr}");
    assert!(stderr.contains("git commands in"), "stderr:\n{stderr}");
    // Only the unresolved remote trunk needs Git, not either stack edge.
    let ranges: Vec<_> = stderr
        .lines()
        .filter_map(|line| {
            line.split_once("rev-list --left-right --count ")
                .map(|(_, range)| range)
        })
        .collect();
    assert_eq!(ranges, ["origin/main...main"], "{stderr}");
    let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let trunk = status["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "main")
        .unwrap();
    assert_eq!(trunk["ahead"], 0);
    assert_eq!(trunk["behind"], 0);
}

#[test]
fn filtered_status_keeps_other_stacks_and_skips_missing_remote_probes() {
    let repo = TestRepo::new();
    repo.create_stack(&["sibling"]);
    repo.git(&["checkout", "main"]).assert_success();
    repo.create_stack(&["current"]);
    let cache = repo.path().join(".git/stax/line-stats-v1.json");
    let full = repo.run_stax(&["--trace", "status", "--json"]);
    full.assert_success();
    let trace = TestRepo::stderr(&full);
    assert!(!trace.contains("git remote get-url"), "{trace}");
    assert!(!trace.contains("origin/main...main"), "{trace}");
    let before = std::fs::read(&cache).unwrap();
    let entries: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(entries.as_object().unwrap().len(), 2);
    let current = repo.run_stax(&["status", "--json", "--current"]);
    current.assert_success();
    assert!(!TestRepo::stdout(&current).contains("sibling"));
    assert_eq!(before, std::fs::read(&cache).unwrap());
    for i in 0..7 {
        repo.create_file("new.txt", &format!("{i}"));
        repo.commit("advance");
        repo.run_stax(&["status", "--json", "--current"])
            .assert_success();
    }
    let size = || {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&cache).unwrap())
            .unwrap()
            .as_object()
            .unwrap()
            .len()
    };
    assert!(size() <= 6);
    repo.run_stax(&["status", "--json"]).assert_success();
    assert_eq!(size(), 2);
}

#[test]
fn status_line_cache_tracks_tip_and_attribute_changes_and_recovers_from_corruption() {
    let repo = TestRepo::new();
    repo.git(&["config", "diff.colorMoved", "default"])
        .assert_success();
    let branch = repo.create_stack(&["line-cache"]).remove(0);
    let added = || {
        let output = repo.run_stax(&["status", "--json"]);
        output.assert_success();
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        value["branches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["name"] == branch)
            .unwrap()["lines_added"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(added(), 1);
    let cache = repo.path().join(".git/stax/line-stats-v1.json");
    let initial = std::fs::read(&cache).unwrap();
    assert_ne!(initial, b"{}");
    repo.git(&["config", "diff.algorithm", "patience"])
        .assert_success();
    assert_eq!(added(), 1);
    assert_eq!(std::fs::read(&cache).unwrap(), b"{}");
    repo.git(&["config", "--unset", "diff.algorithm"])
        .assert_success();
    assert_eq!(added(), 1);
    assert_eq!(initial, std::fs::read(&cache).unwrap());
    repo.create_file("line-cache.txt", "first\nsecond\n");
    repo.commit("change line count");
    assert_eq!(added(), 2);
    std::fs::write(&cache, "invalid").unwrap();
    assert_eq!(added(), 2);
    repo.create_file(".gitattributes", "line-cache.txt -diff\n");
    assert_eq!(added(), 0);
}

#[test]
fn sweep_reuses_negative_tip_evidence_but_never_assumes_a_positive() {
    let repo = TestRepo::new();
    let branches = repo.create_stack(&["unique", "second", "picked-tip", "leaf"]);
    repo.git(&["checkout", "main"]).assert_success();
    repo.git(&["cherry-pick", &branches[2]]).assert_success();
    let output = repo.run_stax(&["--trace", "sweep", "--json"]);
    output.assert_success();
    let trace = TestRepo::stderr(&output);
    // Scan leaf, trunk and the apparently matching tip. Its ancestors are
    // unique, so even that tip must remain active.
    assert_eq!(trace.matches("git patch-id --stable").count(), 3, "{trace}");
    assert!(trace.contains("git for-each-ref --merged main"), "{trace}");
    assert!(!trace.contains("git diff --quiet"), "{trace}");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let rows = value["branches"].as_array().unwrap();
    assert_eq!(rows.len(), branches.len());
    assert!(rows.iter().all(|b| b["status"] == "active"));
}

#[test]
fn sweep_scans_shared_trunk_once_without_sharing_branch_results() {
    let repo = TestRepo::new();
    let branches = repo.create_stack(&["picked", "pending", "other"]);
    repo.git(&["checkout", "main"]).assert_success();
    repo.create_file("unrelated", "trunk change");
    repo.commit("advance trunk");
    repo.git(&["cherry-pick", &branches[0]]).assert_success();
    let output = repo.run_stax(&["--trace", "sweep", "--json"]);
    output.assert_success();
    let stderr = TestRepo::stderr(&output);
    assert_eq!(
        stderr.matches("git rev-list --count").count(),
        1,
        "{stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for (name, expected) in branches.iter().zip(["merged", "active", "active"]) {
        let branch = json["branches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["name"] == *name)
            .unwrap();
        assert_eq!(branch["status"], expected);
    }
}

#[test]
fn sync_plan_batches_siblings_but_checks_matching_patches_individually() {
    let repo = TestRepo::new_with_remote();
    let mut branches = Vec::new();
    for name in ["landed", "unique-a", "unique-b"] {
        branches.extend(repo.create_stack(&[name]));
        repo.git(&["checkout", "main"]).assert_success();
    }
    repo.create_file("unrelated", "advance");
    repo.commit("advance");
    repo.git(&["cherry-pick", &branches[0]]).assert_success();
    repo.git(&["push", "origin", "main"]).assert_success();
    let out = repo.run_stax(&["--trace", "sync", "--dry-run", "--json"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert_eq!(trace.matches("git log --no-walk").count(), 1, "{trace}");
    assert_eq!(trace.matches("git patch-id --stable").count(), 3, "{trace}");
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let merged = plan["merged_candidates"].as_array().unwrap();
    assert_eq!(merged.len(), 1, "{plan}");
    assert_eq!(merged[0]["name"], branches[0]);
    assert!(plan.get("partially_merged").is_none(), "{plan}");
}

#[test]
fn sync_plan_counts_over_cap_trunk_once_and_keeps_unmatched_siblings() {
    let repo = TestRepo::new_with_remote();
    for name in ["independent-a", "independent-b"] {
        repo.create_stack(&[name]);
        repo.git(&["checkout", "main"]).assert_success();
    }
    repo.create_file("trunk", "unrelated");
    repo.commit("advance");
    // Cross the 200-commit provenance cap without spawning 200 processes.
    {
        let git = git2::Repository::open(repo.path()).unwrap();
        let mut tip = git.head().unwrap().peel_to_commit().unwrap();
        let tree = tip.tree().unwrap();
        let author = git2::Signature::now("Test", "test@example.com").unwrap();
        for _ in 0..200 {
            let id = git
                .commit(Some("HEAD"), &author, &author, "advance", &tree, &[&tip])
                .unwrap();
            tip = git.find_commit(id).unwrap();
        }
    }
    repo.git(&["push", "origin", "main"]).assert_success();
    let out = repo.run_stax(&["--trace", "sync", "--dry-run", "--json"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert_eq!(trace.matches("git rev-list --count").count(), 1, "{trace}");
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(plan.get("merged_candidates").is_none(), "{plan}");
}

#[test]
fn sweep_defers_gitlink_only_differences_to_git() {
    let repo = TestRepo::new();
    let base = repo.get_commit_sha("main");
    repo.git(&["checkout", "-b", "gitlink"]).assert_success();
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{base},module"),
    ])
    .assert_success();
    repo.git(&["commit", "-m", "add gitlink"]).assert_success();
    repo.git(&["checkout", "main"]).assert_success();
    let out = repo.run_stax(&["--trace", "sweep", "--json"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert!(trace.contains("git diff --quiet main gitlink"), "{trace}");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["branches"][0]["status"], "active");
}

#[test]
fn sync_plan_shares_patch_scans_and_preserves_partial_merge_notes() {
    let repo = TestRepo::new_with_remote();
    let branches = repo.create_stack(&["picked", "unique"]);
    repo.git(&["checkout", "main"]).assert_success();
    repo.create_file("unrelated", "advance");
    repo.commit("advance");
    repo.git(&["cherry-pick", &branches[0]]).assert_success();
    repo.git(&["push", "origin", "main"]).assert_success();
    let out = repo.run_stax(&["--trace", "sync", "--dry-run", "--json"]);
    out.assert_success();
    let trace = TestRepo::stderr(&out);
    assert_eq!(trace.matches("git patch-id --stable").count(), 3, "{trace}");
    assert!(
        trace.matches("origin/main^{commit}").count() <= 1,
        "{trace}"
    );
    assert!(!trace.contains("git diff --quiet"), "{trace}");
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(trace.contains("cache merge-base: 1/1 hits"), "{trace}");
    let notes = plan["partially_merged"].as_array().unwrap();
    assert_eq!(notes.len(), 1, "{plan}");
    assert_eq!(notes[0]["name"], branches[1]);
    assert_eq!(notes[0]["reason"], "history_merged");
    assert_eq!(notes[0]["extra_commits"], 2);
}

#[test]
fn standup_counts_shared_merge_ancestors_once_per_tip() {
    let repo = TestRepo::new();
    let mut branches = repo.create_stack(&["left"]);
    repo.git(&["checkout", "main"]).assert_success();
    branches.extend(repo.create_stack(&["right"]));
    repo.git(&["merge", "--no-edit", &branches[0]])
        .assert_success();
    let output = repo.run_stax(&["--trace", "standup", "--all", "--json"]);
    output.assert_success();
    let stderr = TestRepo::stderr(&output);
    assert_eq!(
        stderr.matches("git rev-list --parents").count(),
        1,
        "{stderr}"
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for name in branches {
        let log = repo.git(&["log", "--since=24 hours ago", "--oneline", &name]);
        log.assert_success();
        let push = json["recent_pushes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["branch"] == name)
            .unwrap();
        assert_eq!(push["commit_count"], TestRepo::stdout(&log).lines().count());
    }
}
