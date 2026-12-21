use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::remote::ForgeType;

/// Main config (safe to commit to dotfiles)
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    /// Preferred editor for interactive text edits (e.g. `stax pr --edit`).
    /// Falls back to `$EDITOR` when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(default)]
    pub branch: BranchConfig,
    #[serde(default)]
    pub remote: RemoteConfig,
    #[serde(default)]
    pub submit: SubmitConfig,
    #[serde(default)]
    pub ci: CiConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub display: DisplayConfig,
    #[serde(default)]
    pub ai: AiConfig,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub worktree: WorktreeConfig,
    #[serde(default)]
    pub git: GitConfig,
    #[serde(default)]
    pub restack: RestackConfig,
    #[serde(default)]
    pub sync: SyncConfig,
    #[serde(default)]
    pub undo: UndoConfig,
    #[serde(default)]
    pub skills: SkillsConfig,
    #[serde(default)]
    pub board: BoardConfig,
}

/// Preferences for the `stax board` dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardConfig {
    /// Show only PRs/issues authored by the current user by default.
    /// Toggled at runtime with `a`; the choice is persisted here.
    #[serde(default = "default_board_mine_only")]
    pub mine_only: bool,
}

impl Default for BoardConfig {
    fn default() -> Self {
        Self {
            mine_only: default_board_mine_only(),
        }
    }
}

fn default_board_mine_only() -> bool {
    true
}

/// Which agent harnesses receive stax skill files.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SkillsConfig {
    /// Harness ids to manage (`claude`, `codex`, `cursor`, `opencode`, `pi`, `hermes`).
    /// Unset = auto (detected harnesses plus any that already have a skill file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harnesses: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Default)]
struct TrustedNetworkRepoConfig {
    #[serde(default)]
    remote: TrustedNetworkRepoRemoteConfig,
}

#[derive(Debug, Deserialize, Default)]
struct TrustedNetworkRepoRemoteConfig {
    #[serde(default)]
    name: Option<String>,
}

/// User-configurable restack behaviour.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestackConfig {
    /// Automatically use `merge-base(parent, branch)` as the rebase boundary
    /// when the stored `parentBranchRevision` would replay a much larger range
    /// (default: true).
    #[serde(default = "default_true")]
    pub preflight_auto_repair: bool,
    /// Print a non-fatal advisory before rebasing a branch when the stored
    /// `parentBranchRevision` would have forced git to replay a much larger range
    /// than `merge-base(parent, branch)` would (default: true).
    #[serde(default = "default_true")]
    pub preflight_warn: bool,
}

impl Default for RestackConfig {
    fn default() -> Self {
        Self {
            preflight_auto_repair: true,
            preflight_warn: true,
        }
    }
}

/// User-configurable sync behaviour.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    /// Fetch all remote tags as if `st sync --tags` was passed.
    #[serde(default)]
    pub fetch_tags: bool,
    /// Ask before deleting merged or upstream-gone branches during an
    /// interactive sync (default: true). Branches checked out in a linked
    /// worktree still prompt.
    #[serde(default = "default_true")]
    pub confirm_delete: bool,
    /// With `confirm_delete = false`, also remove the linked worktree of a
    /// merged branch (instead of asking) before deleting the branch
    /// (default: false). Dirty worktrees are never removed automatically.
    #[serde(default)]
    pub remove_worktrees: bool,
    /// Record merged-branch CI timings during sync at most once per this many
    /// days (default: 3). `0` records on every sync.
    #[serde(default = "default_ci_history_interval_days")]
    pub ci_history_interval_days: u64,
}

fn default_ci_history_interval_days() -> u64 {
    3
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            fetch_tags: false,
            confirm_delete: true,
            remove_worktrees: false,
            ci_history_interval_days: default_ci_history_interval_days(),
        }
    }
}

/// Retention of undo receipts and their backup refs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UndoConfig {
    /// During `st sync`, at most once a day, delete old successful undo
    /// receipts and their backup refs (default: true).
    #[serde(default = "default_true")]
    pub auto_prune: bool,
    /// Always keep the newest N operations (default: 50). Values below 1 are
    /// treated as 1.
    #[serde(default = "default_undo_keep_last")]
    pub keep_last: usize,
    /// Always keep operations younger than this many days (default: 14).
    /// `0` means age never protects an operation.
    #[serde(default = "default_undo_keep_days")]
    pub keep_days: u64,
}

fn default_undo_keep_last() -> usize {
    50
}

fn default_undo_keep_days() -> u64 {
    14
}

