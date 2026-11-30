//! Enqueue a stack into the forge's merge queue, wait for completion, and sync.
//!
//! Retargets all stack PRs to trunk, enqueues them via the forge's merge
//! queue API (GitHub `enqueuePullRequest`, GitLab merge trains), then
//! polls until all PRs are merged.  Finishes with auto-sync and a desktop
//! notification — the same "land and walk away" experience as Graphite.

use crate::commands::merge_shared::{
    PrBaseUpdate, calculate_scope, print_header, print_header_error, print_header_success,
    update_pr_base_unless_current,
};
use crate::config::Config;
use crate::engine::Stack;
use crate::forge::ForgeClient;
use crate::git::GitRepo;
use crate::progress::LiveTimer;
use crate::remote::{ForgeType, RemoteInfo};
use anyhow::{Context, Result};
use colored::Colorize;
use dialoguer::{Confirm, theme::ColorfulTheme};
use std::time::{Duration, Instant};

#[derive(Debug)]
struct QueueBranchInfo {
    branch: String,
    pr_number: u64,
    /// The original PR base branch (stacked parent) so we can restore it if
    /// enqueue fails after retargeting.
    original_base: String,
}

fn duration_from_seconds(seconds: u64) -> Duration {
    #[cfg(debug_assertions)]
    if let Some(milliseconds_per_second) = std::env::var_os("STAX_TEST_MILLIS_PER_SECOND")
        .and_then(|value| value.to_str().and_then(|value| value.parse::<u64>().ok()))
    {
        return Duration::from_millis(seconds.saturating_mul(milliseconds_per_second));
    }

    Duration::from_secs(seconds)
}

