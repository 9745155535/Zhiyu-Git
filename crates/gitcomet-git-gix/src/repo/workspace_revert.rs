//! Prepare filtered index exports without changing the real index or files.
use super::{GixRepo, patch::write_pathspec_file, selected_commit::IndexLock};
use crate::util::{
    git_command_timeout, push_literal_pathspec_file, run_git_capture_bytes_cancellable,
    run_git_with_stdin_capture,
};
use gitcomet_core::{
    error::{Error, ErrorKind},
    services::{CancellationToken, Result, StagedCommit},
    workspace_revert::{
        PreparedWorkspaceRevert, WorkspaceRevertFile, WorkspaceRevertMode, WorkspaceRevertSnapshot,
        WorkspaceRevertTransaction,
    },
};
use std::{fs, path::Path, sync::Arc};

mod index;
#[cfg(test)]
mod tests;
mod transaction;

#[derive(Debug)]
struct BackendProof;

fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Backend(message.into()))
}

impl GixRepo {
    fn verify_revert_selection(
        &self,
        selection: &StagedCommit,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        cancellation.check_cancelled()?;
        let branch = self.current_branch_impl()?;
        let branch = (!branch.is_empty() && branch != "HEAD").then_some(branch);
        if self.head_commit_id_impl()? != selection.checkout.expected_head
            || branch != selection.checkout.expected_branch
        {
            return Err(refused("Branch or HEAD changed. Review the revert again."));
        }
        if self.staged_commit_fingerprint_impl()? != selection.index_fingerprint {
            return Err(refused("Staged content changed. Review the revert again."));
        }
        cancellation.check_cancelled()
    }

    pub(super) fn prepare_workspace_revert_impl(
        &self,
        selection: &StagedCommit,
        mode: WorkspaceRevertMode,
        cancellation: &CancellationToken,
    ) -> Result<Arc<PreparedWorkspaceRevert>> {
        if selection.checkout.paths.is_empty() {
            return Err(refused("Select files before preparing a revert."));
        }
        self.verify_revert_selection(selection, cancellation)?;
        let repo = self.repo();
        let _index = IndexLock::acquire(&repo.index_path())?;
        self.verify_revert_selection(selection, cancellation)?;
        let storage = tempfile::Builder::new().prefix("zhiyu-revert-").tempdir()?;
        let candidate = storage.path().join("index");
        match fs::copy(repo.index_path(), &candidate) {
            Ok(_) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut command = self.git_workdir_cmd();
                command
                    .env("GIT_INDEX_FILE", &candidate)
                    .args(["read-tree", "--empty"]);
                run_git_capture_bytes_cancellable(
                    command,
                    "prepare empty revert index",
                    cancellation,
                )?;
            }
            Err(error) => return Err(error.into()),
        }
        let mut normalize = self.git_workdir_cmd();
        normalize.env("GIT_INDEX_FILE", &candidate).args([
            "-c",
            "core.splitIndex=false",
            "update-index",
            "--no-split-index",
        ]);
        run_git_capture_bytes_cancellable(
            normalize,
            "prepare portable revert index",
            cancellation,
        )?;
        let original = index::read(&candidate, repo.object_hash())?;
        let paths = index::paths(&selection.checkout.paths)?;
        for path in &paths {
            index::selected_entry(&original, path)?;
        }
        if mode == WorkspaceRevertMode::IncludeStaging {
            self.prepare_head_revert_index(selection, &candidate, &paths, cancellation)?;
        }
        let target = index::read(&candidate, repo.object_hash())?;
        index::verify_unselected(&original, &target, &paths)?;
        let export = storage.path().join("files");
        fs::create_dir(&export)?;
        let mut files = Vec::with_capacity(paths.len());
        let mut exported = Vec::new();
        for path in &paths {
            let present = index::selected_entry(&target, path)?.is_some();
            if present {
                exported.push(index::path_bytes(path)?);
            }
            files.push((
                path.clone(),
                present,
                index::selected_entry(&original, path)?.is_some(),
            ));
        }
        if !exported.is_empty() {
            let mut command = self.git_workdir_cmd();
            let mut prefix = export.as_os_str().to_os_string();
            prefix.push(std::path::MAIN_SEPARATOR_STR);
            command
                .env("GIT_INDEX_FILE", &candidate)
                .env("GIT_LITERAL_PATHSPECS", "1")
                .args([
                    "checkout-index",
                    "--ignore-skip-worktree-bits",
                    "-z",
                    "--stdin",
                ])
                .arg({
                    let mut arg = std::ffi::OsString::from("--prefix=");
                    arg.push(prefix);
                    arg
                });
            run_git_with_stdin_capture(
                command,
                index::nul_paths(&exported),
                "export reviewed revert files",
                git_command_timeout(),
                Some(cancellation),
            )?;
        }
        let files = files
            .into_iter()
            .map(|(path, present, before)| {
                let source = present.then(|| export.join(&path));
                let changed = index::entry_changed(&original, &target, &path)?;
                WorkspaceRevertFile::new(path, source, before, changed)
            })
            .collect::<Result<Vec<_>>>()?;
        self.verify_revert_selection(selection, cancellation)?;
        let snapshot = WorkspaceRevertSnapshot {
            workdir: self.spec.workdir.clone(),
            selection: selection.clone(),
            mode,
        };
        Ok(Arc::new(PreparedWorkspaceRevert::new(
            snapshot,
            files,
            storage,
            candidate,
            BackendProof,
        )?))
    }

    fn prepare_head_revert_index(
        &self,
        selection: &StagedCommit,
        candidate: &Path,
        paths: &[std::path::PathBuf],
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let paths = paths
            .iter()
            .map(|path| index::path_bytes(path))
            .collect::<Result<Vec<_>>>()?;
        let mut command = self.git_workdir_cmd();
        command.env("GIT_INDEX_FILE", candidate);
        if let Some(head) = &selection.checkout.expected_head {
            command.args(["reset", "--quiet", head.as_ref()]);
            let pathspec = write_pathspec_file(paths.iter().map(Vec::as_slice))?;
            push_literal_pathspec_file(&mut command, pathspec.path());
            run_git_capture_bytes_cancellable(
                command,
                "prepare selected HEAD versions in private index",
                cancellation,
            )?;
        } else {
            command.args(["update-index", "--force-remove", "-z", "--stdin"]);
            run_git_with_stdin_capture(
                command,
                index::nul_paths(&paths),
                "prepare unborn selected index entries",
                git_command_timeout(),
                Some(cancellation),
            )?;
        }
        Ok(())
    }

    pub(super) fn begin_workspace_revert_impl(
        &self,
        prepared: Arc<PreparedWorkspaceRevert>,
        cancellation: &CancellationToken,
    ) -> Result<Box<dyn WorkspaceRevertTransaction>> {
        let operation = self.operation_lease()?;
        self.require_working_tree()?;
        if prepared.backend::<BackendProof>().is_none()
            || prepared.snapshot().workdir != self.spec.workdir
        {
            return Err(refused("The revert belongs to another repository."));
        }
        let repo = self.repo();
        let lock = IndexLock::acquire(&repo.index_path())?;
        self.verify_revert_selection(&prepared.snapshot().selection, cancellation)?;
        prepared.validate_artifacts(cancellation)?;
        Ok(Box::new(transaction::Transaction::new(
            prepared,
            repo.index_path(),
            operation,
            lock,
        )?))
    }
}
