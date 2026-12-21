use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use colored::Colorize;
use reqwest::Client;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::time::Duration;

use crate::ci::CheckRunInfo;
use crate::config::Config;
use crate::github::client::GitHubClient;
use crate::remote::{ForgeType, RemoteInfo, TrustedRemoteInfo};

mod gitea;
mod gitlab;
mod model;
mod traits;

pub use model::*;
pub use traits::Forge;
#[cfg(test)]
pub(crate) use traits::tests::FakeForge;

use gitea::GiteaClient;
use gitlab::GitLabClient;

/// HTML comment marker embedded in stack comments to identify them for updates/deletion.
pub(crate) const STACK_COMMENT_MARKER: &str = "<!-- stax-stack-comment -->";

pub fn stack_comment_body(stack_comment: &str) -> String {
    format!("{}\n{}", STACK_COMMENT_MARKER, stack_comment)
}

#[derive(Clone, Copy)]
pub enum AuthStyle {
    AuthorizationToken,
    PrivateToken,
}

/// Dispatch an async trait method call uniformly across all forge variants.
///
/// Each arm forwards to the per-variant `Forge` implementation, which in turn
/// resolves to the concrete inherent method (inherent-priority) — no recursion.
macro_rules! dispatch {
    ($self:expr, $method:ident ( $($arg:expr),* $(,)? )) => {
        match $self {
            Self::GitHub(c) => Forge::$method(c, $($arg),*).await,
            Self::GitLab(c) => Forge::$method(c, $($arg),*).await,
            Self::Gitea(c) => Forge::$method(c, $($arg),*).await,
        }
    };
}

#[derive(Clone)]
pub enum ForgeClient {
    GitHub(GitHubClient),
    GitLab(GitLabClient),
    Gitea(GiteaClient),
}

impl ForgeClient {
    pub fn new(remote: &RemoteInfo) -> Result<Self> {
        match remote.forge {
            ForgeType::GitHub => Ok(Self::GitHub(GitHubClient::new(
                remote.owner(),
                &remote.repo,
                remote.api_base_url.clone(),
            )?)),
            ForgeType::GitLab => Ok(Self::GitLab(GitLabClient::new(remote)?)),
            ForgeType::Gitea => Ok(Self::Gitea(GiteaClient::new(remote)?)),
        }
    }

    pub(crate) fn new_for_trusted_remote(
        trusted_remote: &TrustedRemoteInfo,
        config: &Config,
    ) -> Result<Self> {
        let remote = trusted_remote.remote();
        match remote.forge {
            ForgeType::GitHub => Ok(Self::GitHub(GitHubClient::new_for_trusted_remote(
                remote.owner(),
                &remote.repo,
                remote.api_base_url.clone(),
                config,
                &remote.host,
            )?)),
            ForgeType::GitLab => Ok(Self::GitLab(GitLabClient::new(remote)?)),
            ForgeType::Gitea => Ok(Self::Gitea(GiteaClient::new(remote)?)),
        }
    }

    pub fn api_call_stats(&self) -> Option<crate::github::client::ApiCallStats> {
        match self {
            Self::GitHub(client) => Some(client.api_call_stats()),
            Self::GitLab(_) | Self::Gitea(_) => None,
        }
    }

    pub async fn preflight_stack_merge(&self, method: MergeMethod) -> Result<()> {
        match self {
            Self::GitHub(_) => Ok(()),
            Self::GitLab(client) => client.preflight_stack_merge(method).await,
            Self::Gitea(_) => bail!("`stax merge --stack` is not supported on Gitea/Forgejo"),
        }
    }

    /// Find an open PR by head branch.
    ///
    /// GitHub uses the stored owner for fork-aware lookup; other forges
    /// filter by source branch only.
    pub async fn find_open_pr_by_head(&self, branch: &str) -> Result<Option<PrInfoWithHead>> {
        dispatch!(self, find_open_pr_by_head(branch))
    }

    pub async fn find_pr(&self, branch: &str) -> Result<Option<PrInfo>> {
        dispatch!(self, find_pr(branch))
    }

    /// Latest PR of any state for a head branch, with its head commit SHA.
    /// GitHub only; other forges report `None` so callers fall back to git.
    pub async fn find_latest_pr_by_head(&self, branch: &str) -> Result<Option<(PrInfo, String)>> {
        match self {
            Self::GitHub(c) => c.find_latest_pr_by_head(branch).await,
            Self::GitLab(_) | Self::Gitea(_) => Ok(None),
        }
    }

    pub async fn list_open_prs_by_head(&self) -> Result<HashMap<String, PrInfoWithHead>> {
        dispatch!(self, list_open_prs_by_head())
    }

    pub async fn list_open_pull_requests(&self, limit: u8) -> Result<Vec<RepoPrListItem>> {
        dispatch!(self, list_open_pull_requests(limit))
    }

    pub async fn list_open_issues(&self, limit: u8) -> Result<Vec<RepoIssueListItem>> {
        dispatch!(self, list_open_issues(limit))
    }

    pub async fn create_pr(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        is_draft: bool,
    ) -> Result<PrInfo> {
        dispatch!(self, create_pr(head, base, title, body, is_draft))
    }

    pub(crate) async fn batch_pr_heads(&self, numbers: Vec<u64>) -> HashMap<u64, PrInfoWithHead> {
        match self {
            Self::GitHub(client) => client.batch_pr_heads(numbers).await,
            _ => HashMap::new(),
        }
    }

    pub async fn get_pr(&self, number: u64) -> Result<PrInfo> {
        dispatch!(self, get_pr(number))
    }

    pub async fn get_pr_with_head(&self, number: u64) -> Result<PrInfoWithHead> {
        dispatch!(self, get_pr_with_head(number))
    }

