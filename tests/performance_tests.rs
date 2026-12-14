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
fn trace_reports_git_subprocess_count_and_total_time() {
    let repo = TestRepo::new();
    repo.create_stack(&["trace-a", "trace-b"]);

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
