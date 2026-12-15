use crate::commands::generate;
use crate::commands::worktree::pool;
use crate::config::Config;
use crate::engine::BranchMetadata;
use crate::git::GitRepo;
use crate::git::repo::WorktreeInfo;
use crate::progress::LiveTimer;
use anyhow::{Context, Result, bail};
use colored::Colorize;
use dialoguer::{FuzzySelect, theme::ColorfulTheme};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const SHELL_PATH_PREFIX: &str = "STAX_SHELL_PATH=";
const SHELL_LAUNCH_PREFIX: &str = "STAX_SHELL_LAUNCH=";
const SHELL_MESSAGE_PREFIX: &str = "STAX_SHELL_MESSAGE=";
const DEFAULT_WORKTREE_ROOT_MARKER: &str = ".stax-repo-root";

/// Build a [`Command`] that runs a shell snippet on the current platform.
/// Uses `sh -c` on Unix and `cmd /C` on Windows.
pub(crate) fn platform_shell(command: &str) -> Command {
    if cfg!(target_os = "windows") {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        cmd
    }
}

const ADJECTIVES: &[&str] = &[
    "beaming", "bouncy", "brisk", "cheeky", "chirpy", "curious", "dapper", "fizzy", "fluffy",
    "giddy", "jolly", "lively", "loopy", "merry", "nimble", "peppy", "perky", "plucky", "puffy",
    "quirky", "snappy", "sparkly", "spicy", "spry", "sunny", "toasty", "wacky", "wiggly", "zesty",
    "zippy",
];

const NOUNS: &[&str] = &[
    "badger",
    "bagel",
    "banjo",
    "biscuit",
    "buffalo",
    "burrito",
    "capybara",
    "croissant",
    "dumpling",
    "falcon",
    "ferret",
    "gecko",
    "gherkin",
    "goblin",
    "kiwi",
    "lemur",
    "mango",
    "meerkat",
    "muffin",
    "narwhal",
    "otter",
    "pancake",
    "penguin",
    "pickle",
    "puffin",
    "raccoon",
    "scooter",
    "taco",
    "walrus",
    "waffle",
];

#[derive(Debug, Clone)]
pub struct WorktreeDetails {
    pub info: WorktreeInfo,
    pub branch_label: String,
    pub is_managed: bool,
    pub stack_parent: Option<String>,
    pub dirty: bool,
    pub rebase_in_progress: bool,
    pub merge_in_progress: bool,
    pub has_conflicts: bool,
    pub marker: Option<String>,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
}

pub fn worktree_removal_blockers(detail: &WorktreeDetails) -> Vec<&'static str> {
    let mut blockers = Vec::new();

    if detail.info.is_current {
        blockers.push("current");
    }
    if detail.info.is_locked {
        blockers.push("locked");
    }
    if detail.rebase_in_progress {
        blockers.push("rebase");
    }
    if detail.merge_in_progress {
        blockers.push("merge");
    }
    if detail.has_conflicts {
        blockers.push("conflicts");
    }
    if detail.dirty {
        blockers.push("dirty");
    }

    blockers
}

pub fn worktree_removal_blockers_for_cleanup(
    detail: &WorktreeDetails,
    force: bool,
) -> Vec<&'static str> {
    let mut blockers = worktree_removal_blockers(detail);
    if force {
        blockers.retain(|blocker| *blocker != "dirty");
    }
    blockers
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmuxSession {
    pub name: String,
    pub attached_clients: usize,
}

#[derive(Debug, Clone, Default)]
pub struct LaunchOptions {
    pub agent: Option<String>,
    pub model: Option<String>,
    pub run: Option<String>,
    pub tmux: bool,
    pub tmux_session: Option<String>,
    pub args: Vec<String>,
    pub yolo: bool,
    pub agent_args: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum LaunchSpec {
    Process {
        program: String,
        args: Vec<String>,
        display: String,
    },
    Shell {
        command: String,
        display: String,
    },
}

impl LaunchSpec {
    pub fn display(&self) -> &str {
        match self {
            Self::Process { display, .. } | Self::Shell { display, .. } => display,
        }
    }

    pub fn shell_command(&self) -> String {
        match self {
            Self::Process { program, args, .. } => {
                let mut parts = vec![shell_escape(program)];
                parts.extend(args.iter().map(|arg| shell_escape(arg)));
                parts.join(" ")
            }
            Self::Shell { command, .. } => command.clone(),
        }
    }

