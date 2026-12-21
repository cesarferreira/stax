use anyhow::{Context, Result};
use git2::{BranchType, Repository};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use super::command;

/// The leading commits of a branch that already landed on its parent as one commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SquashMergedPrefix {
    /// Newest branch commit contained in the squash; the rebase boundary to use.
    pub tip: String,
    /// Number of branch commits (counted from the merge-base) the squash covers.
    pub commit_count: usize,
    /// The parent commit that contains their combined changes.
    pub trunk_commit: String,
}

#[derive(Default)]
pub(crate) struct TrunkPatches {
    ids: HashSet<String>,
    cached_range: Option<String>,
    missing: HashSet<git2::Oid>,
}

impl TrunkPatches {
    pub(crate) fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// A non-merge commit whose patch is absent from this trunk range cannot
    /// be the tip of an equivalent branch. Never infer a positive from a tip:
    /// earlier commits may be unique, and empty commits have no patch ID.
    pub(crate) fn covers_pairs(
        &mut self,
        repo: &GitRepo,
        cwd: &Path,
        pairs: Vec<(String, String)>,
    ) -> Result<bool> {
        if pairs.is_empty() {
            return Ok(true);
        }
        let mut patches = HashSet::new();
        for (patch, commit) in pairs {
            if !self.ids.contains(&patch)
                && let Ok(oid) = repo.parse_oid(&commit)
            {
                self.missing.insert(oid);
            }
            patches.insert(patch);
        }
        self.covers(repo, cwd, &patches)
    }

    /// A disk hit can reject a candidate, but never authorize branch removal.
    pub(crate) fn covers(
        &mut self,
        repo: &GitRepo,
        cwd: &Path,
        branch: &HashSet<String>,
    ) -> Result<bool> {
        if !branch.is_subset(&self.ids) {
            return Ok(false);
        }
        if let Some(range) = &self.cached_range {
            self.ids = repo.patch_ids_for_range(cwd, range)?;
            self.cached_range = None;
            self.missing.clear();
        }
        Ok(branch.is_subset(&self.ids))
    }
}

pub(crate) enum MergeCheck {
    Merged,
    NeedsPatches {
        base: git2::Oid,
        trunk: git2::Oid,
        tip: git2::Oid,
    },
    Unrelated,
}

pub struct GitRepo {
    repo: Repository,
}

/// Immutable object IDs for one merge-base branch diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffTarget {
    pub(crate) parent_oid: String,
    pub(crate) branch_oid: String,
    pub(crate) merge_base_oid: String,
}

fn normalize_local_branch_name(branch: &str) -> &str {
    branch.strip_prefix("refs/heads/").unwrap_or(branch)
}

fn parse_branch_vv_worktree_path(line: &str) -> Option<PathBuf> {
    let start = line.find(" (")?;
    let rest = &line[start + 2..];
    let end = rest.find(')')?;
    Some(PathBuf::from(&rest[..end]))
}

fn worktree_basename(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_string())
}

fn branch_leaf(branch: &str) -> String {
    branch.rsplit('/').next().unwrap_or(branch).to_string()
}

fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
            Component::Prefix(value) => Some(value.as_os_str().to_string_lossy().into_owned()),
            Component::RootDir | Component::CurDir | Component::ParentDir => None,
        })
        .collect()
}

fn path_suffix_label(path: &Path, depth: usize) -> String {
    let components = path_components(path);
    let start = components.len().saturating_sub(depth);
    components[start..].join("/")
}

fn minimal_unique_path_suffix(
    path: &Path,
    all_paths: &[PathBuf],
    reserved: &HashSet<String>,
) -> String {
    let component_count = path_components(path).len();
    for depth in 1..=component_count {
        let candidate = path_suffix_label(path, depth);
        if reserved.contains(&candidate) {
            continue;
        }

        let matches = all_paths
            .iter()
            .filter(|other| path_suffix_label(other, depth) == candidate)
            .count();
        if matches == 1 {
            return candidate;
        }
    }

    path.display().to_string()
}

#[derive(Debug, Clone)]
struct WorktreeLabelCandidate {
    is_main: bool,
    path: PathBuf,
    basename: String,
    branch: Option<String>,
}

fn assign_unique_label_stage<F>(
    labels: &mut [Option<String>],
    reserved: &mut HashSet<String>,
    candidates: &[WorktreeLabelCandidate],
    mut label_for: F,
) where
    F: FnMut(&WorktreeLabelCandidate) -> Option<String>,
{
    let mut counts = HashMap::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        if labels[idx].is_some() {
            continue;
        }

        if let Some(label) = label_for(candidate)
            && !reserved.contains(&label)
        {
            *counts.entry(label).or_insert(0usize) += 1;
        }
    }

    for (idx, candidate) in candidates.iter().enumerate() {
        if labels[idx].is_some() {
            continue;
        }

        let Some(label) = label_for(candidate) else {
            continue;
        };

        if reserved.contains(&label) || counts.get(&label).copied() != Some(1) {
            continue;
        }

        reserved.insert(label.clone());
        labels[idx] = Some(label);
    }
}

fn derive_worktree_names(candidates: &[WorktreeLabelCandidate]) -> Vec<String> {
    let mut labels = vec![None; candidates.len()];
    let mut reserved = HashSet::new();

    for (idx, candidate) in candidates.iter().enumerate() {
        if candidate.is_main {
            labels[idx] = Some("main".to_string());
            reserved.insert("main".to_string());
        }
    }

    assign_unique_label_stage(&mut labels, &mut reserved, candidates, |candidate| {
        (!candidate.is_main).then(|| candidate.basename.clone())
    });
    assign_unique_label_stage(&mut labels, &mut reserved, candidates, |candidate| {
        candidate.branch.as_deref().map(branch_leaf)
    });
    assign_unique_label_stage(&mut labels, &mut reserved, candidates, |candidate| {
        candidate.branch.clone()
    });

    let all_paths = candidates
        .iter()
        .map(|candidate| candidate.path.clone())
        .collect::<Vec<_>>();
    for (idx, candidate) in candidates.iter().enumerate() {
        if labels[idx].is_none() {
            let label = minimal_unique_path_suffix(&candidate.path, &all_paths, &reserved);
            reserved.insert(label.clone());
            labels[idx] = Some(label);
        }
    }

    labels
        .into_iter()
        .map(|label| label.expect("every worktree should get a label"))
        .collect()
}

fn run_git_in(cwd: &Path, args: &[&str]) -> Result<Output> {
    command::output(cwd, args).with_context(|| format!("Failed to run git {}", args.join(" ")))
}

pub fn checkout_branch_in(workdir: &Path, branch: &str) -> Result<()> {
    let output = command::output(workdir, &["checkout", branch])
        .with_context(|| format!("Failed to run git checkout {}", branch))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!("git checkout {} failed: {}", branch, stderr);
    }

    Ok(())
}

pub fn local_branch_exists_in(workdir: &Path, branch: &str) -> bool {
    let local_ref = format!("refs/heads/{}", branch);
    command::status(workdir, &["show-ref", "--verify", "--quiet", &local_ref])
        .map(|status| status.success())
        .unwrap_or(false)
}

#[derive(Debug, Clone)]
pub struct WorktreeInfo {
    /// Short display/selector label: "main" for the main worktree, otherwise a unique label
    /// derived from the basename, branch, or path suffix.
    pub name: String,
    pub path: PathBuf,
    pub branch: Option<String>,
    /// True for the first entry (main worktree, not a linked worktree)
    pub is_main: bool,
    /// True if this worktree's path matches the current working directory
    pub is_current: bool,
    /// True when git marks the worktree as locked
    pub is_locked: bool,
    /// Optional lock reason from `git worktree list --porcelain`
    pub lock_reason: Option<String>,
    /// True when git marks the worktree as prunable/stale
    pub is_prunable: bool,
    /// Optional prune reason from `git worktree list --porcelain`
    pub prunable_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub enum BranchDeleteSwitchTarget {
    Branch(String),
    Detach,
}

#[derive(Debug, Clone)]
pub struct BranchDeleteResolution {
    pub worktree: WorktreeInfo,
    pub remove_worktree_selector: String,
    pub switch_target: BranchDeleteSwitchTarget,
}

impl BranchDeleteResolution {
    pub fn remove_worktree_cmd(&self) -> Option<String> {
        if self.worktree.is_main {
            None
        } else {
            Some(format!("st wt rm {}", self.remove_worktree_selector))
        }
    }

    pub fn remove_worktree_and_branch_cmd(&self) -> Option<String> {
        self.remove_worktree_cmd()
            .map(|command| format!("{command} --delete-branch"))
    }