    pub async fn update_pr_base(&self, number: u64, new_base: &str) -> Result<()> {
        dispatch!(self, update_pr_base(number, new_base))
    }

    /// Set the draft status of an existing PR.
    /// `is_draft = true` converts to draft, `is_draft = false` marks ready for review.
    pub async fn set_pr_draft(&self, number: u64, is_draft: bool) -> Result<()> {
        dispatch!(self, set_pr_draft(number, is_draft))
    }

    /// Enqueue a PR into the forge's merge queue (GitHub) or merge train (GitLab).
    /// Not supported on Gitea/Forgejo (no merge queue feature).
    pub async fn enqueue_pr(&self, number: u64) -> Result<EnqueueResult> {
        dispatch!(self, enqueue_pr(number))
    }

    /// GitHub only: merge the PR base into the head branch remotely ("Update branch").
    pub async fn update_pr_branch(&self, number: u64) -> Result<()> {
        dispatch!(self, update_pr_branch(number))
    }

    pub async fn update_pr_title(&self, number: u64, title: &str) -> Result<()> {
        dispatch!(self, update_pr_title(number, title))
    }

    pub async fn update_pr_body(&self, number: u64, body: &str) -> Result<()> {
        dispatch!(self, update_pr_body(number, body))
    }

    pub async fn get_pr_body(&self, number: u64) -> Result<String> {
        dispatch!(self, get_pr_body(number))
    }

