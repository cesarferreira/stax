//! Undo the last stax operation (or a specific one).

use crate::application::{NoopOperationReporter, OperationOutcome, RepositorySession};
use crate::config::Config;
use crate::git::GitRepo;
use crate::ops;
use crate::ops::receipt::{OpReceipt, OpStatus};
use anyhow::{Context, Result};
use colored::Colorize;
use dialoguer::{Confirm, theme::ColorfulTheme};

pub fn run(op_id: Option<String>, yes: bool, no_push: bool, quiet: bool) -> Result<()> {
    let repo = GitRepo::open()?;
    let git_dir = repo.git_dir()?;

    // Load the receipt
    let receipt = match op_id {
        Some(id) => OpReceipt::load(git_dir, &id)?,
        None => OpReceipt::load_latest(git_dir)?
            .context("No operations to undo. Run a stax command first.")?,
    };

    // A receipt whose branches were all recorded unchanged (every submit) only
    // pushed: there is nothing local to restore.
    let undo_local = receipt.can_undo()
        && receipt
            .local_refs
            .iter()
            .any(|entry| !(entry.after_recorded && entry.oid_before == entry.oid_after));
    let remote_count = receipt
        .remote_refs
        .iter()
        .filter(|r| r.oid_before.is_some())
        .count();
    // A push-only operation (submit) has no local refs: only its remote side can be undone.
    if !undo_local && (remote_count == 0 || no_push) {
        anyhow::bail!(
            "Operation {} cannot be undone ({})",
            receipt.op_id,
            if remote_count > 0 {
                "it only pushed branches; rerun without --no-push"
            } else {
                "no refs with before-OIDs"
            }
        );
    }

    if !quiet {
        println!("{}", "Undoing operation...".bold());
        println!(
            "  {} Operation: {} ({})",
            "▸".dimmed(),
            receipt.op_id.cyan(),
            receipt.kind.display_name()
        );
        println!(
            "  {} Status: {}",
            "▸".dimmed(),
            match receipt.status {
                OpStatus::Success => "success".green(),
                OpStatus::Failed => "failed".red(),
                OpStatus::InProgress => "in_progress".yellow(),
            }
        );
    }

    let mut restored_count = 0;
    if undo_local {
        // Check for rebase in progress
        if repo.rebase_in_progress()? {
            if !quiet {
                println!("  {} Aborting in-progress rebase...", "▸".dimmed());
            }
            repo.rebase_abort()?;
        }

        let mut stashed = false;
        // Check for dirty working tree
        if repo.is_dirty()? {
            if quiet {
                anyhow::bail!("Working tree is dirty. Please stash or commit changes first.");
            }

            let stash = if yes {
                true
            } else {
                Confirm::with_theme(&ColorfulTheme::default())
                    .with_prompt("Working tree has uncommitted changes. Stash them?")
                    .default(true)
                    .interact()?
            };

            if stash {
                stashed = repo.stash_push()?;
                if !quiet {
                    println!("  {} Stashed working tree changes.", "✓".green());
                }
            } else {
                anyhow::bail!("Cannot undo with dirty working tree");
            }
        }

        if !quiet {
            println!();
            println!("{}", "Restoring local refs...".bold());
        }

        // Pop on every error path too, so the user's edits never stay hidden in the stash.
        let undone =
            RepositorySession::open(repo.workdir()?).and_then(|session| {
                Ok(session.undo_transaction(
                    Some(&receipt.op_id),
                    false,
                    &mut NoopOperationReporter,
                )?)
            });
        if stashed {
            pop_auto_stash(&repo, quiet);
        }
        restored_count = match undone?.outcome {
            OperationOutcome::TransactionUndone { changed_refs, .. } => changed_refs.len(),
            _ => 0,
        };
    }

    // Handle remote refs
    if remote_count > 0 && !no_push {
        if !quiet {
            println!();
            println!(
                "{}",
                format!(
                    "This operation force-pushed {} {} to remote.",
                    remote_count,
                    if remote_count == 1 {
                        "branch"
                    } else {
                        "branches"
                    }
                )
                .yellow()
            );
        }

        let push = if yes {
            true
        } else if quiet {
            false
        } else {
            Confirm::with_theme(&ColorfulTheme::default())
                .with_prompt("Force-push to restore remote branches too?")
                .default(false)
                .interact()?
        };

        if push {
            restore_remote_refs(&repo, &receipt, quiet)?;
        } else if !undo_local {
            anyhow::bail!(
                "Nothing was undone: this operation only pushed branches. Rerun with --yes to restore them on the remote."
            );
        } else if !quiet {
            println!("  {} Skipping remote restore (local only)", "▸".dimmed());
        }
    }

    // Clean up backup refs for this operation
    ops::delete_backup_refs(&repo, &receipt.op_id)?;

    if !quiet {
        let (count, kind) = if undo_local {
            (restored_count, "branch")
        } else {
            (remote_count, "remote branch")
        };
        println!();
        println!(
            "{}",
            format!(
                "✓ Undone! Restored {} {}{}.",
                count,
                kind,
                if count == 1 { "" } else { "es" }
            )
            .green()
            .bold()
        );
    }

    Ok(())
}