impl Default for UndoConfig {
    fn default() -> Self {
        Self {
            auto_prune: true,
            keep_last: default_undo_keep_last(),
            keep_days: default_undo_keep_days(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchConfig {
    /// Prefix for new branches (e.g., "cesar/")
    /// DEPRECATED: Use `format` instead. Kept for backward compatibility.
    #[serde(default)]
    pub prefix: Option<String>,
    /// Whether to add date to branch names
    /// DEPRECATED: Use `format` instead. Kept for backward compatibility.
    #[serde(default)]
    pub date: bool,
    /// Date format string (default: "%m-%d", e.g., "01-19")
    /// Use chrono strftime format: %Y=year, %m=month, %d=day
    #[serde(default = "default_date_format")]
    pub date_format: String,
    /// Character to replace spaces and special chars (default: "-")
    #[serde(default = "default_replacement")]
    pub replacement: String,
    /// Lowercase generated branch names (default: true). Commit messages are
    /// never affected — only the branch name derived from them.
    #[serde(default = "default_branch_lowercase")]
    pub lowercase: bool,
    /// Branch name format template. Placeholders:
    /// - {user}: Git username (from config.branch.user or git user.name)
    /// - {date}: Current date (formatted by date_format)
    /// - {message}: The branch name/message input
    ///
    /// Examples: "{message}", "{user}/{message}", "{user}/{date}/{message}"
    #[serde(default)]
    pub format: Option<String>,
    /// Username for branch naming. If not set, uses git config user.name
    #[serde(default)]
    pub user: Option<String>,
    /// Number of days without commits before a branch is considered stale by `stax sweep` (default: 30)
    #[serde(default = "default_stale_days")]
    pub stale_days: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteConfig {
    /// Git remote name (default: "origin")
    #[serde(default = "default_remote_name")]
    pub name: String,
    /// Base web URL for GitHub (e.g., https://github.com or GitHub Enterprise URL)
    #[serde(default = "default_remote_base_url")]
    pub base_url: String,
    /// API base URL (GitHub Enterprise), e.g., https://github.company.com/api/v3
    #[serde(default)]
    pub api_base_url: Option<String>,
    /// Explicit forge type override: "github", "gitlab", or "gitea" / "forgejo".
    /// When set, skips auto-detection from the remote hostname.
    #[serde(default)]
    pub forge: Option<ForgeType>,
    /// Automatically fall back to submitting from a fork when a push to the
    /// upstream remote is rejected for lack of write access. Equivalent to
    /// always passing `--fork` to `stax submit`.
    #[serde(default)]
    pub auto_fork: bool,
    /// Name of an existing Git remote pointing at the user's fork, to reuse
    /// instead of auto-detecting/creating one via the GitHub API.
    #[serde(default)]
    pub fork_remote: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubmitConfig {
    /// Where stax-managed stack links should be synced on submit.
    #[serde(default)]
    pub stack_links: StackLinksMode,
    /// Whether to register a native GitHub Stack via `gh stack` after submit.
    #[serde(default)]
    pub native_stack: NativeStackMode,
    /// Whether stax-managed stack links should still sync when native stack
    /// registration succeeds.
    #[serde(default)]
    pub stack_links_when_native: StackLinksWhenNative,
    /// Whether to sync stack links when the stack has only one PR.
    /// `On` (default) always syncs per `stack_links`. `Off` skips link sync
    /// (and cleans up stale links) while the stack has <= 1 PRs; once a 2nd
    /// PR exists, all PRs in the stack get links synced normally.
    #[serde(default)]
    pub single_stack: SingleStackMode,
    /// Whether the default PR body (used when no template is picked) includes
    /// a `## Summary` bullet list of commit messages (default: true).
    #[serde(default = "default_true")]
    pub commit_messages_in_body: bool,
}

impl Default for SubmitConfig {
    fn default() -> Self {
        Self {
            stack_links: StackLinksMode::default(),
            native_stack: NativeStackMode::default(),
            stack_links_when_native: StackLinksWhenNative::default(),
            single_stack: SingleStackMode::default(),
            commit_messages_in_body: default_true(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CiConfig {
    /// Play a sound when `stax ci --watch` exits after CI completion.
    #[serde(default)]
    pub alert: bool,
    /// Optional custom sound file for successful CI completion alerts.
    #[serde(default)]
    pub success_alert_sound: Option<String>,
    /// Optional custom sound file for failed CI completion alerts.
    #[serde(default)]
    pub error_alert_sound: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum StackLinksMode {
    #[default]
    Comment,
    Body,
    Both,
    Off,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NativeStackMode {
    Off,
    Link,
    #[default]
    Auto,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum StackLinksWhenNative {
    #[default]
    Keep,
    Off,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SingleStackMode {
    #[default]
    On,
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    /// Whether to show contextual tips/suggestions (default: true)
    #[serde(default = "default_tips")]
    pub tips: bool,
    /// Whether to show release notes on the first run after an upgrade (default: true)
    #[serde(default = "default_whats_new")]
    pub whats_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayConfig {
    /// Linked-worktree marker in stack views: "auto", "tree" (Nerd Font), or "wt" (ASCII).
    #[serde(default = "default_worktree_glyph")]
    pub worktree_glyph: String,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            worktree_glyph: default_worktree_glyph(),
        }
    }
}

fn default_worktree_glyph() -> String {
    "auto".to_string()
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct AiFeatureConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AiConfig {
    /// AI agent to use: "claude", "codex", "gemini", "opencode", "pi", or "hermes" (default: auto-detect)
    #[serde(default)]
    pub agent: Option<String>,
    /// Model to use with the AI agent (default: agent's own default)
    #[serde(default)]
    pub model: Option<String>,
    /// Per-feature overrides for create/PR generation (`stax create --ai`, `stax generate`, `stax submit --ai`)
    #[serde(default, skip_serializing_if = "AiFeatureConfig::is_empty")]
    pub generate: AiFeatureConfig,
    /// Per-feature overrides for standup summaries (`stax standup --ai`)
    #[serde(default, skip_serializing_if = "AiFeatureConfig::is_empty")]
    pub standup: AiFeatureConfig,
    /// Per-feature overrides for conflict resolution (`stax resolve`)
    #[serde(default, skip_serializing_if = "AiFeatureConfig::is_empty")]
    pub resolve: AiFeatureConfig,
    /// Per-feature overrides for interactive AI lanes (`stax lane`)
    #[serde(default, skip_serializing_if = "AiFeatureConfig::is_empty")]
    pub lane: AiFeatureConfig,
}

impl AiFeatureConfig {
    pub fn is_empty(&self) -> bool {
        self.agent.is_none() && self.model.is_none() && self.title.is_none() && self.body.is_none()
    }
}

impl AiConfig {
    /// Return a mutable reference to the per-feature config for `feature`.
    /// Returns `None` for unknown feature keys.
    pub fn feature_config_mut(&mut self, feature: &str) -> Option<&mut AiFeatureConfig> {
        match feature {
            "generate" => Some(&mut self.generate),
            "standup" => Some(&mut self.standup),
            "resolve" => Some(&mut self.resolve),
            "lane" => Some(&mut self.lane),
            _ => None,
        }
    }

    /// Resolve the agent for a given feature, falling back to the global default.
    pub fn agent_for(&self, feature: &str) -> Option<&str> {
        let feature_cfg = match feature {
            "generate" => &self.generate,
            "standup" => &self.standup,
            "resolve" => &self.resolve,
            "lane" => &self.lane,
            _ => return self.agent.as_deref(),
        };
        feature_cfg
            .agent
            .as_deref()
            .filter(|a| !a.is_empty())
            .or(self.agent.as_deref())
    }

    /// Resolve the model for a given feature, falling back to the global default.
    pub fn model_for(&self, feature: &str) -> Option<&str> {
        let feature_cfg = match feature {
            "generate" => &self.generate,
            "standup" => &self.standup,
            "resolve" => &self.resolve,
            "lane" => &self.lane,
            _ => return self.model.as_deref(),
        };
        feature_cfg
            .model
            .as_deref()
            .filter(|m| !m.is_empty())
            .or(self.model.as_deref())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Whether to use `gh auth token` as a fallback auth source (default: true)
    #[serde(default = "default_use_gh_cli")]
    pub use_gh_cli: bool,
    /// Whether to allow ambient GITHUB_TOKEN env var (default: false)
    #[serde(default = "default_allow_github_token_env")]
    pub allow_github_token_env: bool,
    /// Optional GitHub hostname for `gh auth token --hostname` (enterprise)
    #[serde(default)]
    pub gh_hostname: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeConfig {
    /// Directory for stax-managed worktrees. Relative paths resolve from the main
    /// checkout. Empty means the default external root: ~/.stax/worktrees/<repo>.
    #[serde(default = "default_worktree_root_dir")]
    pub root_dir: String,
    /// Recycle removed worktrees as warm slots instead of deleting them, so a new
    /// lane can adopt an existing directory (keeping built gitignored deps) rather
    /// than a cold `git worktree add` (default: true).
    #[serde(default = "default_true")]
    pub reuse_slots: bool,
    /// Maximum number of idle warm slots to keep parked in the pool (default: 4).
    #[serde(default = "default_max_idle_slots")]
    pub max_idle_slots: usize,
    /// Optional command run (non-fatally) inside a worktree after it is adopted
    /// from the warm pool, to re-sync dependencies (e.g. "pnpm install").
    #[serde(default)]
    pub reconcile: Option<String>,
    #[serde(default)]
    pub hooks: WorktreeHooksConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorktreeHooksConfig {
    /// Blocking hook run after creating a worktree and before launch
    #[serde(default)]
    pub post_create: Option<String>,
    /// Background hook run after a new worktree is ready
    #[serde(default)]
    pub post_start: Option<String>,
    /// Background hook run after jumping to an existing worktree
    #[serde(default)]
    pub post_go: Option<String>,
    /// Blocking hook run before removing a worktree
    #[serde(default)]
    pub pre_remove: Option<String>,
    /// Background hook run after removing a worktree
    #[serde(default)]
    pub post_remove: Option<String>,
}

impl Default for WorktreeConfig {
    fn default() -> Self {
        Self {
            root_dir: default_worktree_root_dir(),
            reuse_slots: true,
            max_idle_slots: default_max_idle_slots(),
            reconcile: None,
            hooks: WorktreeHooksConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitConfig {
    /// Auto-enable git rerere on init (default: true)
    #[serde(default = "default_true")]
    pub rerere: bool,
}

impl Default for GitConfig {
    fn default() -> Self {
        Self { rerere: true }
    }
}

fn default_true() -> bool {
    true
}

fn default_max_idle_slots() -> usize {
    4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubAuthSource {
    StaxGithubTokenEnv,
    CredentialsFile,
    GhCli,
    GithubTokenEnv,
}

impl GitHubAuthSource {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::StaxGithubTokenEnv => "STAX_GITHUB_TOKEN",
            Self::CredentialsFile => "credentials file (~/.config/stax/.credentials)",
            Self::GhCli => "gh auth token",
            Self::GithubTokenEnv => "GITHUB_TOKEN",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GitHubAuthStatus {
    pub active_source: Option<GitHubAuthSource>,
    pub stax_env_available: bool,
    pub credentials_file_available: bool,
    pub gh_cli_available: bool,
    pub github_env_available: bool,
    pub use_gh_cli: bool,
    pub allow_github_token_env: bool,
    pub gh_hostname: Option<String>,
}

impl Default for BranchConfig {
    fn default() -> Self {
        Self {
            prefix: None,
            date: false,
            date_format: default_date_format(),
            replacement: default_replacement(),
            lowercase: default_branch_lowercase(),
            format: None,
            user: None,
            stale_days: default_stale_days(),
        }
    }
}

fn default_date_format() -> String {
    "%m-%d".to_string()
}

fn default_stale_days() -> u64 {
    30
}

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            name: default_remote_name(),
            base_url: default_remote_base_url(),
            api_base_url: None,
            forge: None,
            auto_fork: false,
            fork_remote: None,
        }
    }
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            tips: default_tips(),
            whats_new: default_whats_new(),
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            use_gh_cli: default_use_gh_cli(),
            allow_github_token_env: default_allow_github_token_env(),
            gh_hostname: None,
        }
    }
}

fn default_replacement() -> String {
    "-".to_string()
}

fn default_branch_lowercase() -> bool {
    true
}

fn default_worktree_root_dir() -> String {
    String::new()
}

fn default_remote_name() -> String {
    "origin".to_string()
}

fn default_remote_base_url() -> String {
    "https://github.com".to_string()
}

fn default_tips() -> bool {
    true
}

fn default_whats_new() -> bool {
    true
}

fn default_use_gh_cli() -> bool {
    true
}

fn default_allow_github_token_env() -> bool {
    false
}

fn config_dir_override() -> Option<PathBuf> {
    std::env::var("STAX_CONFIG_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

impl Config {
    /// Get the config directory.
    /// Default: `~/.config/stax` (Unix) or `C:\Users\<you>\.config\stax` (Windows).
    /// Override with `STAX_CONFIG_DIR` env var for testing or custom locations.
    pub fn dir() -> Result<PathBuf> {
        if let Some(dir) = config_dir_override() {
            return Ok(dir);
        }
        let home = std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .or_else(dirs::home_dir)
            .context("Could not find home directory")?;
        Ok(home.join(".config").join("stax"))
    }

    /// Get the config file path
    pub fn path() -> Result<PathBuf> {
        Ok(Self::dir()?.join("config.toml"))
    }

    /// Get the repo-local config file path when the current directory is inside
    /// a git repository and `stax.toml` exists at its root.
    fn repo_local_path() -> Result<Option<PathBuf>> {
        let Some(root) = git_root()? else {
            return Ok(None);
        };

        let path = root.join("stax.toml");
        Ok(path.exists().then_some(path))
    }

    /// Get the credentials file path (separate from config, not for dotfiles)
    fn credentials_path() -> Result<PathBuf> {
        Ok(Self::dir()?.join(".credentials"))
    }

    /// Ensure config exists, creating default if needed
    /// Call this once at startup
    pub fn ensure_exists() -> Result<()> {
        let path = Self::path()?;
        if !path.exists() {
            let config = Config::default();
            config.save()?;
        }
        Ok(())
    }

    /// Load config from file
    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if config_dir_override().is_some() {
            return Self::load_path_or_default(&path);
        }

        let config = Self::load_path_or_default(&path)?;
        if let Some(repo_path) = Self::repo_local_path()? {
            Self::load_with_overlay(config, &repo_path)
        } else {
            Ok(config)
        }
    }

    /// Load only the global config, without applying a repository overlay.
    pub(crate) fn load_global() -> Result<Self> {
        Self::load_path_or_default(&Self::path()?)
    }

    /// Load global config with the selected repository's `stax.toml` overlay.
    ///
    /// `STAX_CONFIG_DIR` intentionally keeps its existing test-isolation
    /// behavior and disables repository overlays.
    pub(crate) fn load_for_repo(root: &Path) -> Result<Self> {
        let path = Self::path()?;
        let config = Self::load_path_or_default(&path)?;
        if config_dir_override().is_some() {
            return Ok(config);
        }

        let repo_path = root.join("stax.toml");
        if repo_path.exists() {
            Self::load_with_overlay(config, &repo_path)
        } else {
            Ok(config)
        }
    }

    /// Load config for noninteractive credential-bearing repository network access.
    ///
    /// Repository-local config may select the non-secret Git remote name, but
    /// network destinations, provider selection, and auth settings are loaded
    /// only from the trusted global config.
    pub(crate) fn load_for_trusted_network(root: &Path) -> Result<Self> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        let repo_path = root.join("stax.toml");
        if !repo_path.exists() {
            return Ok(config);
        }

        let repo_content = fs::read_to_string(&repo_path)
            .with_context(|| format!("Failed to read repo config {}", repo_path.display()))?;
        let repo_config: TrustedNetworkRepoConfig = toml::from_str(&repo_content)
            .with_context(|| format!("Failed to parse repo config {}", repo_path.display()))?;
        if let Some(remote_name) = repo_config
            .remote
            .name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
        {
            config.remote.name = remote_name;
        }
        Ok(config)
    }

    /// Load global config plus repository-local submit preferences only.
    ///
    /// Unlike the general repository overlay, this method ignores repository
    /// `remote.*`, `auth.*`, and provider/API settings so submit preferences
    /// cannot redirect trusted network endpoints.
    #[allow(dead_code)]
    pub(crate) fn load_repository_submit_preferences(root: &Path) -> Result<Self> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        let repo_path = root.join("stax.toml");
        if !repo_path.exists() {
            return Ok(config);
        }

        let repo_content = fs::read_to_string(&repo_path)
            .with_context(|| format!("Failed to read repo config {}", repo_path.display()))?;
        let repo_overlay: toml::Value = toml::from_str(&repo_content)
            .with_context(|| format!("Failed to parse repo config {}", repo_path.display()))?;
        let Some(submit_overlay) = repo_overlay.get("submit").cloned() else {
            return Ok(config);
        };

        let mut submit = toml::Value::try_from(config.submit.clone())?;
        merge_toml_values(&mut submit, submit_overlay);
        config.submit = submit.try_into()?;
        Ok(config)
    }

    fn load_path_or_default(path: &Path) -> Result<Self> {
        if path.exists() {
            let content = fs::read_to_string(path)?;
            let config: Config = toml::from_str(&content)?;
            Ok(config)
        } else {
            Ok(Config::default())
        }
    }

    fn load_with_overlay(config: Config, repo_path: &Path) -> Result<Self> {
        let mut base = toml::Value::try_from(config)?;
        let repo_content = fs::read_to_string(repo_path)
            .with_context(|| format!("Failed to read repo config {}", repo_path.display()))?;
        let repo_overlay: toml::Value = toml::from_str(&repo_content)
            .with_context(|| format!("Failed to parse repo config {}", repo_path.display()))?;
        merge_toml_values(&mut base, repo_overlay);
        Ok(base.try_into()?)
    }

    /// Annotated default config template (commented keys and allowed values).
    pub fn default_toml() -> Result<String> {
        Ok(include_str!("default_config.toml").to_string())
    }

    /// Save config to file
    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        fs::write(&path, content)?;
        Ok(())
    }

    /// Persist which agent harnesses should receive skill files (global config only).
    pub fn set_skill_harnesses(harnesses: &[String]) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.skills.harnesses = Some(harnesses.to_vec());
        config.save()
    }

    /// Persist the `stax board` "mine only" preference (global config only).
    pub fn set_board_mine_only(mine_only: bool) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.board.mine_only = mine_only;
        config.save()
    }

    /// Persist the branch prefix preference (global config only).
    pub fn set_branch_prefix(prefix: Option<String>) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.branch.prefix = prefix;
        config.save()
    }

    /// Persist whether new branch names include a date (global config only).
    pub fn set_branch_date(enabled: bool) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.branch.date = enabled;
        config.save()
    }

    /// Persist the branch name replacement character (global config only).
    pub fn set_branch_replacement(replacement: String) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.branch.replacement = replacement;
        config.save()
    }

    /// Persist the preferred editor for interactive text edits (global config only).
    pub fn set_editor(editor: Option<String>) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.editor = editor;
        config.save()
    }

    /// Persist whether contextual tips/suggestions are shown (global config only).
    pub fn set_tips(enabled: bool) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.ui.tips = enabled;
        config.save()
    }

    /// Persist whether the default PR body includes a commit-message summary
    /// (global config only).
    pub fn set_submit_commit_messages_in_body(enabled: bool) -> Result<()> {
        let path = Self::path()?;
        let mut config = Self::load_path_or_default(&path)?;
        config.submit.commit_messages_in_body = enabled;
        config.save()
    }

    /// Clear any saved AI agent/model defaults so interactive commands can re-prompt.
    pub fn clear_ai_defaults(&mut self) -> bool {
        let had_saved_defaults = self.ai.agent.is_some()
            || self.ai.model.is_some()
            || self.ai.generate.agent.is_some()
            || self.ai.generate.model.is_some()
            || self.ai.standup.agent.is_some()
            || self.ai.standup.model.is_some()
            || self.ai.resolve.agent.is_some()
            || self.ai.resolve.model.is_some()
            || self.ai.lane.agent.is_some()
            || self.ai.lane.model.is_some();
        self.ai.agent = None;
        self.ai.model = None;
        self.ai.generate.agent = None;
        self.ai.generate.model = None;
        self.ai.standup.agent = None;
        self.ai.standup.model = None;
        self.ai.resolve.agent = None;
        self.ai.resolve.model = None;
        self.ai.lane.agent = None;
        self.ai.lane.model = None;
        had_saved_defaults
    }

    /// Update the effective config for immediate use while persisting only the
    /// selected agent/model keys to the global config.
    pub(crate) fn persist_ai_selection(
        &mut self,
        feature: &str,
        agent: &str,
        model: Option<String>,
    ) -> Result<()> {
        Self::set_ai_selection(self, feature, agent, model.clone());

        let mut global = Self::load_global()?;
        Self::set_ai_selection(&mut global, feature, agent, model);
        global.save()
    }

    fn set_ai_selection(config: &mut Self, feature: &str, agent: &str, model: Option<String>) {
        if let Some(feature_config) = config.ai.feature_config_mut(feature) {
            feature_config.agent = Some(agent.to_string());
            feature_config.model = model;
        } else {
            config.ai.agent = Some(agent.to_string());
            config.ai.model = model;
        }
    }

    /// Get GitHub token (from env var, credentials file, or gh cli)
    /// Priority:
    /// 1. STAX_GITHUB_TOKEN
    /// 2. credentials file (~/.config/stax/.credentials)
    /// 3. gh auth token (if auth.use_gh_cli = true)
    /// 4. GITHUB_TOKEN (if auth.allow_github_token_env = true)
    pub fn github_token() -> Option<String> {
        let auth_config = Self::load().map(|c| c.auth).unwrap_or_default();
        Self::resolve_github_auth_with_config(&auth_config).map(|(_, token)| token)
    }

    /// Like `github_token` but also returns the source for error messages.
    pub fn github_token_with_source() -> Option<(GitHubAuthSource, String)> {
        let auth_config = Self::load().map(|c| c.auth).unwrap_or_default();
        Self::resolve_github_auth_with_config(&auth_config)
    }

    /// Resolve GitHub auth for a validated trusted network destination.
    ///
    /// The gh CLI lookup is always scoped to the validated Git remote host. An
    /// explicitly configured global hostname must match before gh is executed.
    pub(crate) fn github_token_with_source_for_host(
        &self,
        validated_host: &str,
    ) -> Result<Option<(GitHubAuthSource, String)>> {
        if self
            .auth
            .gh_hostname
            .as_deref()
            .and_then(Self::normalize_token)
            .is_some_and(|configured| !configured.eq_ignore_ascii_case(validated_host))
        {
            anyhow::bail!(
                "Configured GitHub auth hostname does not match the validated Git remote \
                 hostname; update global auth.gh_hostname before noninteractive repository network access"
            );
        }

        if let Some(token) = Self::read_env_token("STAX_GITHUB_TOKEN") {
            return Ok(Some((GitHubAuthSource::StaxGithubTokenEnv, token)));
        }

        if let Some(token) = Self::token_from_credentials_file() {
            return Ok(Some((GitHubAuthSource::CredentialsFile, token)));
        }

        if self.auth.use_gh_cli
            && let Some(token) = Self::token_from_gh_cli(Some(validated_host))?
        {
            return Ok(Some((GitHubAuthSource::GhCli, token)));
        }

        if self.auth.allow_github_token_env
            && let Some(token) = Self::read_env_token("GITHUB_TOKEN")
        {
            return Ok(Some((GitHubAuthSource::GithubTokenEnv, token)));
        }

        Ok(None)
    }

    /// Get the saved credentials-file token written by `stax auth`.
    ///
    /// This stored token is forge-agnostic and can be reused across GitHub,
    /// GitLab, and Gitea when forge-specific env vars are not set.
    pub fn saved_forge_token() -> Option<String> {
        Self::token_from_credentials_file()
    }

    pub fn github_auth_status() -> GitHubAuthStatus {
        let auth_config = Self::load().map(|c| c.auth).unwrap_or_default();

        let stax_env_available = Self::read_env_token("STAX_GITHUB_TOKEN").is_some();
        let credentials_file_available = Self::token_from_credentials_file().is_some();
        let gh_cli_available = if auth_config.use_gh_cli {
            Self::token_from_gh_cli(auth_config.gh_hostname.as_deref())
                .ok()
                .flatten()
                .is_some()
        } else {
            false
        };
        let github_env_available = Self::read_env_token("GITHUB_TOKEN").is_some();

        let active_source = if stax_env_available {
            Some(GitHubAuthSource::StaxGithubTokenEnv)
        } else if credentials_file_available {
            Some(GitHubAuthSource::CredentialsFile)
        } else if auth_config.use_gh_cli && gh_cli_available {
            Some(GitHubAuthSource::GhCli)
        } else if auth_config.allow_github_token_env && github_env_available {
            Some(GitHubAuthSource::GithubTokenEnv)
        } else {
            None
        };

        GitHubAuthStatus {
            active_source,
            stax_env_available,
            credentials_file_available,
            gh_cli_available,
            github_env_available,
            use_gh_cli: auth_config.use_gh_cli,
            allow_github_token_env: auth_config.allow_github_token_env,
            gh_hostname: auth_config.gh_hostname,
        }
    }

    /// Set the saved API token (to credentials file)
    pub fn set_github_token(token: &str) -> Result<()> {
        let path = Self::credentials_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

            let mut file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)?;
            // Tighten permissions if the file already existed with looser mode.
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            file.write_all(token.as_bytes())?;
        }

        #[cfg(not(unix))]
        {
            fs::write(&path, token)?;
        }

        Ok(())
    }

    /// Read token from gh CLI for explicit import (`stax auth --from-gh`).
    pub fn gh_cli_token_for_import() -> Result<String> {
        let auth_config = Self::load().map(|c| c.auth).unwrap_or_default();

        Self::token_from_gh_cli(auth_config.gh_hostname.as_deref())?.context(
            "Could not read token from `gh auth token`.\n\
             Ensure GitHub CLI is installed and authenticated (`gh auth login`).",
        )
    }

    fn read_env_token(var_name: &str) -> Option<String> {
        std::env::var(var_name)
            .ok()
            .and_then(|value| Self::normalize_token(value.as_str()))
    }

    fn token_from_credentials_file() -> Option<String> {
        let path = Self::credentials_path().ok()?;
        let token = fs::read_to_string(path).ok()?;
        Self::normalize_token(token.as_str())
    }

    fn token_from_gh_cli(hostname: Option<&str>) -> Result<Option<String>> {
        let mut command = Command::new("gh");
        command.args(["auth", "token"]);
        if let Some(host) = hostname.and_then(Self::normalize_token) {
            command.args(["--hostname", host.as_str()]);
        }

        let output = match command.output() {
            Ok(output) => output,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err).context("Failed to execute `gh auth token`"),
        };

        if !output.status.success() {
            return Ok(None);
        }

        let token = String::from_utf8_lossy(&output.stdout);
        Ok(Self::normalize_token(token.as_ref()))
    }

    fn normalize_token(token: &str) -> Option<String> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    fn resolve_github_auth_with_config(
        auth_config: &AuthConfig,
    ) -> Option<(GitHubAuthSource, String)> {
        if let Some(token) = Self::read_env_token("STAX_GITHUB_TOKEN") {
            return Some((GitHubAuthSource::StaxGithubTokenEnv, token));
        }

        if let Some(token) = Self::token_from_credentials_file() {
            return Some((GitHubAuthSource::CredentialsFile, token));
        }

        if auth_config.use_gh_cli
            && let Ok(Some(token)) = Self::token_from_gh_cli(auth_config.gh_hostname.as_deref())
        {
            return Some((GitHubAuthSource::GhCli, token));
        }

        if auth_config.allow_github_token_env
            && let Some(token) = Self::read_env_token("GITHUB_TOKEN")
        {
            return Some((GitHubAuthSource::GithubTokenEnv, token));
        }

        None
    }

    /// Format a branch name according to config settings
    pub fn format_branch_name(&self, name: &str) -> String {
        self.format_branch_name_with_prefix_override(name, None)
    }

    /// Format a branch name, optionally overriding the configured prefix
    pub fn format_branch_name_with_prefix_override(
        &self,
        name: &str,
        prefix_override: Option<&str>,
    ) -> String {
        let formatted = self.build_branch_name(name, prefix_override);
        if self.branch.lowercase {
            formatted.to_lowercase()
        } else {
            formatted
        }
    }

    fn build_branch_name(&self, name: &str, prefix_override: Option<&str>) -> String {
        // Sanitize the message/name first
        let sanitized_name = self.sanitize_branch_segment(name);

        // If format template is set, use it (new behavior)
        if let Some(ref format_template) = self.branch.format {
            if !format_template.contains("{message}") {
                eprintln!(
                    "Warning: branch.format template is missing {{message}} placeholder. \
                     The branch name input will not appear in the generated name."
                );
            }
            return self.apply_format_template(format_template, &sanitized_name, prefix_override);
        }

        // Legacy behavior: use prefix/date fields for backward compatibility
        let replacement = &self.branch.replacement;
        let mut result = sanitized_name;

        // Add date if enabled (legacy, preserves original %Y-%m-%d format)
        if self.branch.date {
            let date = chrono::Local::now().format("%Y-%m-%d").to_string();
            result = format!("{}{}{}", date, replacement, result);
        }

        let prefix = if let Some(override_prefix) = prefix_override {
            let trimmed = override_prefix.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(Self::normalize_prefix_override(trimmed))
            }
        } else {
            self.branch.prefix.clone()
        };

        if let Some(prefix) = prefix
            && !result.starts_with(&prefix)
        {
            result = format!("{}{}", prefix, result);
        }

        result
    }

    /// Apply the format template to create a branch name
    fn apply_format_template(
        &self,
        template: &str,
        message: &str,
        prefix_override: Option<&str>,
    ) -> String {
        let mut result = template.to_string();

        // Replace {message} placeholder
        result = result.replace("{message}", message);

        // Replace {date} placeholder if present
        if result.contains("{date}") {
            let date = chrono::Local::now()
                .format(&self.branch.date_format)
                .to_string();
            result = result.replace("{date}", &date);
        }

        // Replace {user} placeholder if present
        if result.contains("{user}") {
            let user = self.get_user_for_branch();
            result = result.replace("{user}", &user);
        }

        // Clean up empty segments: collapse repeated separators and trim leading/trailing ones
        // This handles cases where {user} resolves to "" (e.g., "/02-11/msg" -> "02-11/msg")
        while result.contains("//") {
            result = result.replace("//", "/");
        }
        result = result.trim_matches('/').to_string();

        // Handle prefix override (for -p flag compatibility)
        if let Some(override_prefix) = prefix_override {
            let trimmed = override_prefix.trim();
            if !trimmed.is_empty() {
                let normalized = Self::normalize_prefix_override(trimmed);
                if !result.starts_with(&normalized) {
                    result = format!("{}{}", normalized, result);
                }
            }
        }

        result
    }

    /// Sanitize a segment of the branch name (replace special chars, collapse duplicates)
    fn sanitize_branch_segment(&self, segment: &str) -> String {
        let replacement = &self.branch.replacement;

        let mut result: String = segment
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' || c == '/' {
                    c
                } else {
                    replacement.chars().next().unwrap_or('-')
                }
            })
            .collect();

        // Replace multiple consecutive replacements with single one
        while result.contains(&format!("{}{}", replacement, replacement)) {
            result = result.replace(&format!("{}{}", replacement, replacement), replacement);
        }

        // Trim leading/trailing replacement chars
        let replacement_char = replacement.chars().next().unwrap_or('-');
        result = result
            .trim_start_matches(replacement_char)
            .trim_end_matches(replacement_char)
            .to_string();

        result
    }

    /// Get the username for branch naming
    /// Priority: 1. config.branch.user (explicit empty disables fallback),
    /// 2. git config user.name, 3. empty string
    fn get_user_for_branch(&self) -> String {
        // First check config
        if let Some(ref user) = self.branch.user {
            if user.is_empty() {
                return String::new();
            }
            return self.sanitize_branch_segment(user);
        }

        // Then try git config user.name
        if let Ok(output) = std::process::Command::new("git")
            .args(["config", "user.name"])
            .output()
            && output.status.success()
        {
            let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !name.is_empty() {
                return self.sanitize_branch_segment(&name);
            }
        }

        // Fallback to empty
        String::new()
    }

    fn normalize_prefix_override(prefix: &str) -> String {
        if prefix.ends_with('/') || prefix.ends_with('-') || prefix.ends_with('_') {
            prefix.to_string()
        } else {
            format!("{}/", prefix)
        }
    }

    pub fn remote_name(&self) -> &str {
        self.remote.name.as_str()
    }

    pub fn remote_base_url(&self) -> &str {
        self.remote.base_url.as_str()
    }

    pub fn remote_forge_override(&self) -> Option<ForgeType> {
        self.remote.forge
    }

    pub fn auto_fork(&self) -> bool {
        self.remote.auto_fork
    }

    pub fn fork_remote(&self) -> Option<&str> {
        self.remote.fork_remote.as_deref()
    }
}

fn git_root() -> Result<Option<PathBuf>> {
    Ok(git2::Repository::discover(".")
        .ok()
        .and_then(|repo| repo.workdir().map(PathBuf::from)))
}

fn merge_toml_values(base: &mut toml::Value, overlay: toml::Value) {
    match (base, overlay) {
        (toml::Value::Table(base_table), toml::Value::Table(overlay_table)) => {
            for (key, value) in overlay_table {
                match base_table.get_mut(&key) {
                    Some(base_value) => merge_toml_values(base_value, value),
                    None => {
                        base_table.insert(key, value);
                    }
                }
            }
        }
        (base_value, overlay_value) => {
            *base_value = overlay_value;
        }
    }
}

#[cfg(test)]
mod tests;