    pub async fn update_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        dispatch!(self, update_stack_comment(number, stack_comment))
    }

    pub async fn create_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        dispatch!(self, create_stack_comment(number, stack_comment))
    }

    pub async fn create_issue_comment(&self, number: u64, body: &str) -> Result<()> {
        dispatch!(self, create_issue_comment(number, body))
    }

    pub async fn close_pr(&self, number: u64) -> Result<()> {
        dispatch!(self, close_pr(number))
    }

    pub async fn delete_stack_comment(&self, number: u64) -> Result<()> {
        dispatch!(self, delete_stack_comment(number))
    }

    pub async fn list_all_comments(&self, number: u64) -> Result<Vec<PrComment>> {
        dispatch!(self, list_all_comments(number))
    }

    pub async fn merge_pr(
        &self,
        number: u64,
        method: MergeMethod,
        commit_title: Option<&str>,
        sha: Option<&str>,
    ) -> Result<()> {
        dispatch!(self, merge_pr(number, method, commit_title, sha))
    }

    pub async fn get_pr_merge_status(&self, number: u64) -> Result<PrMergeStatus> {
        dispatch!(self, get_pr_merge_status(number))
    }

    pub async fn get_pr_review_decision(&self, number: u64) -> Result<Option<String>> {
        dispatch!(self, get_pr_review_decision(number))
    }

    pub async fn is_pr_merged(&self, number: u64) -> Result<bool> {
        dispatch!(self, is_pr_merged(number))
    }

    pub async fn get_pr_head_sha(&self, number: u64) -> Result<String> {
        dispatch!(self, get_pr_head_sha(number))
    }

    pub async fn fetch_checks(
        &self,
        repo: &crate::git::GitRepo,
        sha: &str,
    ) -> Result<(Option<String>, Vec<CheckRunInfo>)> {
        dispatch!(self, fetch_checks(repo, sha))
    }

    pub async fn request_reviewers(&self, number: u64, reviewers: &[String]) -> Result<()> {
        dispatch!(self, request_reviewers(number, reviewers))
    }

    pub async fn get_requested_reviewers(&self, number: u64) -> Result<Vec<String>> {
        dispatch!(self, get_requested_reviewers(number))
    }

    pub async fn add_labels(&self, number: u64, labels: &[String]) -> Result<()> {
        dispatch!(self, add_labels(number, labels))
    }

    pub async fn add_assignees(&self, number: u64, assignees: &[String]) -> Result<()> {
        dispatch!(self, add_assignees(number, assignees))
    }

    pub async fn get_current_user(&self) -> Result<String> {
        dispatch!(self, get_current_user())
    }

    pub async fn get_user_open_prs(&self, username: &str) -> Result<Vec<OpenPrInfo>> {
        dispatch!(self, get_user_open_prs(username))
    }

    pub async fn get_recent_merged_prs(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<PrActivity>> {
        dispatch!(self, get_recent_merged_prs(hours, username))
    }

    pub async fn get_recent_opened_prs(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<PrActivity>> {
        dispatch!(self, get_recent_opened_prs(hours, username))
    }

    pub async fn get_reviews_received(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<ReviewActivity>> {
        dispatch!(self, get_reviews_received(hours, username))
    }

    pub async fn get_reviews_given(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<ForgeSignal<Vec<ReviewActivity>>> {
        dispatch!(self, get_reviews_given(hours, username))
    }

    /// Find an existing fork of this repo owned by `login` that stax can
    /// push to. GitHub-only: fork-fallback submit is not supported on other
    /// forges yet.
    pub async fn find_pushable_fork(&self, login: &str) -> Result<Option<ForkTarget>> {
        dispatch!(self, find_pushable_fork(login))
    }

    /// Fork this repo under the authenticated user's account. GitHub-only:
    /// fork-fallback submit is not supported on other forges yet.
    pub async fn create_fork(&self) -> Result<ForkTarget> {
        dispatch!(self, create_fork())
    }
}

impl Forge for GitHubClient {
    async fn find_open_pr_by_head(&self, branch: &str) -> Result<Option<PrInfoWithHead>> {
        self.find_open_pr_by_head(&self.owner, branch).await
    }
    async fn find_pr(&self, branch: &str) -> Result<Option<PrInfo>> {
        self.find_pr(branch).await
    }
    async fn list_open_prs_by_head(&self) -> Result<HashMap<String, PrInfoWithHead>> {
        self.list_open_prs_by_head().await
    }
    async fn list_open_pull_requests(&self, limit: u8) -> Result<Vec<RepoPrListItem>> {
        self.list_open_pull_requests(limit).await
    }
    async fn list_open_issues(&self, limit: u8) -> Result<Vec<RepoIssueListItem>> {
        self.list_open_issues(limit).await
    }
    async fn create_pr(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        is_draft: bool,
    ) -> Result<PrInfo> {
        self.create_pr(head, base, title, body, is_draft).await
    }
    async fn get_pr(&self, number: u64) -> Result<PrInfo> {
        self.get_pr(number).await
    }
    async fn get_pr_with_head(&self, number: u64) -> Result<PrInfoWithHead> {
        self.get_pr_with_head(number).await
    }
    async fn update_pr_base(&self, number: u64, new_base: &str) -> Result<()> {
        self.update_pr_base(number, new_base).await
    }
    async fn set_pr_draft(&self, number: u64, is_draft: bool) -> Result<()> {
        self.set_pr_draft(number, is_draft).await
    }
    async fn enqueue_pr(&self, number: u64) -> Result<EnqueueResult> {
        self.enqueue_pr(number).await
    }
    async fn update_pr_branch(&self, number: u64) -> Result<()> {
        self.update_pr_branch(number).await
    }
    async fn update_pr_title(&self, number: u64, title: &str) -> Result<()> {
        self.update_pr_title(number, title).await
    }
    async fn update_pr_body(&self, number: u64, body: &str) -> Result<()> {
        self.update_pr_body(number, body).await
    }
    async fn get_pr_body(&self, number: u64) -> Result<String> {
        self.get_pr_body(number).await
    }
    async fn update_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.update_stack_comment(number, stack_comment).await
    }
    async fn create_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.create_stack_comment(number, stack_comment).await
    }
    async fn create_issue_comment(&self, number: u64, body: &str) -> Result<()> {
        self.create_issue_comment(number, body).await
    }
    async fn close_pr(&self, number: u64) -> Result<()> {
        self.close_pr(number).await
    }
    async fn delete_stack_comment(&self, number: u64) -> Result<()> {
        self.delete_stack_comment(number).await
    }
    async fn list_all_comments(&self, number: u64) -> Result<Vec<PrComment>> {
        self.list_all_comments(number).await
    }
    async fn merge_pr(
        &self,
        number: u64,
        method: MergeMethod,
        commit_title: Option<&str>,
        sha: Option<&str>,
    ) -> Result<()> {
        self.merge_pr(
            number,
            method,
            commit_title.map(str::to_string),
            None,
            sha.map(str::to_string),
        )
        .await
    }
    async fn get_pr_merge_status(&self, number: u64) -> Result<PrMergeStatus> {
        self.get_pr_merge_status(number).await
    }
    async fn get_pr_review_decision(&self, number: u64) -> Result<Option<String>> {
        self.get_pr_review_decision(number).await
    }
    async fn is_pr_merged(&self, number: u64) -> Result<bool> {
        self.is_pr_merged(number).await
    }
    async fn get_pr_head_sha(&self, number: u64) -> Result<String> {
        self.get_pr_head_sha(number).await
    }
    async fn fetch_checks(
        &self,
        repo: &crate::git::GitRepo,
        sha: &str,
    ) -> Result<(Option<String>, Vec<CheckRunInfo>)> {
        self.fetch_checks(repo, sha).await
    }
    async fn request_reviewers(&self, number: u64, reviewers: &[String]) -> Result<()> {
        self.request_reviewers(number, reviewers).await
    }
    async fn get_requested_reviewers(&self, number: u64) -> Result<Vec<String>> {
        self.get_requested_reviewers(number).await
    }
    async fn add_labels(&self, number: u64, labels: &[String]) -> Result<()> {
        self.add_labels(number, labels).await
    }
    async fn add_assignees(&self, number: u64, assignees: &[String]) -> Result<()> {
        self.add_assignees(number, assignees).await
    }
    async fn get_current_user(&self) -> Result<String> {
        self.get_current_user().await
    }
    async fn get_user_open_prs(&self, username: &str) -> Result<Vec<OpenPrInfo>> {
        self.get_user_open_prs(username).await
    }
    async fn get_recent_merged_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_merged_prs(hours, username).await
    }
    async fn get_recent_opened_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_opened_prs(hours, username).await
    }
    async fn get_reviews_received(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<ReviewActivity>> {
        self.get_reviews_received(hours, username).await
    }
    async fn get_reviews_given(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<ForgeSignal<Vec<ReviewActivity>>> {
        self.get_reviews_given(hours, username).await
    }
    async fn find_pushable_fork(&self, login: &str) -> Result<Option<ForkTarget>> {
        self.find_pushable_fork(login).await
    }
    async fn create_fork(&self) -> Result<ForkTarget> {
        self.create_fork().await
    }
}

impl Forge for GitLabClient {
    async fn find_open_pr_by_head(&self, branch: &str) -> Result<Option<PrInfoWithHead>> {
        self.find_open_pr_by_head(branch).await
    }
    async fn find_pr(&self, branch: &str) -> Result<Option<PrInfo>> {
        self.find_pr(branch).await
    }
    async fn list_open_prs_by_head(&self) -> Result<HashMap<String, PrInfoWithHead>> {
        self.list_open_prs_by_head().await
    }
    async fn list_open_pull_requests(&self, limit: u8) -> Result<Vec<RepoPrListItem>> {
        self.list_open_pull_requests(limit).await
    }
    async fn list_open_issues(&self, limit: u8) -> Result<Vec<RepoIssueListItem>> {
        self.list_open_issues(limit).await
    }
    async fn create_pr(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        is_draft: bool,
    ) -> Result<PrInfo> {
        self.create_pr(head, base, title, body, is_draft).await
    }
    async fn get_pr(&self, number: u64) -> Result<PrInfo> {
        self.get_pr(number).await
    }
    async fn get_pr_with_head(&self, number: u64) -> Result<PrInfoWithHead> {
        self.get_pr_with_head(number).await
    }
    async fn update_pr_base(&self, number: u64, new_base: &str) -> Result<()> {
        self.update_pr_base(number, new_base).await
    }
    async fn set_pr_draft(&self, number: u64, is_draft: bool) -> Result<()> {
        self.set_pr_draft(number, is_draft).await
    }
    async fn enqueue_pr(&self, number: u64) -> Result<EnqueueResult> {
        self.add_to_merge_train(number).await
    }
    async fn update_pr_branch(&self, _number: u64) -> Result<()> {
        bail!("`stax merge --remote` is currently only supported for GitHub")
    }
    async fn update_pr_title(&self, number: u64, title: &str) -> Result<()> {
        self.update_pr_title(number, title).await
    }
    async fn update_pr_body(&self, number: u64, body: &str) -> Result<()> {
        self.update_pr_body(number, body).await
    }
    async fn get_pr_body(&self, number: u64) -> Result<String> {
        self.get_pr_body(number).await
    }
    async fn update_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.update_stack_comment(number, stack_comment).await
    }
    async fn create_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.create_stack_comment(number, stack_comment).await
    }
    async fn create_issue_comment(&self, _number: u64, _body: &str) -> Result<()> {
        bail!("creating plain PR comments is currently only supported for GitHub")
    }
    async fn close_pr(&self, _number: u64) -> Result<()> {
        bail!("closing PRs from stack merge is currently only supported for GitHub")
    }
    async fn delete_stack_comment(&self, number: u64) -> Result<()> {
        self.delete_stack_comment(number).await
    }
    async fn list_all_comments(&self, number: u64) -> Result<Vec<PrComment>> {
        self.list_all_comments(number).await
    }
    async fn merge_pr(
        &self,
        number: u64,
        method: MergeMethod,
        commit_title: Option<&str>,
        sha: Option<&str>,
    ) -> Result<()> {
        self.merge_pr(number, method, commit_title, sha).await
    }
    async fn get_pr_merge_status(&self, number: u64) -> Result<PrMergeStatus> {
        self.get_pr_merge_status(number).await
    }
    async fn get_pr_review_decision(&self, number: u64) -> Result<Option<String>> {
        self.get_pr_review_decision(number).await
    }
    async fn is_pr_merged(&self, number: u64) -> Result<bool> {
        self.is_pr_merged(number).await
    }
    async fn get_pr_head_sha(&self, number: u64) -> Result<String> {
        self.get_pr_head_sha(number).await
    }
    async fn fetch_checks(
        &self,
        _repo: &crate::git::GitRepo,
        sha: &str,
    ) -> Result<(Option<String>, Vec<CheckRunInfo>)> {
        self.fetch_checks(sha).await
    }
    async fn request_reviewers(&self, _number: u64, reviewers: &[String]) -> Result<()> {
        if !reviewers.is_empty() {
            eprintln!(
                "{} Requesting reviewers is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn get_requested_reviewers(&self, _number: u64) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn add_labels(&self, _number: u64, labels: &[String]) -> Result<()> {
        if !labels.is_empty() {
            eprintln!(
                "{} Adding labels is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn add_assignees(&self, _number: u64, assignees: &[String]) -> Result<()> {
        if !assignees.is_empty() {
            eprintln!(
                "{} Adding assignees is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn get_current_user(&self) -> Result<String> {
        self.get_current_user().await
    }
    async fn get_user_open_prs(&self, username: &str) -> Result<Vec<OpenPrInfo>> {
        self.get_user_open_prs(username).await
    }
    async fn get_recent_merged_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_merged_prs(hours, username).await
    }
    async fn get_recent_opened_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_opened_prs(hours, username).await
    }
    async fn get_reviews_received(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<ReviewActivity>> {
        self.get_reviews_received(hours, username).await
    }
    async fn get_reviews_given(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<ForgeSignal<Vec<ReviewActivity>>> {
        self.get_reviews_given(hours, username).await
    }
    async fn find_pushable_fork(&self, _login: &str) -> Result<Option<ForkTarget>> {
        bail!("Fork fallback for submit is currently only supported on GitHub")
    }
    async fn create_fork(&self) -> Result<ForkTarget> {
        bail!("Fork fallback for submit is currently only supported on GitHub")
    }
}

impl Forge for GiteaClient {
    async fn find_open_pr_by_head(&self, branch: &str) -> Result<Option<PrInfoWithHead>> {
        self.find_open_pr_by_head(branch).await
    }
    async fn find_pr(&self, branch: &str) -> Result<Option<PrInfo>> {
        self.find_pr(branch).await
    }
    async fn list_open_prs_by_head(&self) -> Result<HashMap<String, PrInfoWithHead>> {
        self.list_open_prs_by_head().await
    }
    async fn list_open_pull_requests(&self, limit: u8) -> Result<Vec<RepoPrListItem>> {
        self.list_open_pull_requests(limit).await
    }
    async fn list_open_issues(&self, limit: u8) -> Result<Vec<RepoIssueListItem>> {
        self.list_open_issues(limit).await
    }
    async fn create_pr(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        is_draft: bool,
    ) -> Result<PrInfo> {
        self.create_pr(head, base, title, body, is_draft).await
    }
    async fn get_pr(&self, number: u64) -> Result<PrInfo> {
        self.get_pr(number).await
    }
    async fn get_pr_with_head(&self, number: u64) -> Result<PrInfoWithHead> {
        self.get_pr_with_head(number).await
    }
    async fn update_pr_base(&self, number: u64, new_base: &str) -> Result<()> {
        self.update_pr_base(number, new_base).await
    }
    async fn set_pr_draft(&self, number: u64, is_draft: bool) -> Result<()> {
        self.set_pr_draft(number, is_draft).await
    }
    async fn enqueue_pr(&self, _number: u64) -> Result<EnqueueResult> {
        bail!(
            "`stax merge --queue` is not supported for Gitea/Forgejo — \
             Gitea does not have a merge queue feature"
        )
    }
    async fn update_pr_branch(&self, _number: u64) -> Result<()> {
        bail!("`stax merge --remote` is currently only supported for GitHub")
    }
    async fn update_pr_title(&self, number: u64, title: &str) -> Result<()> {
        self.update_pr_title(number, title).await
    }
    async fn update_pr_body(&self, number: u64, body: &str) -> Result<()> {
        self.update_pr_body(number, body).await
    }
    async fn get_pr_body(&self, number: u64) -> Result<String> {
        self.get_pr_body(number).await
    }
    async fn update_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.update_stack_comment(number, stack_comment).await
    }
    async fn create_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.create_stack_comment(number, stack_comment).await
    }
    async fn create_issue_comment(&self, _number: u64, _body: &str) -> Result<()> {
        bail!("creating plain PR comments is currently only supported for GitHub")
    }
    async fn close_pr(&self, _number: u64) -> Result<()> {
        bail!("closing PRs from stack merge is currently only supported for GitHub")
    }
    async fn delete_stack_comment(&self, number: u64) -> Result<()> {
        self.delete_stack_comment(number).await
    }
    async fn list_all_comments(&self, number: u64) -> Result<Vec<PrComment>> {
        self.list_all_comments(number).await
    }
    async fn merge_pr(
        &self,
        number: u64,
        method: MergeMethod,
        commit_title: Option<&str>,
        sha: Option<&str>,
    ) -> Result<()> {
        self.merge_pr(number, method, commit_title, sha).await
    }
    async fn get_pr_merge_status(&self, number: u64) -> Result<PrMergeStatus> {
        self.get_pr_merge_status(number).await
    }
    async fn get_pr_review_decision(&self, number: u64) -> Result<Option<String>> {
        self.get_pr_review_decision(number).await
    }
    async fn is_pr_merged(&self, number: u64) -> Result<bool> {
        self.is_pr_merged(number).await
    }
    async fn get_pr_head_sha(&self, number: u64) -> Result<String> {
        self.get_pr_head_sha(number).await
    }
    async fn fetch_checks(
        &self,
        _repo: &crate::git::GitRepo,
        sha: &str,
    ) -> Result<(Option<String>, Vec<CheckRunInfo>)> {
        self.fetch_checks(sha).await
    }
    async fn request_reviewers(&self, _number: u64, reviewers: &[String]) -> Result<()> {
        if !reviewers.is_empty() {
            eprintln!(
                "{} Requesting reviewers is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn get_requested_reviewers(&self, _number: u64) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    async fn add_labels(&self, _number: u64, labels: &[String]) -> Result<()> {
        if !labels.is_empty() {
            eprintln!(
                "{} Adding labels is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn add_assignees(&self, _number: u64, assignees: &[String]) -> Result<()> {
        if !assignees.is_empty() {
            eprintln!(
                "{} Adding assignees is not yet supported for this forge — skipping.",
                "warn:".yellow()
            );
        }
        Ok(())
    }
    async fn get_current_user(&self) -> Result<String> {
        self.get_current_user().await
    }
    async fn get_user_open_prs(&self, username: &str) -> Result<Vec<OpenPrInfo>> {
        self.get_user_open_prs(username).await
    }
    async fn get_recent_merged_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_merged_prs(hours, username).await
    }
    async fn get_recent_opened_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_opened_prs(hours, username).await
    }
    async fn get_reviews_received(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<ReviewActivity>> {
        self.get_reviews_received(hours, username).await
    }
    async fn get_reviews_given(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<ForgeSignal<Vec<ReviewActivity>>> {
        self.get_reviews_given(hours, username).await
    }
    async fn find_pushable_fork(&self, _login: &str) -> Result<Option<ForkTarget>> {
        bail!("Fork fallback for submit is currently only supported on GitHub")
    }
    async fn create_fork(&self) -> Result<ForkTarget> {
        bail!("Fork fallback for submit is currently only supported on GitHub")
    }
}

impl Forge for ForgeClient {
    async fn find_open_pr_by_head(&self, branch: &str) -> Result<Option<PrInfoWithHead>> {
        self.find_open_pr_by_head(branch).await
    }
    async fn find_pr(&self, branch: &str) -> Result<Option<PrInfo>> {
        self.find_pr(branch).await
    }
    async fn list_open_prs_by_head(&self) -> Result<HashMap<String, PrInfoWithHead>> {
        self.list_open_prs_by_head().await
    }
    async fn list_open_pull_requests(&self, limit: u8) -> Result<Vec<RepoPrListItem>> {
        self.list_open_pull_requests(limit).await
    }
    async fn list_open_issues(&self, limit: u8) -> Result<Vec<RepoIssueListItem>> {
        self.list_open_issues(limit).await
    }
    async fn create_pr(
        &self,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        is_draft: bool,
    ) -> Result<PrInfo> {
        self.create_pr(head, base, title, body, is_draft).await
    }
    async fn get_pr(&self, number: u64) -> Result<PrInfo> {
        self.get_pr(number).await
    }
    async fn get_pr_with_head(&self, number: u64) -> Result<PrInfoWithHead> {
        self.get_pr_with_head(number).await
    }
    async fn update_pr_base(&self, number: u64, new_base: &str) -> Result<()> {
        self.update_pr_base(number, new_base).await
    }
    async fn set_pr_draft(&self, number: u64, is_draft: bool) -> Result<()> {
        self.set_pr_draft(number, is_draft).await
    }
    async fn enqueue_pr(&self, number: u64) -> Result<EnqueueResult> {
        self.enqueue_pr(number).await
    }
    async fn update_pr_branch(&self, number: u64) -> Result<()> {
        self.update_pr_branch(number).await
    }
    async fn update_pr_title(&self, number: u64, title: &str) -> Result<()> {
        self.update_pr_title(number, title).await
    }
    async fn update_pr_body(&self, number: u64, body: &str) -> Result<()> {
        self.update_pr_body(number, body).await
    }
    async fn get_pr_body(&self, number: u64) -> Result<String> {
        self.get_pr_body(number).await
    }
    async fn update_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.update_stack_comment(number, stack_comment).await
    }
    async fn create_stack_comment(&self, number: u64, stack_comment: &str) -> Result<()> {
        self.create_stack_comment(number, stack_comment).await
    }
    async fn create_issue_comment(&self, number: u64, body: &str) -> Result<()> {
        self.create_issue_comment(number, body).await
    }
    async fn close_pr(&self, number: u64) -> Result<()> {
        self.close_pr(number).await
    }
    async fn delete_stack_comment(&self, number: u64) -> Result<()> {
        self.delete_stack_comment(number).await
    }
    async fn list_all_comments(&self, number: u64) -> Result<Vec<PrComment>> {
        self.list_all_comments(number).await
    }
    async fn merge_pr(
        &self,
        number: u64,
        method: MergeMethod,
        commit_title: Option<&str>,
        sha: Option<&str>,
    ) -> Result<()> {
        self.merge_pr(number, method, commit_title, sha).await
    }
    async fn get_pr_merge_status(&self, number: u64) -> Result<PrMergeStatus> {
        self.get_pr_merge_status(number).await
    }
    async fn get_pr_review_decision(&self, number: u64) -> Result<Option<String>> {
        self.get_pr_review_decision(number).await
    }
    async fn is_pr_merged(&self, number: u64) -> Result<bool> {
        self.is_pr_merged(number).await
    }
    async fn get_pr_head_sha(&self, number: u64) -> Result<String> {
        self.get_pr_head_sha(number).await
    }
    async fn fetch_checks(
        &self,
        repo: &crate::git::GitRepo,
        sha: &str,
    ) -> Result<(Option<String>, Vec<CheckRunInfo>)> {
        self.fetch_checks(repo, sha).await
    }
    async fn request_reviewers(&self, number: u64, reviewers: &[String]) -> Result<()> {
        self.request_reviewers(number, reviewers).await
    }
    async fn get_requested_reviewers(&self, number: u64) -> Result<Vec<String>> {
        self.get_requested_reviewers(number).await
    }
    async fn add_labels(&self, number: u64, labels: &[String]) -> Result<()> {
        self.add_labels(number, labels).await
    }
    async fn add_assignees(&self, number: u64, assignees: &[String]) -> Result<()> {
        self.add_assignees(number, assignees).await
    }
    async fn get_current_user(&self) -> Result<String> {
        self.get_current_user().await
    }
    async fn get_user_open_prs(&self, username: &str) -> Result<Vec<OpenPrInfo>> {
        self.get_user_open_prs(username).await
    }
    async fn get_recent_merged_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_merged_prs(hours, username).await
    }
    async fn get_recent_opened_prs(&self, hours: i64, username: &str) -> Result<Vec<PrActivity>> {
        self.get_recent_opened_prs(hours, username).await
    }
    async fn get_reviews_received(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<Vec<ReviewActivity>> {
        self.get_reviews_received(hours, username).await
    }
    async fn get_reviews_given(
        &self,
        hours: i64,
        username: &str,
    ) -> Result<ForgeSignal<Vec<ReviewActivity>>> {
        self.get_reviews_given(hours, username).await
    }
    async fn find_pushable_fork(&self, login: &str) -> Result<Option<ForkTarget>> {
        self.find_pushable_fork(login).await
    }
    async fn create_fork(&self) -> Result<ForkTarget> {
        self.create_fork().await
    }
}

pub fn forge_token(forge: ForgeType) -> Option<String> {
    match forge {
        ForgeType::GitHub => Config::github_token(),
        ForgeType::GitLab => read_env_token("STAX_GITLAB_TOKEN")
            .or_else(|| read_env_token("GITLAB_TOKEN"))
            .or_else(|| read_env_token("STAX_FORGE_TOKEN"))
            .or_else(Config::saved_forge_token),
        ForgeType::Gitea => read_env_token("STAX_GITEA_TOKEN")
            .or_else(|| read_env_token("GITEA_TOKEN"))
            .or_else(|| read_env_token("STAX_FORGE_TOKEN"))
            .or_else(Config::saved_forge_token),
    }
}

fn read_env_token(var_name: &str) -> Option<String> {
    std::env::var(var_name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn base_headers(token: &str, auth_style: AuthStyle) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static("stax"));
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    match auth_style {
        AuthStyle::AuthorizationToken => {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&format!("token {}", token))
                    .context("Invalid auth header")?,
            );
        }
        AuthStyle::PrivateToken => {
            headers.insert(
                "PRIVATE-TOKEN",
                HeaderValue::from_str(token).context("Invalid private token header")?,
            );
        }
    }
    Ok(headers)
}

fn build_http_client(token: &str, auth_style: AuthStyle) -> Result<Client> {
    Client::builder()
        .default_headers(base_headers(token, auth_style)?)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let stays_on_origin = attempt.previous().first().is_some_and(|origin| {
                attempt.url().scheme() == origin.scheme()
                    && attempt.url().host_str() == origin.host_str()
                    && attempt.url().port_or_known_default() == origin.port_or_known_default()
            });
            if stays_on_origin {
                reqwest::redirect::Policy::limited(10).redirect(attempt)
            } else {
                attempt.stop()
            }
        }))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(60))
        .build()
        .context("Failed to build forge HTTP client")
}

