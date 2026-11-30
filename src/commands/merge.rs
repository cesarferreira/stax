use crate::commands::merge_rebase::{
    fetch_remote_for_descendant_rebase, rebase_descendant_onto_remote_trunk_with_provenance,
};
use crate::commands::merge_shared::{
    BlockedReasonStyle, PrBaseUpdate, WaitResult, blocked_reason, print_native_stack_locked_note,
    rebase_and_finalize_remaining_branch, record_ci_history_for_branch, sync_head_after_push,
    update_pr_base_unless_current, wait_for_pr_ready, warn_ignored_ci_failure,
};
use crate::config::Config;
use crate::engine::Stack;
use crate::forge::ForgeClient;
use crate::git::{GitRepo, RebaseResult};
use crate::github::pr::{MergeMethod, PrMergeStatus, ReadinessPolicy};
use crate::progress::LiveTimer;
use crate::remote::RemoteInfo;
use anyhow::{Context, Result};
use colored::Colorize;
use futures_util::stream::{self, StreamExt};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// Information about a branch in the merge scope
#[derive(Debug, Clone)]
#[allow(dead_code)]
struct MergeBranchInfo {
    branch: String,
    pr_number: Option<u64>,
    pr_status: Option<PrMergeStatus>,
    is_current: bool,
    position: usize,
}

