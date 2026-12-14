use crate::engine::Stack;
use crate::git::{GitRepo, command};
use anyhow::Result;
use colored::Colorize;

pub fn run(stack_filter: Option<String>, all: bool) -> Result<()> {
    let repo = GitRepo::open()?;
    let current = repo.current_branch()?;
    let stack = Stack::load(&repo)?;
    let workdir = repo.workdir()?;

    let target = stack_filter.clone().unwrap_or_else(|| current.clone());
    let show_all = if all {
        true
    } else {
        stack_filter.is_none() && !stack.branches.contains_key(&target)
    };

    if !show_all && !stack.branches.contains_key(&target) {
        anyhow::bail!("Branch '{}' is not tracked in the stack.", target);
    }

    let branches: Vec<String> = if show_all {
        let mut list: Vec<String> = stack
            .branches
            .keys()
            .filter(|&b| b != &stack.trunk)
            .cloned()
            .collect();
        list.sort();
        list
    } else {
        stack
            .current_stack(&target)
            .into_iter()
            .filter(|b| b != &stack.trunk)
            .collect()
    };

    if branches.is_empty() {
        println!("{}", "No tracked branches to diff.".dimmed());
        return Ok(());
    }

    let aggregate_stack = if show_all {
        stack.current_stack(&current)
    } else {
        stack.current_stack(&target)
    };
    let mut pairs = Vec::new();
    for branch in &branches {
        if let Some(parent) = stack.branches.get(branch).and_then(|b| b.parent.as_deref()) {
            pairs.push((parent, branch.as_str()));
        }
    }
    let branch_count = pairs.len();
    if let Some(top) = aggregate_stack.iter().rev().find(|b| *b != &stack.trunk) {
        pairs.push((&stack.trunk, top));
    }
    let stats = batch_stats(&repo, &pairs);
    for (i, (parent, branch)) in pairs.iter().enumerate() {
        if i == branch_count {
            println!("\n{}", "Aggregate stack diff".cyan());
        } else {
            let marker = if stack.branches.get(*branch).is_some_and(|b| b.needs_restack) {
                " ⟳"
            } else {
                ""
            };
            println!(
                "\n{} {}{}",
                "Diff".cyan(),
                format!("{parent}..{branch}").bold(),
                marker.yellow()
            );
        }
        let fallback;
        let stdout = if let Some(stats) = &stats {
            stats[i].as_str()
        } else {
            let output =
                command::output(workdir, &["diff", "--stat", &format!("{parent}..{branch}")])?;
            if !output.status.success() {
                continue;
            }
            fallback = String::from_utf8_lossy(&output.stdout).into_owned();
            &fallback
        };
        if stdout.trim().is_empty() {
            println!("  {}", "(no changes)".dimmed());
        } else {
            for line in stdout.lines() {
                println!("  {line}");
            }
        }
    }
    Ok(())
}

/// diff-tree ignores some porcelain settings. Only allow known presentation
/// options that cannot affect --stat; count-only callers can also ignore widths.
pub(super) fn compatible_diff_config(repo: &git2::Repository, extra: &[&str]) -> bool {
    let Ok(cfg) = repo.config() else {
        return false;
    };
    let Ok(mut entries) = cfg.entries(Some(r"^diff[.]")) else {
        return false;
    };
    while let Some(entry) = entries.next() {
        let Ok(entry) = entry else {
            return false;
        };
        let Ok(key) = entry.name() else {
            return false;
        };
        if !matches!(
            key,
            "diff.colormoved" | "diff.colormovedws" | "diff.mnemonicprefix" | "diff.noprefix"
        ) && !extra.contains(&key)
        {
            return false;
        }
    }
    true
}

/// With --always even empty comparisons get a header. Require exactly the
/// requested sequence (including repeated heads), or fall back to git diff.
fn batch_stats(repo: &GitRepo, pairs: &[(&str, &str)]) -> Option<Vec<String>> {
    use std::fmt::Write;
    if pairs.len() < 2 || !compatible_diff_config(repo.inner(), &[]) {
        return None;
    }
    let mut input = String::new();
    let mut heads = Vec::with_capacity(pairs.len());
    for &(base, head) in pairs {
        let sha = repo.branch_commit(head).ok()?;
        writeln!(input, "{sha} {}", repo.branch_commit(base).ok()?).ok()?;
        heads.push(sha);
    }
    let output = command::output_with_input(
        repo.workdir().ok()?,
        &["diff-tree", "--stdin", "--always", "--stat", "-r", "-M"],
        input.as_bytes(),
    )
    .ok()?;
    if !output.status.success() || !output.stderr.is_empty() {
        return None;
    }
    let mut stats = Vec::<String>::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if line.starts_with(' ') {
            writeln!(stats.last_mut()?, "{line}").ok()?;
        } else if heads.get(stats.len())? == line {
            stats.push(String::new());
        } else {
            return None;
        }
    }
    (stats.len() == pairs.len()).then_some(stats)
}