async fn get_json<T: DeserializeOwned>(client: &Client, url: &str) -> Result<T> {
    let response = client.get(url).send().await?;
    parse_json_response(response).await
}

/// GET every page of a list endpoint; `url` already carries its query string.
/// Follows GitLab's `x-next-page` and Gitea's `x-total-count` headers, so a
/// server-side page-size cap cannot hide later pages.
async fn get_json_pages<T: DeserializeOwned>(client: &Client, url: &str) -> Result<Vec<T>> {
    let mut all = Vec::new();
    // Capped so a server that keeps advertising more pages cannot loop forever.
    for page in 1..=100 {
        let response = client.get(format!("{url}&page={page}")).send().await?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        let has_next = header("x-next-page").is_some_and(|next| !next.is_empty());
        let total = header("x-total-count").and_then(|total| total.parse::<usize>().ok());
        let items: Vec<T> = parse_json_response(response).await?;
        let got = items.len();
        all.extend(items);
        if got == 0 || !(has_next || total.is_some_and(|total| all.len() < total)) {
            break;
        }
    }
    Ok(all)
}

async fn post_json<T: DeserializeOwned, B: Serialize>(
    client: &Client,
    url: &str,
    body: &B,
) -> Result<T> {
    let response = client.post(url).json(body).send().await?;
    parse_json_response(response).await
}