/// Result of the merge scope calculation
struct MergeScope {
    /// Branches to merge (bottom to current)
    to_merge: Vec<MergeBranchInfo>,
    /// Branches not included (above current)
    remaining: Vec<MergeBranchInfo>,
    /// The trunk branch name
    trunk: String,
    /// The branch that was checked out when merge started
    current: String,
    /// Whether current branch is excluded from the merge scope
    downstack_only: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    all: bool,
    downstack_only: bool,
    dry_run: bool,
    method: MergeMethod,
    no_delete: bool,
    no_wait: bool,
    readiness: ReadinessPolicy,
    timeout_mins: u64,
    no_sync: bool,
    yes: bool,
    quiet: bool,
) -> Result<()> {
    let repo = GitRepo::open()?;
    let current = repo.current_branch()?;
    let stack = Stack::load(&repo)?;
    let config = Config::load()?;

    // Check if we're on a tracked branch
    if current == stack.trunk {
        if !quiet {
            println!(
                "{}",
                "You are on trunk. Checkout a branch in a stack to merge.".yellow()
            );
        }
        return Ok(());
    }

    if !stack.branches.contains_key(&current) {
        if !quiet {
            println!(
                "{}",
                format!(
                    "Branch '{}' is not tracked. Run 'stax branch track' first.",
                    current
                )
                .yellow()
            );
        }
        return Ok(());
    }

    // Calculate merge scope based on current position
    let mut scope = calculate_merge_scope(&stack, &current, all, downstack_only);

    if scope.to_merge.is_empty() {
        if !quiet {
            println!("{}", "No branches to merge.".yellow());
        }
        return Ok(());
    }

    // Set up forge client for PR lookups
    let remote_info = RemoteInfo::from_repo(&repo, &config);
    let rt = tokio::runtime::Runtime::new()?;

    // Try to create forge client (may fail if no remote or no token)
    let client = remote_info.as_ref().ok().and_then(|info| {
        let _enter = rt.enter();
        ForgeClient::new(info).ok()
    });

    // For branches missing PR metadata, check the forge for existing PRs concurrently
    if let Some(ref client) = client {
        let missing_indices: Vec<(usize, String)> = scope
            .to_merge
            .iter()
            .enumerate()
            .filter(|(_, b)| b.pr_number.is_none())
            .map(|(idx, b)| (idx, b.branch.clone()))
            .collect();
        if !missing_indices.is_empty() {
            let found = rt.block_on(async {
                stream::iter(missing_indices.into_iter().map(|(idx, branch)| async move {
                    let pr_num = client
                        .find_pr(&branch)
                        .await
                        .ok()
                        .flatten()
                        .map(|pr| pr.number);
                    (idx, pr_num)
                }))
                .buffer_unordered(crate::parallel::IO_CONCURRENCY_LIMIT)
                .collect::<Vec<_>>()
                .await
            });
            for (idx, pr_num) in found {
                if let Some(num) = pr_num {
                    scope.to_merge[idx].pr_number = Some(num);
                }
            }
        }
    }

    // Check that all branches have PRs (after forge lookup)
    let missing_prs: Vec<_> = scope
        .to_merge
        .iter()
        .filter(|b| b.pr_number.is_none())
        .map(|b| b.branch.clone())
        .collect();

    if !missing_prs.is_empty() {
        anyhow::bail!(
            "The following branches don't have PRs:\n  {}\n\nRun 'stax submit' first to create PRs.",
            missing_prs.join("\n  ")
        );
    }

    // Get remote info and client (will fail with clear error if not available)
    let remote_info = remote_info?;
    let client = client.ok_or_else(|| {
        anyhow::anyhow!(
            "Failed to connect to the configured forge. Check your token and remote configuration."
        )
    })?;

    let fetch_status_timer = LiveTimer::maybe_new(!quiet, "Fetching PR status...");

    // Fetch status for to_merge (required) and remaining (best-effort) concurrently
    let to_merge_jobs: Vec<(bool, usize, u64)> = scope
        .to_merge
        .iter()
        .enumerate()
        .filter_map(|(idx, b)| b.pr_number.map(|pr_num| (true, idx, pr_num)))
        .collect();
    let remaining_jobs: Vec<(bool, usize, u64)> = scope
        .remaining
        .iter()
        .enumerate()
        .filter_map(|(idx, b)| b.pr_number.map(|pr_num| (false, idx, pr_num)))
        .collect();
    let status_results = rt.block_on(async {
        stream::iter(to_merge_jobs.into_iter().chain(remaining_jobs).map(
            |(is_to_merge, idx, pr_num)| {
                let client = &client;
                async move { (is_to_merge, idx, client.get_pr_merge_status(pr_num).await) }
            },
        ))
        .buffer_unordered(crate::parallel::IO_CONCURRENCY_LIMIT)
        .collect::<Vec<_>>()
        .await
    });

    let mut to_merge_errors: Vec<(usize, anyhow::Error)> = Vec::new();
    for (is_to_merge, idx, res) in status_results {
        if is_to_merge {
            match res {
                Ok(status) => scope.to_merge[idx].pr_status = Some(status),
                Err(err) => to_merge_errors.push((idx, err)),
            }
        } else if let Ok(status) = res {
            scope.remaining[idx].pr_status = Some(status);
        }
    }
    if let Some((_, err)) = to_merge_errors.into_iter().min_by_key(|(idx, _)| *idx) {
        return Err(err);
    }

    LiveTimer::maybe_finish_ok(fetch_status_timer, "done");

    // Display the merge plan
    if !quiet {
        print_merge_plan(&scope, &method);
    }

    // Dry run - just show plan and exit
    if dry_run {
        if !quiet {
            println!("{}", "  Dry run — no changes made.".dimmed());
        }
        return Ok(());
    }

    // Confirm with user
    if !yes && !quiet {
        print!("Proceed? [Y/n] ");
        std::io::stdout().flush().ok();
        let mut input = String::new();
        std::io::stdin().read_line(&mut input).ok();
        if input.trim().eq_ignore_ascii_case("n") {
            println!("{}", "Aborted.".dimmed());
            return Ok(());
        }
    }

    // Execute the merge
    if !quiet {
        println!("Merging stack...");
    }

    let timeout = Duration::from_secs(timeout_mins * 60);
    let mut merged_prs: Vec<(String, u64)> = Vec::new();
    let mut failed_pr: Option<(String, u64, String)> = None;

    for (idx, branch_info) in scope.to_merge.iter().enumerate() {
        let pr_number = branch_info.pr_number.unwrap();
        let next_branch = scope.to_merge.get(idx + 1);

        // Check if already merged
        let is_merged = rt.block_on(async { client.is_pr_merged(pr_number).await })?;
        if is_merged {
            let timer =
                LiveTimer::maybe_new(!quiet, &format!("#{} {}...", pr_number, branch_info.branch));
            LiveTimer::maybe_finish_ok(timer, "already merged");
            merged_prs.push((branch_info.branch.clone(), pr_number));
        } else {
            // Wait for CI and approval if needed (kept outside the per-PR spinner
            // because it can span minutes).
            if !no_wait {
                match wait_for_pr_ready(
                    &rt,
                    &client,
                    pr_number,
                    timeout,
                    Duration::from_secs(10),
                    BlockedReasonStyle::Detailed,
                    readiness,
                    quiet,
                )? {
                    WaitResult::Ready(status) => {
                        warn_ignored_ci_failure(&status, readiness, quiet);
                    }
                    WaitResult::Failed(reason) => {
                        failed_pr = Some((branch_info.branch.clone(), pr_number, reason));
                        break;
                    }
                    WaitResult::Timeout => {
                        failed_pr = Some((
                            branch_info.branch.clone(),
                            pr_number,
                            "Timeout waiting for CI".to_string(),
                        ));
                        break;
                    }
                }
            } else {
                // Check if ready without waiting
                let status = rt.block_on(async { client.get_pr_merge_status(pr_number).await })?;
                if !status.is_ready(readiness) {
                    let reason = if status.is_blocked(readiness) {
                        blocked_reason(&status, readiness)
                    } else {
                        format!("PR not ready: {}", status.status_text(readiness))
                    };
                    failed_pr = Some((branch_info.branch.clone(), pr_number, reason));
                    break;
                }
                warn_ignored_ci_failure(&status, readiness, quiet);
            }

            // Merge the PR
            let merge_timer =
                LiveTimer::maybe_new(!quiet, &format!("#{} {}...", pr_number, branch_info.branch));

            match rt.block_on(async { client.merge_pr(pr_number, method, None, None).await }) {
                Ok(()) => {
                    LiveTimer::maybe_finish_ok(merge_timer, "merged");
                    merged_prs.push((branch_info.branch.clone(), pr_number));

                    // Record CI history for the merged branch
                    record_ci_history_for_branch(&repo, &rt, &client, &stack, &branch_info.branch);
                }
                Err(e) => {
                    LiveTimer::maybe_finish_err(merge_timer, &format!("{:#}", e));
                    failed_pr = Some((branch_info.branch.clone(), pr_number, format!("{:#}", e)));
                    break;
                }
            }

            // Retarget next PR to trunk after successful merge
            if let Some(next_branch) = next_branch {
                let next_pr = next_branch.pr_number.unwrap();
                let update_base_timer = LiveTimer::maybe_new(
                    !quiet,
                    &format!("Retargeting #{} to {}...", next_pr, scope.trunk),
                );

                match update_pr_base_unless_current(
                    &rt,
                    &client,
                    next_pr,
                    &scope.trunk,
                    &next_branch.branch,
                ) {
                    Ok(PrBaseUpdate::Updated) => {
                        LiveTimer::maybe_finish_ok(update_base_timer, "done");
                    }
                    Ok(PrBaseUpdate::AlreadyTargeted) => {
                        LiveTimer::maybe_finish_ok(update_base_timer, "already on base");
                    }
                    Ok(PrBaseUpdate::NativeStackLocked) => {
                        LiveTimer::maybe_finish_warn(update_base_timer, "skipped (native Stack)");
                        print_native_stack_locked_note(quiet, next_pr);
                    }
                    Err(e) => {
                        LiveTimer::maybe_finish_err(update_base_timer, "failed");
                        failed_pr = Some((
                            branch_info.branch.clone(),
                            pr_number,
                            format!("Failed to retarget dependent PR #{}: {:#}", next_pr, e),
                        ));
                        break;
                    }
                }
            }
        }

        // If there are more PRs, rebase the next one onto trunk.
        if let Some(next_branch) = next_branch {
            let next_pr = next_branch.pr_number.unwrap();

            // Fetch latest from remote
            let fetch_timer = LiveTimer::maybe_new(!quiet, "Fetching latest...");
            let fetch_ok = fetch_remote_for_descendant_rebase(&repo, &remote_info.name)?;
            if !fetch_ok {
                // Rebasing onto a stale remote trunk would leave out the commit just merged.
                LiveTimer::maybe_finish_err(fetch_timer, "failed");
                failed_pr = Some((
                    next_branch.branch.clone(),
                    next_pr,
                    "Fetch failed; not rebasing onto a stale trunk".to_string(),
                ));
                break;
            }
            LiveTimer::maybe_finish_ok(fetch_timer, "done");

            // Rebase next branch onto trunk
            let rebase_timer = LiveTimer::maybe_new(
                !quiet,
                &format!("Rebasing {} onto {}...", next_branch.branch, scope.trunk),
            );

            let rebase_result = rebase_descendant_onto_remote_trunk_with_provenance(
                &repo,
                &next_branch.branch,
                &scope.trunk,
                &remote_info.name,
            )?;
            match rebase_result {
                RebaseResult::Success => {
                    LiveTimer::maybe_finish_ok(rebase_timer, "done");
                }
                RebaseResult::Conflict => {
                    let abort_dir = repo
                        .branch_worktree_path(&next_branch.branch)?
                        .unwrap_or(repo.workdir()?.to_path_buf());
                    let _ = Command::new("git")
                        .args(["rebase", "--abort"])
                        .current_dir(&abort_dir)
                        .output();

                    LiveTimer::maybe_finish_err(rebase_timer, "conflict");
                    failed_pr = Some((
                        next_branch.branch.clone(),
                        next_pr,
                        "Rebase conflict".to_string(),
                    ));
                    break;
                }
            }

            // Force push the rebased branch
            let push_timer =
                LiveTimer::maybe_new(!quiet, &format!("Pushing {}...", next_branch.branch));

            let push_status = Command::new("git")
                .args([
                    "push",
                    "--force-with-lease",
                    &remote_info.name,
                    &next_branch.branch,
                ])
                .current_dir(repo.workdir()?)
                .output()
                .context("Failed to push")?;

            if !push_status.status.success() {
                // If the next PR is already merged the push isn't needed — skip the error.
                let next_is_merged = rt
                    .block_on(async { client.is_pr_merged(next_pr).await })
                    .unwrap_or(false);
                if next_is_merged {
                    LiveTimer::maybe_finish_ok(push_timer, "skipped (already merged)");
                } else {
                    LiveTimer::maybe_finish_err(push_timer, "failed");
                    failed_pr = Some((
                        next_branch.branch.clone(),
                        next_pr,
                        "Failed to push rebased branch".to_string(),
                    ));
                    break;
                }
            } else {
                LiveTimer::maybe_finish_ok(push_timer, "done");
            }
            sync_head_after_push(&rt, &client, next_pr, &repo, &next_branch.branch);
        }
    }

    // Rebase remaining branches while preserving their relative stack chain.
    // First remaining branch is rebased onto trunk, then each subsequent branch
    // is rebased onto the previous remaining branch.
    if !merged_prs.is_empty() && !scope.remaining.is_empty() && failed_pr.is_none() {
        if !quiet {
            println!();
            println!("{}", "Rebasing remaining stack branches...".dimmed());
        }

        for (idx, remaining) in scope.remaining.iter().enumerate() {
            let previous = if idx == 0 {
                None
            } else {
                Some(scope.remaining[idx - 1].branch.as_str())
            };
            rebase_and_finalize_remaining_branch(
                &repo,
                &rt,
                &client,
                &remote_info.name,
                &scope.trunk,
                &remaining.branch,
                remaining.pr_number,
                previous,
                quiet,
            )?;
        }
    }

    // Cleanup merged branches
    if !no_delete && !merged_prs.is_empty() {
        // Leave any merged branch checked out in this worktree before deleting
        // it so `git branch -D` only fails for branches active in other worktrees.
        let checkout_after_cleanup = if scope.downstack_only {
            &scope.current
        } else {
            &scope.trunk
        };
        let _ = repo.checkout(checkout_after_cleanup);

        crate::commands::merge_shared::cleanup_merged_branches(
            &repo,
            &remote_info.name,
            merged_prs.iter().map(|(branch, _)| branch.as_str()),
            quiet,
        )?;
    }

    // Print summary
    println!();

    if let Some((branch, pr, reason)) = failed_pr {
        println!("  {} #{} {} → {}", "✗".red(), pr, branch, reason);
        if reason == "CI failed" && !readiness.ignore_failed_ci {
            println!(
                "{}",
                "If only optional checks failed, re-run with --ignore-failed-ci.".dimmed()
            );
        }
        println!("{}", "Fix the issue and run 'stax merge' again.".dimmed());
    } else {
        let pr_word = if merged_prs.len() == 1 { "PR" } else { "PRs" };
        println!(
            "{} {} {} merged into {}",
            "✓".green(),
            merged_prs.len(),
            pr_word,
            scope.trunk.cyan()
        );

        if !no_sync {
            if !quiet {
                println!();
                println!("{}", "Running post-merge sync...".dimmed());
            }

            // After squash merges, local trunk may have commits not on remote (diverged).
            // Update the trunk ref directly so sync finds a clean fast-forward state, but only
            // when doing so would not discard local-only trunk content.
            let workdir = repo.workdir()?.to_path_buf();
            if local_trunk_reset_is_safe(&workdir, &scope.trunk) {
                if !quiet {
                    println!("{}", "  Resetting local trunk to remote...".dimmed());
                }
                // Use update-ref so this works whether or not trunk is currently checked out.
                let remote_ref = format!("refs/remotes/origin/{}", scope.trunk);
                let local_ref = format!("refs/heads/{}", scope.trunk);
                let _ = Command::new("git")
                    .args(["update-ref", &local_ref, &remote_ref])
                    .current_dir(&workdir)
                    .output();
            }

            // Release merge-side handles before sync opens a fresh repo view.
            drop(rt);
            drop(client);
            drop(repo);

            if let Err(err) = crate::commands::sync::run(
                false,      // restack
                false,      // full (fast trunk + ls-remote when deleting merged)
                false,      // tags
                !no_delete, // delete merged branches unless explicitly kept
                false,      // delete upstream-gone branches
                true,       // force
                false,      // safe
                false,      // continue
                quiet,
                false, // verbose
                false, // auto_stash_pop
                crate::commands::sync::StashPolicy::Prompt,
                false, // json
                &[],
                false,
                crate::commands::sync::GetScope::Off,
            ) && !quiet
            {
                println!();
                println!(
                    "{} {}",
                    "warning:".yellow().bold(),
                    format!("post-merge sync failed: {}", err).yellow()
                );
                println!(
                    "{}",
                    "Run 'stax rs --force' manually to sync local state.".dimmed()
                );
            }
        }
    }

    Ok(())
}