/// Restore the auto-stash taken before undo/redo, or say how to if the pop fails.
pub(super) fn pop_auto_stash(repo: &GitRepo, quiet: bool) {
    match repo.stash_pop() {
        Ok(()) => {
            if !quiet {
                println!("  {} Restored stashed changes.", "✓".green());
            }
        }
        Err(e) => eprintln!(
            "{} could not restore stashed changes ({e}); they are still in the stash: resolve any conflicts, then run `git stash pop`.",
            "warning:".yellow().bold()
        ),
    }
}

/// Restore remote refs by force-pushing
fn restore_remote_refs(repo: &GitRepo, receipt: &OpReceipt, quiet: bool) -> Result<()> {
    let config = Config::load()?;
    let remote_name = config.remote_name();

    if !quiet {
        println!();
        println!("{}", "Restoring remote refs...".bold());
    }

    let mut failed = Vec::new();
    for entry in &receipt.remote_refs {
        if let Some(oid_before) = &entry.oid_before {
            if !quiet {
                print!(
                    "  {} {}/{} → {}... ",
                    "▸".dimmed(),
                    entry.remote,
                    entry.branch.cyan(),
                    &oid_before[..10.min(oid_before.len())]
                );
                std::io::Write::flush(&mut std::io::stdout()).ok();
            }

            // Push the old commit straight to the remote branch. The local ref
            // was already restored by the undo above and must not move again.
            // Lease on exactly what the operation left on the remote: the commit
            // it pushed, or no branch at all after sync's push-delete. Never on
            // the tracking ref, which a later fetch moves to someone else's push.
            let branch_ref = format!("refs/heads/{}", entry.branch);
            let lease = format!(
                "--force-with-lease={}:{}",
                branch_ref,
                entry.oid_after.as_deref().unwrap_or("")
            );
            let refspec = format!("{}:{}", oid_before, branch_ref);
            let workdir = repo.workdir()?;
            let result =
                crate::git::command::output(workdir, &["push", &lease, remote_name, &refspec])
                    .map_err(anyhow::Error::from)
                    .and_then(|output| {
                        if output.status.success() {
                            return Ok(());
                        }
                        // Rejected, but already where we want it (e.g. sync's
                        // push-delete never went through): nothing to restore.
                        let remote_tip = crate::git::command::output(
                            workdir,
                            &["ls-remote", remote_name, &branch_ref],
                        )?;
                        if String::from_utf8_lossy(&remote_tip.stdout).starts_with(oid_before) {
                            return Ok(());
                        }
                        anyhow::bail!(
                            "git push failed: {}",
                            String::from_utf8_lossy(&output.stderr).trim()
                        )
                    });

            match result {
                Ok(()) => {
                    if !quiet {
                        println!("{}", "done".green());
                    }
                }
                Err(e) => {
                    if !quiet {
                        println!("{}", format!("failed: {}", e).red());
                    }
                    failed.push(format!("{}: {}", entry.branch, e));
                }
            }
        }
    }

    if !failed.is_empty() {
        anyhow::bail!("Failed to restore remote refs:\n  {}", failed.join("\n  "));
    }
    Ok(())
}
