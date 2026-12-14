use crate::engine::{BranchMetadata, Stack};
use crate::git::{GitRepo, checkout_branch_in, local_branch_exists_in, refs};
use anyhow::{Result, bail};
use colored::Colorize;
use dialoguer::{FuzzySelect, theme::ColorfulTheme};
use std::collections::{HashSet, VecDeque};

/// Move up the stack (to child branches)
/// If count > 1, moves up multiple branches
pub fn up(count: Option<usize>) -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let mut current = repo.current_branch()?;
    let stack = Stack::topology(&repo)?;
    let steps = count.unwrap_or(1);

    if steps == 0 {
        return Ok(());
    }

    let mut visited = HashSet::new();
    for _ in 0..steps {
        if !visited.insert(current.clone()) {
            bail!("Cycle in branch metadata at '{}'.", current);
        }
        // Get children of current branch
        let children: Vec<String> = stack
            .branches
            .get(&current)
            .map(|b| b.children.clone())
            .unwrap_or_default();

        if children.is_empty() {
            if current == repo.current_branch()? {
                println!(
                    "{}",
                    "Already at the top of the stack (no child branches).".dimmed()
                );
                return Ok(());
            } else {
                // We moved some steps but can't go further
                break;
            }
        }

        current = if children.len() == 1 {
            children[0].clone()
        } else {
            // Multiple children - let user choose
            let selection = FuzzySelect::with_theme(&ColorfulTheme::default())
                .with_prompt("Multiple child branches - select one")
                .items(&children)
                .default(0)
                .interact()?;
            children[selection].clone()
        };
    }

    let previous = repo.current_branch()?;
    drop(repo);
    switch_branch(&workdir, &previous, &current)?;
    println!("Switched to branch '{}'", current.bright_cyan());

    Ok(())
}

/// Move down the stack (to parent branches)
/// If count > 1, moves down multiple branches
pub fn down(count: Option<usize>) -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let previous = repo.current_branch()?;
    let mut current = previous.clone();
    let trunk = repo.trunk_branch()?;
    let mut visited = HashSet::new();
    for _ in 0..count.unwrap_or(1) {
        if current == trunk {
            if current == previous {
                println!(
                    "{}",
                    "Already at the bottom of the stack (on trunk).".dimmed()
                );
                return Ok(());
            }
            break;
        }
        if !visited.insert(current.clone()) {
            bail!("Cycle in branch metadata at '{}'.", current);
        }
        let Some(meta) = BranchMetadata::read(repo.inner(), &current)? else {
            bail!("Branch '{}' has no tracked parent.", current);
        };
        let parent = meta.parent_branch_name;
        // Match Stack::load: an absent or untracked parent means an orphan.
        current = if parent == trunk
            || repo
                .inner()
                .find_branch(&parent, git2::BranchType::Local)
                .is_err()
            || BranchMetadata::read(repo.inner(), &parent)?.is_none()
        {
            trunk.clone()
        } else {
            parent
        };
    }
    if current == previous {
        return Ok(());
    }
    drop(repo);
    switch_branch(&workdir, &previous, &current)?;
    println!("Switched to branch '{}'", current.bright_cyan());

    Ok(())
}

/// Move to the top of the stack (the tip/leaf branch)
pub fn top() -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let mut current = repo.current_branch()?;
    let stack = Stack::topology(&repo)?;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current.clone()) {
            bail!("Cycle in branch metadata at '{}'.", current);
        }
        let children: Vec<String> = stack
            .branches
            .get(&current)
            .map(|b| b.children.clone())
            .unwrap_or_default();

        if children.is_empty() {
            break;
        }

        current = if children.len() == 1 {
            children[0].clone()
        } else {
            // Multiple children - let user choose
            let selection = FuzzySelect::with_theme(&ColorfulTheme::default())
                .with_prompt("Multiple child branches - select one")
                .items(&children)
                .default(0)
                .interact()?;
            children[selection].clone()
        };
    }

    let original = repo.current_branch()?;
    if current == original {
        println!("{}", "Already at the top of the stack.".dimmed());
        return Ok(());
    }

    drop(repo);
    switch_branch(&workdir, &original, &current)?;
    println!("Switched to branch '{}'", current.bright_cyan());

    Ok(())
}