/// Calculate which branches to merge based on current position
fn calculate_merge_scope(
    stack: &Stack,
    current: &str,
    all: bool,
    downstack_only: bool,
) -> MergeScope {
    // Get ancestors of current branch (from current up to trunk)
    let mut ancestors = stack.ancestors(current);
    ancestors.reverse(); // Now bottom-to-top (trunk-adjacent first)

    // Remove trunk from ancestors if present
    ancestors.retain(|b| b != &stack.trunk);

    // Build list of branches from bottom to current
    let mut to_merge: Vec<MergeBranchInfo> = Vec::new();

    for (idx, branch) in ancestors.iter().enumerate() {
        let branch_info = stack.branches.get(branch);
        let pr_number = branch_info.and_then(|b| b.pr_number);

        to_merge.push(MergeBranchInfo {
            branch: branch.clone(),
            pr_number,
            pr_status: None,
            is_current: false,
            position: idx + 1,
        });
    }

    let current_info = stack.branches.get(current);
    let current_pr = current_info.and_then(|b| b.pr_number);
    let current_position = to_merge.len() + 1;

    let current_branch_info = MergeBranchInfo {
        branch: current.to_string(),
        pr_number: current_pr,
        pr_status: None,
        is_current: true,
        position: current_position,
    };

    let mut remaining: Vec<MergeBranchInfo> = Vec::new();

    if downstack_only {
        remaining.push(current_branch_info);
    } else {
        to_merge.push(current_branch_info);
    }

    // Get descendants (branches above current)
    let descendants = stack.descendants(current);

    for (idx, branch) in descendants.iter().enumerate() {
        let branch_info = stack.branches.get(branch);
        let pr_number = branch_info.and_then(|b| b.pr_number);

        remaining.push(MergeBranchInfo {
            branch: branch.clone(),
            pr_number,
            pr_status: None,
            is_current: false,
            position: current_position + idx + 1,
        });
    }

    // If --all flag, merge everything
    if all && !remaining.is_empty() {
        to_merge.extend(remaining);
        remaining = Vec::new();
    }

    MergeScope {
        to_merge,
        remaining,
        trunk: stack.trunk.clone(),
        current: current.to_string(),
        downstack_only,
    }
}

