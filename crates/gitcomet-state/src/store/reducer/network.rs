use super::prepared::ReducerInputs;
use super::{actions_emit_effects, annex_adjusted_refusal, annex_takeover};
use crate::model::{AppState, CheckedNetworkCommand, RepoId};
use crate::msg::Effect;
use crate::store::repository_runtime::RepositoryRuntimes;
use gitcomet_core::services::PullMode;
use std::sync::Arc;

pub(super) fn pull(
    inputs: &ReducerInputs,
    repos: &RepositoryRuntimes,
    state: &mut AppState,
    repo_id: RepoId,
    mode: PullMode,
    checked: Option<Arc<CheckedNetworkCommand>>,
) -> Vec<Effect> {
    if checked.is_none()
        && let Some(effects) = annex_takeover(inputs, repos, state, repo_id, true)
    {
        return effects;
    }
    actions_emit_effects::pull(repos, state, repo_id, mode, checked)
}

pub(super) fn push(
    inputs: &ReducerInputs,
    repos: &RepositoryRuntimes,
    state: &mut AppState,
    repo_id: RepoId,
    checked: Option<Arc<CheckedNetworkCommand>>,
) -> Vec<Effect> {
    if checked.is_none()
        && let Some(effects) = annex_takeover(inputs, repos, state, repo_id, false)
    {
        return effects;
    }
    actions_emit_effects::push(repos, state, repo_id, checked)
}

pub(super) fn pull_branch(
    inputs: &ReducerInputs,
    repos: &RepositoryRuntimes,
    state: &mut AppState,
    repo_id: RepoId,
    remote: String,
    branch: String,
) -> Vec<Effect> {
    match annex_adjusted_refusal(inputs, state, repo_id, "Pull from another branch") {
        Some(effects) => effects,
        None => actions_emit_effects::pull_branch(repos, state, repo_id, remote, branch),
    }
}