    pub fn switch_branch_cmd(&self) -> String {
        match &self.switch_target {
            BranchDeleteSwitchTarget::Branch(target) => format!(
                "git -C '{}' switch {}",
                self.worktree.path.display(),
                target
            ),
            BranchDeleteSwitchTarget::Detach => {
                format!("git -C '{}' switch --detach", self.worktree.path.display())
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BranchParentMetadata {
    parent_branch_name: String,
}

impl GitRepo {
    pub(crate) fn parse_oid(&self, value: &str) -> Result<git2::Oid, git2::Error> {
        git2::Oid::from_str_ext(value, self.repo.object_format())
    }

    /// Open the repository at the current directory or any parent
    pub fn open() -> Result<Self> {
        let repo = Repository::discover(".").map_err(|_| {
            anyhow::anyhow!(
                "Not in a Git repository. Run this command from inside a Git repository."
            )
        })?;
        Ok(Self { repo })
    }

    /// Open the repository from a known repository path without rediscovering the cwd.
    pub fn open_from_path(path: &Path) -> Result<Self> {
        let repo = Repository::open(path)
            .with_context(|| format!("Failed to open git repository at '{}'", path.display()))?;
        Ok(Self { repo })
    }

    /// Re-open this repository from scratch, returning a new `GitRepo` with a fresh libgit2
    /// handle.
    ///
    /// libgit2's refdb caches ref-OIDs in memory for the lifetime of the `Repository` object.
    /// Any branch created, moved, or deleted by a git subprocess (e.g. `git update-ref`, `git
    /// fetch`, or `git push`) will not be visible through the stale handle.  Call `refresh()`
    /// after subprocess-driven ref mutations to obtain a handle that sees the current on-disk
    /// state.
    pub fn refresh(&self) -> Result<Self> {
        Self::open_from_path(self.repo.path())
    }

    /// Get the repository root path
    pub fn workdir(&self) -> Result<&Path> {
        self.repo
            .workdir()
            .context("Repository has no working directory")
    }

    /// Get the .git directory path
    pub fn git_dir(&self) -> Result<&Path> {
        Ok(self.repo.path())
    }

    /// Get the common .git directory shared by linked worktrees.
    pub fn common_git_dir(&self) -> Result<PathBuf> {
        Ok(self.repo.commondir().to_path_buf())
    }

    fn run_git(&self, cwd: &Path, args: &[&str]) -> Result<Output> {
        command::output(cwd, args).with_context(|| format!("Failed to run git {}", args.join(" ")))
    }

    pub(crate) fn normalize_path(path: &Path) -> PathBuf {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }

    fn current_branch_in_path(&self, cwd: &Path) -> Result<String> {
        let output = self.run_git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git rev-parse --abbrev-ref HEAD failed in '{}': {}",
                cwd.display(),
                stderr
            );
        }

        let branch = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if branch.is_empty() || branch == "HEAD" {
            anyhow::bail!(
                "HEAD is detached in '{}'. Please checkout a branch first.",
                cwd.display()
            );
        }
        Ok(branch)
    }

    fn git_dir_in_path(&self, cwd: &Path) -> Result<PathBuf> {
        let output = self.run_git(cwd, &["rev-parse", "--git-dir"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git rev-parse --git-dir failed in '{}': {}",
                cwd.display(),
                stderr
            );
        }

        let git_dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if git_dir.is_empty() {
            anyhow::bail!("git rev-parse --git-dir returned empty output");
        }

        let path = PathBuf::from(git_dir);
        if path.is_absolute() {
            Ok(path)
        } else {
            Ok(cwd.join(path))
        }
    }

    fn rebase_in_progress_at(&self, cwd: &Path) -> Result<bool> {
        let git_dir = self.git_dir_in_path(cwd)?;
        Ok(git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists())
    }

    pub(crate) fn is_dirty_at(&self, cwd: &Path) -> Result<bool> {
        let output = self.run_git(cwd, &["status", "--porcelain"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git status failed in '{}': {}", cwd.display(), stderr);
        }
        Ok(!String::from_utf8_lossy(&output.stdout).trim().is_empty())
    }

    /// Like `is_dirty_at`, but ignores untracked files. Use this before an
    /// operation (like `git reset --hard`) that only destroys tracked
    /// changes, so an unrelated untracked scratch file doesn't block it.
    pub(crate) fn has_tracked_changes_at(&self, cwd: &Path) -> Result<bool> {
        let output = self.run_git(cwd, &["status", "--porcelain", "--untracked-files=no"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git status failed in '{}': {}", cwd.display(), stderr);
        }
        Ok(!String::from_utf8_lossy(&output.stdout).trim().is_empty())
    }

    pub(crate) fn head_oid_in(&self, cwd: &Path) -> Result<String> {
        let output = self.run_git(cwd, &["rev-parse", "HEAD"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git rev-parse HEAD failed in '{}': {}",
                cwd.display(),
                stderr
            );
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub(crate) fn switch_detached_in(&self, cwd: &Path, target: Option<&str>) -> Result<()> {
        let mut args = vec!["switch", "--detach"];
        if let Some(target) = target {
            args.push(target);
        }
        let output = self.run_git(cwd, &args)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git switch --detach failed in '{}': {}",
                cwd.display(),
                stderr
            );
        }
        Ok(())
    }

    pub(crate) fn stash_push_at(&self, cwd: &Path) -> Result<bool> {
        let output = self.run_git(cwd, &["stash", "push", "-u", "-m", "stax auto-stash"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git stash failed in '{}': {}", cwd.display(), stderr);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(!stdout.contains("No local changes"))
    }

    pub(crate) fn stash_pop_at(&self, cwd: &Path) -> Result<()> {
        let output = self.run_git(cwd, &["stash", "pop"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git stash pop failed in '{}': {}", cwd.display(), stderr);
        }
        Ok(())
    }

    pub fn list_worktrees(&self) -> Result<Vec<WorktreeInfo>> {
        Self::list_worktrees_in(self.workdir()?)
    }

    /// Lightweight alternative to [`Self::list_worktrees`] for the status/ls path.
    /// Returns a `branch → display label` map using libgit2 worktree APIs, avoiding
    /// the `git worktree list --porcelain` subprocess. Use `list_worktrees()` when
    /// you need the full `WorktreeInfo` model (stale/prunable details, paths, etc.).
    pub fn linked_worktree_names_by_branch(&self) -> Result<HashMap<String, String>> {
        let main_path = self
            .repo
            .commondir()
            .parent()
            .map(Self::normalize_path)
            .unwrap_or_else(|| {
                Self::normalize_path(self.workdir().unwrap_or_else(|_| Path::new(".")))
            });

        let mut entries: Vec<(PathBuf, Option<String>, bool)> = vec![(main_path, None, false)];

        let worktree_names = self.repo.worktrees()?;
        for name in worktree_names.iter().filter_map(|r| r.ok().flatten()) {
            let worktree = self.repo.find_worktree(name)?;
            let is_prunable = worktree.is_prunable(None).unwrap_or(false);
            let path = Self::normalize_path(worktree.path());
            let branch = Repository::open(worktree.path()).ok().and_then(|repo| {
                repo.head()
                    .ok()
                    .filter(|head| head.is_branch())
                    .and_then(|head| head.shorthand().ok().map(str::to_string))
            });
            entries.push((path, branch, is_prunable));
        }

        let label_candidates = entries
            .iter()
            .enumerate()
            .map(|(idx, (path, branch, _))| WorktreeLabelCandidate {
                is_main: idx == 0,
                path: path.clone(),
                basename: if idx == 0 {
                    "main".to_string()
                } else {
                    worktree_basename(path)
                },
                branch: branch.clone(),
            })
            .collect::<Vec<_>>();
        let labels = derive_worktree_names(&label_candidates);

        let mut by_branch = HashMap::new();
        for (idx, (_, branch, is_prunable)) in entries.into_iter().enumerate().skip(1) {
            if !is_prunable && let Some(branch) = branch {
                by_branch.insert(branch, labels[idx].clone());
            }
        }

        Ok(by_branch)
    }

    pub fn list_worktrees_in(cwd: &Path) -> Result<Vec<WorktreeInfo>> {
        let output = run_git_in(cwd, &["worktree", "list", "--porcelain"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree list failed: {}", stderr);
        }

        let cwd = std::env::current_dir().unwrap_or_default();
        let cwd_normalized = Self::normalize_path(&cwd);

        let stdout = String::from_utf8_lossy(&output.stdout);
        #[allow(clippy::type_complexity)]
        let mut raw_entries: Vec<(
            PathBuf,
            Option<String>,
            bool,
            Option<String>,
            bool,
            Option<String>,
        )> = Vec::new();
        let mut current_path: Option<PathBuf> = None;
        let mut current_branch: Option<String> = None;
        let mut current_locked = false;
        let mut current_lock_reason: Option<String> = None;
        let mut current_prunable = false;
        let mut current_prunable_reason: Option<String> = None;

        let mut flush_entry = |path: &mut Option<PathBuf>,
                               branch: &mut Option<String>,
                               locked: &mut bool,
                               lock_reason: &mut Option<String>,
                               prunable: &mut bool,
                               prunable_reason: &mut Option<String>| {
            if let Some(p) = path.take() {
                raw_entries.push((
                    Self::normalize_path(&p),
                    branch.take(),
                    std::mem::take(locked),
                    lock_reason.take(),
                    std::mem::take(prunable),
                    prunable_reason.take(),
                ));
            }
        };

        for line in stdout.lines() {
            if line.is_empty() {
                flush_entry(
                    &mut current_path,
                    &mut current_branch,
                    &mut current_locked,
                    &mut current_lock_reason,
                    &mut current_prunable,
                    &mut current_prunable_reason,
                );
                continue;
            }

            if let Some(path) = line.strip_prefix("worktree ") {
                flush_entry(
                    &mut current_path,
                    &mut current_branch,
                    &mut current_locked,
                    &mut current_lock_reason,
                    &mut current_prunable,
                    &mut current_prunable_reason,
                );
                current_path = Some(PathBuf::from(path.trim()));
                continue;
            }

            if let Some(branch) = line.strip_prefix("branch ") {
                let branch = branch
                    .trim()
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch.trim())
                    .to_string();
                current_branch = Some(branch);
                continue;
            }

            if let Some(reason) = line.strip_prefix("locked") {
                current_locked = true;
                let reason = reason.trim();
                if !reason.is_empty() {
                    current_lock_reason = Some(reason.to_string());
                }
                continue;
            }

            if let Some(reason) = line.strip_prefix("prunable") {
                current_prunable = true;
                let reason = reason.trim();
                if !reason.is_empty() {
                    current_prunable_reason = Some(reason.to_string());
                }
            }
        }

        flush_entry(
            &mut current_path,
            &mut current_branch,
            &mut current_locked,
            &mut current_lock_reason,
            &mut current_prunable,
            &mut current_prunable_reason,
        );

        // Worktrees can be nested beneath another worktree's path (for example,
        // `<repo>/.worktrees/feature`). Choose the deepest matching root so only
        // the actual current worktree is marked current.
        let current_worktree_path = raw_entries
            .iter()
            .map(|(path, _, _, _, _, _)| path)
            .filter(|path| cwd_normalized.starts_with(path))
            .max_by_key(|path| path.components().count())
            .cloned();

        let label_candidates = raw_entries
            .iter()
            .enumerate()
            .map(|(idx, (path, branch, _, _, _, _))| WorktreeLabelCandidate {
                is_main: idx == 0,
                path: path.clone(),
                basename: if idx == 0 {
                    "main".to_string()
                } else {
                    worktree_basename(path)
                },
                branch: branch.clone(),
            })
            .collect::<Vec<_>>();
        let labels = derive_worktree_names(&label_candidates);

        let worktrees = raw_entries
            .into_iter()
            .enumerate()
            .map(
                |(idx, (path, branch, is_locked, lock_reason, is_prunable, prunable_reason))| {
                    let is_main = idx == 0;
                    let is_current = current_worktree_path.as_ref() == Some(&path);
                    WorktreeInfo {
                        name: labels[idx].clone(),
                        path,
                        branch,
                        is_main,
                        is_current,
                        is_locked,
                        lock_reason,
                        is_prunable,
                        prunable_reason,
                    }
                },
            )
            .collect();

        Ok(worktrees)
    }

    /// Return the absolute path to the main repo's working directory.
    /// Works correctly even when called from inside a linked worktree.
    pub fn main_repo_workdir(&self) -> Result<PathBuf> {
        let worktrees = self.list_worktrees()?;
        worktrees
            .into_iter()
            .next()
            .map(|wt| wt.path)
            .context("git worktree list returned no entries")
    }

    /// Create a new linked worktree at `path` for an existing `branch`.
    pub fn worktree_create(&self, branch: &str, path: &Path) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let output = self.run_git(
            &main_dir,
            &[
                "worktree",
                "add",
                path.to_str().context("Non-UTF-8 worktree path")?,
                branch,
            ],
        )?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree add failed: {}", stderr);
        }
        Ok(())
    }

    /// Create a new linked worktree at `path` by creating a local branch that tracks `remote_ref`.
    pub fn worktree_create_tracking_branch(
        &self,
        branch: &str,
        path: &Path,
        remote_ref: &str,
    ) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let output = self.run_git(
            &main_dir,
            &[
                "worktree",
                "add",
                "--track",
                "-b",
                branch,
                path.to_str().context("Non-UTF-8 worktree path")?,
                remote_ref,
            ],
        )?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree add --track -b failed: {}", stderr);
        }
        Ok(())
    }

    /// Create a new linked worktree at `path` with a brand-new `branch` stacked on `base`.
    pub fn worktree_create_new_branch(&self, branch: &str, path: &Path, base: &str) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let output = self.run_git(
            &main_dir,
            &[
                "worktree",
                "add",
                "-b",
                branch,
                path.to_str().context("Non-UTF-8 worktree path")?,
                base,
            ],
        )?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree add -b failed: {}", stderr);
        }
        Ok(())
    }

    /// Remove a linked worktree by path.
    pub fn worktree_remove(&self, path: &Path, force: bool) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let path_str = path.to_str().context("Non-UTF-8 worktree path")?;
        let args: Vec<&str> = if force {
            vec!["worktree", "remove", "--force", path_str]
        } else {
            vec!["worktree", "remove", path_str]
        };
        let output = self.run_git(&main_dir, &args)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree remove failed: {}", stderr);
        }
        Ok(())
    }

