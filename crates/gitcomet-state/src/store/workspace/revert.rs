//! Review exact paths before changing files. The index is published last.
use super::{AppStore, unavailable};
use crate::model::RepoId;
use gitcomet_core::{
    filesystem::{DirectoryIdentity, DiskVersion, OperationResult},
    path_utils::{
        strip_windows_verbatim_prefix, symlink_free_write_target, validated_repo_relative_path,
    },
    services::{CancellationToken, GitRepository, Result, StagedCommit},
    workspace_revert::{PreparedWorkspaceRevert, WorkspaceRevertMode},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod execution;
mod requests;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceRevertAction {
    Restore,
    TrashRequired,
    TrashOptional,
    Keep,
}

#[derive(Debug)]
pub struct WorkspaceRevertPath {
    pub path: PathBuf,
    pub action: WorkspaceRevertAction,
    pub index_changed: bool,
    target: PathBuf,
    expected: Option<DiskVersion>,
}

#[derive(Debug)]
pub struct WorkspaceRevertPreview {
    repo_id: RepoId,
    lifetime: u64,
    prepared: Arc<PreparedWorkspaceRevert>,
    root: PathBuf,
    root_identity: DirectoryIdentity,
    git_directory: (PathBuf, DirectoryIdentity),
    paths: Vec<WorkspaceRevertPath>,
}

impl WorkspaceRevertPreview {
    pub fn selection(&self) -> &StagedCommit {
        &self.prepared.snapshot().selection
    }
    pub fn repo_id(&self) -> RepoId {
        self.repo_id
    }
    pub fn lifetime(&self) -> u64 {
        self.lifetime
    }
    pub fn mode(&self) -> WorkspaceRevertMode {
        self.prepared.snapshot().mode
    }
    pub fn workdir(&self) -> &Path {
        &self.prepared.snapshot().workdir
    }
    pub fn paths(&self) -> &[WorkspaceRevertPath] {
        &self.paths
    }
}

#[derive(Debug)]
pub struct WorkspaceRevertOutcome {
    pub result: Result<()>,
    pub filesystem: OperationResult,
    pub rolled_back: bool,
}

impl AppStore {
    /// Blocking, read-only preparation. No lock is retained across user review.
    pub fn prepare_workspace_revert(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        selection: &StagedCommit,
        mode: WorkspaceRevertMode,
        cancellation: &CancellationToken,
    ) -> Result<Arc<WorkspaceRevertPreview>> {
        let repo = self.workspace_repository(repo_id, lifetime, cancellation)?;
        let gate = super::super::mutation_gate::for_repo(repo.as_ref());
        let _read = gate.read().unwrap_or_else(|error| error.into_inner());
        let root = canonical_root(&repo.spec().workdir)?;
        let root_identity = DirectoryIdentity::read(&root)?;
        let git_path = gitcomet_core::path_utils::resolved_git_dir(&root).ok_or_else(|| {
            unavailable("The project repository directory changed. Review the revert again.")
        })?;
        let git_directory = (git_path.clone(), DirectoryIdentity::read(&git_path)?);
        let prepared = repo.prepare_workspace_revert(selection, mode, cancellation)?;
        let mut paths: Vec<WorkspaceRevertPath> = Vec::new();
        for file in prepared.files() {
            cancellation.check_cancelled()?;
            let relative = validated_repo_relative_path(file.path())?;
            let target = checked_target(&root, &relative)?;
            let expected = file_version(&target)?;
            // Different Git names can address one physical file on Windows.
            // Never restore one alias and then trash the other.
            if paths.iter().any(|other| {
                other.target == target
                    || expected
                        .as_ref()
                        .is_some_and(|version| other.expected.as_ref() == Some(version))
            }) {
                return Err(unavailable(
                    "Selected paths refer to the same file. Revert them separately.",
                ));
            }
            let action = match (file.export_version(), expected.as_ref()) {
                (Some(export), Some(current)) if export.same_contents(current) => {
                    WorkspaceRevertAction::Keep
                }
                (Some(_), _) => WorkspaceRevertAction::Restore,
                (None, Some(_))
                    if mode == WorkspaceRevertMode::IncludeStaging && file.indexed_before() =>
                {
                    WorkspaceRevertAction::TrashRequired
                }
                (None, Some(_)) => WorkspaceRevertAction::TrashOptional,
                (None, None) => WorkspaceRevertAction::Keep,
            };
            paths.push(WorkspaceRevertPath {
                path: relative,
                action,
                index_changed: file.index_changed(),
                target,
                expected,
            });
        }
        verify_checkout(repo.as_ref(), selection, cancellation)?;
        let preview = WorkspaceRevertPreview {
            repo_id,
            lifetime,
            prepared,
            root,
            root_identity,
            git_directory,
            paths,
        };
        requests::validate(&preview)?;
        Ok(Arc::new(preview))
    }
}

fn canonical_root(path: &Path) -> Result<PathBuf> {
    let root = strip_windows_verbatim_prefix(std::fs::canonicalize(path)?);
    if !root.is_dir() {
        return Err(unavailable("Project directory is unavailable."));
    }
    Ok(root)
}

fn checked_target(root: &Path, relative: &Path) -> Result<PathBuf> {
    let parent = relative.parent().unwrap_or_else(|| Path::new(""));
    symlink_free_write_target(root, parent)?;
    let mut prefix = root.to_owned();
    for component in parent.components() {
        prefix.push(component.as_os_str());
        if prefix.join(".git").symlink_metadata().is_ok() {
            return Err(unavailable(
                "A selected path enters another project. Use that project's own file list.",
            ));
        }
    }
    Ok(root.join(relative))
}

fn file_version(path: &Path) -> Result<Option<DiskVersion>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
            Ok(Some(DiskVersion::read(path)?))
        }
        Ok(_) => Err(unavailable(
            "Revert accepts individual files, not directories or nested projects.",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn verify_checkout(
    repo: &dyn GitRepository,
    selection: &StagedCommit,
    cancellation: &CancellationToken,
) -> Result<()> {
    cancellation.check_cancelled()?;
    let branch = repo.current_branch(cancellation)?;
    let branch = (!branch.is_empty() && branch != "HEAD").then_some(branch);
    if repo.head_commit_id()? != selection.checkout.expected_head
        || branch != selection.checkout.expected_branch
        || repo.staged_commit_fingerprint()?.as_ref() != Some(&selection.index_fingerprint)
    {
        return Err(unavailable(
            "The branch or staging area changed. Review the revert again.",
        ));
    }
    cancellation.check_cancelled()
}
