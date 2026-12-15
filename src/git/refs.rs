use anyhow::{Context, Result};
use git2::Repository;
use std::path::Path;

use super::command;

pub(crate) const METADATA_REF_PREFIX: &str = "refs/branch-metadata/";

/// Build the full ref name for a branch's stax metadata blob.
pub(crate) fn metadata_refname(branch: &str) -> String {
    format!("{}{}", METADATA_REF_PREFIX, branch)
}

/// Resolve a branch's metadata-ref OID via libgit2 (no subprocess).
/// Returns `None` if the ref is missing.
pub(crate) fn metadata_ref_oid(repo: &Repository, branch: &str) -> Option<String> {
    let refname = metadata_refname(branch);
    repo.find_reference(&refname)
        .ok()
        .and_then(|r| r.target())
        .map(|oid| oid.to_string())
}
const STAX_TRUNK_REF: &str = "refs/stax/trunk";
const STAX_PREV_BRANCH_REF: &str = "refs/stax/prev-branch";
const FORK_PUBLISHED_REF_PREFIX: &str = "refs/stax/fork-published/";

/// Build the full ref name for the fork-published marker of `remote`/`branch`.
fn fork_published_refname(remote: &str, branch: &str) -> String {
    format!("{FORK_PUBLISHED_REF_PREFIX}{remote}/{branch}")
}

/// Read the OID that stax last published for `branch` on the fork `remote`.
/// Unlike `read_metadata`/`read_trunk`, this ref points directly at a commit, not a blob.
pub fn read_fork_published(
    repo: &Repository,
    remote: &str,
    branch: &str,
) -> Result<Option<String>> {
    let ref_name = fork_published_refname(remote, branch);

    match repo.find_reference(&ref_name) {
        Ok(reference) => Ok(reference.target().map(|oid| oid.to_string())),
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Record that stax published `oid` for `branch` on the fork `remote`.
pub fn write_fork_published_at(
    workdir: &Path,
    remote: &str,
    branch: &str,
    oid: &str,
) -> Result<()> {
    let ref_name = fork_published_refname(remote, branch);
    let status = command::status(workdir, &["update-ref", &ref_name, oid])
        .context("Failed to update ref")?;

    if !status.success() {
        anyhow::bail!("Failed to update ref {}", ref_name);
    }

    Ok(())
}

/// Read metadata JSON for a branch from git refs
pub fn read_metadata(repo: &Repository, branch: &str) -> Result<Option<String>> {
    let ref_name = metadata_refname(branch);

    match repo.find_reference(&ref_name) {
        Ok(reference) => {
            let oid = reference.target().context("Reference has no target")?;
            let blob = repo.find_blob(oid)?;
            let content = std::str::from_utf8(blob.content())?;
            Ok(Some(content.to_string()))
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_blob(workdir: &Path, contents: &str) -> Result<String> {
    let output = command::output_with_input(
        workdir,
        &["hash-object", "-w", "--stdin"],
        contents.as_bytes(),
    )?;
    anyhow::ensure!(
        output.status.success(),
        "Failed to write blob: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}

/// Reserve metadata without overwriting another writer. Verify both ends
/// before the implicit-HEAD checkout; rollback only our own reservation.
pub(crate) fn reserve_metadata(
    workdir: &Path,
    branch: &str,
    parent_oid: &str,
    json: &str,
) -> Result<String> {
    let hash = write_blob(workdir, json)?;
    let input = format!(
        "verify HEAD {parent_oid}\nverify refs/heads/{branch}\ncreate {} {hash}\n",
        metadata_refname(branch)
    );
    update_metadata_transaction(workdir, &input)?;
    Ok(hash)
}

pub(crate) fn release_metadata(workdir: &Path, branch: &str, hash: &str) -> Result<()> {
    let input = format!(
        "verify refs/heads/{branch}\ndelete {} {hash}\n",
        metadata_refname(branch)
    );
    update_metadata_transaction(workdir, &input)
}

fn update_metadata_transaction(workdir: &Path, input: &str) -> Result<()> {
    let output = command::output_with_input(workdir, &["update-ref", "--stdin"], input.as_bytes())?;
    anyhow::ensure!(
        output.status.success(),
        "Metadata transaction failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Write metadata JSON for a branch to git refs
pub fn write_metadata(repo: &Repository, branch: &str, json: &str) -> Result<()> {
    let workdir = repo
        .workdir()
        .context("Repository has no working directory")?;

    let hash = write_blob(workdir, json)?;

    // Update the ref to point to the blob
    let ref_name = metadata_refname(branch);
    let status = command::status(workdir, &["update-ref", &ref_name, &hash])
        .context("Failed to update ref")?;

    if !status.success() {
        anyhow::bail!("Failed to update ref {}", ref_name);
    }

    Ok(())
}

/// Delete metadata ref for a branch
pub fn delete_metadata(repo: &Repository, branch: &str) -> Result<()> {
    let ref_name = metadata_refname(branch);
    let workdir = repo
        .workdir()
        .context("Repository has no working directory")?;

    let status = command::status(workdir, &["update-ref", "-d", &ref_name])
        .context("Failed to delete ref")?;

    if !status.success() {
        anyhow::bail!("Failed to delete ref {}", ref_name);
    }

    Ok(())
}

/// List all branches that have metadata
pub fn list_metadata_branches(repo: &Repository) -> Result<Vec<String>> {
    let mut branches = Vec::new();

    for reference in repo.references_glob(&format!("{}*", METADATA_REF_PREFIX))? {
        let reference = reference?;
        if let Ok(name) = reference.name() {
            let branch = name.strip_prefix(METADATA_REF_PREFIX).unwrap_or(name);
            branches.push(branch.to_string());
        }
    }

    Ok(branches)
}

/// Check if stax has been initialized in this repo
pub fn is_initialized(repo: &Repository) -> bool {
    repo.find_reference(STAX_TRUNK_REF).is_ok()
}

/// Read the configured trunk branch
pub fn read_trunk(repo: &Repository) -> Result<Option<String>> {
    match repo.find_reference(STAX_TRUNK_REF) {
        Ok(reference) => {
            let oid = reference.target().context("Reference has no target")?;
            let blob = repo.find_blob(oid)?;
            let content = std::str::from_utf8(blob.content())?;
            Ok(Some(content.trim().to_string()))
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Write the trunk branch setting
pub fn write_trunk(repo: &Repository, trunk: &str) -> Result<()> {
    let workdir = repo
        .workdir()
        .context("Repository has no working directory")?;

    let hash = write_blob(workdir, trunk)?;

    // Update the ref
    command::status(workdir, &["update-ref", STAX_TRUNK_REF, &hash])
        .context("Failed to update trunk ref")?;

    Ok(())
}

/// Read the previous branch (for `stax prev` command)
pub fn read_prev_branch(repo: &Repository) -> Result<Option<String>> {
    match repo.find_reference(STAX_PREV_BRANCH_REF) {
        Ok(reference) => {
            let oid = reference.target().context("Reference has no target")?;
            let blob = repo.find_blob(oid)?;
            let content = std::str::from_utf8(blob.content())?;
            Ok(Some(content.trim().to_string()))
        }
        Err(e) if e.code() == git2::ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Write the previous branch (for `stax prev` command)
pub fn write_prev_branch_at(workdir: &Path, branch: &str) -> Result<()> {
    let hash = write_blob(workdir, branch)?;

    // Update the ref
    command::status(workdir, &["update-ref", STAX_PREV_BRANCH_REF, &hash])
        .context("Failed to update prev-branch ref")?;

    Ok(())
}
