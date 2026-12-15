#![allow(clippy::result_large_err)]

use super::branch_name::BranchNameResult;
use super::operation::report_operation;
use super::{
    BranchNameError, OperationError, OperationErrorDetails, OperationErrorKind, OperationEvent,
    OperationOutcome, OperationProgress, OperationReceipt, OperationReporter, OperationRequest,
    OperationResult, OperationSideEffects, OperationStage, RepositorySession, format_branch_name,
};
use crate::application::repository::MutationTargets;
use crate::engine::BranchMetadata;
use crate::git::{GitRepo, command, refs};
use anyhow::Context;

impl RepositorySession {
    pub fn create_empty_branch(
        &self,
        name: &str,
        parent: &str,
        reporter: &mut dyn OperationReporter,
    ) -> OperationResult {
        let request = OperationRequest::CreateBranch {
            name: name.to_owned(),
            parent: parent.to_owned(),
        };
        report_operation(request.clone(), reporter, |reporter| {
            self.create_empty_branch_unframed(&request, name, parent, reporter)
        })
    }

    pub(crate) fn create_empty_branch_with_formatted_name(
        &self,
        result: BranchNameResult,
        parent: &str,
        reporter: &mut dyn OperationReporter,
    ) -> OperationResult {
        let request = OperationRequest::CreateBranch {
            name: result.name.clone(),
            parent: parent.to_owned(),
        };
        report_operation(request.clone(), reporter, |reporter| {
            self.with_mutation(
                &request,
                MutationTargets::branches([parent.to_string()]),
                || create_empty_branch_inner(self, &request, result, parent, reporter),
            )
        })
    }

    pub(super) fn create_empty_branch_unframed(
        &self,
        request: &OperationRequest,
        name: &str,
        parent: &str,
        reporter: &mut dyn OperationReporter,
    ) -> OperationResult {
        let context = self.literal_branch_name_context(request)?;
        let result = format_branch_name(name, &context)
            .map_err(|error| map_branch_name_error(request, error))?;
        self.with_mutation(
            request,
            MutationTargets::branches([parent.to_string()]),
            || create_empty_branch_inner(self, request, result, parent, reporter),
        )
    }
}

fn create_empty_branch_inner(
    session: &RepositorySession,
    request: &OperationRequest,
    result: BranchNameResult,
    parent: &str,
    reporter: &mut dyn OperationReporter,
) -> OperationResult {
    let branch = result.name;
    let repo = session.open_repo().map_err(|error| {
        OperationError::from_source(
            request.clone(),
            OperationErrorKind::RepositoryUnavailable,
            OperationErrorDetails::None,
            "Could not open the repository",
            "Check the repository path and retry",
            &error,
            None,
            OperationSideEffects::None,
        )
    })?;
    let parent_oid = repo.branch_commit(parent).map_err(|error| {
        OperationError::from_source(
            request.clone(),
            OperationErrorKind::InvalidInput,
            OperationErrorDetails::Branch {
                branch: parent.to_string(),
            },
            format!("Parent branch '{parent}' does not exist locally"),
            "Choose an existing local parent branch and retry",
            &error,
            None,
            OperationSideEffects::None,
        )
    })?;
    reject_branch_conflict(request, &repo, &branch)?;

    reporter.report(OperationEvent::Progress(OperationProgress {
        stage: OperationStage::CreatingBranch,
        completed: 0,
        total: Some(1),
        branch: Some(branch.clone()),
        message: format!("Creating branch {branch}"),
    }));

    let metadata = BranchMetadata::new(parent, &parent_oid);
    if can_create_at_head(&repo, parent, &branch) {
        create_at_head(request, &repo, &branch, &parent_oid, &metadata)?;
    } else {
        repo.create_branch_at_commit(&branch, &parent_oid)
            .map_err(|error| {
                OperationError::from_source(
                    request.clone(),
                    OperationErrorKind::LocalGit,
                    OperationErrorDetails::Branch {
                        branch: branch.clone(),
                    },
                    format!("Could not create branch '{branch}'"),
                    "Resolve the Git error and retry",
                    &error,
                    None,
                    OperationSideEffects::None,
                )
            })?;

        if let Err(error) = metadata.write(repo.inner(), &branch) {
            return Err(rollback_created_branch_error(
                request,
                &repo,
                &branch,
                false,
                error.context("metadata write failed after branch creation"),
            ));
        }

        if let Err(error) = repo.checkout(&branch) {
            return Err(rollback_created_branch_error(
                request,
                &repo,
                &branch,
                true,
                error.context("checkout failed after branch creation"),
            ));
        }
    }

    Ok(OperationReceipt {
        request: request.clone(),
        summary: format!("Created branch {branch}"),
        affected_branches: vec![branch.clone()],
        outcome: OperationOutcome::BranchCreated {
            branch,
            parent: parent.to_string(),
        },
        transaction: None,
        warnings: result.warnings,
        side_effects: OperationSideEffects::RepositoryChanged,
    })
}