async fn put_json<T: DeserializeOwned, B: Serialize>(
    client: &Client,
    url: &str,
    body: &B,
) -> Result<T> {
    let response = client.put(url).json(body).send().await?;
    parse_json_response(response).await
}

async fn patch_json<T: DeserializeOwned, B: Serialize>(
    client: &Client,
    url: &str,
    body: &B,
) -> Result<T> {
    let response = client.patch(url).json(body).send().await?;
    parse_json_response(response).await
}

async fn delete_empty(client: &Client, url: &str) -> Result<()> {
    let response = client.delete(url).send().await?;
    if response.status().is_success() || response.status().as_u16() == 404 {
        Ok(())
    } else {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        bail!("Forge API request failed: {} {}", status, body);
    }
}

async fn parse_json_response<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    if response.status().is_success() {
        Ok(response.json().await?)
    } else {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        bail!("Forge API request failed: {} {}", status, body);
    }
}

/// Aggregate individual CI statuses into one overall result.
/// Scans all statuses so that failure always takes priority over pending.
fn aggregate_ci_overall<'a>(
    statuses: impl Iterator<Item = &'a str>,
    is_failure: impl Fn(&str) -> bool,
    is_pending: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut has_any = false;
    let mut has_failure = false;
    let mut has_pending = false;
    for status in statuses {
        has_any = true;
        if is_failure(status) {
            has_failure = true;
        } else if is_pending(status) {
            has_pending = true;
        }
    }
    if has_failure {
        Some("failure".to_string())
    } else if has_pending {
        Some("pending".to_string())
    } else if has_any {
        Some("success".to_string())
    } else {
        None
    }
}

