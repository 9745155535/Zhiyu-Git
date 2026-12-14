//! Local, cancellable review reads for the workspace sync dialog.
use super::AppStore;
use crate::model::RepoId;
use gitcomet_core::network_target::NetworkTarget;
use gitcomet_core::services::CancellationToken;
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceSyncPreview {
    pub repo_id: RepoId,
    pub lifetime: u64,
    pub workdir: PathBuf,
    pub target: Result<NetworkTarget, String>,
}

impl AppStore {
    /// Blocking: call off the UI thread. Parked and never-visited tabs are read
    /// through temporary handles, without opening history or starting watchers.
    pub fn preview_workspace_sync(
        &self,
        cancellation: &CancellationToken,
    ) -> Vec<WorkspaceSyncPreview> {
        let snapshot = self.snapshot();
        let mut rows = Vec::with_capacity(snapshot.repos.len());
        for repo in &snapshot.repos {
            if cancellation.is_cancelled() {
                break;
            }
            let target = self
                .backend
                .open_cancellable(&repo.spec.workdir, cancellation)
                .and_then(|repo| NetworkTarget::read(repo.as_ref(), cancellation))
                .map_err(|error| error.to_string());
            rows.push(WorkspaceSyncPreview {
                repo_id: repo.id,
                lifetime: repo.lifetime(),
                workdir: repo.spec.workdir.clone(),
                target,
            });
        }
        rows
    }
}

#[cfg(test)]
mod execution_tests;
#[cfg(test)]
mod tests;
