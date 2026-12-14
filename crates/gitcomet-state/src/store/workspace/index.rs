//! Explicit paths only: an empty selection must never mean the entire index.
use super::{AppStore, unavailable};
use crate::{
    model::RepoId,
    msg::{Msg, RepoExternalChange},
};
use gitcomet_core::{
    domain::FileStatusKind,
    path_utils::validated_repo_relative_path,
    services::{CancellationToken, Result, SelectedCommit},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceIndexOperation {
    Stage,
    Unstage,
}

impl AppStore {
    /// Blocking. Works on parked projects without opening history or another tab.
    pub fn update_workspace_index(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        selection: &SelectedCommit,
        operation: WorkspaceIndexOperation,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        if selection.paths.is_empty() {
            return Err(unavailable("Select files before changing the staging area"));
        }
        let repo = self.workspace_repository(repo_id, lifetime, cancellation)?;
        let gate = super::super::mutation_gate::for_repo(repo.as_ref());
        let _mutation = gate.write().unwrap_or_else(|error| error.into_inner());
        cancellation.check_cancelled()?;
        if !self
            .snapshot()
            .repos
            .iter()
            .any(|state| state.id == repo_id && state.lifetime() == lifetime)
        {
            return Err(unavailable(
                "Repository was closed before the staging operation started",
            ));
        }
        let branch = repo.current_branch(cancellation)?;
        let branch = (!branch.is_empty() && branch != "HEAD").then_some(branch);
        if repo.head_commit_id()? != selection.expected_head || branch != selection.expected_branch
        {
            return Err(unavailable(
                "Branch or HEAD changed. Refresh before changing the staging area",
            ));
        }
        let status = repo.status(cancellation)?;
        for path in &selection.paths {
            validated_repo_relative_path(path)?;
            if status
                .staged
                .iter()
                .chain(status.unstaged.iter())
                .any(|file| file.path == *path && file.kind == FileStatusKind::Conflicted)
            {
                return Err(unavailable(
                    "Resolve conflicts before changing this file's staging state",
                ));
            }
            // Folder commands are expanded by the caller into individual files.
            // A tracked deletion replaced by a directory is handled by the backend.
            let directory = std::fs::symlink_metadata(repo.spec().workdir.join(path))
                .is_ok_and(|metadata| metadata.is_dir());
            let deleted_file = status
                .unstaged
                .iter()
                .any(|file| file.path == *path && file.kind == FileStatusKind::Deleted);
            if directory && !deleted_file && !repo.head_path_is_gitlink(path)? {
                return Err(unavailable(
                    "Expand folders to individual files before changing the staging area",
                ));
            }
        }
        cancellation.check_cancelled()?;
        let paths: Vec<_> = selection.paths.iter().map(|path| path.as_path()).collect();
        let result = match operation {
            WorkspaceIndexOperation::Stage => repo.stage(&paths),
            WorkspaceIndexOperation::Unstage => repo.unstage(&paths),
        };
        if self.snapshot().repos.iter().any(|state| {
            state.id == repo_id && state.lifetime() == lifetime && !state.is_backend_parked()
        }) {
            self.dispatch(Msg::RepoExternallyChanged {
                repo_id,
                change: RepoExternalChange::all(),
            });
        }
        result
    }
}

#[cfg(test)]
mod tests;