fn mergeable_bool(mergeable_state: &str) -> Option<bool> {
    match mergeable_state {
        "checking" | "unchecked" | "preparing" | "unknown" => None,
        "mergeable" | "can_be_merged" | "clean" => Some(true),
        _ => Some(false),
    }
}

fn ci_status_from_string(status: Option<&str>) -> CiStatus {
    status.map(CiStatus::from_str).unwrap_or(CiStatus::NoCi)
}

fn make_issue_comment(id: u64, body: String, user: String, created_at: DateTime<Utc>) -> PrComment {
    PrComment::Issue(IssueComment {
        id,
        body,
        user,
        created_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::sync::{Mutex, OnceLock};
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
    }

    fn restore_env(var: &str, value: Option<String>) {
        match value {
            Some(value) => unsafe { env::set_var(var, value) },
            None => unsafe { env::remove_var(var) },
        }
    }

    fn is_failure(s: &str) -> bool {
        matches!(s, "failed" | "canceled" | "failure" | "error")
    }
    fn is_pending(s: &str) -> bool {
        matches!(s, "running" | "pending" | "created")
    }

    #[test]
    fn aggregate_ci_failure_takes_priority_over_pending() {
        let statuses = ["pending", "failed"];
        let result = aggregate_ci_overall(statuses.iter().copied(), is_failure, is_pending);
        assert_eq!(result.as_deref(), Some("failure"));
    }

    #[test]
    fn aggregate_ci_pending_before_failure_still_reports_failure() {
        let statuses = ["running", "success", "failed"];
        let result = aggregate_ci_overall(statuses.iter().copied(), is_failure, is_pending);
        assert_eq!(result.as_deref(), Some("failure"));
    }

    #[test]
    fn aggregate_ci_all_success() {
        let statuses = ["success", "success"];
        let result = aggregate_ci_overall(statuses.iter().copied(), is_failure, is_pending);
        assert_eq!(result.as_deref(), Some("success"));
    }

    #[test]
    fn aggregate_ci_pending_only() {
        let statuses = ["success", "running"];
        let result = aggregate_ci_overall(statuses.iter().copied(), is_failure, is_pending);
        assert_eq!(result.as_deref(), Some("pending"));
    }

    #[test]
    fn aggregate_ci_empty_returns_none() {
        let statuses: [&str; 0] = [];
        let result = aggregate_ci_overall(statuses.iter().copied(), is_failure, is_pending);
        assert_eq!(result, None);
    }

    #[test]
    fn authenticated_forge_client_does_not_forward_headers_across_origins() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            for (auth_style, header_name) in [
                (AuthStyle::AuthorizationToken, "authorization"),
                (AuthStyle::PrivateToken, "private-token"),
            ] {
                let attacker = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
                    .mount(&attacker)
                    .await;

                let trusted = MockServer::start().await;
                Mock::given(method("GET"))
                    .respond_with(ResponseTemplate::new(302).insert_header(
                        "Location",
                        format!(
                            "{}/stolen",
                            attacker.uri().replacen("127.0.0.1", "localhost", 1)
                        ),
                    ))
                    .mount(&trusted)
                    .await;

                let client = build_http_client("redirect-secret", auth_style).unwrap();
                let _ = client
                    .get(format!("{}/checks", trusted.uri()))
                    .send()
                    .await
                    .unwrap();
                let trusted_requests = trusted.received_requests().await.unwrap_or_default();
                let attacker_requests = attacker.received_requests().await.unwrap_or_default();

                assert_eq!(trusted_requests.len(), 1);
                assert!(
                    trusted_requests[0].headers.contains_key(header_name),
                    "trusted endpoint did not receive {header_name}"
                );
                assert!(
                    attacker_requests
                        .iter()
                        .all(|request| !request.headers.contains_key(header_name)),
                    "attacker endpoint received {header_name}"
                );
            }
        });
    }

    #[test]
    fn authenticated_forge_client_preserves_same_origin_redirects() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/checks"))
                .respond_with(ResponseTemplate::new(302).insert_header("Location", "/final"))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path("/final"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
                .mount(&server)
                .await;

            let client = build_http_client("redirect-secret", AuthStyle::PrivateToken).unwrap();
            let response = client
                .get(format!("{}/checks", server.uri()))
                .send()
                .await
                .unwrap();
            let requests = server.received_requests().await.unwrap_or_default();

            assert!(response.status().is_success());
            assert_eq!(requests.len(), 2);
            assert!(
                requests
                    .iter()
                    .all(|request| request.headers.contains_key("private-token"))
            );
        });
    }

    #[test]
    fn gitlab_forge_token_falls_back_to_saved_credentials_token() {
        let _guard = env_lock();

        let orig_home = env::var("HOME").ok();
        let orig_stax_config_dir = env::var("STAX_CONFIG_DIR").ok();
        let orig_stax_gitlab = env::var("STAX_GITLAB_TOKEN").ok();
        let orig_gitlab = env::var("GITLAB_TOKEN").ok();
        let orig_stax_forge = env::var("STAX_FORGE_TOKEN").ok();

        let temp_dir =
            env::temp_dir().join(format!("stax-forge-token-gitlab-{}", std::process::id()));
        fs::create_dir_all(&temp_dir).unwrap();

        unsafe { env::set_var("HOME", &temp_dir) };
        unsafe { env::set_var("STAX_CONFIG_DIR", temp_dir.join(".config").join("stax")) };
        unsafe { env::remove_var("STAX_GITLAB_TOKEN") };
        unsafe { env::remove_var("GITLAB_TOKEN") };
        unsafe { env::remove_var("STAX_FORGE_TOKEN") };

        Config::set_github_token("saved-token").unwrap();

        assert_eq!(
            forge_token(ForgeType::GitLab),
            Some("saved-token".to_string())
        );

        let _ = fs::remove_dir_all(&temp_dir);
        restore_env("HOME", orig_home);
        restore_env("STAX_CONFIG_DIR", orig_stax_config_dir);
        restore_env("STAX_GITLAB_TOKEN", orig_stax_gitlab);
        restore_env("GITLAB_TOKEN", orig_gitlab);
        restore_env("STAX_FORGE_TOKEN", orig_stax_forge);
    }

    #[test]
    fn gitea_forge_token_falls_back_to_saved_credentials_token() {
        let _guard = env_lock();

        let orig_home = env::var("HOME").ok();
        let orig_stax_config_dir = env::var("STAX_CONFIG_DIR").ok();
        let orig_stax_gitea = env::var("STAX_GITEA_TOKEN").ok();
        let orig_gitea = env::var("GITEA_TOKEN").ok();
        let orig_stax_forge = env::var("STAX_FORGE_TOKEN").ok();

        let temp_dir =
            env::temp_dir().join(format!("stax-forge-token-gitea-{}", std::process::id()));
        fs::create_dir_all(&temp_dir).unwrap();

        unsafe { env::set_var("HOME", &temp_dir) };
        unsafe { env::set_var("STAX_CONFIG_DIR", temp_dir.join(".config").join("stax")) };
        unsafe { env::remove_var("STAX_GITEA_TOKEN") };
        unsafe { env::remove_var("GITEA_TOKEN") };
        unsafe { env::remove_var("STAX_FORGE_TOKEN") };

        Config::set_github_token("saved-token").unwrap();

        assert_eq!(
            forge_token(ForgeType::Gitea),
            Some("saved-token".to_string())
        );

        let _ = fs::remove_dir_all(&temp_dir);
        restore_env("HOME", orig_home);
        restore_env("STAX_CONFIG_DIR", orig_stax_config_dir);
        restore_env("STAX_GITEA_TOKEN", orig_stax_gitea);
        restore_env("GITEA_TOKEN", orig_gitea);
        restore_env("STAX_FORGE_TOKEN", orig_stax_forge);
    }
}
