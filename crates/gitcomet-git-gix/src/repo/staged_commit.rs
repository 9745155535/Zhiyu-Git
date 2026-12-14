//! Keep the reviewed index stable across queued commits and hook failures.
use super::{GixRepo, selected_commit::IndexLock};
use crate::util::run_git_simple;
use gitcomet_core::{
    commit_identity::CommitIdentity,
    error::{Error, ErrorKind},
    services::{CommitOperationOutcome, GitHooks, Result, StagedCommit},
};

fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Backend(message.into()))
}

impl GixRepo {
    pub(super) fn staged_commit_fingerprint_impl(&self) -> Result<String> {
        let repo = self.repo();
        let mut hash = gix::hash::hasher(gix::hash::Kind::Sha256);
        // Load from disk, including index.skipHash repositories. Stat-cache-only
        // refreshes do not change this identity; paths, modes and objects do.
        if repo.index_path().try_exists()? {
            let index = repo
                .open_index()
                .map_err(|error| refused(format!("Cannot read staging area: {error}")))?;
            for entry in index.entries() {
                let path = entry.path(&index);
                hash.update(&(path.len() as u64).to_le_bytes());
                hash.update(path);
                hash.update(&entry.mode.bits().to_le_bytes());
                hash.update(entry.id.as_bytes());
                hash.update(&[entry.stage_raw() as u8]);
                hash.update(&[u8::from(
                    entry
                        .flags
                        .contains(gix::index::entry::Flags::INTENT_TO_ADD),
                )]);
            }
        }
        hash.try_finalize()
            .map(|id| id.to_hex().to_string())
            .map_err(|error| refused(format!("Cannot identify staging area: {error}")))
    }

    pub(super) fn commit_staged_impl(
        &self,
        message: &str,
        selection: &StagedCommit,
        identity: Option<&CommitIdentity>,
        hooks: GitHooks,
    ) -> Result<CommitOperationOutcome> {
        if message.trim().is_empty() || selection.checkout.paths.is_empty() {
            return Err(refused("Stage files and enter a commit message first"));
        }
        let repo = self.repo();
        let index = repo.index_path();
        let _lock = IndexLock::acquire(&index)?;
        if crate::refs::operation_state(&repo)?.is_some() {
            return Err(refused(
                "Finish the current Git operation before a workspace staged commit",
            ));
        }
        let pre_head = self.head_commit_id_impl()?;
        let branch = self.current_branch_impl()?;
        let local_branch = (!branch.trim().is_empty() && branch.trim() != "HEAD")
            .then(|| branch.trim().to_owned());
        if pre_head != selection.checkout.expected_head
            || local_branch != selection.checkout.expected_branch
        {
            return Err(refused(
                "Branch or HEAD changed. Refresh and review staged content again",
            ));
        }
        if self.staged_commit_fingerprint_impl()? != selection.index_fingerprint {
            return Err(refused(
                "Staged content changed. Refresh and review it before committing",
            ));
        }
        let candidate = tempfile::Builder::new()
            .prefix("workspace-staged-index-")
            .tempfile_in(repo.git_dir())?
            .into_temp_path();
        std::fs::copy(&index, &candidate)?;
        let mut command = self.git_workdir_cmd();
        command
            .env("GIT_INDEX_FILE", &candidate)
            .args(["commit", "-m"])
            .arg(message);
        if let Some(identity) = identity {
            identity.apply(&mut command)?;
        }
        if hooks.skipped() {
            command.arg("--no-verify");
        }
        run_git_simple(command, "git commit (reviewed staging area)")?;
        let post_head = self.head_commit_id_impl()?;
        if let Err(error) = candidate.persist(&index) {
            let detail = error.error.to_string();
            let mut recovery = error.path;
            recovery.disable_cleanup(true);
            return Err(refused(format!(
                "Commit {} was created, but its index could not be published: {detail}. The prepared index is retained at {}. Refresh before retrying",
                post_head.as_ref().map_or("(unknown)", AsRef::as_ref),
                recovery.display()
            )));
        }
        Ok(CommitOperationOutcome {
            local_branch,
            pre_head,
            post_head,
        })
    }
}

#[cfg(test)]
mod tests;