/// Move to the bottom of the stack (first branch above trunk)
pub fn bottom() -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let current = repo.current_branch()?;
    let stack = Stack::topology(&repo)?;

    drop(repo);
    bottom_with_loaded_stack(&stack, &workdir, &current)
}

pub(crate) fn bottom_with_loaded_stack(
    stack: &Stack,
    workdir: &std::path::Path,
    current: &str,
) -> Result<()> {
    // Get the current stack and find the bottom (first branch above trunk)
    let current_stack = stack.current_stack(current);

    // Find the first branch that's not trunk
    let bottom_branch = current_stack.iter().find(|b| *b != &stack.trunk);

    match bottom_branch {
        Some(target) => {
            if target == current {
                println!("{}", "Already at the bottom of the stack.".dimmed());
                return Ok(());
            }
            switch_branch(workdir, current, target)?;
            println!("Switched to branch '{}'", target.bright_cyan());
        }
        None => {
            println!(
                "{}",
                "No branches above trunk in the current stack.".dimmed()
            );
        }
    }

    Ok(())
}

/// Switch to the previous branch (like git checkout -)
pub fn prev() -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let current = repo.current_branch()?;

    let prev_branch = refs::read_prev_branch(repo.inner())?;

    match prev_branch {
        Some(target) => {
            if target == current {
                println!(
                    "{}",
                    "Previous branch is the same as current branch.".dimmed()
                );
                return Ok(());
            }

            // Verify the branch still exists
            if !local_branch_exists_in(&workdir, &target) {
                bail!("Previous branch '{}' no longer exists.", target);
            }

            drop(repo);
            switch_branch(&workdir, &current, &target)?;
            println!("Switched to branch '{}'", target.bright_cyan());
        }
        None => {
            println!(
                "{}",
                "No previous branch recorded. Use checkout, up, down, etc. first.".dimmed()
            );
        }
    }

    Ok(())
}

/// Move to the first unmerged descendant. Branch-name ordering makes the
/// choice deterministic when the current branch has multiple children.
pub fn next() -> Result<()> {
    let repo = GitRepo::open()?;
    let workdir = repo.workdir()?.to_path_buf();
    let current = repo.current_branch()?;
    let stack = Stack::topology(&repo)?;
    let mut queue = VecDeque::new();
    enqueue_sorted_children(&stack, &current, &mut queue);

    let mut visited = HashSet::from([current.clone()]);
    while let Some(candidate) = queue.pop_front() {
        if !visited.insert(candidate.clone()) {
            continue;
        }
        let is_merged = stack
            .branches
            .get(&candidate)
            .and_then(|branch| branch.pr_state.as_deref())
            .is_some_and(|state| state.eq_ignore_ascii_case("merged"));
        if !is_merged {
            drop(repo);
            switch_branch(&workdir, &current, &candidate)?;
            println!("Switched to branch '{}'", candidate.bright_cyan());
            return Ok(());
        }
        enqueue_sorted_children(&stack, &candidate, &mut queue);
    }

    println!(
        "{}",
        "No unmerged branch remains above the current branch.".dimmed()
    );
    Ok(())
}

fn enqueue_sorted_children(stack: &Stack, branch: &str, queue: &mut VecDeque<String>) {
    let mut children = stack
        .branches
        .get(branch)
        .map(|branch| branch.children.clone())
        .unwrap_or_default();
    children.sort();
    queue.extend(children);
}

fn switch_branch(workdir: &std::path::Path, previous: &str, target: &str) -> Result<()> {
    let _ = refs::write_prev_branch_at(workdir, previous);
    checkout_branch_in(workdir, target)
}
