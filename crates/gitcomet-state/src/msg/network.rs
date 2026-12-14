use super::Msg;
use crate::model::{CheckedNetworkCommand, RepoId};
use gitcomet_core::services::PullMode;
use std::sync::Arc;

impl Msg {
    pub fn pull(
        repo_id: RepoId,
        mode: PullMode,
        checked: Option<Arc<CheckedNetworkCommand>>,
    ) -> Self {
        Self::Pull {
            repo_id,
            mode,
            checked,
        }
    }
    pub fn push(repo_id: RepoId, checked: Option<Arc<CheckedNetworkCommand>>) -> Self {
        Self::Push { repo_id, checked }
    }
}
