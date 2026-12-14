use super::{
    AppStore, WorkspaceRevertAction, WorkspaceRevertOutcome, WorkspaceRevertPreview, file_version,
    requests, unavailable,
};
use crate::msg::{Msg, RepoExternalChange};
use gitcomet_core::filesystem::{Filesystem, Operation, OperationId, PathChange, Request};
use gitcomet_core::{
    filesystem::OperationResult,
    services::{CancellationToken, Result},
};
use std::collections::BTreeMap;

impl AppStore {
    /// Blocking. Call after pausing all editor owners and draining saves.
    /// File recovery events are returned even on failure; the caller must always
    /// finish its editor operation, including when the originating view closed.
    pub fn apply_workspace_revert(
        &self,
        preview: &WorkspaceRevertPreview,
        trash_files: bool,
        job: OperationId,
        cancellation: &CancellationToken,
    ) -> WorkspaceRevertOutcome {
        let flags = &self.snapshot().filesystem;
        let mut outcome = WorkspaceRevertOutcome {
            result: Ok(()),
            filesystem: OperationResult {
                id: job,
                saved_version: None,
                moved_versions: BTreeMap::new(),
                items: vec![],
                changes: vec![],
                undo_available: flags.undo_available,
                redo_available: flags.redo_available,
            },
            rolled_back: false,
        };
        outcome.result = self.revert_locked(preview, trash_files, cancellation, &mut outcome);
        if self.snapshot().repos.iter().any(|state| {
            state.id == preview.repo_id
                && state.lifetime() == preview.lifetime
                && !state.is_backend_parked()
        }) {
            self.dispatch(Msg::RepoExternallyChanged {
                repo_id: preview.repo_id,
                change: RepoExternalChange::all(),
            });
        }
        outcome
    }

    fn revert_locked(
        &self,
        preview: &WorkspaceRevertPreview,
        trash_files: bool,
        cancellation: &CancellationToken,
        outcome: &mut WorkspaceRevertOutcome,
    ) -> Result<()> {
        if !trash_files
            && preview
                .paths
                .iter()
                .any(|path| path.action == WorkspaceRevertAction::TrashRequired)
        {
            return Err(unavailable(
                "Restoring these selected staged additions requires explicit confirmation to move their files to Trash.",
            ));
        }
        let repo = self.workspace_repository(preview.repo_id, preview.lifetime, cancellation)?;
        let gate = super::super::super::mutation_gate::for_repo(repo.as_ref());
        let _mutation = gate.write().unwrap_or_else(|error| error.into_inner());
        cancellation.check_cancelled()?;
        if repo.spec().workdir != preview.workdir()
            || !self
                .snapshot()
                .repos
                .iter()
                .any(|state| state.id == preview.repo_id && state.lifetime() == preview.lifetime)
        {
            return Err(unavailable(
                "Project was closed or replaced. Review the revert again.",
            ));
        }
        let mut filesystem = match self.filesystem().try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(unavailable(
                    "Another file operation is in progress. Try again when it finishes.",
                ));
            }
        };
        (
            outcome.filesystem.undo_available,
            outcome.filesystem.redo_available,
        ) = filesystem.journal_status();
        let mut transaction =
            repo.begin_workspace_revert(preview.prepared.clone(), cancellation)?;
        requests::validate(preview)?;
        let job = OperationId::allocate();
        let result = requests::execute(&mut filesystem, preview, trash_files, job, cancellation)
            .and_then(|()| {
                requests::validate_root(preview)?;
                transaction.publish(cancellation)
            });
        let result = rollback_if_needed(&mut filesystem, job, result, outcome);
        finish_files(&filesystem, preview, &mut outcome.filesystem);
        result
    }
}

pub(super) fn rollback_if_needed(
    filesystem: &mut Filesystem,
    job: OperationId,
    result: Result<()>,
    outcome: &mut WorkspaceRevertOutcome,
) -> Result<()> {
    if let Err(error) = &result
        && filesystem.undo_operation_id() == Some(job)
    {
        // Revocation stops new writes, but must not prevent recovery of the
        // already-authorized operation's own changes. Never undo another job.
        let restored = filesystem.execute(Request::new(Operation::Undo), |_| {});
        outcome.rolled_back = restored.succeeded();
        if outcome.rolled_back {
            filesystem.forget_redo_operation(job);
        }
        if !outcome.rolled_back {
            return Err(unavailable(&format!(
                "{} File recovery could not finish because files changed. The recovery journal is retained; inspect the selected files before retrying.",
                error
            )));
        }
    }
    result
}

fn finish_files(
    filesystem: &Filesystem,
    preview: &WorkspaceRevertPreview,
    result: &mut OperationResult,
) {
    for path in &preview.paths {
        match file_version(&path.target) {
            Ok(current) if current == path.expected => {}
            Ok(Some(version)) => {
                result.changes.push(PathChange {
                    old: Some(path.target.clone()),
                    new: Some(path.target.clone()),
                });
                result.moved_versions.insert(path.target.clone(), version);
            }
            Ok(None) if path.expected.is_some() => result.changes.push(PathChange {
                old: Some(path.target.clone()),
                new: None,
            }),
            _ => {}
        }
    }
    (result.undo_available, result.redo_available) = filesystem.journal_status();
}