    /// Lock a linked worktree by path (`git worktree lock`), optionally with a reason.
    pub fn worktree_lock(&self, path: &Path, reason: Option<&str>) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let path_str = path.to_str().context("Non-UTF-8 worktree path")?;
        let mut args = vec!["worktree", "lock"];
        if let Some(reason) = reason {
            args.extend(["--reason", reason]);
        }
        args.push(path_str);
        let output = self.run_git(&main_dir, &args)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree lock failed: {}", stderr);
        }
        Ok(())
    }

    /// Remove the lock on a linked worktree by path (`git worktree unlock`).
    pub fn worktree_unlock(&self, path: &Path) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let path_str = path.to_str().context("Non-UTF-8 worktree path")?;
        let output = self.run_git(&main_dir, &["worktree", "unlock", path_str])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree unlock failed: {}", stderr);
        }
        Ok(())
    }

    /// Run `git worktree prune` from the main worktree.
    pub fn worktree_prune(&self) -> Result<()> {
        let main_dir = self.main_repo_workdir()?;
        let output = self.run_git(&main_dir, &["worktree", "prune"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git worktree prune failed: {}", stderr);
        }
        Ok(())
    }

    pub fn branch_worktree(&self, branch: &str) -> Result<Option<WorktreeInfo>> {
        Self::branch_worktree_in(self.workdir()?, branch)
    }

    pub fn branch_worktree_in(cwd: &Path, branch: &str) -> Result<Option<WorktreeInfo>> {
        let branch = normalize_local_branch_name(branch);
        let worktrees = Self::list_worktrees_in(cwd)?;

        let output = run_git_in(cwd, &["branch", "-vv", "--list", branch])?;
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(path) = stdout.lines().find_map(parse_branch_vv_worktree_path) {
                let normalized_path = Self::normalize_path(&path);
                if let Some(worktree) = worktrees
                    .iter()
                    .find(|worktree| worktree.path == normalized_path)
                {
                    return Ok(Some(worktree.clone()));
                }
            }
        }

        Ok(worktrees.into_iter().find(|worktree| {
            worktree.branch.as_deref().map(normalize_local_branch_name) == Some(branch)
        }))
    }

    pub fn branch_worktree_path(&self, branch: &str) -> Result<Option<PathBuf>> {
        Ok(self.branch_worktree(branch)?.map(|worktree| worktree.path))
    }

    pub fn branch_delete_resolution(&self, branch: &str) -> Result<Option<BranchDeleteResolution>> {
        let branch = normalize_local_branch_name(branch);
        let Some(worktree) = self.branch_worktree(branch)? else {
            return Ok(None);
        };

        let switch_target = match self.trunk_branch() {
            Ok(trunk)
                if self
                    .branch_worktree(&trunk)?
                    .is_some_and(|target_worktree| target_worktree.path != worktree.path) =>
            {
                BranchDeleteSwitchTarget::Detach
            }
            Ok(trunk) => BranchDeleteSwitchTarget::Branch(trunk),
            Err(_) => BranchDeleteSwitchTarget::Detach,
        };

        Ok(Some(BranchDeleteResolution {
            remove_worktree_selector: worktree
                .branch
                .clone()
                .unwrap_or_else(|| worktree.path.display().to_string()),
            worktree,
            switch_target,
        }))
    }

    pub fn switch_worktree_for_branch_delete(
        &self,
        resolution: &BranchDeleteResolution,
    ) -> Result<BranchDeleteSwitchTarget> {
        let switch_error =
            if let BranchDeleteSwitchTarget::Branch(target) = &resolution.switch_target {
                match self.switch_branch_in(&resolution.worktree.path, target) {
                    Ok(()) => return Ok(BranchDeleteSwitchTarget::Branch(target.clone())),
                    Err(error) => Some(error),
                }
            } else {
                None
            };

        let output = self.run_git(&resolution.worktree.path, &["switch", "--detach"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if let Some(switch_error) = switch_error {
                anyhow::bail!(
                    "{}; fallback git switch --detach failed in '{}': {}",
                    switch_error,
                    resolution.worktree.path.display(),
                    stderr
                );
            }
            anyhow::bail!(
                "git switch --detach failed in '{}': {}",
                resolution.worktree.path.display(),
                stderr
            );
        }

        Ok(BranchDeleteSwitchTarget::Detach)
    }

    pub fn branch_delete_resolution_hint(&self, branch: &str) -> Result<Option<String>> {
        let Some(resolution) = self.branch_delete_resolution(branch)? else {
            return Ok(None);
        };

        let switch_cmd = resolution.switch_branch_cmd();
        let hint = if let Some(remove_cmd) = resolution.remove_worktree_cmd() {
            format!(
                "run {} to remove the linked worktree; or run {} to keep the worktree and free the branch",
                remove_cmd, switch_cmd
            )
        } else {
            format!(
                "run {} to free the branch in main worktree '{}'",
                switch_cmd,
                resolution.worktree.path.display()
            )
        };

        Ok(Some(hint))
    }

    /// Get the current branch name
    pub fn current_branch(&self) -> Result<String> {
        let head = self.repo.head().context("Failed to get HEAD")?;

        // Check if HEAD is detached
        if !head.is_branch() {
            anyhow::bail!(
                "HEAD is detached (not on a branch).\n\
                 Please checkout a branch first: stax checkout <branch>"
            );
        }

        let name = head
            .shorthand()
            .context("HEAD is not a branch")?
            .to_string();
        Ok(name)
    }

    /// Get all local branch names
    pub fn list_branches(&self) -> Result<Vec<String>> {
        let branches = self.repo.branches(Some(BranchType::Local))?;
        let mut names = Vec::new();
        for branch in branches {
            let (branch, _) = branch?;
            if let Some(name) = branch.name()? {
                names.push(name.to_string());
            }
        }
        Ok(names)
    }

    /// Get the commit SHA for a branch
    pub fn branch_commit(&self, branch: &str) -> Result<String> {
        let reference = self
            .repo
            .find_branch(branch, BranchType::Local)
            .with_context(|| format!("Branch '{}' not found", branch))?;
        let commit = reference.get().peel_to_commit()?;
        Ok(commit.id().to_string())
    }

    /// Get commits ahead/behind between two branches (uses libgit2, no subprocess)
    pub fn commits_ahead_behind(&self, base: &str, head: &str) -> Result<(usize, usize)> {
        let base_oid = Self::resolve_to_oid_in(&self.repo, base)?;
        let head_oid = Self::resolve_to_oid_in(&self.repo, head)?;
        if head_oid == base_oid {
            return Ok((0, 0));
        }
        if !self.repo.is_shallow()
            && let Ok(head) = self.repo.find_commit(head_oid)
            && head.parent_count() == 1
            && head.parent_id(0)? == base_oid
        {
            return Ok((1, 0));
        }
        let (ahead, behind) = self.repo.graph_ahead_behind(head_oid, base_oid)?;
        Ok((ahead, behind))
    }

    /// A short single-parent path proves the exact count without a subprocess.
    /// Stop at merges and bound work on diverged or deep histories.
    fn linear_distance(&self, base: &str, head: &str) -> Option<usize> {
        let base = self.parse_oid(base).ok()?;
        let mut tip = self.parse_oid(head).ok()?;
        for distance in 0..=16 {
            if tip == base {
                return Some(distance);
            }
            let commit = self.repo.find_commit(tip).ok()?;
            if commit.parent_count() != 1 {
                return None;
            }
            tip = commit.parent_id(0).ok()?;
        }
        None
    }

    /// Get ahead/behind counts for multiple branch pairs.
    ///
    /// Results are cached by (base_sha, head_sha) in `.git/stax/ahead-behind-cache.json`.
    /// Cache entries self-invalidate when either ref moves (push, rebase, fetch)
    /// because the SHA changes → cache miss → recomputed.
    ///
    /// For misses outside short linear stacks, runs `git rev-list --left-right --count base...head` in
    /// parallel subprocesses. Git uses the commit-graph file when present (O(1) per
    /// lookup), and even without it its traversal is better optimised than libgit2's
    /// for repos with deep history.
    pub fn commits_ahead_behind_many(
        &self,
        pairs: &[(String, String)],
    ) -> Vec<Result<(usize, usize)>> {
        let git_dir = self.repo.path().to_path_buf();
        let workdir = match self.workdir() {
            Ok(w) => w.to_path_buf(),
            Err(e) => {
                let msg = e.to_string();
                return pairs
                    .iter()
                    .map(|_| Err(anyhow::anyhow!("{}", msg)))
                    .collect();
            }
        };

        // Resolve current tip OIDs for all pairs in the main thread (fast ref
        // lookups on the already-open repo — no extra Repository::open() needed).
        let shas: Vec<Option<(String, String)>> = pairs
            .iter()
            .map(|(base, head)| {
                let base_sha = Self::resolve_to_oid_in(&self.repo, base)
                    .ok()
                    .map(|o| o.to_string());
                let head_sha = Self::resolve_to_oid_in(&self.repo, head)
                    .ok()
                    .map(|o| o.to_string());
                base_sha.zip(head_sha)
            })
            .collect();

        let mut cache = crate::cache::AheadBehindCache::load(&git_dir);
        let mut results: Vec<Option<(usize, usize)>> = vec![None; pairs.len()];

        // Git may see a different parent graph from the raw commit objects.
        let raw_parents = std::cell::LazyCell::new(|| self.raw_history_is_visible());
        // Collect indices that need computation (cache misses).
        let mut cache_dirty = false;
        let mut hits = 0;
        let mut misses: Vec<(usize, String, String)> = Vec::new();
        for (i, ((base, head), sha_pair)) in pairs.iter().zip(shas.iter()).enumerate() {
            if let Some((base_sha, head_sha)) = sha_pair
                && let Some(cached) = cache.get(base_sha, head_sha)
            {
                hits += 1;
                results[i] = Some(cached);
                continue;
            }
            if let Some((base_sha, head_sha)) = sha_pair
                && *raw_parents
                && let Some(ahead) = self.linear_distance(base_sha, head_sha)
            {
                results[i] = Some((ahead, 0));
                cache.set(base_sha, head_sha, ahead, 0);
                cache_dirty = true;
                continue;
            }
            misses.push((i, base.clone(), head.clone()));
        }

        command::trace_cache("ahead-behind", hits, pairs.len());
        if !misses.is_empty() {
            // Compute cache misses with a shared concurrency cap.
            let computed: Vec<Result<(usize, usize)>> =
                crate::parallel::map_ordered(&misses, |(_, base, head)| {
                    let range = format!("{}...{}", base, head);
                    let output =
                        command::output(&workdir, &["rev-list", "--left-right", "--count", &range])
                            .context("git rev-list failed")?;

                    if !output.status.success() {
                        return Ok((0, 0));
                    }

                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let parts: Vec<&str> = stdout.trim().split('\t').collect();
                    if parts.len() != 2 {
                        return Ok((0, 0));
                    }
                    // left  = commits in base not in head → behind
                    // right = commits in head not in base → ahead
                    let behind: usize = parts[0].parse().unwrap_or(0);
                    let ahead: usize = parts[1].parse().unwrap_or(0);
                    Ok((ahead, behind))
                });

            for ((orig_idx, _, _), result) in misses.iter().zip(computed.iter()) {
                if let Ok(&val) = result.as_ref() {
                    results[*orig_idx] = Some(val);
                    if let Some((base_sha, head_sha)) = &shas[*orig_idx] {
                        cache.set(base_sha, head_sha, val.0, val.1);
                        cache_dirty = true;
                    }
                }
            }
        }
        if cache_dirty {
            let _ = cache.save(&git_dir); // best-effort
        }

        results
            .into_iter()
            .map(|r| r.map(Ok).unwrap_or_else(|| Ok((0, 0))))
            .collect()
    }

    /// Get commit messages between base and head (commits on head not in base)
    pub fn commits_between(&self, base: &str, head: &str) -> Result<Vec<String>> {
        self.commit_summaries(base, head, usize::MAX)
    }

    pub(crate) fn commit_summaries(
        &self,
        base: &str,
        head: &str,
        limit: usize,
    ) -> Result<Vec<String>> {
        let base_oid = self.resolve_to_oid(base)?;
        let head_oid = self.resolve_to_oid(head)?;

        let mut revwalk = self.repo.revwalk()?;
        revwalk.push(head_oid)?;
        revwalk.hide(base_oid)?;

        let mut commits = Vec::new();
        for oid in revwalk {
            let oid = oid?;
            if let Ok(commit) = self.repo.find_commit(oid)
                && let Ok(Some(msg)) = commit.summary()
            {
                commits.push(msg.to_string());
                if commits.len() == limit {
                    break;
                }
            }
        }

        Ok(commits)
    }

    /// Resolve any ref (local branch, remote branch, SHA) to a commit SHA string.
    /// Useful for resolving refs like "origin/main" to their current commit.
    pub fn resolve_ref(&self, refspec: &str) -> Result<String> {
        let oid = self.resolve_to_oid(refspec)?;
        Ok(oid.to_string())
    }

    /// Resolve a branch name or ref to an OID
    fn resolve_to_oid(&self, refspec: &str) -> Result<git2::Oid> {
        Self::resolve_to_oid_in(&self.repo, refspec)
    }

    fn resolve_to_oid_in(repo: &Repository, refspec: &str) -> Result<git2::Oid> {
        // Try as local branch first
        if let Ok(branch) = repo.find_branch(refspec, BranchType::Local)
            && let Some(oid) = branch.get().target()
        {
            return Ok(oid);
        }
        // Try as remote branch (e.g., "origin/main")
        if let Ok(branch) = repo.find_branch(refspec, BranchType::Remote)
            && let Some(oid) = branch.get().target()
        {
            return Ok(oid);
        }
        // Try as reference
        if let Ok(reference) = repo.find_reference(refspec)
            && let Some(oid) = reference.target()
        {
            return Ok(oid);
        }
        // Try revparse
        let obj = repo.revparse_single(refspec)?;
        Ok(obj.id())
    }

    /// Get the trunk branch name (from stored setting or auto-detect main/master)
    pub fn trunk_branch(&self) -> Result<String> {
        // First check if trunk is stored
        if let Some(trunk) = super::refs::read_trunk(&self.repo)? {
            // Validate the stored trunk branch actually exists locally
            if self.repo.find_branch(&trunk, BranchType::Local).is_ok() {
                return Ok(trunk);
            }
            // Stored trunk doesn't exist, fall through to auto-detection
        }
        // Fall back to auto-detection and persist the result
        let detected = self.detect_trunk()?;
        super::refs::write_trunk(&self.repo, &detected)?;
        Ok(detected)
    }

    /// Auto-detect trunk branch (main or master)
    pub fn detect_trunk(&self) -> Result<String> {
        for name in ["main", "master"] {
            if self.repo.find_branch(name, BranchType::Local).is_ok() {
                return Ok(name.to_string());
            }
        }
        anyhow::bail!("No trunk branch (main/master) found")
    }

    /// Check if stax has been initialized in this repo
    pub fn is_initialized(&self) -> bool {
        super::refs::is_initialized(&self.repo)
    }

    /// Check if working tree has uncommitted changes
    pub fn is_dirty(&self) -> Result<bool> {
        self.is_dirty_at(self.workdir()?)
    }

    /// Stash local changes (including untracked)
    pub fn stash_push(&self) -> Result<bool> {
        self.stash_push_at(self.workdir()?)
    }

    /// Pop the most recent stash
    pub fn stash_pop(&self) -> Result<()> {
        self.stash_pop_at(self.workdir()?)
    }

    /// Set the trunk branch
    pub fn set_trunk(&self, trunk: &str) -> Result<()> {
        super::refs::write_trunk(&self.repo, trunk)
    }

    /// Checkout a branch
    pub fn checkout(&self, branch: &str) -> Result<()> {
        let output = self.run_git(self.workdir()?, &["checkout", branch])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git checkout {} failed: {}", branch, stderr);
        }
        Ok(())
    }

    /// Fetch a remote and return whether the fetch succeeded.
    pub fn fetch_remote(&self, remote: &str) -> Result<bool> {
        let output = self.run_git(self.workdir()?, &["fetch", remote])?;
        Ok(output.status.success())
    }

    fn rebase_with_args_in_path(
        &self,
        cwd: &Path,
        args: &[&str],
        progress: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> Result<RebaseResult> {
        let output = self.run_rebase_reporting_progress(cwd, args, progress)?;
        if output.status.success() {
            return Ok(RebaseResult::Success);
        }

        if self.rebase_in_progress_at(cwd)? {
            return Ok(RebaseResult::Conflict);
        }

        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        anyhow::bail!(
            "git {} failed in '{}': {}",
            args.join(" "),
            cwd.display(),
            stderr
        );
    }

    /// Run `git rebase` and, when a listener is attached, poll Git's on-disk
    /// rebase state so the caller can show the commit currently being applied.
    fn run_rebase_reporting_progress(
        &self,
        cwd: &Path,
        args: &[&str],
        progress: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> Result<Output> {
        let Some(progress) = progress else {
            return self.run_git(cwd, args);
        };
        let git_dir = self.git_dir_in_path(cwd).ok();
        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            if let Some(git_dir) = git_dir.as_deref() {
                scope.spawn(|| {
                    let mut last = String::new();
                    while !stop.load(Ordering::Relaxed) {
                        if let Some(detail) = super::rebase_progress::rebase_detail_line(git_dir)
                            && detail != last
                            && !stop.load(Ordering::Relaxed)
                        {
                            progress(&detail);
                            last = detail;
                        }
                        thread::sleep(Duration::from_millis(50));
                    }
                });
            }
            let output = self.run_git(cwd, args);
            stop.store(true, Ordering::Relaxed);
            output
        })
    }

    fn rebase_in_path(
        &self,
        cwd: &Path,
        onto: &str,
        progress: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> Result<RebaseResult> {
        self.rebase_with_args_in_path(cwd, &["rebase", "--empty=drop", onto], progress)
    }

    fn rebase_onto_upstream_in_path(
        &self,
        cwd: &Path,
        onto: &str,
        upstream: &str,
        progress: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> Result<RebaseResult> {
        self.rebase_with_args_in_path(
            cwd,
            &["rebase", "--empty=drop", "--onto", onto, upstream],
            progress,
        )
    }

    fn reset_hard_in_path(&self, cwd: &Path, target: &str) -> Result<()> {
        let output = self.run_git(cwd, &["reset", "--hard", target])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git reset --hard {} failed in '{}': {}",
                target,
                cwd.display(),
                stderr
            );
        }
        Ok(())
    }

    /// Remove untracked files and directories from a worktree.
    ///
    /// This deliberately uses `git clean -fd` and NEVER `-x`: gitignored
    /// dependency directories (node_modules, .venv, vendor, ...) must survive so
    /// a recycled warm slot stays warm. Adding `-x` would wipe them.
    pub fn git_clean_fd(&self, cwd: &Path) -> Result<()> {
        let output = self.run_git(cwd, &["clean", "-fd"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git clean -fd failed in '{}': {}", cwd.display(), stderr);
        }
        Ok(())
    }

    /// Create and switch to a brand-new `branch` at `base` inside a worktree.
    pub fn switch_new_branch_in(&self, cwd: &Path, branch: &str, base: &str) -> Result<()> {
        let output = self.run_git(cwd, &["switch", "-c", branch, base])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git switch -c {} {} failed in '{}': {}",
                branch,
                base,
                cwd.display(),
                stderr
            );
        }
        Ok(())
    }

    /// Switch an existing `branch` inside a worktree.
    pub fn switch_branch_in(&self, cwd: &Path, branch: &str) -> Result<()> {
        let output = self.run_git(cwd, &["switch", branch])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git switch {} failed in '{}': {}",
                branch,
                cwd.display(),
                stderr
            );
        }
        Ok(())
    }

    /// Park a slot for reuse: move it OFF its lane branch (so that branch can be
    /// checked out elsewhere), reset it hard to `trunk`, and remove untracked
    /// files while preserving gitignored dependency dirs.
    pub fn park_slot(&self, cwd: &Path, trunk: &str) -> Result<()> {
        // Detach directly onto `trunk` so the slot gets trunk's tree without
        // holding either the old lane branch or `trunk` checked out.
        let output = self.run_git(cwd, &["switch", "--detach", "--force", trunk])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git switch --detach --force {} failed in '{}': {}",
                trunk,
                cwd.display(),
                stderr
            );
        }
        self.git_clean_fd(cwd)?;
        Ok(())
    }

    /// Resolve the worktree path where a branch rebase would run.
    /// Returns the linked worktree path if one exists, otherwise the main workdir.
    pub(crate) fn branch_rebase_target_workdir(&self, branch: &str) -> Result<PathBuf> {
        let current_workdir = Self::normalize_path(self.workdir()?);
        let target_workdir = self
            .branch_worktree_path(branch)?
            .unwrap_or_else(|| current_workdir.clone());
        let target_workdir = Self::normalize_path(&target_workdir);

        if target_workdir != current_workdir {
            let current_in_target = self.current_branch_in_path(&target_workdir)?;
            if current_in_target != branch {
                anyhow::bail!(
                    "Expected '{}' in '{}', found '{}' instead.",
                    branch,
                    target_workdir.display(),
                    current_in_target
                );
            }
        }

        Ok(target_workdir)
    }

    fn prepare_branch_rebase_context(&self, branch: &str) -> Result<(PathBuf, PathBuf)> {
        let current_workdir = Self::normalize_path(self.workdir()?);
        let target_workdir = self.branch_rebase_target_workdir(branch)?;

        if target_workdir == current_workdir && self.current_branch()? != branch {
            self.checkout(branch)?;
        }

        Ok((current_workdir, target_workdir))
    }

    /// Return true when merging `branch` into `base` would leave `base` unchanged.
    ///
    /// This catches squash merges where the branch commits are not ancestors of
    /// `base`, but the branch's net tree changes are already present there.
    fn branch_is_integrated_into(&self, base: &str, branch: &str) -> Result<bool> {
        let merge_base = match self.merge_base_refs(base, branch) {
            Ok(base) => base,
            Err(_) => return Ok(false),
        };

        let output = self.run_git(
            self.workdir()?,
            &[
                "merge-tree",
                "--write-tree",
                "--no-messages",
                "--merge-base",
                &merge_base,
                base,
                branch,
            ],
        )?;

        if !output.status.success() {
            return Ok(false);
        }

        let merged_tree = String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|line| {
                let trimmed = line.trim();
                (!trimmed.is_empty()).then_some(trimmed.to_string())
            });
        let Some(merged_tree) = merged_tree else {
            return Ok(false);
        };

        let base_oid = self.resolve_to_oid(base)?;
        let base_tree = self.repo.find_commit(base_oid)?.tree_id().to_string();
        Ok(merged_tree == base_tree)
    }

    fn run_patch_id_from_input(&self, cwd: &Path, input: &[u8]) -> Result<Vec<String>> {
        Ok(self
            .run_patch_id_pairs_from_input(cwd, input)?
            .into_iter()
            .map(|(patch_id, _)| patch_id)
            .collect())
    }

    /// Run `git patch-id --stable` and return `(patch_id, commit_id)` pairs.
    fn run_patch_id_pairs_from_input(
        &self,
        cwd: &Path,
        input: &[u8],
    ) -> Result<Vec<(String, String)>> {
        let output = command::output_with_input(cwd, &["patch-id", "--stable"], input)
            .context("Failed to run git patch-id --stable")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git patch-id --stable failed: {}", stderr);
        }

        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let mut columns = line.split_whitespace();
                let patch_id = columns.next()?;
                let commit_id = columns.next().unwrap_or_default();
                Some((patch_id.to_string(), commit_id.to_string()))
            })
            .collect())
    }

    /// Max commits in `merge_base..trunk` for patch-id merged-branch detection; beyond this we
    /// skip the expensive `git log -p` path (see `is_branch_merged_equivalent_to_trunk`).
    pub(crate) const PATCH_ID_TRUNK_COMMIT_CAP: usize = 200;

    /// Max branch commits examined by `find_squash_merged_prefix`.
    pub(crate) const SQUASH_PREFIX_BRANCH_COMMIT_CAP: usize = 100;

    /// Max changed files passed as a pathspec to narrow the trunk commits searched by
    /// `find_squash_merged_prefix`; above this the filter is skipped.
    pub(crate) const SQUASH_PREFIX_PATHSPEC_CAP: usize = 500;

    pub(crate) fn rev_list_count(&self, cwd: &Path, range: &str) -> Result<usize> {
        let output = self.run_git(cwd, &["rev-list", "--count", range])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git rev-list --count {} failed: {}", range, stderr);
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .unwrap_or(0))
    }

    /// Patch-ids for the non-merge commits in `range`.
    ///
    /// Never lazily fetches blobs: in a partial clone that turns a 200-commit range into
    /// thousands of sequential remote fetches. A missing blob returns `Err`, and callers
    /// fall back to the cheaper ancestor/tree-equivalence checks.
    pub(crate) fn patch_ids_for_range(&self, cwd: &Path, range: &str) -> Result<HashSet<String>> {
        let input = self.patch_input(cwd, range)?;
        Ok(self
            .run_patch_id_from_input(cwd, &input)?
            .into_iter()
            .collect())
    }

    /// Visit leaves first so their patch scans also cover the lower tips.
    /// Only a scheduling hint: absent branches and forks use normal checks.
    pub(crate) fn prioritize_patch_tips(&self, branches: &mut [String]) {
        let mut tips = HashMap::new();
        let mut parents = HashSet::new();
        for name in branches.iter() {
            if let Ok(branch) = self.repo.find_branch(name, BranchType::Local)
                && let Ok(tip) = branch.get().peel_to_commit()
            {
                parents.extend(tip.parent_ids());
                tips.insert(name.clone(), tip.id());
            }
        }
        branches.sort_by_key(|name| tips.get(name).is_some_and(|tip| parents.contains(tip)));
    }

    /// A direct parent proves there is exactly one commit in base..branch.
    /// Only used when the raw graph is visible (no grafts or replacements).
    pub(crate) fn direct_child_tip(&self, base: &str, branch: &str) -> Option<String> {
        let tip = self
            .repo
            .find_branch(branch, BranchType::Local)
            .ok()?
            .get()
            .peel_to_commit()
            .ok()?;
        (tip.parent_count() == 1 && tip.parent_id(0).ok()?.to_string() == base)
            .then(|| tip.id().to_string())
    }

    /// Scan independent single-commit branches in bounded groups. Only an
    /// explicit nonmatching patch can rule a tip out; missing/empty entries,
    /// matches and failed batches still go through the individual check.
    pub(crate) fn unmatched_siblings(
        &self,
        cwd: &Path,
        base: &str,
        branches: &[String],
        trunk: &TrunkPatches,
    ) -> HashSet<String> {
        let tips: Vec<_> = branches
            .iter()
            .filter_map(|b| self.direct_child_tip(base, b))
            .collect();
        let mut missing = HashSet::new();
        for chunk in tips.chunks(32).filter(|c| c.len() > 1) {
            let mut args = vec![
                "log",
                "--no-walk=unsorted",
                "--no-merges",
                "--format=%H",
                "-p",
            ];
            args.extend(chunk.iter().map(String::as_str));
            let Ok(log) = command::output_no_lazy_fetch(cwd, &args) else {
                continue;
            };
            if !log.status.success() {
                continue;
            }
            let Ok(pairs) = self.run_patch_id_pairs_from_input(cwd, &log.stdout) else {
                continue;
            };
            for (patch, oid) in pairs {
                if chunk.contains(&oid) && !trunk.contains(&patch) {
                    missing.insert(oid);
                }
            }
        }
        missing
    }

    pub(crate) fn branch_patch_pairs(
        &self,
        cwd: &Path,
        base: &str,
        tip: &str,
        trunk: Option<&TrunkPatches>,
    ) -> Result<Option<Vec<(String, String)>>> {
        let tip = self.parse_oid(tip)?;
        if trunk.is_some_and(|t| t.missing.contains(&tip)) && tip.to_string() != base {
            return Ok(None);
        }
        let input = self.patch_input(cwd, &format!("{base}..{tip}"))?;
        self.run_patch_id_pairs_from_input(cwd, &input).map(Some)
    }

    fn patch_input(&self, cwd: &Path, range: &str) -> Result<Vec<u8>> {
        let args = ["log", "--format=%H", "-p", "--no-merges", range];
        let output = command::output_no_lazy_fetch(cwd, &args)
            .with_context(|| format!("Failed to run git {}", args.join(" ")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git log --format=%H -p --no-merges {} failed: {}",
                range,
                stderr
            );
        }

        Ok(output.stdout)
    }

    pub(crate) fn trunk_patches(&self, cwd: &Path, range: &str) -> Result<TrunkPatches> {
        let input = self.patch_input(cwd, range)?;
        // Hash Git's actual output, not just the tips: attributes, config, shallow
        // boundaries and replace refs can all change the patch for a given range.
        // One slot per first digest byte bounds disk use. Skip tiny inputs.
        let slot = (input.len() >= 64 * 1024)
            .then(|| {
                let digest = git2::Oid::hash_object(git2::ObjectType::Blob, &input)
                    .ok()?
                    .to_string();
                let path = self
                    .repo
                    .commondir()
                    .join("stax/trunk-patches-v1")
                    .join(&digest[..2]);
                Some((digest, path))
            })
            .flatten();
        if let Some((digest, path)) = &slot
            && let Ok((key, ids)) =
                crate::cache::load_json_unlocked::<(String, HashSet<String>)>(path)
            && key == *digest
            && !ids.is_empty()
        {
            return Ok(TrunkPatches {
                ids,
                cached_range: Some(range.to_owned()),
                missing: HashSet::new(),
            });
        }
        let ids: HashSet<_> = self
            .run_patch_id_from_input(cwd, &input)?
            .into_iter()
            .collect();
        if let Some((digest, path)) = slot
            && !ids.is_empty()
        {
            let _ = crate::cache::store_hint(&path, &(digest, &ids));
        }
        Ok(TrunkPatches {
            ids,
            ..Default::default()
        })
    }

    /// Find the longest prefix of `branch`'s own commits that already landed on
    /// `parent` as a single squash (or cherry-pick) commit.
    ///
    /// A squash commit has the *cumulative* diff of the PR's commits, so no
    /// single branch commit shares its patch-id and git cannot drop them while
    /// rebasing. Instead, for each branch commit `C_i` (newest first) this compares
    /// the patch-id of `merge-base..C_i` with the patch-ids of the commits that
    /// `parent` gained since the merge-base. The first match is returned, so the
    /// caller can rebase only the commits after `C_i`.
    ///
    /// Returns `Ok(None)` when nothing matches or when the search would be too
    /// expensive (see [`Self::PATCH_ID_TRUNK_COMMIT_CAP`] and
    /// [`Self::SQUASH_PREFIX_BRANCH_COMMIT_CAP`]). Diffs use `-U0` so unrelated
    /// edits near the squashed hunks on trunk do not change the patch-id.
    pub(crate) fn find_squash_merged_prefix(
        &self,
        branch: &str,
        parent: &str,
    ) -> Result<Option<SquashMergedPrefix>> {
        let cwd = self.workdir()?;
        let merge_base = self.merge_base(parent, branch)?;

        let parent_range = format!("{merge_base}..{parent}");
        let parent_count = self.rev_list_count(cwd, &parent_range)?;
        if parent_count == 0 || parent_count > Self::PATCH_ID_TRUNK_COMMIT_CAP {
            return Ok(None);
        }

        let branch_range = format!("{merge_base}..{branch}");
        let branch_commits = self.git_stdout_lines(
            cwd,
            &["rev-list", "--topo-order", "--reverse", &branch_range],
        )?;
        if branch_commits.is_empty() || branch_commits.len() > Self::SQUASH_PREFIX_BRANCH_COMMIT_CAP
        {
            return Ok(None);
        }

        // Only trunk commits touching a file the branch touches can be the squash.
        let changed_files = self.git_stdout_lines(
            cwd,
            &["diff", "--name-only", "--no-renames", &merge_base, branch],
        )?;
        let mut rev_list_args = vec!["rev-list", "--no-merges", parent_range.as_str()];
        if !changed_files.is_empty() && changed_files.len() <= Self::SQUASH_PREFIX_PATHSPEC_CAP {
            rev_list_args.push("--");
            rev_list_args.extend(changed_files.iter().map(String::as_str));
        }
        let candidates = self.git_stdout_lines(cwd, &rev_list_args)?;
        if candidates.is_empty() {
            return Ok(None);
        }

        let mut log_args = vec![
            "log",
            "--format=%H",
            "-p",
            "-U0",
            "--no-renames",
            "--binary",
            "--no-ext-diff",
            "--no-color",
            "--no-walk=unsorted",
        ];
        log_args.extend(candidates.iter().map(String::as_str));
        let log = self.run_git(cwd, &log_args)?;
        if !log.status.success() {
            return Ok(None);
        }
        let trunk_patch_ids: HashMap<String, String> = self
            .run_patch_id_pairs_from_input(cwd, &log.stdout)?
            .into_iter()
            .collect();
        if trunk_patch_ids.is_empty() {
            return Ok(None);
        }

        for (index, tip) in branch_commits.iter().enumerate().rev() {
            let diff = self.run_git(
                cwd,
                &[
                    "diff",
                    "-U0",
                    "--no-renames",
                    "--binary",
                    "--no-ext-diff",
                    "--no-color",
                    &merge_base,
                    tip,
                ],
            )?;
            if !diff.status.success() {
                continue;
            }
            let patch_ids = self.run_patch_id_pairs_from_input(cwd, &diff.stdout)?;
            let Some((patch_id, _)) = patch_ids.first() else {
                continue;
            };
            if let Some(trunk_commit) = trunk_patch_ids.get(patch_id)
                && self.merging_adds_nothing(cwd, &merge_base, parent, tip)
            {
                return Ok(Some(SquashMergedPrefix {
                    tip: tip.clone(),
                    commit_count: index + 1,
                    trunk_commit: trunk_commit.clone(),
                }));
            }
        }

        Ok(None)
    }

    /// True when merging `tip` into `parent` (3-way, from `merge_base`) is clean and
    /// leaves `parent`'s tree unchanged, i.e. every change in `merge_base..tip` is
    /// already present in `parent`.
    ///
    /// Patch-ids ignore line numbers and, with `-U0`, context, so the same text added
    /// at a different place in a file would match. This check rules that out: a
    /// misplaced copy of the change would show up as a difference in the merged tree.
    fn merging_adds_nothing(&self, cwd: &Path, merge_base: &str, parent: &str, tip: &str) -> bool {
        let Ok(output) = self.run_git(
            cwd,
            &[
                "merge-tree",
                "--write-tree",
                "--no-messages",
                "--merge-base",
                merge_base,
                parent,
                tip,
            ],
        ) else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
        let merged_tree = String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .map(|line| line.trim().to_string())
            .unwrap_or_default();
        let Ok(parent_tree) =
            self.git_stdout_lines(cwd, &["rev-parse", &format!("{parent}^{{tree}}")])
        else {
            return false;
        };
        !merged_tree.is_empty() && parent_tree.first() == Some(&merged_tree)
    }

    /// Run git and return non-empty stdout lines; a non-zero exit is an error.
    fn git_stdout_lines(&self, cwd: &Path, args: &[&str]) -> Result<Vec<String>> {
        let output = self.run_git(cwd, args)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git {} failed: {}", args.join(" "), stderr);
        }
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToString::to_string)
            .collect())
    }

    /// Rebase a branch onto `onto` using the stored parent revision as upstream.
    ///
    /// When `fallback_upstream` is non-empty, always runs:
    ///   `git rebase --onto <onto> <fallback_upstream> <branch>`
    /// This is exactly freephite's restack strategy: replay only the commits that
    /// sit between the stored divergence point and the branch tip, regardless of
    /// whether that point is still a reachable ancestor.  Falling back to plain
    /// `git rebase <onto>` (no `--onto`) recomputes the merge-base from scratch
    /// and can replay hundreds of unrelated commits, causing spurious conflicts.
    pub fn rebase_branch_onto_with_provenance(
        &self,
        branch: &str,
        onto: &str,
        fallback_upstream: &str,
        auto_stash_pop: bool,
    ) -> Result<RebaseResult> {
        Ok(self
            .rebase_branch_onto_with_provenance_timing(
                branch,
                onto,
                fallback_upstream,
                auto_stash_pop,
                true,
            )?
            .result)
    }

    /// Like [`rebase_branch_onto_with_provenance`] but skips the squash-merge
    /// integration check (`git merge-tree --write-tree`). Safe to use when the
    /// caller already knows the branch has not been squash-merged (e.g. its PR
    /// is still open). Avoids a multi-second `git merge-tree` call per branch
    /// in large repos.
    pub fn rebase_branch_onto_with_provenance_no_squash_check(
        &self,
        branch: &str,
        onto: &str,
        fallback_upstream: &str,
        auto_stash_pop: bool,
    ) -> Result<RebaseResult> {
        Ok(self
            .rebase_branch_onto_with_provenance_timing(
                branch,
                onto,
                fallback_upstream,
                auto_stash_pop,
                false,
            )?
            .result)
    }

    pub fn rebase_branch_onto_with_provenance_timing(
        &self,
        branch: &str,
        onto: &str,
        fallback_upstream: &str,
        auto_stash_pop: bool,
        check_squash_merge: bool,
    ) -> Result<RebaseOutcome> {
        self.rebase_branch_onto_with_provenance_timing_reporting(
            branch,
            onto,
            fallback_upstream,
            auto_stash_pop,
            check_squash_merge,
            None,
        )
    }

    /// Like [`rebase_branch_onto_with_provenance_timing`], and reports each slow
    /// phase through `progress` when the caller is drawing a live status line.
    pub(crate) fn rebase_branch_onto_with_provenance_timing_reporting(
        &self,
        branch: &str,
        onto: &str,
        fallback_upstream: &str,
        auto_stash_pop: bool,
        check_squash_merge: bool,
        progress: Option<&(dyn Fn(&str) + Send + Sync)>,
    ) -> Result<RebaseOutcome> {
        let report = |detail: &str| {
            if let Some(progress) = progress {
                progress(detail);
            }
        };
        let mut timings = RebaseTimings::default();

        report("Preparing worktree");
        let prepare_started_at = Instant::now();
        let (_current_workdir, target_workdir) = self.prepare_branch_rebase_context(branch)?;
        timings.prepare_context = prepare_started_at.elapsed();

        let mut stashed = false;
        report("Checking for local changes");
        let dirty_check_started_at = Instant::now();
        let target_is_dirty = self.is_dirty_at(&target_workdir)?;
        timings.dirty_check = dirty_check_started_at.elapsed();
        if target_is_dirty {
            if !auto_stash_pop {
                anyhow::bail!(
                    "Cannot restack '{}': worktree '{}' has uncommitted changes. \
Use --auto-stash-pop or stash/commit changes first.",
                    branch,
                    target_workdir.display()
                );
            }
            report("Stashing local changes");
            let auto_stash_push_started_at = Instant::now();
            stashed = self.stash_push_at(&target_workdir)?;
            timings.auto_stash_push = auto_stash_push_started_at.elapsed();
        }

        let git_rebase_started_at = Instant::now();
        if check_squash_merge {
            report("Checking if this branch is already merged");
            if self
                .branch_is_integrated_into(onto, branch)
                .unwrap_or(false)
            {
                report(&format!("Moving onto {onto}; changes are already there"));
                self.reset_hard_in_path(&target_workdir, onto)
                    .with_context(|| format!("Failed to move '{}' to '{}'", branch, onto))?;
                timings.git_rebase = git_rebase_started_at.elapsed();

                if stashed {
                    report("Restoring stashed changes");
                    let auto_stash_pop_started_at = Instant::now();
                    self.stash_pop_at(&target_workdir).with_context(|| {
                        format!(
                            "Moved '{}' to '{}' successfully, but failed to auto-pop stash in '{}'",
                            branch,
                            onto,
                            target_workdir.display()
                        )
                    })?;
                    timings.auto_stash_pop = auto_stash_pop_started_at.elapsed();
                }

                return Ok(RebaseOutcome {
                    result: RebaseResult::Success,
                    timings,
                });
            }
        }

        // Always prefer `git rebase --onto <onto> <upstream> <branch>` when the
        // caller supplies a stored upstream (parent_branch_revision).  This
        // confines the replay to the branch's own commits and avoids re-applying
        // thousands of trunk commits when the stored revision is no longer a
        // reachable ancestor (e.g. after squash-merges or metadata drift).
        // Only fall back to plain `git rebase <onto>` when no upstream is provided.
        report(&format!("Rebasing onto {onto}"));
        let fallback_upstream = self.clamp_upstream_to_merge_base(onto, branch, fallback_upstream);
        let fallback_upstream = fallback_upstream.as_str();
        let rebase_result = if !fallback_upstream.trim().is_empty() {
            self.rebase_onto_upstream_in_path(&target_workdir, onto, fallback_upstream, progress)
                .with_context(|| {
                    format!(
                        "Failed to rebase '{}' onto '{}' with upstream '{}' in '{}'",
                        branch,
                        onto,
                        fallback_upstream,
                        target_workdir.display()
                    )
                })
        } else {
            self.rebase_in_path(&target_workdir, onto, progress)
                .with_context(|| {
                    format!(
                        "Failed to rebase '{}' onto '{}' in '{}'",
                        branch,
                        onto,
                        target_workdir.display()
                    )
                })
        };
        timings.git_rebase = git_rebase_started_at.elapsed();

        let result = match rebase_result {
            Ok(result) => result,
            Err(err) => {
                if stashed {
                    return Err(err.context(format!(
                        "Auto-stash was kept in '{}' due to rebase failure.",
                        target_workdir.display()
                    )));
                }
                return Err(err);
            }
        };

        if stashed && result == RebaseResult::Success {
            report("Restoring stashed changes");
            let auto_stash_pop_started_at = Instant::now();
            self.stash_pop_at(&target_workdir).with_context(|| {
                format!(
                    "Rebased '{}' successfully, but failed to auto-pop stash in '{}'",
                    branch,
                    target_workdir.display()
                )
            })?;
            timings.auto_stash_pop = auto_stash_pop_started_at.elapsed();
        }

        Ok(RebaseOutcome { result, timings })
    }

    /// Never start a replay behind the merge-base of `onto` and `branch`.
    ///
    /// A stored boundary that is a proper ancestor of that merge-base points at
    /// history `branch` already shares with `onto`. This happens when the branch
    /// was rebased outside stax (`git rebase`, `git pull --rebase`, or finishing
    /// a stax rebase with `git rebase --continue`), which leaves stax's recorded
    /// boundary behind. Replaying from it re-applies commits that are already on
    /// `onto` and conflicts on files the branch never touched. The merge-base is
    /// always a correct boundary in that case. Any other value is returned as is.
    fn clamp_upstream_to_merge_base(&self, onto: &str, branch: &str, upstream: &str) -> String {
        let upstream = upstream.trim();
        if upstream.is_empty() {
            return String::new();
        }
        match self.merge_base_refs(onto, branch) {
            Ok(merge_base)
                if merge_base != upstream
                    && self.is_ancestor(upstream, &merge_base).unwrap_or(false) =>
            {
                merge_base
            }
            _ => upstream.to_string(),
        }
    }

    /// Rebase the target branch onto another branch, using the branch's owning worktree.
    /// If the target branch is not checked out in any worktree, it falls back to current workdir.
    pub fn rebase_branch_onto(
        &self,
        branch: &str,
        onto: &str,
        auto_stash_pop: bool,
    ) -> Result<RebaseResult> {
        self.rebase_branch_onto_with_provenance(branch, onto, "", auto_stash_pop)
    }

    /// Continue a rebase after resolving conflicts.
    ///
    /// If `git rebase --continue` stops again because the next commit became
    /// empty (not because of real conflicts), automatically `--skip` it and
    /// keep going, so users aren't stuck on commits stax should have dropped.
    pub fn rebase_continue(&self) -> Result<RebaseResult> {
        let workdir = self.workdir()?.to_path_buf();

        for _ in 0..1000 {
            let output = Command::new("git")
                .args(["rebase", "--continue"])
                .env("GIT_EDITOR", "true")
                .current_dir(&workdir)
                .output()
                .context("Failed to run git rebase --continue")?;

            if output.status.success() {
                return Ok(RebaseResult::Success);
            }

            if !self.rebase_in_progress()? {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                anyhow::bail!("git rebase --continue failed: {}", stderr);
            }

            if self.has_conflicts_in(&workdir)? {
                return Ok(RebaseResult::Conflict);
            }

            let skip_output = Command::new("git")
                .args(["rebase", "--skip"])
                .env("GIT_EDITOR", "true")
                .current_dir(&workdir)
                .output()
                .context("Failed to run git rebase --skip")?;

            if !skip_output.status.success() && self.rebase_in_progress()? {
                if self.has_conflicts_in(&workdir)? {
                    return Ok(RebaseResult::Conflict);
                }
                let stderr = String::from_utf8_lossy(&skip_output.stderr)
                    .trim()
                    .to_string();
                anyhow::bail!("git rebase --skip failed: {}", stderr);
            }
        }

        anyhow::bail!("git rebase --continue did not converge after 1000 iterations")
    }

    /// Check if a rebase is in progress
    pub fn rebase_in_progress(&self) -> Result<bool> {
        let git_dir = self.repo.path();
        Ok(git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists())
    }

    /// Check whether a rebase is in progress inside the given worktree path.
    pub fn rebase_in_progress_in(&self, cwd: &Path) -> Result<bool> {
        self.rebase_in_progress_at(cwd)
    }

    /// Check whether a merge is in progress inside the given worktree path.
    pub fn merge_in_progress_in(&self, cwd: &Path) -> Result<bool> {
        let git_dir = self.git_dir_in_path(cwd)?;
        Ok(git_dir.join("MERGE_HEAD").exists())
    }

    /// Check whether the given worktree path currently has unresolved conflicts.
    pub fn has_conflicts_in(&self, cwd: &Path) -> Result<bool> {
        let output = self.run_git(cwd, &["diff", "--name-only", "--diff-filter=U"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git diff --name-only --diff-filter=U failed: {}", stderr);
        }
        Ok(!String::from_utf8_lossy(&output.stdout).trim().is_empty())
    }

    /// Create a new branch at HEAD
    pub fn create_branch(&self, name: &str) -> Result<()> {
        let head = self.repo.head()?;
        let commit = head.peel_to_commit()?;
        self.repo.branch(name, &commit, false)?;
        Ok(())
    }

    /// Create a new branch from another local branch
    pub fn create_branch_at(&self, name: &str, base_branch: &str) -> Result<()> {
        let reference = self
            .repo
            .find_branch(base_branch, BranchType::Local)
            .with_context(|| format!("Branch '{}' not found", base_branch))?;
        let commit = reference.get().peel_to_commit()?;
        self.repo.branch(name, &commit, false)?;
        Ok(())
    }

    /// Create a new branch at a specific commit SHA
    pub fn create_branch_at_commit(&self, name: &str, commit_sha: &str) -> Result<()> {
        let oid = self
            .parse_oid(commit_sha)
            .with_context(|| format!("Invalid commit SHA: {}", commit_sha))?;
        let commit = self
            .repo
            .find_commit(oid)
            .with_context(|| format!("Commit '{}' not found", commit_sha))?;
        self.repo.branch(name, &commit, false)?;
        Ok(())
    }

    /// Find merge-base commit between two local branches
    pub fn merge_base(&self, left: &str, right: &str) -> Result<String> {
        let left_commit = self
            .repo
            .find_branch(left, BranchType::Local)?
            .get()
            .peel_to_commit()?;
        let right_commit = self
            .repo
            .find_branch(right, BranchType::Local)?
            .get()
            .peel_to_commit()?;

        let base = self.repo.merge_base(left_commit.id(), right_commit.id())?;
        Ok(base.to_string())
    }

    /// Find merge-base commit between any two refs (branch names, remote refs, or SHAs).
    pub fn merge_base_refs(&self, left: &str, right: &str) -> Result<String> {
        let left_oid = self.resolve_to_oid(left)?;
        let right_oid = self.resolve_to_oid(right)?;
        Ok(self.repo.merge_base(left_oid, right_oid)?.to_string())
    }

    /// Check whether `ancestor` is an ancestor of `descendant`.
    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let ancestor_oid = self.resolve_to_oid(ancestor)?;
        let descendant_oid = self.resolve_to_oid(descendant)?;
        if ancestor_oid == descendant_oid {
            return Ok(true);
        }
        Ok(self
            .repo
            .graph_descendant_of(descendant_oid, ancestor_oid)?)
    }

    /// Resolve the `parentBranchRevision` boundary to persist for `child` when it is
    /// reparented onto a new parent.
    ///
    /// The stored boundary is what the next restack feeds to
    /// `git rebase --onto <parent> <boundary>`, so it MUST be a commit that is really
    /// in `child`'s ancestry. Stamping a commit `child` was never actually rebased
    /// onto (e.g. a sibling branch's tip after a metadata-only reparent) makes the
    /// next restack replay stale or already-upstream commits back in (see #830).
    ///
    /// Candidates are tried in order; the first one genuinely in `child`'s ancestry
    /// wins, otherwise the previously recorded revision is preserved (see #120).
    pub fn resolve_child_parent_boundary(
        &self,
        child: &str,
        candidates: &[Option<&str>],
        recorded_revision: &str,
    ) -> String {
        for candidate in candidates.iter().flatten() {
            if self.is_ancestor(candidate, child).unwrap_or(false) {
                return candidate.to_string();
            }
        }
        recorded_revision.to_string()
    }

    /// Delete a branch
    pub fn delete_branch(&self, name: &str, force: bool) -> Result<()> {
        let name = normalize_local_branch_name(name);
        if let Some(hint) = self.branch_delete_resolution_hint(name)? {
            anyhow::bail!(
                "Cannot delete branch '{}' because it is currently checked out in a linked worktree. To fix it, {}.",
                name,
                hint
            );
        }

        if !force {
            let branch = self.repo.find_branch(name, BranchType::Local)?;
            let branch_commit = branch.get().peel_to_commit()?;
            let mut candidate_bases = vec![self.trunk_branch()?];

            if let Ok(Some(json)) = crate::git::refs::read_metadata(&self.repo, name)
                && let Ok(meta) = serde_json::from_str::<BranchParentMetadata>(&json)
                && meta.parent_branch_name != name
                && !candidate_bases.contains(&meta.parent_branch_name)
            {
                candidate_bases.insert(0, meta.parent_branch_name);
            }

            let merged_into_any_base = candidate_bases.into_iter().any(|base| {
                let Ok(base_branch) = self.repo.find_branch(&base, BranchType::Local) else {
                    return false;
                };
                let Ok(base_commit) = base_branch.get().peel_to_commit() else {
                    return false;
                };
                self.repo
                    .merge_base(base_commit.id(), branch_commit.id())
                    .map(|base_oid| base_oid == branch_commit.id())
                    .unwrap_or(false)
            });

            if !merged_into_any_base {
                anyhow::bail!(
                    "Branch '{}' is not merged. Use --force to delete anyway.",
                    name
                );
            }
        }

        // Use git CLI instead of libgit2's branch.delete() to avoid issues
        // with config cleanup on branch names containing slashes
        let flag = if force { "-D" } else { "-d" };
        let output = self.run_git(self.workdir()?, &["branch", flag, name])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Failed to delete branch '{}': {}", name, stderr.trim());
        }
        Ok(())
    }

    /// Read an optional user-defined worktree marker for a branch from git config.
    pub fn worktree_marker(&self, branch: &str) -> Option<String> {
        let key = format!(
            "stax.worktree-marker.{}",
            branch
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        );
        self.repo
            .config()
            .ok()
            .and_then(|cfg| cfg.get_string(&key).ok())
            .filter(|value| !value.trim().is_empty())
    }

    /// Branch names that already have an upstream remote configured
    /// (`branch.<name>.remote` set). Used to avoid overwriting an upstream a
    /// pre-existing local branch may have intentionally pointed at a fork or a
    /// different remote. Exit code 1 from `git config --get-regexp` means "no
    /// matches" in a repo with no branch config yet — that is not an error, it
    /// is the normal case, so it maps to an empty set rather than propagating.
    pub fn branches_with_configured_upstream(&self) -> Result<HashSet<String>> {
        let output = self.run_git(
            self.workdir()?,
            &["config", "--local", "--get-regexp", r"^branch\..*\.remote$"],
        )?;
        if !output.status.success() {
            return Ok(HashSet::new());
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(crate::application::parse_branches_with_upstream(&stdout))
    }

    /// Configure `branch` to pull from and push to `remote`. Writes
    /// `branch.<branch>.merge` before `branch.<branch>.remote` deliberately: if
    /// the second write fails, git defaults an unset `branch.<name>.remote` to
    /// `origin`, so the partial state still usually works. The reverse order
    /// would leave `git pull` erroring with "did not specify a branch".
    ///
    /// Uses `--local` rather than `--worktree` because branch upstream config
    /// is shared across linked worktrees.
    pub fn set_branch_upstream(&self, branch: &str, remote: &str) -> Result<()> {
        let workdir = self.workdir()?;
        let merge_key = format!("branch.{}.merge", branch);
        let merge_value = format!("refs/heads/{}", branch);
        let output = self.run_git(workdir, &["config", "--local", &merge_key, &merge_value])?;
        if !output.status.success() {
            anyhow::bail!(
                "Failed to set '{}': {}",
                merge_key,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }

        let remote_key = format!("branch.{}.remote", branch);
        let output = self.run_git(workdir, &["config", "--local", &remote_key, remote])?;
        if !output.status.success() {
            anyhow::bail!(
                "Failed to set '{}': {}",
                remote_key,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }

        Ok(())
    }

    /// Get underlying repository (for advanced operations)
    pub fn inner(&self) -> &Repository {
        &self.repo
    }

    /// Get commits unique to a branch (not in parent)
    pub fn branch_commits(&self, branch: &str, parent: Option<&str>) -> Result<Vec<CommitInfo>> {
        let branch_ref = self.repo.find_branch(branch, BranchType::Local)?;
        let branch_commit = branch_ref.get().peel_to_commit()?;

        let mut commits = Vec::new();
        let mut revwalk = self.repo.revwalk()?;
        revwalk.push(branch_commit.id())?;

        // If parent specified, exclude its commits
        if let Some(parent_name) = parent
            && let Ok(parent_ref) = self.repo.find_branch(parent_name, BranchType::Local)
            && let Ok(parent_commit) = parent_ref.get().peel_to_commit()
        {
            if branch_commit.id() == parent_commit.id() {
                return Ok(commits);
            }
            if !self.repo.is_shallow()
                && branch_commit.parent_count() == 1
                && branch_commit.parent_id(0)? == parent_commit.id()
            {
                return Ok(vec![CommitInfo {
                    short_hash: branch_commit.id().to_string()[..10].to_owned(),
                    message: branch_commit
                        .summary()
                        .ok()
                        .flatten()
                        .unwrap_or_default()
                        .to_owned(),
                }]);
            }
            revwalk.hide(parent_commit.id())?;
        }

        for oid in revwalk.take(5) {
            // Max 5 commits
            let oid = oid?;
            let commit = self.repo.find_commit(oid)?;
            let message = commit.summary().ok().flatten().unwrap_or("").to_string();
            let short_id = &oid.to_string()[..10];
            commits.push(CommitInfo {
                short_hash: short_id.to_string(),
                message,
            });
        }

        Ok(commits)
    }

    /// Get time since last commit on a branch
    pub fn branch_age(&self, branch: &str) -> Result<String> {
        let branch_ref = self.repo.find_branch(branch, BranchType::Local)?;
        let commit = branch_ref.get().peel_to_commit()?;
        let time = commit.time();
        let commit_ts = time.seconds();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let diff = now - commit_ts;

        Ok(format_duration(diff))
    }

    /// Walk only the requested tips. Count shared ancestors once per branch,
    /// including when two paths through a merge reach the same commit.
    pub(crate) fn recent_commit_counts(
        &self,
        branches: &[String],
        hours: i64,
    ) -> Result<Vec<usize>> {
        if branches.is_empty() {
            return Ok(Vec::new());
        }
        let tips = branches
            .iter()
            .map(|b| self.branch_commit(b))
            .collect::<Result<Vec<_>>>()?;
        let since = format!("--since={hours} hours ago");
        let mut args = vec!["rev-list", "--parents", &since];
        args.extend(tips.iter().map(String::as_str));
        let output = self.run_git(self.workdir()?, &args)?;
        anyhow::ensure!(output.status.success(), "git rev-list failed");
        let graph: HashMap<_, _> = std::str::from_utf8(&output.stdout)?
            .lines()
            .map(|line| line.split_once(' ').unwrap_or((line, "")))
            .collect();
        // A linear suffix adds one commit per edge. Memoize it regardless of
        // tip order. At merges walk the union, never add overlapping counts.
        let mut counts = HashMap::new();
        let mut path = Vec::new();
        Ok(tips
            .iter()
            .map(|tip| {
                let mut id = tip.as_str();
                let mut count = loop {
                    if let Some(&n) = counts.get(id) {
                        break n;
                    }
                    let Some(&parents) = graph.get(id) else {
                        break 0;
                    };
                    // A replacement ref can introduce a cycle. Fall back to
                    // the visited-set walk from the original tip in that case.
                    if parents.contains(' ') || path.len() >= graph.len() {
                        if path.len() >= graph.len() {
                            path.clear();
                            id = tip.as_str();
                        }
                        let mut seen = HashSet::new();
                        let mut pending = vec![id];
                        while let Some(node) = pending.pop() {
                            if let Some(parents) = graph.get(node)
                                && seen.insert(node)
                            {
                                pending.extend(parents.split_ascii_whitespace());
                            }
                        }
                        counts.insert(id, seen.len());
                        break seen.len();
                    }
                    path.push(id);
                    id = parents;
                };
                while let Some(node) = path.pop() {
                    count += 1;
                    counts.insert(node, count);
                }
                count
            })
            .collect())
    }

    /// Get recent commits on a branch within the last N hours
    /// Returns (branch_name, commit_count, most_recent_age)
    pub fn recent_branch_activity(
        &self,
        branch: &str,
        hours: i64,
    ) -> Result<Option<(usize, String)>> {
        let workdir = self.workdir()?;
        let since_arg = format!("--since={} hours ago", hours);

        let output = self.run_git(workdir, &["log", since_arg.as_str(), "--oneline", branch])?;

        if !output.status.success() {
            return Ok(None);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let commit_count = stdout.lines().filter(|l| !l.is_empty()).count();

        if commit_count == 0 {
            return Ok(None);
        }

        // Get the age of the most recent commit
        let age = self.branch_age(branch).ok();

        Ok(Some((
            commit_count,
            age.unwrap_or_else(|| "recently".to_string()),
        )))
    }

    fn raw_history_is_visible(&self) -> bool {
        !self.repo.is_shallow()
            && !self.repo.commondir().join("info/grafts").exists()
            && std::env::var_os("GIT_GRAFT_FILE").is_none()
            && std::env::var_os("GIT_REPLACE_REF_BASE").is_none()
            && self
                .repo
                .references_glob("refs/replace/*")
                .is_ok_and(|mut refs| refs.next().is_none())
    }

    /// Share one trunk tree across the whole read-only classification pass.
    /// Fall back to Git if object replacement or external diffs can affect it.
    pub(crate) fn comparison_tree(&self, trunk: &str) -> Option<git2::Tree<'_>> {
        if !self.raw_history_is_visible()
            || std::env::var_os("GIT_EXTERNAL_DIFF").is_some()
            || self
                .repo
                .config()
                .ok()?
                .entries(Some(r"^diff\..*(external|command|textconv)$"))
                .ok()?
                .next()
                .is_some()
        {
            return None;
        }
        self.repo
            .find_branch(trunk, BranchType::Local)
            .ok()?
            .get()
            .peel_to_tree()
            .ok()
    }

    /// Find one ordinary file change without materializing a monorepo-wide
    /// diff. Equal subtrees cost a single OID comparison. A negative answer
    /// here is inconclusive: Git still decides equality and gitlink changes.
    fn has_blob_difference(&self, base: &git2::Tree<'_>, head: &git2::Tree<'_>) -> bool {
        use git2::ObjectType::{Blob, Tree};
        let mut pending = vec![(base.id(), head.id())];
        let mut visited = HashSet::new();
        while let Some((left, right)) = pending.pop() {
            if left == right || !visited.insert((left, right)) {
                continue;
            }
            let (Ok(a), Ok(b)) = (self.repo.find_tree(left), self.repo.find_tree(right)) else {
                return false;
            };
            for entry in a.iter() {
                let Some(other) = b.get_name_bytes(entry.name_bytes()) else {
                    if entry.kind() == Some(Blob) {
                        return true;
                    }
                    continue;
                };
                if entry.id() == other.id() && entry.filemode() == other.filemode() {
                    continue;
                }
                match (entry.kind(), other.kind()) {
                    (Some(Blob), Some(Blob)) => return true,
                    (Some(Tree), Some(Tree)) => pending.push((entry.id(), other.id())),
                    _ => {}
                }
            }
            if b.iter()
                .any(|e| e.kind() == Some(Blob) && a.get_name_bytes(e.name_bytes()).is_none())
            {
                return true;
            }
        }
        false
    }

    /// Resolve ancestry once and reuse the merge base for patch checks.
    pub(crate) fn patch_candidate(
        &self,
        trunk: &str,
        branch: &str,
        shared: Option<&git2::Tree<'_>>,
    ) -> Result<MergeCheck> {
        let parent = self
            .repo
            .find_branch(trunk, BranchType::Local)?
            .get()
            .peel_to_commit()?;
        let tip = self
            .repo
            .find_branch(branch, BranchType::Local)?
            .get()
            .peel_to_commit()?;
        let base = if tip.parent_ids().any(|id| id == parent.id()) {
            Ok(parent.id())
        } else {
            self.repo.merge_base(parent.id(), tip.id())
        };
        if base.as_ref().is_ok_and(|base| *base == tip.id()) {
            return Ok(MergeCheck::Merged);
        }

        // Only shortcut *differences*. Never approve deletion based on raw
        // tree IDs. Submodule-only changes, equal trees, and errors use Git.
        let different = shared
            .filter(|tree| tree.id() == parent.tree_id() && tree.id() != tip.tree_id())
            .is_some_and(|tree| {
                tip.tree()
                    .is_ok_and(|head| self.has_blob_difference(tree, &head))
            });
        if !different && self.refs_have_no_diff(trunk, branch)? {
            return Ok(MergeCheck::Merged);
        }
        Ok(
            base.map_or(MergeCheck::Unrelated, |base| MergeCheck::NeedsPatches {
                base,
                trunk: parent.id(),
                tip: tip.id(),
            }),
        )
    }

    /// Check whether a branch is merged-equivalent to trunk.
    ///
    /// Uses multiple strategies in order:
    /// 1. Ancestor check (`git branch --merged`)
    /// 2. Tree-level diff (`git diff --quiet`) — catches multi-commit squash merges
    ///    when trunk hasn't diverged
    /// 3. Patch-id provenance — catches single-commit squash/cherry-pick merges even
    ///    after trunk has advanced with unrelated commits
    pub fn is_branch_merged_equivalent_to_trunk(&self, branch: &str) -> Result<bool> {
        self.is_merged_cached(branch, &mut HashMap::new(), None)
    }

    /// Share successful trunk scans only within a single classification pass.
    pub(crate) fn is_merged_cached(
        &self,
        branch: &str,
        trunk_patches: &mut HashMap<String, TrunkPatches>,
        shared: Option<&git2::Tree<'_>>,
    ) -> Result<bool> {
        let trunk = self.trunk_branch()?;
        let merge_base = match self.patch_candidate(&trunk, branch, shared)? {
            MergeCheck::Merged => return Ok(true),
            MergeCheck::Unrelated => return Ok(false),
            MergeCheck::NeedsPatches { base, .. } => base.to_string(),
        };

        let cwd = self.workdir()?;
        // Key and query by immutable endpoints, even if trunk moves mid-pass.
        let range = format!("{}..{}", merge_base, self.branch_commit(&trunk)?);
        let Some(pairs) = self.branch_patch_pairs(
            cwd,
            &merge_base,
            &self.branch_commit(branch)?,
            trunk_patches.get(&range),
        )?
        else {
            return Ok(false);
        };
        if pairs.is_empty() {
            return Ok(true);
        }
        let ids = match trunk_patches.entry(range) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let ids =
                    if self.rev_list_count(cwd, entry.key())? > Self::PATCH_ID_TRUNK_COMMIT_CAP {
                        TrunkPatches::default()
                    } else {
                        self.trunk_patches(cwd, entry.key())?
                    };
                entry.insert(ids)
            }
        };
        ids.covers_pairs(self, cwd, pairs)
    }

    /// Return true when two refs have identical trees (no content diff).
    fn refs_have_no_diff(&self, left: &str, right: &str) -> Result<bool> {
        let output = self.run_git(self.workdir()?, &["diff", "--quiet", left, right])?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                anyhow::bail!("git diff --quiet {} {} failed: {}", left, right, stderr)
            }
        }
    }

    /// Check if a branch has an origin remote-tracking branch.
    pub fn has_remote(&self, branch: &str) -> bool {
        self.has_remote_named("origin", branch)
    }

    /// Check if a branch has a remote-tracking branch for the named remote.
    pub fn has_remote_named(&self, remote: &str, branch: &str) -> bool {
        let remote_name = format!("{remote}/{branch}");
        self.repo
            .find_branch(&remote_name, BranchType::Remote)
            .is_ok()
    }

    /// Check if a remote named `name` is configured for this repository.
    pub fn remote_exists(&self, name: &str) -> bool {
        self.repo.find_remote(name).is_ok()
    }

    /// Add a remote named `name` pointing at `url`, or update its URL if it
    /// already exists and points somewhere else.
    pub fn ensure_remote(&self, name: &str, url: &str) -> Result<()> {
        match self.repo.find_remote(name) {
            Ok(remote) => {
                if remote.url().ok() != Some(url) {
                    self.repo
                        .remote_set_url(name, url)
                        .with_context(|| format!("Failed to update remote '{name}' URL"))?;
                }
            }
            Err(_) => {
                self.repo
                    .remote(name, url)
                    .with_context(|| format!("Failed to add remote '{name}'"))?;
            }
        }
        Ok(())
    }

    /// URL configured for a given git remote, or `None` if it does not exist.
    pub fn remote_url(&self, name: &str) -> Result<Option<String>> {
        match self.repo.find_remote(name) {
            Ok(remote) => Ok(remote.url().ok().map(str::to_string)),
            Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
            Err(e) => Err(anyhow::anyhow!(e))
                .with_context(|| format!("Failed to look up remote '{name}'")),
        }
    }

    /// Return all branch names under `refs/remotes/<remote>/` as a set.
    /// One libgit2 ref-glob instead of one subprocess per branch.
    pub fn remote_branch_names(&self, remote: &str) -> Result<HashSet<String>> {
        let prefix = format!("refs/remotes/{}/", remote);
        let refs = self
            .repo
            .references_glob(&format!("{}*", prefix))
            .context("Failed to glob remote refs")?;
        let mut names = HashSet::new();
        for r in refs.flatten() {
            if let Ok(name) = r.name()
                && let Some(branch) = name.strip_prefix(&prefix)
            {
                names.insert(branch.to_string());
            }
        }
        Ok(names)
    }

    /// Get commits ahead/behind compared to the origin remote-tracking branch.
    /// Returns (unpushed, unpulled) or None if no remote tracking branch exists
    pub fn commits_vs_remote(&self, branch: &str) -> Option<(usize, usize)> {
        self.commits_vs_remote_named("origin", branch)
    }

    /// Get commits ahead/behind compared to a named remote-tracking branch.
    /// Returns (unpushed, unpulled) or None if no remote tracking branch exists.
    pub fn commits_vs_remote_named(&self, remote: &str, branch: &str) -> Option<(usize, usize)> {
        let remote_name = format!("{remote}/{branch}");
        if self
            .repo
            .find_branch(&remote_name, BranchType::Remote)
            .is_ok()
        {
            self.commits_ahead_behind(&remote_name, branch).ok()
        } else {
            None
        }
    }

    /// Resolve the refs for a diff once so subsequent work cannot observe ref movement.
    pub(crate) fn resolve_diff_target(&self, branch: &str, parent: &str) -> Result<DiffTarget> {
        let parent_oid = self.resolve_to_oid(parent).with_context(|| {
            format!("Failed to resolve parent '{parent}' for branch '{branch}'")
        })?;
        let branch_oid = self
            .resolve_to_oid(branch)
            .with_context(|| format!("Failed to resolve branch '{branch}' against '{parent}'"))?;
        let merge_base_oid = self
            .repo
            .merge_base(parent_oid, branch_oid)
            .with_context(|| {
                format!("Failed to find merge base for parent '{parent}' and branch '{branch}'")
            })?;

        Ok(DiffTarget {
            parent_oid: parent_oid.to_string(),
            branch_oid: branch_oid.to_string(),
            merge_base_oid: merge_base_oid.to_string(),
        })
    }

    /// Get diff between a branch and its parent
    pub fn diff_against_parent(&self, branch: &str, parent: &str) -> Result<Vec<String>> {
        let target = self.resolve_diff_target(branch, parent)?;
        self.diff_against_target(branch, parent, &target)
    }

    /// Get a patch from a previously captured merge base and branch tip.
    pub(crate) fn diff_against_target(
        &self,
        branch: &str,
        parent: &str,
        target: &DiffTarget,
    ) -> Result<Vec<String>> {
        let output = command::output(
            self.workdir()?,
            &[
                "diff",
                "--color=never",
                &target.merge_base_oid,
                &target.branch_oid,
            ],
        )
        .context("Failed to get diff")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git diff patch for branch '{}' against parent '{}' failed with {}: {}",
                branch,
                parent,
                output.status,
                if stderr.is_empty() {
                    "<no stderr>"
                } else {
                    &stderr
                }
            );
        }

        let diff = String::from_utf8_lossy(&output.stdout);
        Ok(diff.lines().map(|s| s.to_string()).collect())
    }

    /// Get diff stat (numstat) between a branch and its parent
    pub fn diff_stat(&self, branch: &str, parent: &str) -> Result<Vec<(String, usize, usize)>> {
        let target = self.resolve_diff_target(branch, parent)?;
        self.diff_stat_at_target(branch, parent, &target)
    }

    /// Get a diffstat from a previously captured merge base and branch tip.
    pub(crate) fn diff_stat_at_target(
        &self,
        branch: &str,
        parent: &str,
        target: &DiffTarget,
    ) -> Result<Vec<(String, usize, usize)>> {
        let output = command::output(
            self.workdir()?,
            &[
                "diff",
                "--numstat",
                &target.merge_base_oid,
                &target.branch_oid,
            ],
        )
        .context("Failed to get diff stat")?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git diff --numstat for branch '{}' against parent '{}' failed with {}: {}",
                branch,
                parent,
                output.status,
                if stderr.is_empty() {
                    "<no stderr>"
                } else {
                    &stderr
                }
            );
        }

        let stat = String::from_utf8_lossy(&output.stdout);
        let mut results = Vec::new();

        for line in stat.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 {
                let additions = parts[0].parse().unwrap_or(0);
                let deletions = parts[1].parse().unwrap_or(0);
                let file = parts[2].to_string();
                results.push((file, additions, deletions));
            }
        }

        Ok(results)
    }

    /// Get all branches that are merged into trunk (excluding trunk itself)
    pub fn merged_branches(&self) -> Result<Vec<String>> {
        let trunk = self.trunk_branch()?;
        let current = self.current_branch()?;
        let mut all_branches = self.list_branches()?;
        self.prioritize_patch_tips(&mut all_branches);

        let mut merged = Vec::new();
        let mut trunk_patches = HashMap::new();
        for branch in all_branches {
            if branch == trunk || branch == current {
                continue;
            }
            if self
                .is_merged_cached(&branch, &mut trunk_patches, None)
                .unwrap_or(false)
            {
                merged.push(branch);
            }
        }
        Ok(merged)
    }

    /// Check if rebasing a branch onto target would produce conflicts
    /// Uses git merge-tree to detect potential conflicts without actually rebasing
    /// Returns a list of files that would have conflicts
    pub fn check_rebase_conflicts(&self, branch: &str, onto: &str) -> Result<Vec<String>> {
        // Get the merge base between the branch and onto target
        let merge_base = match self.merge_base(onto, branch) {
            Ok(base) => base,
            Err(_) => return Ok(Vec::new()),
        };

        // Use git merge-tree to check for conflicts
        // git merge-tree --write-tree <base> <onto> <branch>
        let output = self.run_git(
            self.workdir()?,
            &[
                "merge-tree",
                "--write-tree",
                "--no-messages",
                merge_base.as_str(),
                onto,
                branch,
            ],
        )?;

        // If the command fails (non-zero exit), there are conflicts
        // The output will contain the conflicting files
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);

            // Parse conflict information from output
            let mut conflict_files = Vec::new();

            // The output format typically shows conflicting files
            for line in stdout.lines().chain(stderr.lines()) {
                // Look for lines indicating conflicts (file paths in merge conflicts)
                if line.contains("CONFLICT") {
                    // Extract filename from conflict message
                    // Format: "CONFLICT (content): Merge conflict in <file>"
                    if let Some(file) = line.split("Merge conflict in ").nth(1) {
                        conflict_files.push(file.trim().to_string());
                    } else if let Some(file) = line.split("CONFLICT (").nth(1) {
                        // Other conflict formats
                        if let Some(f) = file.split("):").nth(1) {
                            conflict_files.push(f.trim().to_string());
                        }
                    }
                }
            }

            return Ok(conflict_files);
        }

        Ok(Vec::new())
    }

    /// Predict conflicts for multiple branches before restacking.
    /// Returns only branches that would have conflicts.
    pub fn predict_restack_conflicts(
        &self,
        branches_with_parents: &[(String, String)],
    ) -> Vec<ConflictPrediction> {
        branches_with_parents
            .iter()
            .filter_map(
                |(branch, parent)| match self.check_rebase_conflicts(branch, parent) {
                    Ok(files) if !files.is_empty() => Some(ConflictPrediction {
                        branch: branch.clone(),
                        onto: parent.clone(),
                        conflicting_files: files,
                    }),
                    _ => None,
                },
            )
            .collect()
    }

    /// Abort an in-progress rebase
    pub fn rebase_abort(&self) -> Result<()> {
        if !self.rebase_in_progress()? {
            return Ok(());
        }

        let status = Command::new("git")
            .args(["rebase", "--abort"])
            .current_dir(self.workdir()?)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .context("Failed to run git rebase --abort")?;

        if !status.success() {
            anyhow::bail!("git rebase --abort failed");
        }
        Ok(())
    }

    /// List files currently in an unmerged (conflicted) state.
    pub fn conflicted_files(&self) -> Result<Vec<String>> {
        let output = self.run_git(self.workdir()?, &["diff", "--name-only", "--diff-filter=U"])?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("git diff --name-only --diff-filter=U failed: {}", stderr);
        }

        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToString::to_string)
            .collect())
    }

    /// List paths currently modified, staged, unmerged, or untracked.
    pub fn changed_files(&self) -> Result<Vec<String>> {
        let output = self.run_git(
            self.workdir()?,
            &["status", "--porcelain", "--untracked-files=all"],
        )?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(
                "git status --porcelain --untracked-files=all failed: {}",
                stderr
            );
        }

        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if line.len() < 4 {
                continue;
            }
            let mut path = line[3..].trim().to_string();
            if path.is_empty() {
                continue;
            }

            if let Some((_, new_path)) = path.rsplit_once(" -> ") {
                path = new_path.to_string();
            }

            if seen.insert(path.clone()) {
                files.push(path);
            }
        }

        Ok(files)
    }

    /// Stage an explicit list of files.
    pub fn add_files(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }

        let mut args: Vec<&str> = vec!["add", "--"];
        args.extend(paths.iter().map(String::as_str));
        let status = command::status(self.workdir()?, &args)?;

        if !status.success() {
            anyhow::bail!("git add failed");
        }

        Ok(())
    }

    /// Update a ref to point to a specific OID
    pub fn update_ref(&self, refname: &str, oid: &str) -> Result<()> {
        let status = Command::new("git")
            .args(["update-ref", refname, oid])
            .current_dir(self.workdir()?)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .context("Failed to run git update-ref")?;

        if !status.success() {
            anyhow::bail!("git update-ref {} {} failed", refname, oid);
        }
        Ok(())
    }

    /// Delete a ref
    pub fn delete_ref(&self, refname: &str) -> Result<()> {
        let status = Command::new("git")
            .args(["update-ref", "-d", refname])
            .current_dir(self.workdir()?)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .context("Failed to run git update-ref -d")?;

        if !status.success() {
            anyhow::bail!("git update-ref -d {} failed", refname);
        }
        Ok(())
    }

    /// Resolve a refspec to an OID (git rev-parse)
    pub fn rev_parse(&self, refspec: &str) -> Result<String> {
        let output = self.run_git(self.workdir()?, &["rev-parse", refspec])?;

        if !output.status.success() {
            anyhow::bail!("git rev-parse {} failed", refspec);
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    /// Lease-protected force push a branch to the remote.
    pub fn force_push(&self, remote: &str, branch: &str) -> Result<()> {
        let output = self.run_git(
            self.workdir()?,
            &["push", "--force-with-lease", "--atomic", remote, branch],
        )?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);

            // Fallback if remote doesn't support atomic
            if stderr.contains("--atomic") || stderr.contains("atomic push failed") {
                return self.force_push_non_atomic(remote, branch);
            }

            anyhow::bail!("git push failed: {}", stderr);
        }
        Ok(())
    }

    fn force_push_non_atomic(&self, remote: &str, branch: &str) -> Result<()> {
        let status = command::status(
            self.workdir()?,
            &["push", "--force-with-lease", remote, branch],
        )?;

        if !status.success() {
            anyhow::bail!("git push --force-with-lease {} {} failed", remote, branch);
        }
        Ok(())
    }

    /// Hard reset to a specific ref/OID
    pub fn reset_hard(&self, target: &str) -> Result<()> {
        self.reset_hard_in_path(self.workdir()?, target)
    }

    /// Enable git rerere (reuse recorded resolution) for this repository
    pub fn enable_rerere(&self) -> Result<()> {
        let status = command::status(self.workdir()?, &["config", "rerere.enabled", "true"])?;

        if !status.success() {
            anyhow::bail!("Failed to set rerere.enabled config");
        }
        Ok(())
    }

    /// Check if git rerere is enabled for this repository
    pub fn rerere_enabled(&self) -> Result<bool> {
        let output = self.run_git(self.workdir()?, &["config", "--get", "rerere.enabled"])?;

        Ok(output.status.success() && output.stdout.starts_with(b"true"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RebaseResult {
    Success,
    Conflict,
}

#[derive(Debug, Clone, Default)]
pub struct RebaseTimings {
    pub prepare_context: Duration,
    pub dirty_check: Duration,
    pub auto_stash_push: Duration,
    pub git_rebase: Duration,
    pub auto_stash_pop: Duration,
}

impl RebaseTimings {
    pub fn total(&self) -> Duration {
        self.prepare_context
            + self.dirty_check
            + self.auto_stash_push
            + self.git_rebase
            + self.auto_stash_pop
    }
}

#[derive(Debug, Clone)]
pub struct RebaseOutcome {
    pub result: RebaseResult,
    pub timings: RebaseTimings,
}

#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub short_hash: String,
    pub message: String,
}

/// Predicted conflict for a single branch rebase
#[derive(Debug, Clone)]
pub struct ConflictPrediction {
    pub branch: String,
    pub onto: String,
    pub conflicting_files: Vec<String>,
}

fn format_duration(seconds: i64) -> String {
    if seconds < 60 {
        "just now".to_string()
    } else if seconds < 3600 {
        let mins = seconds / 60;
        format!("{} minute{} ago", mins, if mins == 1 { "" } else { "s" })
    } else if seconds < 86400 {
        let hours = seconds / 3600;
        format!("{} hour{} ago", hours, if hours == 1 { "" } else { "s" })
    } else {
        let days = seconds / 86400;
        format!("{} day{} ago", days, if days == 1 { "" } else { "s" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use tempfile::TempDir;

    fn run_git(path: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(path)
            .output()
            .expect("failed to run git");
        assert!(
            output.status.success(),
            "git {:?} failed\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Run git and return stdout, tolerating a non-zero exit. Callers assert on the
    /// value, not the status: `git config --get <key>` exits 1 when the key is unset,
    /// which is a legitimate "no value" answer (and exactly what the upstream tests
    /// assert before configuring one).
    fn run_git_capture(path: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(path)
            .output()
            .expect("failed to run git");
        String::from_utf8_lossy(&output.stdout).to_string()
    }

    #[test]
    fn test_format_duration_just_now() {
        assert_eq!(format_duration(0), "just now");
        assert_eq!(format_duration(30), "just now");
        assert_eq!(format_duration(59), "just now");
    }

    #[test]
    fn test_format_duration_minutes() {
        assert_eq!(format_duration(60), "1 minute ago");
        assert_eq!(format_duration(120), "2 minutes ago");
        assert_eq!(format_duration(3599), "59 minutes ago");
    }

    #[test]
    fn test_format_duration_hours() {
        assert_eq!(format_duration(3600), "1 hour ago");
        assert_eq!(format_duration(7200), "2 hours ago");
        assert_eq!(format_duration(86399), "23 hours ago");
    }

    #[test]
    fn test_format_duration_days() {
        assert_eq!(format_duration(86400), "1 day ago");
        assert_eq!(format_duration(172800), "2 days ago");
        assert_eq!(format_duration(604800), "7 days ago");
    }

    #[test]
    fn test_rebase_result_eq() {
        assert_eq!(RebaseResult::Success, RebaseResult::Success);
        assert_eq!(RebaseResult::Conflict, RebaseResult::Conflict);
        assert_ne!(RebaseResult::Success, RebaseResult::Conflict);
    }

    #[test]
    fn test_rebase_result_debug() {
        let result = RebaseResult::Success;
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("Success"));

        let result = RebaseResult::Conflict;
        let debug_str = format!("{:?}", result);
        assert!(debug_str.contains("Conflict"));
    }

    #[test]
    fn test_open_from_path_opens_repo_from_git_dir() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();

        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);

        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);

        let repo = GitRepo::open_from_path(&path.join(".git")).expect("open repo from git dir");
        assert_eq!(
            std::fs::canonicalize(repo.workdir().expect("repo workdir"))
                .expect("canonical workdir"),
            std::fs::canonicalize(path).expect("canonical temp repo path")
        );
    }

    #[test]
    fn refresh_sees_a_branch_created_by_a_subprocess() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();

        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);

        let repo = GitRepo::open_from_path(path).expect("open repo");

        // Create a branch via subprocess — the original handle's refdb cache will not see it.
        run_git(path, &["branch", "new-branch"]);

        let refreshed = repo.refresh().expect("refresh");
        let oid = refreshed.rev_parse("new-branch");
        assert!(
            oid.is_ok(),
            "refreshed repo should see subprocess-created branch"
        );
    }

    #[test]
    fn configured_remote_helpers_use_the_named_tracking_ref() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        run_git(path, &["switch", "-c", "feature"]);
        fs::write(path.join("feature.txt"), "feature\n").expect("write feature");
        run_git(path, &["add", "feature.txt"]);
        run_git(path, &["commit", "-m", "Feature commit"]);
        run_git(
            path,
            &["update-ref", "refs/remotes/upstream/feature", "main"],
        );
        run_git(
            path,
            &["update-ref", "refs/remotes/origin/feature", "feature"],
        );
        let repo = GitRepo::open_from_path(path).expect("open repo");

        assert!(repo.has_remote_named("upstream", "feature"));
        assert_eq!(
            repo.commits_vs_remote_named("upstream", "feature"),
            Some((1, 0))
        );
        assert!(!repo.has_remote_named("missing", "feature"));
        assert_eq!(repo.commits_vs_remote_named("missing", "feature"), None);
        assert!(repo.has_remote("feature"));
        assert_eq!(repo.commits_vs_remote("feature"), Some((0, 0)));
    }

    #[test]
    fn resolved_diff_target_remains_stable_after_branch_moves() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        run_git(path, &["switch", "-c", "feature"]);
        fs::write(path.join("captured.txt"), "captured\n").expect("write captured");
        run_git(path, &["add", "captured.txt"]);
        run_git(path, &["commit", "-m", "Captured feature"]);

        let repo = GitRepo::open_from_path(path).expect("open repo");
        let target = repo
            .resolve_diff_target("feature", "main")
            .expect("resolve immutable target");

        fs::write(path.join("moved.txt"), "moved\n").expect("write moved");
        run_git(path, &["add", "moved.txt"]);
        run_git(path, &["commit", "-m", "Move feature"]);
        assert_ne!(
            target.branch_oid,
            repo.rev_parse("feature").expect("moved feature oid")
        );

        let stat = repo
            .diff_stat_at_target("feature", "main", &target)
            .expect("diff stat at captured target");
        assert_eq!(stat, vec![("captured.txt".to_string(), 1, 0)]);

        let patch = repo
            .diff_against_target("feature", "main", &target)
            .expect("patch at captured target");
        assert!(patch.iter().any(|line| line == "+captured"));
        assert!(!patch.iter().any(|line| line == "+moved"));
    }

    #[test]
    fn test_commits_ahead_behind_many_matches_single_queries() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();

        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);

        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);

        run_git(path, &["checkout", "-b", "feature-a"]);
        fs::write(path.join("a.txt"), "a\n").expect("write a");
        run_git(path, &["add", "a.txt"]);
        run_git(path, &["commit", "-m", "Feature A"]);

        run_git(path, &["checkout", "main"]);
        fs::write(path.join("main.txt"), "main\n").expect("write main");
        run_git(path, &["add", "main.txt"]);
        run_git(path, &["commit", "-m", "Main update"]);

        run_git(path, &["checkout", "-b", "feature-b"]);
        fs::write(path.join("b.txt"), "b\n").expect("write b");
        run_git(path, &["add", "b.txt"]);
        run_git(path, &["commit", "-m", "Feature B"]);

        let repo = GitRepo {
            repo: Repository::open(path).expect("open repo"),
        };
        let pairs = vec![
            ("main".to_string(), "feature-a".to_string()),
            ("main".to_string(), "feature-b".to_string()),
        ];

        let batch = repo.commits_ahead_behind_many(&pairs);

        assert_eq!(batch.len(), pairs.len());
        for ((base, head), result) in pairs.iter().zip(batch) {
            assert_eq!(
                result.expect("batch ahead/behind"),
                repo.commits_ahead_behind(base, head)
                    .expect("single ahead/behind")
            );
        }
    }

    #[test]
    fn test_commit_info_clone() {
        let commit = CommitInfo {
            short_hash: "abc123".to_string(),
            message: "Test commit".to_string(),
        };
        let cloned = commit.clone();
        assert_eq!(cloned.short_hash, "abc123");
        assert_eq!(cloned.message, "Test commit");
    }

    #[test]
    fn test_commit_info_debug() {
        let commit = CommitInfo {
            short_hash: "abc123".to_string(),
            message: "Test commit".to_string(),
        };
        let debug_str = format!("{:?}", commit);
        assert!(debug_str.contains("abc123"));
        assert!(debug_str.contains("Test commit"));
    }

    #[test]
    fn test_delete_branch_non_force_allows_empty_branch_merged_into_parent() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();

        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);

        fs::write(path.join("README.md"), "# repo\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);

        run_git(path, &["checkout", "-b", "parent"]);
        fs::write(path.join("parent.txt"), "parent change\n").expect("write parent");
        run_git(path, &["add", "parent.txt"]);
        run_git(path, &["commit", "-m", "Parent commit"]);

        run_git(path, &["checkout", "-b", "child"]);
        run_git(path, &["checkout", "parent"]);

        let repo = GitRepo {
            repo: Repository::open(path).expect("open repo"),
        };

        crate::git::refs::write_metadata(
            &repo.repo,
            "child",
            r#"{"parentBranchName":"parent","parentBranchRevision":"ignored"}"#,
        )
        .expect("write metadata");

        repo.delete_branch("child", false)
            .expect("delete should succeed without force");
        assert!(repo.repo.find_branch("child", BranchType::Local).is_err());
    }

    #[test]
    fn derive_worktree_names_prefers_branch_leaf_for_duplicate_basenames() {
        let names = derive_worktree_names(&[
            WorktreeLabelCandidate {
                is_main: true,
                path: PathBuf::from("/tmp/repo"),
                basename: "main".to_string(),
                branch: Some("main".to_string()),
            },
            WorktreeLabelCandidate {
                is_main: false,
                path: PathBuf::from("/tmp/a/stax"),
                basename: "stax".to_string(),
                branch: Some("codex/fix-zsh".to_string()),
            },
            WorktreeLabelCandidate {
                is_main: false,
                path: PathBuf::from("/tmp/b/stax"),
                basename: "stax".to_string(),
                branch: Some("codex/docs".to_string()),
            },
        ]);

        assert_eq!(names, vec!["main", "fix-zsh", "docs"]);
    }

    #[test]
    fn derive_worktree_names_falls_back_to_path_suffix_for_detached_duplicates() {
        let names = derive_worktree_names(&[
            WorktreeLabelCandidate {
                is_main: true,
                path: PathBuf::from("/tmp/repo"),
                basename: "main".to_string(),
                branch: Some("main".to_string()),
            },
            WorktreeLabelCandidate {
                is_main: false,
                path: PathBuf::from("/tmp/00cb/stax"),
                basename: "stax".to_string(),
                branch: None,
            },
            WorktreeLabelCandidate {
                is_main: false,
                path: PathBuf::from("/tmp/073a/stax"),
                basename: "stax".to_string(),
                branch: None,
            },
        ]);

        assert_eq!(names, vec!["main", "00cb/stax", "073a/stax"]);
    }

    #[test]
    fn set_branch_upstream_configures_pull_target() {
        let remote_dir = TempDir::new().expect("tempdir");
        run_git(remote_dir.path(), &["init", "--bare", "-b", "main"]);

        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        run_git(
            path,
            &[
                "remote",
                "add",
                "origin",
                remote_dir.path().to_str().expect("utf8 path"),
            ],
        );
        run_git(path, &["push", "origin", "main"]);

        // Mirror how `stax branch track --all-prs` creates a local branch: a
        // refspec fetch from a remote that already has it, not `git branch`.
        run_git(path, &["switch", "-c", "copied"]);
        fs::write(path.join("copied.txt"), "copied\n").expect("write copied");
        run_git(path, &["add", "copied.txt"]);
        run_git(path, &["commit", "-m", "Copied commit"]);
        run_git(path, &["push", "origin", "copied"]);
        run_git(path, &["switch", "main"]);
        run_git(path, &["branch", "-D", "copied"]);
        run_git(path, &["fetch", "--no-tags", "origin", "copied:copied"]);

        let before = run_git_capture(
            path,
            &["config", "--local", "--get", "branch.copied.remote"],
        );
        assert!(
            before.trim().is_empty(),
            "upstream should be unset before configuring it"
        );

        let repo = GitRepo::open_from_path(path).expect("open repo");
        repo.set_branch_upstream("copied", "origin")
            .expect("set upstream");

        let remote_value = run_git_capture(
            path,
            &["config", "--local", "--get", "branch.copied.remote"],
        );
        assert_eq!(remote_value.trim(), "origin");
        let merge_value =
            run_git_capture(path, &["config", "--local", "--get", "branch.copied.merge"]);
        assert_eq!(merge_value.trim(), "refs/heads/copied");

        let upstream = run_git_capture(path, &["rev-parse", "--abbrev-ref", "copied@{upstream}"]);
        assert_eq!(upstream.trim(), "origin/copied");
    }

    #[test]
    fn set_branch_upstream_is_readable_by_branches_with_configured_upstream() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        run_git(path, &["branch", "copied"]);

        let repo = GitRepo::open_from_path(path).expect("open repo");
        repo.set_branch_upstream("copied", "origin")
            .expect("set upstream");

        let configured = repo
            .branches_with_configured_upstream()
            .expect("read configured upstreams");
        assert!(configured.contains("copied"));
    }

    #[test]
    fn branches_with_configured_upstream_is_empty_when_no_branch_config() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);

        let repo = GitRepo::open_from_path(path).expect("open repo");
        let configured = repo
            .branches_with_configured_upstream()
            .expect("no branch config should not be an error");
        assert!(configured.is_empty());
    }

    #[test]
    fn worktree_unlock_clears_lock_and_errors_when_not_locked() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        let wt_dir = TempDir::new().expect("tempdir");
        let wt_path = wt_dir.path().join("lane");
        let wt_str = wt_path.to_str().expect("utf8 path");
        run_git(path, &["worktree", "add", "-b", "lane", wt_str]);
        run_git(path, &["worktree", "lock", "--reason", "stuck", wt_str]);

        let repo = GitRepo::open_from_path(path).expect("open repo");
        let locked = repo
            .list_worktrees()
            .expect("list")
            .into_iter()
            .find(|wt| wt.branch.as_deref() == Some("lane"))
            .expect("lane worktree");
        assert!(locked.is_locked);

        repo.worktree_unlock(&locked.path).expect("unlock");
        let unlocked = repo
            .list_worktrees()
            .expect("list")
            .into_iter()
            .find(|wt| wt.branch.as_deref() == Some("lane"))
            .expect("lane worktree");
        assert!(!unlocked.is_locked);

        assert!(repo.worktree_unlock(&unlocked.path).is_err());
    }

    #[test]
    fn rebase_progress_reports_phases_before_replaying_commits() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        fs::write(path.join("README.md"), "base\n").expect("write readme");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Initial commit"]);
        run_git(path, &["checkout", "-b", "feature"]);
        fs::write(path.join("feature.txt"), "feature\n").expect("write feature");
        run_git(path, &["add", "feature.txt"]);
        run_git(path, &["commit", "-m", "Fix Kotlin compiler warnings"]);
        run_git(path, &["checkout", "main"]);
        fs::write(path.join("README.md"), "trunk\n").expect("move trunk");
        run_git(path, &["add", "README.md"]);
        run_git(path, &["commit", "-m", "Move trunk"]);

        let upstream = run_git_capture(path, &["rev-parse", "main~1"]);
        let repo = GitRepo::open_from_path(path).expect("open repo");
        let seen = std::sync::Mutex::new(Vec::new());
        repo.rebase_branch_onto_with_provenance_timing_reporting(
            "feature",
            "main",
            upstream.trim(),
            false,
            true,
            Some(&|message| {
                seen.lock().expect("progress log").push(message.to_string());
            }),
        )
        .expect("rebase feature onto main");

        let seen = seen.lock().expect("progress log");
        assert!(
            seen.iter().any(|message| message == "Preparing worktree"),
            "phases: {seen:?}"
        );
        assert!(
            seen.iter()
                .any(|message| message == "Checking if this branch is already merged"),
            "phases: {seen:?}"
        );
        assert!(
            seen.iter().any(|message| message == "Rebasing onto main"),
            "phases: {seen:?}"
        );
    }

    #[test]
    fn disk_patch_hits_recheck_positive_matches_and_invalidate_when_trunk_moves() {
        let dir = TempDir::new().unwrap();
        let path = dir.path();
        run_git(path, &["init", "-b", "main"]);
        run_git(path, &["config", "user.email", "test@example.com"]);
        run_git(path, &["config", "user.name", "Test User"]);
        run_git(path, &["commit", "--allow-empty", "-m", "base"]);
        run_git(path, &["branch", "base"]);
        fs::write(path.join("data"), "a line of text\n".repeat(6000)).unwrap();
        run_git(path, &["add", "data"]);
        run_git(path, &["commit", "-m", "large patch"]);
        let repo = GitRepo::open_from_path(path).unwrap();
        let range = "base..main";
        let fresh = repo.trunk_patches(path, range).unwrap();
        let mut cached = repo.trunk_patches(path, range).unwrap();
        assert!(cached.cached_range.is_some());
        assert_eq!(fresh.ids, cached.ids);
        // Simulate a plausible but incorrect positive from the cache.
        cached.ids.insert("bad".into());
        assert!(
            !cached
                .covers(&repo, path, &HashSet::from(["bad".into()]))
                .unwrap()
        );
        assert!(cached.covers(&repo, path, &fresh.ids).unwrap());
        fs::write(path.join("more"), "new\n").unwrap();
        run_git(path, &["add", "more"]);
        run_git(path, &["commit", "-m", "advance"]);
        let moved = repo.trunk_patches(path, range).unwrap();
        assert!(moved.cached_range.is_none());
        assert_eq!(moved.ids.len(), 2);
    }

    #[test]
    fn patch_ids_for_range_does_not_lazy_fetch_in_partial_clone() {
        let dir = TempDir::new().expect("tempdir");
        let origin = dir.path().join("origin.git");
        let seed = dir.path().join("seed");
        let clone = dir.path().join("clone");
        fs::create_dir_all(&seed).unwrap();
        run_git(&seed, &["init", "-b", "main"]);
        run_git(&seed, &["config", "user.email", "t@example.com"]);
        run_git(&seed, &["config", "user.name", "T"]);
        fs::write(seed.join("a.txt"), "one\n").unwrap();
        run_git(&seed, &["add", "."]);
        run_git(&seed, &["commit", "-m", "base"]);
        fs::write(seed.join("a.txt"), "two\n").unwrap();
        run_git(&seed, &["commit", "-am", "change"]);
        run_git(
            dir.path(),
            &[
                "clone",
                "--bare",
                seed.to_str().unwrap(),
                origin.to_str().unwrap(),
            ],
        );
        run_git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        run_git(
            &origin,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        run_git(
            dir.path(),
            &[
                "clone",
                "--filter=blob:none",
                "--no-checkout",
                &format!("file://{}", origin.display()),
                clone.to_str().unwrap(),
            ],
        );

        let repo = GitRepo::open_from_path(&clone).expect("open repo");
        // The blobs are not local, so this must fail fast instead of fetching them.
        assert!(repo.patch_ids_for_range(&clone, "HEAD~1..HEAD").is_err());
        let missing = run_git_capture(
            &clone,
            &["rev-list", "--objects", "--missing=print", "HEAD"],
        );
        assert!(
            missing.lines().any(|l| l.starts_with('?')),
            "blobs were fetched: {missing}"
        );
    }
}
