//! Reviewed requests use the ordinary operation lifecycle and an exclusive gate.
use super::{GitOperationTask, RepoId, StoreWorkerSender, TaskExecutor, run_with_git_auth};
use crate::model::{AppState, CheckedNetworkCommand, NetworkAction};
use crate::msg::RepoCommandKind;
use gitcomet_core::auth::StagedGitAuth;
use gitcomet_core::domain::RepositoryRequirement;
use gitcomet_core::error::{Error, ErrorKind};
use gitcomet_core::path_utils::canonicalize_or_original;
use gitcomet_core::services::{
    CancellationToken, CommandOutput, GitBackend, GitHooks, GitRepository, PullFetchScope, Result,
    SafePushAfterCommitTarget, UPSTREAM_CONFIG_WRITE_FAILED,
};
use std::sync::{Arc, RwLock};

pub(super) struct Work {
    pub(super) repo_id: RepoId,
    pub(super) checked: Arc<CheckedNetworkCommand>,
    pub(super) action: NetworkAction,
    pub(super) scope: PullFetchScope,
    pub(super) auth: Option<StagedGitAuth>,
}

pub(super) struct Command {
    pub(super) repo_id: RepoId,
    pub(super) checked: Option<Arc<CheckedNetworkCommand>>,
    pub(super) action: NetworkAction,
    pub(super) scope: PullFetchScope,
    pub(super) auth: Option<StagedGitAuth>,
}

pub(super) fn dispatch_effect(
    executor: &TaskExecutor,
    repos: &crate::store::repository_runtime::RepositoryRuntimes,
    state: &Arc<RwLock<Arc<AppState>>>,
    backend: &Arc<dyn GitBackend>,
    msg_tx: StoreWorkerSender,
    effect: crate::msg::RepoCommandEffect,
) {
    let command = match effect {
        crate::msg::RepoCommandEffect::Pull {
            repo_id,
            mode,
            scope,
            auth,
            checked,
        } => Command {
            repo_id,
            checked,
            action: NetworkAction::Pull(mode),
            scope,
            auth,
        },
        crate::msg::RepoCommandEffect::Push {
            repo_id,
            auth,
            checked,
        } => Command {
            repo_id,
            checked,
            action: NetworkAction::Push,
            scope: PullFetchScope::UpstreamBranch,
            auth,
        },
        _ => unreachable!("network dispatcher only receives Pull and Push"),
    };
    dispatch(executor, repos, state, backend, msg_tx, command);
}

pub(super) fn dispatch(
    executor: &TaskExecutor,
    repos: &crate::store::repository_runtime::RepositoryRuntimes,
    state: &Arc<RwLock<Arc<AppState>>>,
    backend: &Arc<dyn GitBackend>,
    msg_tx: StoreWorkerSender,
    command: Command,
) {
    let Command {
        repo_id,
        checked,
        action,
        scope,
        auth,
    } = command;
    if let Some(checked) = checked {
        schedule(
            executor,
            state,
            backend,
            msg_tx,
            Work {
                repo_id,
                checked,
                action,
                scope,
                auth,
            },
        );
    } else {
        match action {
            NetworkAction::Pull(mode) => super::schedule_pull(
                executor,
                repos,
                msg_tx,
                repo_id,
                mode,
                scope,
                super::tracking_branch_context(state, repo_id)
                    .map(|(local, upstream)| format!("{upstream} → {local}"))
                    .or_else(|| super::current_branch_context(state, repo_id)),
                auth,
            ),
            NetworkAction::Push => super::schedule_push(
                executor,
                repos,
                msg_tx,
                repo_id,
                super::tracking_branch_context(state, repo_id),
                auth,
            ),
        }
    }
}