/// Print the one-line merge plan summary
fn print_merge_plan(scope: &MergeScope, method: &MergeMethod) {
    let n = scope.to_merge.len();
    let pr_word = if n == 1 { "PR" } else { "PRs" };
    println!(
        "  {} {} to merge → {} ({}):",
        n.to_string().bold(),
        pr_word,
        scope.trunk.cyan(),
        method.as_str()
    );
    for (i, branch_info) in scope.to_merge.iter().enumerate() {
        let pr_str = branch_info
            .pr_number
            .map(|n| format!(" (#{n})"))
            .unwrap_or_default();
        let current_marker = if branch_info.is_current {
            format!("  {}", "← current".dimmed())
        } else {
            String::new()
        };
        println!(
            "    {}. {}{}{}",
            i + 1,
            branch_info.branch.bold(),
            pr_str.dimmed(),
            current_marker
        );
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn merge_target_label(position: usize, trunk: &str) -> String {
    if position == 1 {
        trunk.to_string()
    } else {
        format!("{trunk} (after rebase)")
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn remaining_rebase_target_label<'a>(
    idx: usize,
    branches: &'a [MergeBranchInfo],
    trunk: &'a str,
) -> &'a str {
    if idx == 0 {
        trunk
    } else {
        &branches[idx - 1].branch
    }
}

/// Returns true when resetting the local trunk to `origin/<trunk>` would not discard any
/// local-only trunk content. False when the trunk has not diverged (nothing to do) or when
/// local trunk holds content that is absent from the remote (would be lost by the reset).
fn local_trunk_reset_is_safe(workdir: &Path, trunk: &str) -> bool {
    let remote_trunk = format!("origin/{}", trunk);

    let diverged = Command::new("git")
        .args([
            "rev-list",
            "--count",
            &format!("{}..{}", remote_trunk, trunk),
        ])
        .current_dir(workdir)
        .output();
    match diverged {
        Ok(out) if out.status.success() => {
            let count = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if count == "0" {
                return false;
            }
        }
        _ => return false,
    }

    let lost = Command::new("git")
        .args([
            "diff",
            "--diff-filter=D",
            "--name-only",
            trunk,
            &remote_trunk,
        ])
        .current_dir(workdir)
        .output();
    match lost {
        Ok(out) if out.status.success() => out.stdout.iter().all(|b| b.is_ascii_whitespace()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::stack::StackBranch;
    use std::collections::HashMap;

    fn create_test_stack() -> Stack {
        let mut branches = HashMap::new();

        branches.insert(
            "main".to_string(),
            StackBranch {
                name: "main".to_string(),
                parent: None,
                parent_revision: None,
                children: vec!["feature-a".to_string()],
                needs_restack: false,
                pr_number: None,
                pr_state: None,
                pr_is_draft: None,
            },
        );

        branches.insert(
            "feature-a".to_string(),
            StackBranch {
                name: "feature-a".to_string(),
                parent: Some("main".to_string()),
                parent_revision: None,
                children: vec!["feature-b".to_string()],
                needs_restack: false,
                pr_number: Some(1),
                pr_state: Some("OPEN".to_string()),
                pr_is_draft: Some(false),
            },
        );

        branches.insert(
            "feature-b".to_string(),
            StackBranch {
                name: "feature-b".to_string(),
                parent: Some("feature-a".to_string()),
                parent_revision: None,
                children: vec!["feature-c".to_string()],
                needs_restack: false,
                pr_number: Some(2),
                pr_state: Some("OPEN".to_string()),
                pr_is_draft: Some(false),
            },
        );

        branches.insert(
            "feature-c".to_string(),
            StackBranch {
                name: "feature-c".to_string(),
                parent: Some("feature-b".to_string()),
                parent_revision: None,
                children: vec![],
                needs_restack: false,
                pr_number: Some(3),
                pr_state: Some("OPEN".to_string()),
                pr_is_draft: Some(false),
            },
        );

        Stack {
            branches,
            trunk: "main".to_string(),
        }
    }

    #[test]
    fn test_merge_branch_info_creation() {
        let info = MergeBranchInfo {
            branch: "feature-test".to_string(),
            pr_number: Some(42),
            pr_status: None,
            is_current: true,
            position: 1,
        };

        assert_eq!(info.branch, "feature-test");
        assert_eq!(info.pr_number, Some(42));
        assert!(info.is_current);
        assert_eq!(info.position, 1);
    }

    #[test]
    fn test_merge_scope_creation() {
        let scope = MergeScope {
            to_merge: vec![
                MergeBranchInfo {
                    branch: "feature-a".to_string(),
                    pr_number: Some(1),
                    pr_status: None,
                    is_current: false,
                    position: 1,
                },
                MergeBranchInfo {
                    branch: "feature-b".to_string(),
                    pr_number: Some(2),
                    pr_status: None,
                    is_current: true,
                    position: 2,
                },
            ],
            remaining: vec![MergeBranchInfo {
                branch: "feature-c".to_string(),
                pr_number: Some(3),
                pr_status: None,
                is_current: false,
                position: 3,
            }],
            trunk: "main".to_string(),
            current: "feature-b".to_string(),
            downstack_only: false,
        };

        assert_eq!(scope.to_merge.len(), 2);
        assert_eq!(scope.remaining.len(), 1);
        assert_eq!(scope.trunk, "main");
    }

    #[test]
    fn test_calculate_merge_scope_downstack_only_excludes_current() {
        let stack = create_test_stack();

        let scope = calculate_merge_scope(&stack, "feature-b", false, true);

        let to_merge: Vec<_> = scope.to_merge.iter().map(|b| b.branch.as_str()).collect();
        let remaining: Vec<_> = scope.remaining.iter().map(|b| b.branch.as_str()).collect();

        assert_eq!(to_merge, vec!["feature-a"]);
        assert_eq!(remaining, vec!["feature-b", "feature-c"]);
        assert!(scope.remaining[0].is_current);
        assert_eq!(scope.remaining[0].position, 2);
        assert_eq!(scope.current, "feature-b");
        assert!(scope.downstack_only);
    }

    #[test]
    fn test_calculate_merge_scope_downstack_only_direct_child_has_no_merge_targets() {
        let stack = create_test_stack();

        let scope = calculate_merge_scope(&stack, "feature-a", false, true);

        let remaining: Vec<_> = scope.remaining.iter().map(|b| b.branch.as_str()).collect();

        assert!(scope.to_merge.is_empty());
        assert_eq!(remaining, vec!["feature-a", "feature-b", "feature-c"]);
        assert!(scope.remaining[0].is_current);
    }

    #[test]
    fn test_merge_target_label_uses_configured_trunk() {
        assert_eq!(merge_target_label(1, "master"), "master");
        assert_eq!(merge_target_label(2, "master"), "master (after rebase)");
    }

    #[test]
    fn test_remaining_rebase_target_label_preserves_remaining_chain() {
        let branches = vec![
            MergeBranchInfo {
                branch: "feature-b".to_string(),
                pr_number: Some(2),
                pr_status: None,
                is_current: false,
                position: 2,
            },
            MergeBranchInfo {
                branch: "feature-c".to_string(),
                pr_number: Some(3),
                pr_status: None,
                is_current: false,
                position: 3,
            },
        ];

        assert_eq!(
            remaining_rebase_target_label(0, &branches, "master"),
            "master"
        );
        assert_eq!(
            remaining_rebase_target_label(1, &branches, "master"),
            "feature-b"
        );
    }
}