    pub fn execute_in(&self, cwd: &Path) -> Result<()> {
        match self {
            Self::Process { program, args, .. } => {
                let status = Command::new(program)
                    .args(args)
                    .current_dir(cwd)
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .status()
                    .with_context(|| format!("Failed to launch '{}'", program))?;
                if !status.success() {
                    bail!("'{}' exited with status {}", program, status);
                }
            }
            Self::Shell { command, .. } => {
                let status = platform_shell(command)
                    .current_dir(cwd)
                    .stdin(Stdio::inherit())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .status()
                    .with_context(|| format!("Failed to launch '{}'", command))?;
                if !status.success() {
                    bail!("Command exited with status {}", status);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExistingTmuxSessionBehavior {
    Attach,
    NewWindow,
}

pub fn managed_worktrees_dir(repo: &GitRepo, config: &Config) -> Result<PathBuf> {
    let configured = config.worktree.root_dir.trim();
    if configured.is_empty() {
        return default_managed_worktrees_dir(repo);
    }

    let expanded = expand_home_path(configured)?;
    if expanded.is_absolute() {
        Ok(expanded)
    } else {
        Ok(repo.main_repo_workdir()?.join(expanded))
    }
}

pub fn ensure_managed_worktrees_root(
    repo: &GitRepo,
    config: &Config,
    worktrees_dir: &Path,
) -> Result<()> {
    if !config.worktree.root_dir.trim().is_empty() {
        return Ok(());
    }

    let repo_id = canonical_repo_identity(repo)?;
    let marker_path = worktrees_dir.join(DEFAULT_WORKTREE_ROOT_MARKER);
    fs::write(marker_path, format!("{}\n", repo_id))?;
    Ok(())
}

pub fn ensure_gitignore(repo_root: &Path, worktrees_dir: &Path) -> Result<()> {
    let repo_root = fs::canonicalize(repo_root).with_context(|| {
        format!(
            "Failed to resolve repository root '{}'",
            repo_root.display()
        )
    })?;
    let worktrees_dir = fs::canonicalize(worktrees_dir).with_context(|| {
        format!(
            "Failed to resolve configured worktree root '{}'",
            worktrees_dir.display()
        )
    })?;

    if worktrees_dir == repo_root {
        bail!(
            "Worktree root cannot be the main repository directory '{}'. \
             Configure a subdirectory or an external directory instead.",
            repo_root.display()
        );
    }

    let Ok(relative_dir) = worktrees_dir.strip_prefix(&repo_root) else {
        return Ok(());
    };

    let gitignore = repo_root.join(".gitignore");
    let relative_dir = relative_dir
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    let entry = format!("{relative_dir}/");

    if gitignore.exists() {
        let content = fs::read_to_string(&gitignore)?;
        if content
            .lines()
            .any(|line| line.trim() == entry.trim_end_matches('/'))
            || content.lines().any(|line| line.trim() == entry)
        {
            return Ok(());
        }

        let updated = if content.ends_with('\n') {
            format!("{}{}\n", content, entry)
        } else {
            format!("{}\n{}\n", content, entry)
        };
        fs::write(&gitignore, updated)?;
    } else {
        fs::write(&gitignore, format!("{}\n", entry))?;
    }

    Ok(())
}

fn default_managed_worktrees_dir(repo: &GitRepo) -> Result<PathBuf> {
    let home =
        dirs::home_dir().context("Could not determine home directory for default worktree root")?;
    let base_dir = home.join(".stax").join("worktrees");
    let repo_root = repo.main_repo_workdir()?;
    let repo_name = repo_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "repo".to_string());
    let repo_id = canonical_repo_identity(repo)?;

    let primary = base_dir.join(&repo_name);
    if repo_dir_available_for(&primary, &repo_id)? {
        return Ok(primary);
    }

    let suffix = short_stable_hash(&repo_id);
    let hashed = base_dir.join(format!("{}-{}", repo_name, suffix));
    if repo_dir_available_for(&hashed, &repo_id)? {
        return Ok(hashed);
    }

    for attempt in 2..=100 {
        let candidate = base_dir.join(format!("{}-{}-{}", repo_name, suffix, attempt));
        if repo_dir_available_for(&candidate, &repo_id)? {
            return Ok(candidate);
        }
    }

    bail!(
        "Could not derive a unique default worktree directory under '{}'",
        base_dir.display()
    )
}

fn canonical_repo_identity(repo: &GitRepo) -> Result<String> {
    let repo_root = repo.main_repo_workdir()?;
    let canonical = fs::canonicalize(&repo_root).unwrap_or_else(|_| repo_root.to_path_buf());
    Ok(canonical.to_string_lossy().into_owned())
}

fn repo_dir_available_for(path: &Path, repo_id: &str) -> Result<bool> {
    if !path.exists() {
        return Ok(true);
    }

    let marker_path = path.join(DEFAULT_WORKTREE_ROOT_MARKER);
    if marker_path.exists() {
        let existing = fs::read_to_string(marker_path)?;
        return Ok(existing.trim() == repo_id);
    }

    let mut entries = fs::read_dir(path)?;
    Ok(entries.next().is_none())
}

fn short_stable_hash(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:04x}", hash & 0xffff)
}

fn expand_home_path(path: &str) -> Result<PathBuf> {
    if path == "~" {
        return dirs::home_dir().context("Could not determine home directory for '~' expansion");
    }

    if let Some(suffix) = path.strip_prefix("~/") {
        return Ok(dirs::home_dir()
            .context("Could not determine home directory for '~' expansion")?
            .join(suffix));
    }

    Ok(PathBuf::from(path))
}

pub fn default_create_base(repo: &GitRepo) -> Result<String> {
    if let Ok(current) = repo.current_branch()
        && BranchMetadata::read(repo.inner(), &current)?.is_some()
    {
        return Ok(current);
    }

    repo.trunk_branch()
}

pub fn pick_branch_interactively(repo: &GitRepo) -> Result<String> {
    let branches = repo.list_branches()?;
    if branches.is_empty() {
        bail!("No local branches found.");
    }

    let current = repo.current_branch().unwrap_or_default();
    let default_idx = branches.iter().position(|b| b == &current).unwrap_or(0);
    let selection = FuzzySelect::with_theme(&ColorfulTheme::default())
        .with_prompt("Select branch for worktree")
        .items(&branches)
        .default(default_idx)
        .interact()?;

    Ok(branches[selection].clone())
}

pub fn pick_worktree_interactively(repo: &GitRepo) -> Result<WorktreeInfo> {
    let worktrees = repo.list_worktrees()?;
    if worktrees.is_empty() {
        bail!("No worktrees found.");
    }

    let items = worktree_picker_items(&worktrees);
    let default_idx = worktrees.iter().position(|wt| wt.is_current).unwrap_or(0);
    let selection = FuzzySelect::with_theme(&ColorfulTheme::default())
        .with_prompt("Select worktree")
        .items(&items)
        .default(default_idx)
        .interact()?;

    Ok(worktrees[selection].clone())
}

fn worktree_picker_items(worktrees: &[WorktreeInfo]) -> Vec<String> {
    use console::{Alignment, measure_text_width, pad_str};

    fn branch(wt: &WorktreeInfo) -> &str {
        wt.branch.as_deref().unwrap_or("(detached)")
    }

    let (name_width, branch_width) = worktrees.iter().fold((18, 28), |(name, label), wt| {
        (
            name.max(measure_text_width(&wt.name)),
            label.max(measure_text_width(branch(wt))),
        )
    });
    worktrees
        .iter()
        .map(|wt| {
            format!(
                "{} {} {} {}",
                if wt.is_current { "*" } else { " " },
                pad_str(&wt.name, name_width, Alignment::Left, None),
                pad_str(branch(wt), branch_width, Alignment::Left, None),
                wt.path.display()
            )
        })
        .collect()
}

pub fn find_worktree(repo: &GitRepo, name: &str) -> Result<Option<WorktreeInfo>> {
    let matches: Vec<WorktreeInfo> = repo
        .list_worktrees()?
        .into_iter()
        .filter(|wt| worktree_matches(wt, name))
        .collect();

    match matches.len() {
        0 => Ok(None),
        1 => Ok(matches.into_iter().next()),
        _ => {
            let labels = matches
                .iter()
                .map(|wt| {
                    wt.branch
                        .clone()
                        .unwrap_or_else(|| wt.path.display().to_string())
                })
                .collect::<Vec<_>>()
                .join(", ");
            bail!("Multiple worktrees match '{}': {}", name, labels);
        }
    }
}

pub fn find_current_worktree(repo: &GitRepo) -> Result<WorktreeInfo> {
    repo.list_worktrees()?
        .into_iter()
        .find(|wt| wt.is_current)
        .context("Could not determine the current worktree")
}

pub fn worktree_matches(worktree: &WorktreeInfo, name: &str) -> bool {
    // canonicalize resolves relative paths too (`st wt rm ./feature`).
    let path_match = std::fs::canonicalize(name)
        .map(|path| path == worktree.path)
        .unwrap_or(false);

    path_match
        || worktree.name == name
        || worktree.branch.as_deref() == Some(name)
        || worktree
            .branch
            .as_deref()
            .map(|branch: &str| branch.ends_with(&format!("/{}", name)))
            .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedBranchSource {
    Local,
    Remote { remote_ref: String },
    New,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBranchName {
    pub name: String,
    pub source: ResolvedBranchSource,
}

impl ResolvedBranchName {
    pub fn is_existing(&self) -> bool {
        matches!(
            self.source,
            ResolvedBranchSource::Local | ResolvedBranchSource::Remote { .. }
        )
    }

    pub fn needs_base_branch(&self) -> bool {
        matches!(self.source, ResolvedBranchSource::New)
    }

    pub fn source_label(&self, repo: &GitRepo, base_branch: Option<&str>) -> String {
        if let Some(base_branch) = base_branch {
            return if repo.has_remote(base_branch) {
                format!("origin/{}", base_branch)
            } else {
                base_branch.to_string()
            };
        }

        match &self.source {
            ResolvedBranchSource::Remote { remote_ref } => remote_ref.clone(),
            ResolvedBranchSource::Local | ResolvedBranchSource::New => self.name.clone(),
        }
    }
}

pub fn resolve_branch_name(
    repo: &GitRepo,
    config: &Config,
    input: &str,
) -> Result<ResolvedBranchName> {
    let branches = repo.list_branches()?;

    if let Some(branch) = branches.iter().find(|branch| branch.as_str() == input) {
        return Ok(ResolvedBranchName {
            name: branch.clone(),
            source: ResolvedBranchSource::Local,
        });
    }

    let suffix_matches: Vec<String> = branches
        .iter()
        .filter(|branch| branch.ends_with(&format!("/{}", input)))
        .cloned()
        .collect();
    if suffix_matches.len() > 1 {
        bail!(
            "Multiple branches match '{}': {}",
            input,
            suffix_matches.join(", ")
        );
    }
    if suffix_matches.len() == 1 {
        return Ok(ResolvedBranchName {
            name: suffix_matches[0].clone(),
            source: ResolvedBranchSource::Local,
        });
    }

    let remote_name = config.remote_name();
    let remote_prefix = format!("{}/", remote_name);
    let mut remote_branches: Vec<String> = repo
        .remote_branch_names(remote_name)?
        .into_iter()
        .filter(|branch| branch != "HEAD")
        .collect();
    remote_branches.sort();

    if let Some(remote_branch) = input.strip_prefix(&remote_prefix) {
        if remote_branch.is_empty() {
            bail!("Remote branch name cannot be empty.");
        }

        if branches.iter().any(|branch| branch == remote_branch) {
            return Ok(ResolvedBranchName {
                name: remote_branch.to_string(),
                source: ResolvedBranchSource::Local,
            });
        }

        if remote_branches
            .iter()
            .any(|branch| branch.as_str() == remote_branch)
        {
            return Ok(ResolvedBranchName {
                name: remote_branch.to_string(),
                source: ResolvedBranchSource::Remote {
                    remote_ref: input.to_string(),
                },
            });
        }

        bail!("Remote branch '{}' not found.", input);
    }

    if remote_branches
        .iter()
        .any(|branch| branch.as_str() == input)
    {
        return Ok(ResolvedBranchName {
            name: input.to_string(),
            source: ResolvedBranchSource::Remote {
                remote_ref: format!("{}{}", remote_prefix, input),
            },
        });
    }

    let remote_suffix_matches: Vec<String> = remote_branches
        .iter()
        .filter(|branch| branch.ends_with(&format!("/{}", input)))
        .cloned()
        .collect();
    if remote_suffix_matches.len() == 1 {
        let branch = remote_suffix_matches[0].clone();
        return Ok(ResolvedBranchName {
            name: branch.clone(),
            source: ResolvedBranchSource::Remote {
                remote_ref: format!("{}{}", remote_prefix, branch),
            },
        });
    }
    if remote_suffix_matches.len() > 1 {
        let matches = remote_suffix_matches
            .iter()
            .map(|branch| format!("{}{}", remote_prefix, branch))
            .collect::<Vec<_>>()
            .join(", ");
        bail!("Multiple remote branches match '{}': {}", input, matches);
    }

    let formatted = config.format_branch_name(input);
    let exists = branches.iter().any(|branch| branch == &formatted);
    if exists {
        return Ok(ResolvedBranchName {
            name: formatted,
            source: ResolvedBranchSource::Local,
        });
    }

    if remote_branches
        .iter()
        .any(|branch| branch.as_str() == formatted)
    {
        return Ok(ResolvedBranchName {
            name: formatted.clone(),
            source: ResolvedBranchSource::Remote {
                remote_ref: format!("{}{}", remote_prefix, formatted),
            },
        });
    }

    Ok(ResolvedBranchName {
        name: formatted,
        source: ResolvedBranchSource::New,
    })
}

pub fn create_worktree_for_resolved_branch(
    repo: &GitRepo,
    resolved_branch: &ResolvedBranchName,
    worktree_path: &Path,
    base_branch: Option<&str>,
) -> Result<()> {
    match &resolved_branch.source {
        ResolvedBranchSource::Local => {
            repo.worktree_create(&resolved_branch.name, worktree_path)?;
        }
        ResolvedBranchSource::Remote { remote_ref } => {
            repo.worktree_create_tracking_branch(&resolved_branch.name, worktree_path, remote_ref)?;
        }
        ResolvedBranchSource::New => {
            let from_branch = base_branch.context("Base branch is required for a new branch")?;
            repo.worktree_create_new_branch(&resolved_branch.name, worktree_path, from_branch)?;
            let parent_rev = repo.branch_commit(from_branch)?;
            let meta = BranchMetadata::new(from_branch, &parent_rev);
            meta.write(repo.inner(), &resolved_branch.name)?;
        }
    }

    Ok(())
}

pub fn derive_unique_worktree_name(repo: &GitRepo, branch: &str) -> Result<String> {
    let existing_names: HashSet<String> = repo
        .list_worktrees()?
        .into_iter()
        .map(|wt| wt.name)
        .collect();

    let segments: Vec<&str> = branch.split('/').collect();
    for start in (0..segments.len()).rev() {
        let candidate = segments[start..].join("-");
        if !existing_names.contains(&candidate) {
            return Ok(candidate);
        }
    }

    let full = branch.replace('/', "-");
    if !existing_names.contains(&full) {
        return Ok(full);
    }

    for i in 2..=99_u32 {
        let candidate = format!("{}-{}", full, i);
        if !existing_names.contains(&candidate) {
            return Ok(candidate);
        }
    }

    bail!("Could not derive a unique worktree name for '{}'", branch)
}

pub fn generate_random_lane_slug(repo: &GitRepo, config: &Config) -> Result<String> {
    let existing_names: HashSet<String> = repo
        .list_worktrees()?
        .into_iter()
        .map(|wt| wt.name)
        .collect();
    let existing_branches: HashSet<String> = repo.list_branches()?.into_iter().collect();

    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
        ^ u64::from(std::process::id());

    for attempt in 0..256_u64 {
        let adjective = ADJECTIVES[((seed.wrapping_add(attempt * 17)) as usize) % ADJECTIVES.len()];
        let noun =
            NOUNS[((seed.wrapping_mul(3).wrapping_add(attempt * 31)) as usize) % NOUNS.len()];
        let slug = format!("{}-{}", adjective, noun);
        let branch_name = config.format_branch_name(&slug);
        if !existing_names.contains(&slug) && !existing_branches.contains(&branch_name) {
            return Ok(slug);
        }
    }

    for suffix in 2..=999_u32 {
        let slug = format!("{}-{}-{}", ADJECTIVES[0], NOUNS[0], suffix);
        let branch_name = config.format_branch_name(&slug);
        if !existing_names.contains(&slug) && !existing_branches.contains(&branch_name) {
            return Ok(slug);
        }
    }

    bail!("Could not generate a unique random worktree name");
}

pub fn compute_worktree_details(repo: &GitRepo, worktree: WorktreeInfo) -> Result<WorktreeDetails> {
    let branch_label = worktree
        .branch
        .clone()
        .unwrap_or_else(|| "(detached)".to_string());

    let (is_managed, stack_parent, marker, ahead, behind) =
        if let Some(branch) = worktree.branch.as_deref() {
            let meta = BranchMetadata::read(repo.inner(), branch)?;
            let parent = meta.as_ref().map(|m| m.parent_branch_name.clone());
            let marker = repo.worktree_marker(branch);
            let fallback_trunk = repo.trunk_branch().ok();
            let diff_base = parent.as_deref().or(fallback_trunk.as_deref());
            let diff_pair = diff_base.and_then(|base| repo.commits_ahead_behind(base, branch).ok());

            (
                meta.is_some(),
                parent,
                marker,
                diff_pair.map(|(ahead, _)| ahead),
                diff_pair.map(|(_, behind)| behind),
            )
        } else {
            (false, None, None, None, None)
        };

    let path_available = worktree.path.exists() && !worktree.is_prunable;
    let dirty = if path_available {
        repo.is_dirty_at(&worktree.path)?
    } else {
        false
    };
    let rebase_in_progress = if path_available {
        repo.rebase_in_progress_in(&worktree.path)?
    } else {
        false
    };
    let merge_in_progress = if path_available {
        repo.merge_in_progress_in(&worktree.path)?
    } else {
        false
    };
    let has_conflicts = if path_available {
        repo.has_conflicts_in(&worktree.path)?
    } else {
        false
    };

    Ok(WorktreeDetails {
        dirty,
        rebase_in_progress,
        merge_in_progress,
        has_conflicts,
        info: worktree,
        branch_label,
        is_managed,
        stack_parent,
        marker,
        ahead,
        behind,
    })
}

pub fn build_launch_spec(
    _config: &Config,
    options: &LaunchOptions,
    default_tmux_session: &str,
) -> Result<Option<LaunchSpec>> {
    if options.agent.is_some() && options.run.is_some() {
        bail!("--agent and --run cannot be used together");
    }
    if options.model.is_some() && options.agent.is_none() {
        bail!("--model requires --agent");
    }
    if options.tmux_session.is_some() && !options.tmux {
        bail!("--tmux-session requires --tmux");
    }
    if options.yolo && options.agent.is_none() {
        bail!("--yolo requires --agent");
    }
    if !options.agent_args.is_empty() && options.agent.is_none() {
        bail!("--agent-arg requires --agent");
    }

    let base_launch = if let Some(agent) = options.agent.as_deref() {
        Some(build_agent_launch_spec_with_options(
            agent,
            options.model.clone(),
            options.args.clone(),
            options.yolo,
            &options.agent_args,
        )?)
    } else if let Some(command) = options.run.as_deref() {
        let full_command = if options.args.is_empty() {
            command.to_string()
        } else {
            let args = options
                .args
                .iter()
                .map(|arg| shell_escape(arg))
                .collect::<Vec<_>>()
                .join(" ");
            format!("{} {}", command, args)
        };
        Some(LaunchSpec::Shell {
            command: full_command.clone(),
            display: full_command,
        })
    } else {
        None
    };

    if options.tmux {
        ensure_tmux_available()?;
        let session = options
            .tmux_session
            .as_deref()
            .unwrap_or(default_tmux_session);
        return Ok(Some(build_tmux_launch_spec(
            session,
            base_launch.as_ref(),
            ExistingTmuxSessionBehavior::Attach,
        )?));
    }

    Ok(base_launch)
}

/// Return the per-agent flag that auto-accepts permission prompts.
///
/// Returns `None` for agents where stax has not verified a supported yolo flag.
/// Note on opencode: `--dangerously-skip-permissions` is documented for
/// `opencode run`, but stax launches the top-level `opencode` command. Until
/// that invocation path is updated (or we confirm the flag is accepted on the
/// top-level CLI), treat opencode yolo as unsupported.
///
/// Note on pi: permission bypass is provided by opt-in permission-mode
/// extensions (configured via mode cycling / settings), not a stable core CLI
/// flag, so there is no universal yolo flag to inject; treat pi yolo as
/// unsupported and let users pass a flag manually via `--agent-arg`.
pub fn yolo_flag_for_agent(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("--dangerously-skip-permissions"),
        "codex" => Some("--dangerously-bypass-approvals-and-sandbox"),
        "gemini" => Some("--yolo"),
        "hermes" => Some("--yolo"),
        // "opencode" and "pi" intentionally unsupported; see function-level
        // docstring.
        _ => None,
    }
}

pub fn build_agent_launch_spec_with_options(
    agent: &str,
    model: Option<String>,
    passthrough_args: Vec<String>,
    yolo: bool,
    extra_agent_args: &[String],
) -> Result<LaunchSpec> {
    generate::validate_agent_name(agent)?;
    let model = model.filter(|value| !value.trim().is_empty());

    let mut args = Vec::new();
    let mut positional_args = passthrough_args;
    match agent {
        "claude" | "codex" | "opencode" | "pi" => {
            if let Some(ref model) = model {
                args.extend(["--model".to_string(), model.clone()]);
            }
        }
        "gemini" => {
            if let Some(ref model) = model {
                args.extend(["-m".to_string(), model.clone()]);
            }
        }
        // Hermes has no bare positional-prompt mode: a bare word would be parsed
        // as a subcommand. `-z/--oneshot` is the documented script/pipe entry
        // point and takes the prompt as its value, so the prompt (the first
        // passthrough arg) is moved into `-z` and the remainder stays positional.
        "hermes" => {
            if let Some(ref model) = model {
                args.extend(["-m".to_string(), model.clone()]);
            }
            if let Some((prompt, rest)) = positional_args.split_first() {
                args.push("-z".to_string());
                args.push(prompt.clone());
                positional_args = rest.to_vec();
            }
        }
        _ => bail!("Unsupported AI agent: {}", agent),
    }

    // Inject the per-agent permission-bypass flag before any user-supplied args.
    if yolo {
        match yolo_flag_for_agent(agent) {
            Some(flag) => args.push(flag.to_string()),
            None => bail!(
                "--yolo is not supported for agent '{}'. \
                 Use --agent-arg to pass a bypass flag manually.",
                agent
            ),
        }
    }

    // Raw agent passthrough (--agent-arg) flags come before the prompt so agents
    // that treat trailing positional args as the prompt still work.
    args.extend(extra_agent_args.iter().cloned());

    args.extend(positional_args);

    let display = if let Some(model) = model {
        format!("{} ({})", agent, model)
    } else {
        agent.to_string()
    };

    Ok(LaunchSpec::Process {
        program: agent.to_string(),
        args,
        display,
    })
}

pub fn default_tmux_session_name(value: &str) -> Result<String> {
    let session = sanitize_tmux_session_name(value);
    if session.is_empty() {
        bail!("Could not derive a valid tmux session name");
    }
    Ok(session)
}

pub fn list_tmux_sessions() -> Result<Vec<TmuxSession>> {
    ensure_tmux_available()?;

    let output = Command::new("tmux")
        .args([
            "list-sessions",
            "-F",
            "#{session_name}\t#{session_attached}",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .context("Failed to list tmux sessions")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if is_tmux_no_server_error(&stderr) {
            return Ok(Vec::new());
        }
        bail!("tmux list-sessions failed: {}", stderr.trim());
    }

    parse_tmux_sessions_output(&String::from_utf8_lossy(&output.stdout))
}

fn is_tmux_no_server_error(stderr: &str) -> bool {
    stderr.contains("no server running")
        || stderr.contains("failed to connect to server")
        || (stderr.contains("error connecting to") && stderr.contains("No such file or directory"))
}

pub fn emit_shell_payload(path: &Path, launch: Option<&LaunchSpec>) {
    println!("{}{}", SHELL_PATH_PREFIX, path.display());
    if let Some(launch) = launch {
        println!("{}{}", SHELL_LAUNCH_PREFIX, launch.shell_command());
    }
}

pub fn emit_shell_message(message: &str) {
    println!("{}{}", SHELL_MESSAGE_PREFIX, message);
}

pub fn status_labels(details: &WorktreeDetails) -> Vec<String> {
    let mut labels = Vec::new();

    if details.info.branch.is_none() {
        labels.push("detached".to_string());
    }
    if details.is_managed {
        labels.push("managed".to_string());
    }
    if details.dirty {
        labels.push("dirty".to_string());
    }
    if details.rebase_in_progress {
        labels.push("rebase".to_string());
    }
    if details.merge_in_progress {
        labels.push("merge".to_string());
    }
    if details.has_conflicts {
        labels.push("conflicts".to_string());
    }
    if details.info.is_locked {
        labels.push("locked".to_string());
    }
    if details.info.is_prunable {
        labels.push("prunable".to_string());
    }
    if let Some(marker) = &details.marker {
        labels.push(format!("marker:{}", marker));
    }

    if labels.is_empty() {
        labels.push("clean".to_string());
    }

    labels
}

pub fn worktree_to_json(details: &WorktreeDetails) -> Value {
    json!({
        "name": details.info.name,
        "branch": details.info.branch,
        "branch_label": details.branch_label,
        "path": details.info.path,
        "is_current": details.info.is_current,
        "is_main": details.info.is_main,
        "is_detached": details.info.branch.is_none(),
        "is_managed": details.is_managed,
        "dirty": details.dirty,
        "rebase_in_progress": details.rebase_in_progress,
        "merge_in_progress": details.merge_in_progress,
        "has_conflicts": details.has_conflicts,
        "is_locked": details.info.is_locked,
        "lock_reason": details.info.lock_reason,
        "is_prunable": details.info.is_prunable,
        "prunable_reason": details.info.prunable_reason,
        "marker": details.marker,
        "stack_parent": details.stack_parent,
        "ahead": details.ahead,
        "behind": details.behind,
        "status": status_labels(details),
    })
}

pub fn run_blocking_hook(command: Option<&str>, cwd: &Path, label: &str) -> Result<()> {
    let Some(command) = command.filter(|cmd| !cmd.trim().is_empty()) else {
        return Ok(());
    };

    let status = platform_shell(command)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .with_context(|| format!("Failed to run {} hook", label))?;

    if !status.success() {
        bail!("{} hook failed with status {}", label, status);
    }

    Ok(())
}

pub fn spawn_background_hook(command: Option<&str>, cwd: &Path, label: &str) -> Result<()> {
    let Some(command) = command.filter(|cmd| !cmd.trim().is_empty()) else {
        return Ok(());
    };

    platform_shell(command)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Failed to start {} hook", label))?;

    Ok(())
}

/// Run the standard post-create setup for a freshly created worktree: run the
/// `post_create` (blocking) and `post_start` (background) hooks. Skipped
/// entirely when `no_verify` is set.
pub fn run_post_create_setup(
    config: &Config,
    _main_workdir: &Path,
    worktree_path: &Path,
    no_verify: bool,
) -> Result<()> {
    if no_verify {
        return Ok(());
    }

    run_blocking_hook(
        config.worktree.hooks.post_create.as_deref(),
        worktree_path,
        "post_create",
    )?;
    spawn_background_hook(
        config.worktree.hooks.post_start.as_deref(),
        worktree_path,
        "post_start",
    )?;

    Ok(())
}

/// Run the configured `worktree.reconcile` command inside `cwd` to re-sync
/// dependencies for a recycled warm slot. Non-fatal: a missing command is a
/// no-op and a failing command only warns, so adoption never fails because a
/// dependency re-sync failed.
pub fn run_reconcile_hook(config: &Config, cwd: &Path) -> Result<()> {
    let Some(command) = config
        .worktree
        .reconcile
        .as_deref()
        .filter(|cmd| !cmd.trim().is_empty())
    else {
        return Ok(());
    };

    let timer = LiveTimer::new("Reconciling dependencies...");
    let status = platform_shell(command)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();

    match status {
        Ok(status) if status.success() => timer.finish_ok("done"),
        Ok(status) => {
            timer.finish_ok("done");
            eprintln!(
                "{}",
                format!("Warning: reconcile hook exited with status {}", status).yellow()
            );
        }
        Err(error) => {
            timer.finish_ok("done");
            eprintln!(
                "{}",
                format!("Warning: could not run reconcile hook: {}", error).yellow()
            );
        }
    }

    Ok(())
}

/// Outcome of resolving a worktree directory for a new lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdoptOutcome {
    /// An idle warm slot at this path was recycled.
    Adopted(PathBuf),
    /// A fresh worktree was created cold at this path.
    Cold(PathBuf),
}

impl AdoptOutcome {
    pub fn path(&self) -> &Path {
        match self {
            Self::Adopted(path) | Self::Cold(path) => path.as_path(),
        }
    }
}

/// Materialize a worktree for `resolved_branch`. When `worktree.reuse_slots` is
/// enabled and an idle warm slot is available, adopt it (switch to the fresh
/// lane branch, reset to base, clean untracked files but keep gitignored deps,
/// run the reconcile hook) and record the new branch in the manifest. Otherwise
/// fall back to a cold `git worktree add` at `cold_path`.
pub fn adopt_or_create_worktree(
    repo: &GitRepo,
    config: &Config,
    resolved_branch: &ResolvedBranchName,
    cold_path: &Path,
    base_branch: Option<&str>,
    worktrees_dir: &Path,
) -> Result<AdoptOutcome> {
    if config.worktree.reuse_slots
        && let Some(slot) = pool::acquire_idle_slot(worktrees_dir)?
    {
        if slot.path.exists() {
            match adopt_slot(repo, config, resolved_branch, &slot.path, base_branch) {
                Ok(()) => {
                    pool::with_lock(worktrees_dir, |pool| {
                        pool.remove_path(&slot.path);
                        Ok(())
                    })?;
                    return Ok(AdoptOutcome::Adopted(slot.path.clone()));
                }
                Err(error) => {
                    eprintln!(
                        "{}",
                        format!(
                            "Warning: could not adopt warm slot '{}': {}. Falling back to a cold worktree.",
                            slot.path.display(),
                            error
                        )
                        .yellow()
                    );
                    // Drop the unusable slot from the manifest so it isn't
                    // handed out again.
                    pool::with_lock(worktrees_dir, |pool| {
                        pool.remove_path(&slot.path);
                        Ok(())
                    })?;
                }
            }
        } else {
            // Slot directory vanished from disk; forget it.
            pool::with_lock(worktrees_dir, |pool| {
                pool.remove_path(&slot.path);
                Ok(())
            })?;
        }
    }

    let timer = LiveTimer::new("Creating worktree...");
    create_worktree_for_resolved_branch(repo, resolved_branch, cold_path, base_branch)?;
    timer.finish_ok("done");
    Ok(AdoptOutcome::Cold(cold_path.to_path_buf()))
}

/// Recycle an existing (parked) slot directory into a worktree for
/// `resolved_branch`. Switches the slot to the lane branch, resets it hard onto
/// the base, removes untracked files (keeping gitignored deps), and runs the
/// non-fatal reconcile hook.
fn adopt_slot(
    repo: &GitRepo,
    config: &Config,
    resolved_branch: &ResolvedBranchName,
    slot_path: &Path,
    base_branch: Option<&str>,
) -> Result<()> {
    let timer = LiveTimer::new("Adopting warm worktree...");
    match &resolved_branch.source {
        ResolvedBranchSource::New => {
            let from_branch = base_branch.context("Base branch is required for a new branch")?;
            repo.switch_new_branch_in(slot_path, &resolved_branch.name, from_branch)?;
            repo.git_clean_fd(slot_path)?;
            let parent_rev = repo.branch_commit(from_branch)?;
            let meta = BranchMetadata::new(from_branch, &parent_rev);
            meta.write(repo.inner(), &resolved_branch.name)?;
        }
        ResolvedBranchSource::Local | ResolvedBranchSource::Remote { .. } => {
            repo.switch_branch_in(slot_path, &resolved_branch.name)?;
            repo.git_clean_fd(slot_path)?;
        }
    }
    timer.finish_ok("done");

    run_reconcile_hook(config, slot_path)?;
    Ok(())
}

pub fn format_create_message(
    repo_name: &str,
    worktree_name: &str,
    branch_name: &str,
    from: &str,
    existing_branch: bool,
) {
    eprintln!(
        "{} {} {} {}",
        "You're in a new copy of".bold(),
        repo_name.cyan().bold(),
        "called".bold(),
        worktree_name.yellow().bold()
    );
    if existing_branch {
        eprintln!(
            "  {} {}",
            "Checked out existing branch".dimmed(),
            branch_name.blue()
        );
    } else {
        eprintln!(
            "  {} {} {} {}",
            "Branched".dimmed(),
            branch_name.blue(),
            "from".dimmed(),
            from.dimmed()
        );
    }
}

pub fn format_go_message(worktree: &WorktreeInfo) {
    eprintln!(
        "{}  worktree '{}' ({})",
        "Opening".green().bold(),
        worktree.name.cyan(),
        worktree.branch.as_deref().unwrap_or("(detached)").dimmed()
    );
    eprintln!("  Path:   {}", worktree.path.display().to_string().dimmed());
}

pub fn shell_escape(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }

    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '='))
    {
        return value.to_string();
    }

    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn ensure_tmux_available() -> Result<()> {
    let status = Command::new("tmux")
        .arg("-V")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    match status {
        Ok(status) if status.success() => Ok(()),
        _ => bail!("tmux is not installed or not available on PATH"),
    }
}

pub fn build_tmux_launch_spec(
    session_name: &str,
    inner: Option<&LaunchSpec>,
    existing_behavior: ExistingTmuxSessionBehavior,
) -> Result<LaunchSpec> {
    let session = default_tmux_session_name(session_name)?;

    let session_escaped = shell_escape(&session);

    // Inside tmux: open a new window in the CURRENT session instead of
    // creating a separate session and switching to it.  switch-client moves
    // the entire tmux client to a different session; when the user later
    // detaches, the client exits and the terminal closes.  A new window
    // keeps the user in their existing session so detach behaves normally.
    let in_tmux_cmd = if let Some(inner) = inner {
        format!(
            "tmux new-window -n {session} -c \"$PWD\" sh -c {command}",
            session = session_escaped,
            command = shell_escape(&inner.shell_command())
        )
    } else {
        format!(
            "tmux new-window -n {session} -c \"$PWD\"",
            session = session_escaped
        )
    };

    // Outside tmux: create a brand-new foreground session (creates + attaches).
    let new_session_cmd = if let Some(inner) = inner {
        format!(
            "tmux new-session -c \"$PWD\" -s {session} sh -c {command}",
            session = session_escaped,
            command = shell_escape(&inner.shell_command())
        )
    } else {
        format!("tmux new-session -c \"$PWD\" -s {}", session_escaped)
    };

    // Outside tmux, session already exists and caller wants a new window in it.
    let new_window_in_session_cmd =
        if matches!(existing_behavior, ExistingTmuxSessionBehavior::NewWindow) {
            inner.map(|inner| {
                format!(
                    "tmux new-window -t {session} -c \"$PWD\" sh -c {command}",
                    session = session_escaped,
                    command = shell_escape(&inner.shell_command())
                )
            })
        } else {
            None
        };

    let command = if let Some(new_window) = new_window_in_session_cmd {
        format!(
            "if [ -n \"${{TMUX:-}}\" ]; then \
                {in_tmux}; \
            elif tmux has-session -t {session} 2>/dev/null; then \
                {new_window} || exit $?; \
                tmux attach-session -t {session}; \
            else \
                {new_attached}; \
            fi",
            in_tmux = in_tmux_cmd,
            session = session_escaped,
            new_window = new_window,
            new_attached = new_session_cmd,
        )
    } else {
        format!(
            "if [ -n \"${{TMUX:-}}\" ]; then \
                {in_tmux}; \
            elif tmux has-session -t {session} 2>/dev/null; then \
                tmux attach-session -t {session}; \
            else \
                {new_attached}; \
            fi",
            in_tmux = in_tmux_cmd,
            session = session_escaped,
            new_attached = new_session_cmd,
        )
    };

    let display = if let Some(inner) = inner {
        format!("tmux:{} -> {}", session, inner.display())
    } else {
        format!("tmux:{}", session)
    };

    Ok(LaunchSpec::Shell { command, display })
}

fn sanitize_tmux_session_name(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':') {
                ch
            } else {
                '-'
            }
        })
        .collect();