pub(super) fn schedule(
    executor: &TaskExecutor,
    state: &Arc<RwLock<Arc<AppState>>>,
    backend: &Arc<dyn GitBackend>,
    msg_tx: StoreWorkerSender,
    work: Work,
) {
    let state = Arc::clone(state);
    let backend = Arc::clone(backend);
    let foreground = msg_tx
        .auto_fetch
        .admission()
        .reserve(work.checked.target().common_dir.clone());
    executor.spawn(move || {
        if !msg_tx.is_alive() || msg_tx.is_cancelled() {
            work.checked.cancel();
            return;
        }
        let command = match work.action {
            NetworkAction::Pull(mode) => RepoCommandKind::Pull {
                mode,
                checked: Some(Arc::clone(&work.checked)),
            },
            NetworkAction::Push => RepoCommandKind::Push {
                checked: Some(Arc::clone(&work.checked)),
            },
        };
        let target = work.checked.target();
        let destination = work.checked.destination();
        let remote = format!("{}/{}", destination.remote, destination.branch);
        let context = match work.action {
            NetworkAction::Pull(_) => format!("{remote} → {}", target.branch),
            NetworkAction::Push => format!("{} → {remote}", target.branch),
        };
        let operation = GitOperationTask::start_with_progress_lane(
            work.repo_id,
            command.hook_activity_label(),
            Some(context),
            true,
            &msg_tx,
        );
        work.checked.started(operation.id());
        operation.command_started();
        let result = {
            let _scope = operation.attach();
            foreground.wait(operation.cancellation()).and_then(|()| {
                execute(
                    backend.as_ref(),
                    &state,
                    &msg_tx,
                    &work,
                    operation.cancellation(),
                )
            })
        };
        drop(foreground);
        operation.finish(
            GitOperationTask::outcome(&result),
            command.finished(work.repo_id, result),
        );
    });
}

fn execute(
    backend: &dyn GitBackend,
    state: &RwLock<Arc<AppState>>,
    msg_tx: &StoreWorkerSender,
    work: &Work,
    cancellation: &CancellationToken,
) -> Result<CommandOutput> {
    let checked = &work.checked;
    checked.check_cancelled(cancellation)?;
    if checked.action() != work.action {
        return Err(stale("The reviewed Git operation changed."));
    }
    let gate = crate::store::mutation_gate::for_common_dir(checked.target().common_dir.clone());
    let _mutation = gate.write().unwrap_or_else(|error| error.into_inner());
    checked.check_cancelled(cancellation)?;
    let current = state
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .repos
        .iter()
        .find(|repo| repo.id == work.repo_id && repo.lifetime() == checked.lifetime())
        .map(|repo| repo.spec.workdir.clone());
    if current.map(canonicalize_or_original).as_ref() != Some(&checked.target().workdir) {
        return Err(stale(
            "The project was closed, replaced or moved before the operation started.",
        ));
    }
    let repo = backend.open_cancellable(&checked.target().workdir, cancellation)?;
    let _lease = repo.acquire_operation_lease()?;
    checked.target().validate(repo.as_ref(), cancellation)?;
    if checked.target().branch.starts_with("adjusted/")
        && repo.large_file_support(cancellation)?.annex.uuid.is_some()
    {
        return Err(stale(
            "Use this project's git-annex sync controls for an adjusted branch.",
        ));
    }
    if matches!(work.action, NetworkAction::Pull(_)) {
        crate::store::repository_requirement::check(
            repo.as_ref(),
            RepositoryRequirement::WorkingTree,
        )?;
    }
    checked.check_cancelled(cancellation)?;
    let result = run_with_git_auth(work.auth.clone(), || {
        execute_destination(repo.as_ref(), work)
    });
    repo.release_object_store();
    super::super::repo_load::release_all_worktree_scan_handles();
    msg_tx.refresh_other_tracking(work.repo_id, repo.as_ref());
    result
}

fn execute_destination(repo: &dyn GitRepository, work: &Work) -> Result<CommandOutput> {
    let checked = &work.checked;
    match work.action {
        NetworkAction::Pull(mode) => {
            let output = repo.pull_from_with_output(checked.destination(), mode, work.scope)?;
            if checked.publish_upstream() {
                repo.set_upstream_branch_with_output(
                    &checked.target().branch,
                    checked.destination(),
                )
                .map_err(|error| {
                    stale(&format!(
                        "The update completed, but saving its tracking branch failed: {error}"
                    ))
                })?;
            }
            Ok(output)
        }
        NetworkAction::Push => {
            let destination = checked.destination();
            let target = SafePushAfterCommitTarget {
                remote: destination.remote.clone(),
                branch: destination.branch.clone(),
                local_branch: checked.target().branch.clone(),
                local_head: checked.target().head.clone(),
            };
            let output = repo.push_after_commit_with_hooks(
                &target,
                checked.publish_upstream(),
                GitHooks::Run,
            )?;
            if output.stderr.contains(UPSTREAM_CONFIG_WRITE_FAILED) {
                return Err(stale(&format!(
                    "The push completed, but saving its tracking branch failed: {}",
                    output.stderr
                )));
            }
            Ok(output)
        }
    }
}

fn stale(message: &str) -> Error {
    Error::new(ErrorKind::Backend(message.to_owned()))
}