pub fn run(
    all: bool,
    timeout: u64,
    interval: u64,
    no_sync: bool,
    yes: bool,
    quiet: bool,
) -> Result<()> {
    let repo = GitRepo::open()?;
    let current = repo.current_branch()?;
    let stack = Stack::load(&repo)?;
    let config = Config::load()?;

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

    let remote_info =
        RemoteInfo::from_repo(&repo, &config).context("Failed to read git remote configuration")?;
    if remote_info.forge == ForgeType::Gitea {
        anyhow::bail!(
            "`stax merge --queue` is not supported for Gitea/Forgejo — \
             Gitea does not have a merge queue feature.\n\
             Tip: use `stax merge` or `stax merge --when-ready` instead."
        );
    }

    let rt = tokio::runtime::Runtime::new()?;
    let _enter = rt.enter();

    let client = ForgeClient::new(&remote_info).context(
        "Failed to connect to the configured forge. Check your token and remote configuration.",
    )?;
    let forge_name = remote_info.forge.to_string();
    let queue_term = match remote_info.forge {
        ForgeType::GitLab => "merge train",
        _ => "merge queue",
    };

    let (to_queue, trunk) = calculate_queue_scope(&stack, &current, all);

    let fetch_timer = LiveTimer::maybe_new(!quiet, "Fetching PR info...");

    let open_prs = rt
        .block_on(async { client.list_open_prs_by_head().await })
        .ok();

    let mut branches: Vec<QueueBranchInfo> = Vec::new();
    for branch_name in &to_queue {
        let pr_number = stack
            .branches
            .get(branch_name)
            .and_then(|b| b.pr_number)
            .or_else(|| {
                open_prs
                    .as_ref()
                    .and_then(|prs| prs.get(branch_name))
                    .map(|pr| pr.info.number)
            });

        let original_base = stack
            .branches
            .get(branch_name)
            .and_then(|b| b.parent.clone())
            .unwrap_or_else(|| trunk.clone());

        match pr_number {
            Some(num) => branches.push(QueueBranchInfo {
                branch: branch_name.clone(),
                pr_number: num,
                original_base,
            }),
            None => {
                LiveTimer::maybe_finish_err(fetch_timer, "missing PR");
                anyhow::bail!(
                    "Branch '{}' has no PR. Run 'stax submit' first to create PRs.",
                    branch_name
                );
            }
        }
    }

    LiveTimer::maybe_finish_ok(fetch_timer, "done");

    if branches.is_empty() {
        if !quiet {
            println!("{}", "No branches to enqueue.".yellow());
        }
        return Ok(());
    }

    if !quiet {
        println!();
        print_header(&capitalize(queue_term));
        println!();
        let pr_word = if branches.len() == 1 { "PR" } else { "PRs" };
        println!(
            "Will retarget and enqueue {} {} into {}'s {}:",
            branches.len().to_string().bold(),
            pr_word,
            trunk.cyan(),
            queue_term,
        );
        println!();
        for (idx, branch) in branches.iter().enumerate() {
            println!(
                "  {}. {} (#{})",
                (idx + 1).to_string().bold(),
                branch.branch.bold(),
                branch.pr_number,
            );
        }
        println!();
        println!(
            "{}",
            format!(
                "{} will run CI on the combined changes and merge automatically.",
                forge_name
            )
            .dimmed()
        );
    }

    if !yes {
        let confirm = Confirm::with_theme(&ColorfulTheme::default())
            .with_prompt("Proceed with merge --queue?")
            .default(false)
            .interact()?;

        if !confirm {
            println!("{}", "Aborted.".dimmed());
            return Ok(());
        }
    }

    if !quiet {
        println!();
        print_header("Enqueuing");
    }

    let total = branches.len();
    let mut enqueued: Vec<(String, u64, Option<u32>)> = Vec::new();
    let mut failed: Option<(String, u64, String)> = None;

    for (idx, branch) in branches.iter().enumerate() {
        if !quiet {
            println!(
                "\n[{}/{}] {} (#{})",
                (idx + 1).to_string().cyan(),
                total,
                branch.branch.bold(),
                branch.pr_number
            );
        }

        match rt.block_on(async { client.is_pr_merged(branch.pr_number).await }) {
            Ok(true) => {
                if !quiet {
                    println!("      {} Already merged", "✓".green());
                }
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                failed = Some((
                    branch.branch.clone(),
                    branch.pr_number,
                    format!("Failed to check merge status: {}", e),
                ));
                break;
            }
        }

        let retarget_timer = LiveTimer::maybe_new(
            !quiet,
            &format!("Retargeting #{} to {}...", branch.pr_number, trunk),
        );

        let retarget_result =
            update_pr_base_unless_current(&rt, &client, branch.pr_number, &trunk, &branch.branch);
        match retarget_result {
            Ok(PrBaseUpdate::Updated) => LiveTimer::maybe_finish_ok(retarget_timer, "done"),
            Ok(PrBaseUpdate::AlreadyTargeted) => {
                LiveTimer::maybe_finish_ok(retarget_timer, "already on base")
            }
            Ok(PrBaseUpdate::NativeStackLocked) => {
                LiveTimer::maybe_finish_err(retarget_timer, "locked");
                failed = Some((
                    branch.branch.clone(),
                    branch.pr_number,
                    format!(
                        "PR #{} is registered in a native GitHub Stack, which locks its base \
                         branch and prevents retargeting it to {} for the queue. Run `st stack \
                         unlink` first if you need to enqueue it out of stack order.",
                        branch.pr_number, trunk
                    ),
                ));
                break;
            }
            Err(e) => {
                LiveTimer::maybe_finish_err(retarget_timer, "failed");
                failed = Some((
                    branch.branch.clone(),
                    branch.pr_number,
                    format!("Failed to retarget PR: {:#}", e),
                ));
                break;
            }
        }

        let enqueue_timer =
            LiveTimer::maybe_new(!quiet, &format!("Enqueuing #{}...", branch.pr_number));

        match rt.block_on(async { client.enqueue_pr(branch.pr_number).await }) {
            Ok(result) => {
                let position = result.merge_queue_entry.and_then(|e| e.position);
                let msg = match position {
                    Some(pos) => format!("queued at position {}", pos),
                    None => "queued".to_string(),
                };
                LiveTimer::maybe_finish_ok(enqueue_timer, &msg);
                enqueued.push((branch.branch.clone(), branch.pr_number, position));
            }
            Err(e) => {
                LiveTimer::maybe_finish_err(enqueue_timer, "failed");

                // Rollback: restore the original PR base since the PR was
                // retargeted to trunk but never actually enqueued.  Use
                // best-effort — if the rollback itself fails we still report
                // the original enqueue error.
                if branch.original_base != trunk {
                    let rollback_timer = LiveTimer::maybe_new(
                        !quiet,
                        &format!(
                            "Rolling back #{} base to {}...",
                            branch.pr_number, branch.original_base
                        ),
                    );
                    match update_pr_base_unless_current(
                        &rt,
                        &client,
                        branch.pr_number,
                        &branch.original_base,
                        &branch.branch,
                    ) {
                        Ok(PrBaseUpdate::Updated) => {
                            LiveTimer::maybe_finish_ok(rollback_timer, "restored")
                        }
                        Ok(PrBaseUpdate::AlreadyTargeted) => {
                            LiveTimer::maybe_finish_ok(rollback_timer, "already restored")
                        }
                        Ok(PrBaseUpdate::NativeStackLocked) => {
                            LiveTimer::maybe_finish_warn(rollback_timer, "skipped (native Stack)");
                            if !quiet {
                                println!(
                                    "      {} #{} manages its base via GitHub's native Stack; \
                                     restore it with `st stack link` if it isn't updated \
                                     automatically",
                                    "note:".dimmed(),
                                    branch.pr_number
                                );
                            }
                        }
                        Err(rb_err) => {
                            LiveTimer::maybe_finish_err(rollback_timer, "rollback failed");
                            if !quiet {
                                println!(
                                    "      {} Could not restore original base: {:#}",
                                    "⚠".yellow(),
                                    rb_err
                                );
                            }
                        }
                    }
                }

                failed = Some((
                    branch.branch.clone(),
                    branch.pr_number,
                    format!("Failed to enqueue: {}", e),
                ));
                break;
            }
        }
    }

    println!();

    if let Some((branch, pr, reason)) = &failed {
        print_header_error(&format!("{} Failed", capitalize(queue_term)));
        println!();
        println!("Progress:");
        for (queued_branch, queued_pr, _) in &enqueued {
            println!(
                "  {} #{} {} → enqueued",
                "✓".green(),
                queued_pr,
                queued_branch
            );
        }
        println!("  {} #{} {} → {}", "✗".red(), pr, branch, reason);
        println!();
        println!(
            "{}",
            format!("Already enqueued PRs remain in the {}.", queue_term).dimmed()
        );
        println!(
            "{}",
            "Fix the issue and run 'stax merge --queue' to continue.".dimmed()
        );
        return Ok(());
    }

    if enqueued.is_empty() {
        if !quiet {
            println!("{}", "All PRs were already merged.".dimmed());
        }
        return Ok(());
    }

    // --- Wait for the merge queue/train to process ---

    if !quiet {
        println!(
            "{}",
            format!(
                "Enqueued {} {}. Waiting for {} to merge...",
                enqueued.len(),
                if enqueued.len() == 1 { "PR" } else { "PRs" },
                queue_term,
            )
            .dimmed()
        );
        println!();
    }

    let timeout_duration = duration_from_seconds(timeout * 60);
    let poll_interval = duration_from_seconds(interval);
    let start = Instant::now();
    let mut pending: Vec<(String, u64)> =
        enqueued.iter().map(|(b, pr, _)| (b.clone(), *pr)).collect();
    let mut timed_out = false;
    let mut failed_polls = 0u32;

    'pending: while !pending.is_empty() {
        let elapsed = start.elapsed();
        if elapsed >= timeout_duration {
            timed_out = true;
            break;
        }

        std::thread::sleep(poll_interval.min(timeout_duration - elapsed));

        let elapsed = start.elapsed();
        if elapsed >= timeout_duration {
            timed_out = true;
            break;
        }

        let mut still_pending = Vec::new();
        let mut poll_error = None;
        for (branch, pr) in &pending {
            if start.elapsed() >= timeout_duration {
                timed_out = true;
                break 'pending;
            }

            match rt.block_on(async { client.is_pr_merged(*pr).await }) {
                Ok(true) => {
                    if !quiet {
                        println!(
                            "  {} #{} {} merged  {}",
                            "✓".green(),
                            pr,
                            branch,
                            format!("({})", crate::duration_fmt::format_secs(elapsed.as_secs()))
                                .dimmed()
                        );
                    }
                }
                Ok(false) => still_pending.push((branch.clone(), *pr)),
                Err(e) => {
                    still_pending.push((branch.clone(), *pr));
                    poll_error = Some(e);
                }
            }
        }
        pending = still_pending;

        // An expired token or dead network must not look like a slow queue.
        match poll_error {
            Some(e) => {
                failed_polls += 1;
                if failed_polls >= 3 {
                    if !quiet {
                        println!();
                    }
                    return Err(e.context("Could not check merge status (3 polls failed in a row)"));
                }
            }
            None => failed_polls = 0,
        }

        if !pending.is_empty() && !quiet {
            let names: Vec<String> = pending.iter().map(|(_, pr)| format!("#{}", pr)).collect();
            print!(
                "\r\x1b[2K  ⏳ {}  {}",
                names.join(", "),
                format!("({})", crate::duration_fmt::format_secs(elapsed.as_secs())).dimmed()
            );
            // Flush without newline so the line updates in-place
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
    }

    // Clear any in-place status line
    if !quiet && !timed_out {
        print!("\r{}\r", " ".repeat(72));
    }
    println!();

    if timed_out {
        if !quiet {
            println!(
                "{} {}",
                "warning:".yellow().bold(),
                format!(
                    "Timed out after {} min waiting for {} to finish.",
                    timeout, queue_term
                )
                .yellow()
            );
            println!("{}", "Run `stax rs` manually to sync once merged.".dimmed());
        }
        return Ok(());
    }

    // --- All merged ---

    print_header_success("Stack Merged");
    println!();
    println!(
        "Merged {} {} into {} via {}:",
        enqueued.len(),
        if enqueued.len() == 1 { "PR" } else { "PRs" },
        trunk.cyan(),
        queue_term,
    );
    for (branch, pr, _) in &enqueued {
        println!("  {} #{} {}", "✓".green(), pr, branch);
    }

    crate::notifications::send_desktop_notification(
        "stax merge --queue",
        &format!(
            "Merged {} {} into {}",
            enqueued.len(),
            if enqueued.len() == 1 { "PR" } else { "PRs" },
            trunk
        ),
    );

    if !no_sync {
        if !quiet {
            println!();
            println!("{}", "Running post-merge sync...".dimmed());
        }

        // Release handles before sync opens a fresh repo view.
        drop(rt);
        drop(client);
        drop(repo);

        if let Err(err) = crate::commands::sync::run(
            false, // restack
            false, // full
            false, // tags
            true,  // delete merged branches
            false, // delete upstream-gone
            true,  // force
            false, // safe
            false, // continue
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

    Ok(())
}

fn calculate_queue_scope(stack: &Stack, current: &str, all: bool) -> (Vec<String>, String) {
    let scope = calculate_scope(stack, current, all, false);
    (scope.to_merge, scope.trunk)
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().to_string() + chars.as_str(),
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
    fn calculate_queue_scope_defaults_to_current_and_below() {
        let stack = create_test_stack();

        let (to_queue, trunk) = calculate_queue_scope(&stack, "feature-b", false);

        assert_eq!(to_queue, vec!["feature-a", "feature-b"]);
        assert_eq!(trunk, "main");
    }

    #[test]
    fn calculate_queue_scope_all_includes_descendants() {
        let stack = create_test_stack();

        let (to_queue, trunk) = calculate_queue_scope(&stack, "feature-b", true);

        assert_eq!(to_queue, vec!["feature-a", "feature-b", "feature-c"]);
        assert_eq!(trunk, "main");
    }
}