    sanitized
        .trim_matches('-')
        .trim_matches(':')
        .trim_matches('_')
        .to_string()
}

fn parse_tmux_sessions_output(output: &str) -> Result<Vec<TmuxSession>> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (name, attached) = line
                .split_once('\t')
                .context("Unexpected tmux list-sessions output")?;
            Ok(TmuxSession {
                name: name.to_string(),
                attached_clients: attached.parse::<usize>().unwrap_or(0),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ExistingTmuxSessionBehavior, LaunchOptions, LaunchSpec, WorktreeDetails,
        build_agent_launch_spec_with_options, build_launch_spec, build_tmux_launch_spec,
        default_tmux_session_name, is_tmux_no_server_error, parse_tmux_sessions_output,
        worktree_removal_blockers_for_cleanup, yolo_flag_for_agent,
    };
    use crate::config::Config;
    use crate::git::repo::WorktreeInfo;
    use std::path::PathBuf;

    fn sample_worktree_details() -> WorktreeDetails {
        WorktreeDetails {
            info: WorktreeInfo {
                name: "lane-a".to_string(),
                path: PathBuf::from("/tmp/lane-a"),
                branch: Some("feature-a".to_string()),
                is_main: false,
                is_current: false,
                is_locked: false,
                lock_reason: None,
                is_prunable: false,
                prunable_reason: None,
            },
            branch_label: "feature-a".to_string(),
            is_managed: true,
            stack_parent: None,
            dirty: true,
            rebase_in_progress: false,
            merge_in_progress: false,
            has_conflicts: false,
            marker: None,
            ahead: None,
            behind: None,
        }
    }

    #[test]
    fn worktree_picker_aligns_long_and_wide_columns() {
        let mut current = sample_worktree_details().info;
        current.name = "really-long-feature-3".into();
        current.is_current = true;
        let mut wide = sample_worktree_details().info;
        wide.name = "開発".into();
        wide.branch = Some("team/長い-branch-name-beyond-28-columns".into());
        let mut detached = sample_worktree_details().info;
        detached.branch = None;

        let rows = super::worktree_picker_items(&[current, wide, detached]);
        assert!(rows[0].starts_with("* really-long-feature-3 feature-a"));
        let column =
            |row: &str, value: &str| console::measure_text_width(row.split_once(value).unwrap().0);
        let branch = column(&rows[0], "feature-a");
        assert_eq!(column(&rows[1], "team/"), branch);
        assert_eq!(column(&rows[2], "(detached)"), branch);
        let path = column(&rows[0], "/tmp/lane-a");
        assert_eq!(column(&rows[1], "/tmp/lane-a"), path);
        assert_eq!(column(&rows[2], "/tmp/lane-a"), path);
    }

    #[test]
    fn default_tmux_session_name_sanitizes_invalid_chars() {
        let session = default_tmux_session_name("review pass/main").expect("session name");
        assert_eq!(session, "review-pass-main");
    }

    #[test]
    fn parse_tmux_sessions_output_parses_attached_counts() {
        let sessions = parse_tmux_sessions_output("lane-a\t0\nlane-b\t2\n").expect("sessions");
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].name, "lane-a");
        assert_eq!(sessions[0].attached_clients, 0);
        assert_eq!(sessions[1].name, "lane-b");
        assert_eq!(sessions[1].attached_clients, 2);
    }

    #[test]
    fn tmux_no_server_errors_are_not_unavailable_tmux_errors() {
        assert!(is_tmux_no_server_error(
            "no server running on /tmp/tmux-501/default"
        ));
        assert!(is_tmux_no_server_error("failed to connect to server"));
        assert!(is_tmux_no_server_error(
            "error connecting to /private/tmp/tmux-501/default (No such file or directory)"
        ));
        assert!(!is_tmux_no_server_error(
            "error connecting to /private/tmp/tmux-501/default (Permission denied)"
        ));
        assert!(!is_tmux_no_server_error(
            "permission denied opening tmux socket"
        ));
    }

    #[test]
    fn cleanup_force_allows_dirty_worktree_removal() {
        let detail = sample_worktree_details();
        assert!(worktree_removal_blockers_for_cleanup(&detail, true).is_empty());
    }

    #[test]
    fn cleanup_force_keeps_non_dirty_blockers() {
        let mut detail = sample_worktree_details();
        detail.info.is_locked = true;

        assert_eq!(
            worktree_removal_blockers_for_cleanup(&detail, true),
            vec!["locked"]
        );
    }

    #[test]
    fn build_agent_launch_spec_adds_agent_specific_model_flag() {
        let launch = build_agent_launch_spec_with_options(
            "gemini",
            Some("gemini-2.5-flash".to_string()),
            vec!["fix flaky tests".to_string()],
            false,
            &[],
        )
        .expect("agent launch");

        match launch {
            LaunchSpec::Process {
                program,
                args,
                display,
            } => {
                assert_eq!(program, "gemini");
                assert_eq!(
                    args,
                    vec![
                        "-m".to_string(),
                        "gemini-2.5-flash".to_string(),
                        "fix flaky tests".to_string(),
                    ]
                );
                assert_eq!(display, "gemini (gemini-2.5-flash)");
            }
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }

    #[test]
    fn yolo_flag_for_agent_maps_each_supported_agent() {
        assert_eq!(
            yolo_flag_for_agent("claude"),
            Some("--dangerously-skip-permissions")
        );
        assert_eq!(
            yolo_flag_for_agent("codex"),
            Some("--dangerously-bypass-approvals-and-sandbox")
        );
        assert_eq!(yolo_flag_for_agent("gemini"), Some("--yolo"));
        assert_eq!(yolo_flag_for_agent("hermes"), Some("--yolo"));
        // opencode and pi are intentionally unsupported for --yolo right now
        // (see yolo_flag_for_agent docstring).
        assert_eq!(yolo_flag_for_agent("opencode"), None);
        assert_eq!(yolo_flag_for_agent("pi"), None);
        assert_eq!(yolo_flag_for_agent("unknown"), None);
    }

    #[test]
    fn build_agent_launch_spec_hermes_moves_prompt_into_oneshot_flag() {
        let launch = build_agent_launch_spec_with_options(
            "hermes",
            Some("anthropic/claude-sonnet-4.6".to_string()),
            vec!["trace the flaky test".to_string()],
            false,
            &[],
        )
        .expect("hermes launch");

        match launch {
            LaunchSpec::Process {
                program,
                args,
                display,
            } => {
                assert_eq!(program, "hermes");
                // A bare positional arg would be parsed by hermes as a
                // subcommand, so the prompt must be carried by -z/--oneshot.
                assert_eq!(
                    args,
                    vec![
                        "-m".to_string(),
                        "anthropic/claude-sonnet-4.6".to_string(),
                        "-z".to_string(),
                        "trace the flaky test".to_string(),
                    ]
                );
                assert_eq!(display, "hermes (anthropic/claude-sonnet-4.6)");
            }
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_agent_launch_spec_hermes_without_prompt_has_no_oneshot_flag() {
        let launch = build_agent_launch_spec_with_options("hermes", None, vec![], false, &[])
            .expect("hermes launch without prompt");

        match launch {
            LaunchSpec::Process { args, .. } => assert_eq!(args, Vec::<String>::new()),
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_agent_launch_spec_pi_uses_model_flag() {
        let launch = build_agent_launch_spec_with_options(
            "pi",
            Some("anthropic/claude-opus-4-8".to_string()),
            vec!["fix flaky tests".to_string()],
            false,
            &[],
        )
        .expect("agent launch");

        match launch {
            LaunchSpec::Process {
                program,
                args,
                display,
            } => {
                assert_eq!(program, "pi");
                assert_eq!(
                    args,
                    vec![
                        "--model".to_string(),
                        "anthropic/claude-opus-4-8".to_string(),
                        "fix flaky tests".to_string(),
                    ]
                );
                assert_eq!(display, "pi (anthropic/claude-opus-4-8)");
            }
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_agent_launch_spec_bails_when_yolo_unsupported_for_agent() {
        let err = build_agent_launch_spec_with_options(
            "opencode",
            None,
            vec!["fix flaky tests".to_string()],
            true,
            &[],
        )
        .expect_err("opencode yolo should bail");
        let msg = err.to_string();
        assert!(
            msg.contains("--yolo is not supported") && msg.contains("opencode"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn build_agent_launch_spec_injects_yolo_flag_per_agent() {
        let launch = build_agent_launch_spec_with_options(
            "claude",
            None,
            vec!["fix flaky tests".to_string()],
            true,
            &[],
        )
        .expect("claude yolo");
        match launch {
            LaunchSpec::Process { args, .. } => {
                assert!(
                    args.contains(&"--dangerously-skip-permissions".to_string()),
                    "claude yolo flag missing: {:?}",
                    args
                );
            }
            _ => panic!("expected process launch"),
        }

        let launch = build_agent_launch_spec_with_options(
            "codex",
            None,
            vec!["fix flaky tests".to_string()],
            true,
            &[],
        )
        .expect("codex yolo");
        match launch {
            LaunchSpec::Process { args, .. } => {
                assert!(
                    args.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()),
                    "codex yolo flag missing: {:?}",
                    args
                );
            }
            _ => panic!("expected process launch"),
        }

        let launch = build_agent_launch_spec_with_options(
            "gemini",
            None,
            vec!["fix flaky tests".to_string()],
            true,
            &[],
        )
        .expect("gemini yolo");
        match launch {
            LaunchSpec::Process { args, .. } => {
                assert!(
                    args.contains(&"--yolo".to_string()),
                    "gemini yolo flag missing: {:?}",
                    args
                );
            }
            _ => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_agent_launch_spec_forwards_agent_args_before_prompt() {
        let launch = build_agent_launch_spec_with_options(
            "claude",
            None,
            vec!["the prompt".to_string()],
            false,
            &["--verbose".to_string(), "--debug".to_string()],
        )
        .expect("agent args launch");

        match launch {
            LaunchSpec::Process { args, .. } => {
                // --verbose + --debug come before the prompt
                assert_eq!(
                    args,
                    vec![
                        "--verbose".to_string(),
                        "--debug".to_string(),
                        "the prompt".to_string(),
                    ]
                );
            }
            _ => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_launch_spec_rejects_yolo_without_agent() {
        let config = Config::default();
        let err = build_launch_spec(
            &config,
            &LaunchOptions {
                yolo: true,
                ..LaunchOptions::default()
            },
            "session",
        )
        .unwrap_err();
        assert!(err.to_string().contains("--yolo requires --agent"));
    }

    #[test]
    fn build_launch_spec_rejects_agent_arg_without_agent() {
        let config = Config::default();
        let err = build_launch_spec(
            &config,
            &LaunchOptions {
                agent_args: vec!["--verbose".to_string()],
                ..LaunchOptions::default()
            },
            "session",
        )
        .unwrap_err();
        assert!(err.to_string().contains("--agent-arg requires --agent"));
    }

    #[test]
    fn build_launch_spec_rejects_agent_with_run() {
        let config = Config::default();
        let err = build_launch_spec(
            &config,
            &LaunchOptions {
                agent: Some("claude".to_string()),
                run: Some("npm test".to_string()),
                ..LaunchOptions::default()
            },
            "session",
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("--agent and --run cannot be used together")
        );
    }

    #[test]
    fn build_launch_spec_rejects_model_without_agent() {
        let config = Config::default();
        let err = build_launch_spec(
            &config,
            &LaunchOptions {
                model: Some("gpt-5".to_string()),
                ..LaunchOptions::default()
            },
            "session",
        )
        .unwrap_err();
        assert!(err.to_string().contains("--model requires --agent"));
    }

    #[test]
    fn build_launch_spec_rejects_tmux_session_without_tmux() {
        let config = Config::default();
        let err = build_launch_spec(
            &config,
            &LaunchOptions {
                tmux_session: Some("my-session".to_string()),
                ..LaunchOptions::default()
            },
            "session",
        )
        .unwrap_err();
        assert!(err.to_string().contains("--tmux-session requires --tmux"));
    }

    #[test]
    fn build_launch_spec_ignores_configured_model_for_worktree_agents() {
        let mut config = Config::default();
        config.ai.model = Some("gpt-5.4".to_string());

        let launch = build_launch_spec(
            &config,
            &LaunchOptions {
                agent: Some("claude".to_string()),
                ..LaunchOptions::default()
            },
            "review-pass",
        )
        .expect("launch spec");

        let launch = launch.expect("process launch");
        match launch {
            LaunchSpec::Process {
                program,
                args,
                display,
            } => {
                assert_eq!(program, "claude");
                assert!(args.is_empty());
                assert_eq!(display, "claude");
            }
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }

    #[test]
    fn build_tmux_launch_spec_uses_new_window_for_existing_prompted_sessions() {
        let inner = LaunchSpec::Process {
            program: "claude".to_string(),
            args: vec!["fix macOS build".to_string()],
            display: "claude".to_string(),
        };
        let launch = build_tmux_launch_spec(
            "review-pass",
            Some(&inner),
            ExistingTmuxSessionBehavior::NewWindow,
        )
        .expect("tmux launch");

        match launch {
            LaunchSpec::Shell { command, .. } => {
                assert!(command.contains("tmux new-window -t review-pass"));
                assert!(command.contains("-c \"$PWD\""));
            }
            LaunchSpec::Process { .. } => panic!("expected shell launch"),
        }
    }

    #[test]
    fn build_tmux_launch_spec_inside_tmux_uses_new_window_in_current_session() {
        // When already inside tmux, the generated command must open a new
        // window in the CURRENT session (new-window -n) instead of creating a
        // separate session and using switch-client.  switch-client moves the
        // tmux client to a different session; detaching then kills the
        // terminal window because the client exits entirely.
        for behavior in [
            ExistingTmuxSessionBehavior::Attach,
            ExistingTmuxSessionBehavior::NewWindow,
        ] {
            let inner = LaunchSpec::Process {
                program: "claude".to_string(),
                args: vec![],
                display: "claude".to_string(),
            };
            let launch =
                build_tmux_launch_spec("my-lane", Some(&inner), behavior).expect("tmux launch");
            match launch {
                LaunchSpec::Shell { command, .. } => {
                    assert!(
                        !command.contains("switch-client"),
                        "must not use switch-client (behavior={behavior:?}): {command}"
                    );
                    assert!(
                        command.contains("tmux new-window -n my-lane"),
                        "inside-tmux path must open a window in current session \
                         (behavior={behavior:?}): {command}"
                    );
                }
                LaunchSpec::Process { .. } => panic!("expected shell launch"),
            }
        }
    }

    #[test]
    fn build_tmux_launch_spec_inside_tmux_no_agent_opens_shell_window() {
        let launch = build_tmux_launch_spec("my-lane", None, ExistingTmuxSessionBehavior::Attach)
            .expect("tmux launch");
        match launch {
            LaunchSpec::Shell { command, .. } => {
                assert!(
                    command.contains("tmux new-window -n my-lane -c \"$PWD\""),
                    "should open a shell window named after the lane: {command}"
                );
                assert!(
                    !command.contains("sh -c"),
                    "no agent, so no sh -c wrapper expected in the TMUX path: {command}"
                );
            }
            LaunchSpec::Process { .. } => panic!("expected shell launch"),
        }
    }

    #[test]
    fn build_tmux_launch_spec_outside_tmux_no_process_replacement() {
        // Outside tmux the shell command must not replace the process so that
        // the user's shell survives after detaching from the tmux session.
        for behavior in [
            ExistingTmuxSessionBehavior::Attach,
            ExistingTmuxSessionBehavior::NewWindow,
        ] {
            let inner = LaunchSpec::Process {
                program: "claude".to_string(),
                args: vec![],
                display: "claude".to_string(),
            };
            let launch =
                build_tmux_launch_spec("my-lane", Some(&inner), behavior).expect("tmux launch");
            match launch {
                LaunchSpec::Shell { command, .. } => {
                    assert!(
                        command.contains("tmux attach-session")
                            || command.contains("tmux new-session"),
                        "outside-tmux path must use attach or new-session \
                         (behavior={behavior:?}): {command}"
                    );
                }
                LaunchSpec::Process { .. } => panic!("expected shell launch"),
            }
        }
    }

    #[test]
    fn build_launch_spec_keeps_explicit_cli_model_for_worktree_agents() {
        let mut config = Config::default();
        config.ai.model = Some("gpt-5.4".to_string());

        let launch = build_launch_spec(
            &config,
            &LaunchOptions {
                agent: Some("claude".to_string()),
                model: Some("claude-sonnet-4-5-20250929".to_string()),
                ..LaunchOptions::default()
            },
            "review-pass",
        )
        .expect("launch spec");

        let launch = launch.expect("process launch");
        match launch {
            LaunchSpec::Process {
                program,
                args,
                display,
            } => {
                assert_eq!(program, "claude");
                assert_eq!(
                    args,
                    vec![
                        "--model".to_string(),
                        "claude-sonnet-4-5-20250929".to_string(),
                    ]
                );
                assert_eq!(display, "claude (claude-sonnet-4-5-20250929)");
            }
            LaunchSpec::Shell { .. } => panic!("expected process launch"),
        }
    }
}