// Git avoids rewriting the index for an implicit start point. Never use
// this path for another parent, stale metadata, a conflicted index or custom tracking rules.
fn can_create_at_head(repo: &GitRepo, parent: &str, branch: &str) -> bool {
    let git = repo.inner();
    git.state() == git2::RepositoryState::Clean
        && git
            .head()
            .is_ok_and(|r| r.is_branch() && r.shorthand().ok() == Some(parent))
        && git2::Reference::is_valid_name(&format!("refs/heads/{branch}"))
        && refs::metadata_ref_oid(git, branch).is_none()
        && git
            .config()
            .is_ok_and(|cfg| cfg.get_entry("branch.autoSetupMerge").is_err())
        // Git can check for conflicts without decoding a large index into libgit2.
        && git.workdir().is_some_and(|cwd| command::output(cwd, &["ls-files", "--unmerged"]).is_ok_and(|out|out.status.success() && out.stdout.is_empty()))
}

fn create_at_head(
    request: &OperationRequest,
    repo: &GitRepo,
    branch: &str,
    parent_oid: &str,
    metadata: &BranchMetadata,
) -> Result<(), OperationError> {
    let failure = |error: anyhow::Error, effects| {
        OperationError::from_source(
            request.clone(),
            OperationErrorKind::LocalGit,
            OperationErrorDetails::Branch {
                branch: branch.to_owned(),
            },
            format!("Could not create branch '{branch}'"),
            "Inspect the branch and working tree before retrying",
            &error,
            None,
            effects,
        )
    };
    let cwd = repo
        .workdir()
        .map_err(|e| failure(e, OperationSideEffects::None))?;
    // post-checkout must see the metadata just as on the explicit-parent path.
    let json = serde_json::to_string(metadata)
        .map_err(|e| failure(e.into(), OperationSideEffects::None))?;
    let hash = refs::reserve_metadata(cwd, branch, parent_oid, &json)
        .map_err(|e| failure(e, OperationSideEffects::None))?;
    let result = command::output(cwd, &["checkout", "-b", branch])
        .context("Failed to run git checkout")
        .and_then(|output| {
            anyhow::ensure!(
                output.status.success(),
                "git checkout -b failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            Ok(())
        });
    if let Err(error) = result {
        // A failing post-checkout hook may have already switched branches.
        // Do not delete an existing branch, its metadata or the user's work.
        return match refs::release_metadata(cwd, branch, &hash) {
            Ok(()) => Err(failure(error, OperationSideEffects::None)),
            Err(rollback) => Err(failure(
                error.context(format!(
                    "Checkout failed and metadata was retained: {rollback:#}"
                )),
                OperationSideEffects::RepositoryChanged,
            )),
        };
    }
    Ok(())
}

fn reject_branch_conflict(
    request: &OperationRequest,
    repo: &GitRepo,
    branch: &str,
) -> Result<(), OperationError> {
    let existing = repo.list_branches().map_err(|error| {
        OperationError::from_source(
            request.clone(),
            OperationErrorKind::LocalGit,
            OperationErrorDetails::None,
            "Could not inspect local branches",
            "Resolve the Git error and retry",
            &error,
            None,
            OperationSideEffects::None,
        )
    })?;
    if let Some(conflict) = existing.iter().find(|existing| {
        existing.as_str() == branch
            || branch.starts_with(&format!("{existing}/"))
            || existing.starts_with(&format!("{branch}/"))
    }) {
        return Err(operation_error(
            request,
            OperationErrorKind::InvalidInput,
            OperationErrorDetails::Branch {
                branch: branch.to_string(),
            },
            format!("Branch '{branch}' conflicts with existing branch '{conflict}'"),
            "Choose a different branch name and retry",
            "local branch ref namespace conflict",
            OperationSideEffects::None,
        ));
    }
    Ok(())
}

fn rollback_created_branch_error(
    request: &OperationRequest,
    repo: &GitRepo,
    branch: &str,
    delete_metadata: bool,
    original: anyhow::Error,
) -> OperationError {
    match rollback_created_branch(repo, branch, delete_metadata) {
        Ok(()) => OperationError::from_source(
            request.clone(),
            OperationErrorKind::LocalGit,
            OperationErrorDetails::Branch {
                branch: branch.to_string(),
            },
            format!("Could not create branch '{branch}'"),
            "Resolve the Git error and retry",
            &original,
            None,
            OperationSideEffects::None,
        ),
        Err(rollback) => {
            let diagnostic =
                format!("original error:\n{original:#}\n\nrollback error:\n{rollback:#}");
            operation_error(
                request,
                OperationErrorKind::LocalGit,
                OperationErrorDetails::Branch {
                    branch: branch.to_string(),
                },
                format!("Could not create branch '{branch}'"),
                "Resolve the Git error, inspect the repository, and retry",
                diagnostic,
                OperationSideEffects::RepositoryChanged,
            )
        }
    }
}

fn rollback_created_branch(
    repo: &GitRepo,
    branch: &str,
    delete_metadata: bool,
) -> anyhow::Result<()> {
    if delete_metadata {
        BranchMetadata::delete(repo.inner(), branch)
            .with_context(|| format!("failed to delete metadata for '{branch}'"))?;
    }
    repo.delete_branch(branch, true)
        .with_context(|| format!("failed to delete branch '{branch}'"))?;
    Ok(())
}

fn map_branch_name_error(request: &OperationRequest, error: BranchNameError) -> OperationError {
    let diagnostic = format!("{error:?}");
    let (primary, action) = match &error {
        BranchNameError::Empty => (
            "Branch name is required".to_string(),
            "Choose a non-empty branch name and retry".to_string(),
        ),
        BranchNameError::MissingMessagePlaceholder { .. } => (
            "Branch name format is invalid".to_string(),
            "Include {message} in the branch name format and retry".to_string(),
        ),
        BranchNameError::InvalidRef { candidate } => (
            format!("Branch name '{candidate}' is not a valid Git ref"),
            "Choose a valid branch name and retry".to_string(),
        ),
    };
    operation_error(
        request,
        OperationErrorKind::InvalidInput,
        OperationErrorDetails::None,
        primary,
        action,
        diagnostic,
        OperationSideEffects::None,
    )
}

fn operation_error(
    request: &OperationRequest,
    kind: OperationErrorKind,
    details: OperationErrorDetails,
    primary: impl Into<String>,
    action: impl Into<String>,
    diagnostic_chain: impl Into<String>,
    side_effects: OperationSideEffects,
) -> OperationError {
    OperationError {
        request: request.clone(),
        kind,
        details,
        primary: primary.into(),
        action: action.into(),
        diagnostic_chain: diagnostic_chain.into(),
        receipt: None,
        side_effects,
    }
}
