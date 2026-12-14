//! Partial index changes retain their originating hosted comparison.
use super::{AppStore, unavailable};
use crate::{
    diff_session::DiffViewId,
    model::RepoId,
    msg::{Msg, RepoExternalChange},
};
use gitcomet_core::{
    domain::DiffTarget,
    patch_action::{PatchOperation, PreparedDiffPatch},
    services::{CancellationToken, Result, SelectedCommit},
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub enum WorkspaceDiffPatch {
    Unified { bytes: Arc<[u8]>, reverse: bool },
    Prepared(Arc<PreparedDiffPatch>),
}

#[derive(Clone, Debug)]
pub struct WorkspaceDiffChange {
    pub repo_id: RepoId,
    pub lifetime: u64,
    pub view: DiffViewId,
    pub file_rev: u64,
    pub generation: u64,
    pub target: DiffTarget,
    pub patch: WorkspaceDiffPatch,
}

impl AppStore {
    /// Blocking: call from a background task, with the project lease and the
    /// checkout reviewed by the owner. Does not activate a parked project.
    pub fn apply_workspace_diff_change(
        &self,
        change: &WorkspaceDiffChange,
        checkout: &SelectedCommit,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let repo = self.workspace_repository(change.repo_id, change.lifetime, cancellation)?;
        let gate = super::super::mutation_gate::for_repo(repo.as_ref());
        let _mutation = match gate.try_write() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(unavailable(
                    "Another write is in progress. Try the current diff again when it finishes.",
                ));
            }
        };
        let _operation = repo.acquire_operation_lease()?;
        let _filesystem = self.filesystem().try_lock().map_err(|_| unavailable("A filesystem operation is in progress. Try the current diff again when it finishes."))?;
        cancellation.check_cancelled()?;
        let live = self.snapshot();
        let current = live
            .repos
            .iter()
            .find(|state| state.id == change.repo_id && state.lifetime() == change.lifetime)
            .is_some_and(|state| {
                state.matches_diff_origin(
                    change.lifetime,
                    Some(change.view),
                    change.file_rev,
                    change.generation,
                    &change.target,
                )
            });
        if !current {
            return Err(unavailable(
                "The comparison changed. Try again on the current diff.",
            ));
        }
        let gitcomet_core::domain::DiffTarget::WorkingTree {
            path,
            area,
            worktree: None,
            ..
        } = &change.target
        else {
            return Err(unavailable(
                "Partial staging requires this project's working directory.",
            ));
        };
        if checkout.paths != [path.clone()] {
            return Err(unavailable(
                "The comparison changed. Try again on the current diff.",
            ));
        }
        let branch = repo.current_branch(cancellation)?;
        let branch = (!branch.is_empty() && branch != "HEAD").then_some(branch);
        if repo.head_commit_id()? != checkout.expected_head || branch != checkout.expected_branch {
            return Err(unavailable(
                "Branch or HEAD changed. Open the file's current diff again.",
            ));
        }
        cancellation.check_cancelled()?;
        let result = match &change.patch {
            WorkspaceDiffPatch::Prepared(patch) => {
                if patch.target() != &change.target
                    || patch.operation() == PatchOperation::Discard
                    || patch.operation().area() != *area
                {
                    return Err(unavailable(
                        "The comparison changed. Try again on the current diff.",
                    ));
                }
                repo.apply_prepared_diff_patch(patch).map(|_| ())
            }
            WorkspaceDiffPatch::Unified { bytes, reverse } => {
                let bytes = gitcomet_core::patch_action::normalize_partial_patch(bytes.to_vec())
                    .map_err(|error| unavailable(&error.to_string()))?;
                validate_unified_patch(&bytes, path)?;
                if *reverse != (*area == gitcomet_core::domain::DiffArea::Staged) {
                    return Err(unavailable(
                        "The comparison changed. Try again on the current diff.",
                    ));
                }
                repo.apply_unified_patch_to_index_with_output(&bytes, *reverse)
                    .map(|_| ())
            }
        };
        if self.snapshot().repos.iter().any(|state| {
            state.id == change.repo_id
                && state.lifetime() == change.lifetime
                && !state.is_backend_parked()
        }) {
            self.dispatch(Msg::RepoExternallyChanged {
                repo_id: change.repo_id,
                change: RepoExternalChange::all(),
            });
        }
        result
    }
}

fn validate_unified_patch(bytes: &[u8], path: &std::path::Path) -> Result<()> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| unavailable("The patch is not valid UTF-8."))?;
    let expected = path
        .to_str()
        .ok_or_else(|| unavailable("The Git path is not valid UTF-8."))?;
    let expected = if cfg!(windows) {
        expected.replace('\\', "/")
    } else {
        expected.to_owned()
    };
    validate_patch_sections(text, &expected)
        .ok_or_else(|| unavailable("The patch does not belong to this comparison's file."))?;
    gitcomet_core::path_utils::validated_repo_relative_path(path)?;
    Ok(())
}

fn validate_patch_sections(text: &str, expected: &str) -> Option<()> {
    let (mut file, mut old, mut new, mut hunk) = (false, false, false, false);
    let (mut old_left, mut new_left) = (0u32, 0u32);
    for line in text.lines() {
        if line == "\\ No newline at end of file" {
            continue;
        }
        if old_left != 0 || new_left != 0 {
            match line.as_bytes().first()? {
                b' ' => {
                    old_left = old_left.checked_sub(1)?;
                    new_left = new_left.checked_sub(1)?;
                }
                b'-' => old_left = old_left.checked_sub(1)?,
                b'+' => new_left = new_left.checked_sub(1)?,
                _ => return None,
            }
        } else if line.starts_with("diff --git ") {
            if file
                || gitcomet_core::diff::unified_diff_file_path([line]).as_deref() != Some(expected)
            {
                return None;
            }
            file = true;
        } else if line.starts_with("@@ ") {
            if !file || !old || !new {
                return None;
            }
            (old_left, new_left) = gitcomet_core::diff::unified_hunk_counts(line.as_bytes())?;
            hunk = true;
        } else if line.starts_with("--- ") || line.starts_with("+++ ") {
            if !file || hunk {
                return None;
            }
            let is_old = line.starts_with("--- ");
            if (is_old && (old || new)) || (!is_old && (!old || new)) {
                return None;
            }
            let name = line.get(4..)?.split('\t').next()?;
            if name != "/dev/null"
                && gitcomet_core::diff::unified_diff_file_path(["diff --git ", line]).as_deref()
                    != Some(expected)
            {
                return None;
            }
            if is_old {
                old = true;
            } else {
                new = true;
            }
        } else if !line.is_empty()
            && (!file
                || hunk
                || !(line.starts_with("new file mode ") || line.starts_with("deleted file mode ")))
        {
            return None;
        }
    }
    (file && old && new && hunk && old_left == 0 && new_left == 0).then_some(())
}

#[cfg(test)]
mod tests;
