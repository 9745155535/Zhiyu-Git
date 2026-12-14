use super::tests::{fixture, git, read};
use crate::model::{
    CheckedNetworkCommand, GitHookOperationStatus, Loadable, NetworkAction, RepoId,
};
use crate::msg::{Msg, RepoCommandKind};
use crate::store::AppStore;
use crate::store::tests::worktree_redirect::wait_until;
use gitcomet_core::domain::Upstream;
use gitcomet_core::services::{CancellationToken, PullMode};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod conflict_tests;
mod destination_tests;

fn local_remote(root: &Path, path: &Path) -> PathBuf {
    let remote = root.join("中文 remote.git");
    std::fs::create_dir(&remote).unwrap();
    git(&remote, &["init", "--bare", "-q", "-b", "main"]);
    git(
        path,
        &["remote", "set-url", "origin", remote.to_str().unwrap()],
    );
    remote
}

fn store_with_inactive(
    root: &Path,
    inactive: &Path,
) -> (
    AppStore,
    smol::channel::Receiver<crate::msg::StoreEvent>,
    RepoId,
    u64,
) {
    let active = fixture(root, "当前项目");
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    store.dispatch(Msg::RestoreSession {
        open_repos: vec![active.clone(), inactive.to_owned()],
        active_repo: Some(active.clone()),
    });
    wait_until("workspace restored", || {
        store
            .snapshot()
            .repos
            .iter()
            .any(|repo| repo.spec.workdir == active && matches!(repo.open, Loadable::Ready(())))
    });
    let snapshot = store.snapshot();
    let repo = snapshot
        .repos
        .iter()
        .find(|repo| repo.spec.workdir == inactive)
        .unwrap();
    (store.clone(), events, repo.id, repo.lifetime())
}

fn dispatch(store: &AppStore, repo_id: RepoId, request: &Arc<CheckedNetworkCommand>) {
    store.dispatch(match request.action() {
        NetworkAction::Pull(mode) => Msg::pull(repo_id, mode, Some(Arc::clone(request))),
        NetworkAction::Push => Msg::push(repo_id, Some(Arc::clone(request))),
    });
}

fn finished(
    store: &AppStore,
    repo_id: RepoId,
    request: &CheckedNetworkCommand,
) -> GitHookOperationStatus {
    wait_until("reviewed operation completed", || {
        let snapshot = store.snapshot();
        let repo = snapshot
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .unwrap();
        repo.feedback.hook_activity.iter().any(|operation| {
            Some(operation.id) == request.operation_id() && !operation.status.is_active()
        }) && repo.pull_in_flight == 0
            && repo.push_in_flight == 0
    });
    let snapshot = store.snapshot();
    let repo = snapshot
        .repos
        .iter()
        .find(|repo| repo.id == repo_id)
        .unwrap();
    assert_eq!(repo.worktree_pull_in_flight, 0);
    assert!(matches!(repo.open, Loadable::NotLoaded) || repo.is_backend_parked());
    assert!(matches!(repo.history_state.log, Loadable::NotLoaded));
    assert!(!repo.loads_in_flight.log_in_flight());
    assert!(
        store
            .attached_repository(repo.id, repo.lifetime())
            .is_none()
    );
    repo.feedback
        .hook_activity
        .iter()
        .find(|operation| Some(operation.id) == request.operation_id())
        .unwrap()
        .status
}

fn push(lifetime: u64, path: &Path) -> Arc<CheckedNetworkCommand> {
    let target = read(path);
    let destination = target.upstream.clone().unwrap_or_else(|| Upstream {
        remote: "origin".into(),
        branch: target.branch.clone(),
    });
    CheckedNetworkCommand::push(lifetime, target, destination).unwrap()
}

#[test]
fn checked_network_first_push_from_unvisited_project_preserves_chinese_draft() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "功能 项目");
    let remote = local_remote(temp.path(), &path);
    git(&path, &["checkout", "-qb", "feature/审批"]);
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    std::fs::write(path.join("审批.txt"), "未提交 中文 🙂\n").unwrap();
    let before_index = git(&path, &["ls-files", "--stage"]);
    let request = push(lifetime, &path);
    assert!(request.publish_upstream());
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/feature/审批"]),
        git(&path, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        git(&path, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/feature/审批"
    );
    assert_eq!(git(&path, &["ls-files", "--stage"]), before_index);
    assert_eq!(
        std::fs::read_to_string(path.join("审批.txt")).unwrap(),
        "未提交 中文 🙂\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn checked_network_ff_pull_from_unvisited_project_preserves_unrelated_draft() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "更新 项目");
    let remote = local_remote(temp.path(), &path);
    git(&path, &["push", "-qu", "origin", "main"]);
    let other = temp.path().join("另一份代码");
    git(
        temp.path(),
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    git(&other, &["config", "user.name", "Test"]);
    git(&other, &["config", "user.email", "test@example.invalid"]);
    git(&other, &["config", "commit.gpgsign", "false"]);
    std::fs::write(other.join("新增.txt"), "远端更新\n").unwrap();
    git(&other, &["add", "."]);
    git(&other, &["commit", "-qm", "remote update"]);
    git(&other, &["push", "-q"]);
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    std::fs::write(path.join("审批.txt"), "本地草稿\n").unwrap();
    let request =
        CheckedNetworkCommand::pull(lifetime, read(&path), PullMode::FastForwardOnly).unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(
        git(&path, &["rev-parse", "HEAD"]),
        git(&other, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        std::fs::read_to_string(path.join("审批.txt")).unwrap(),
        "本地草稿\n"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("新增.txt")).unwrap(),
        "远端更新\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn checked_network_queued_push_revalidates_branch_head_remote_and_lifetime() {
    for changed in ["branch", "head", "pushurl", "lifetime"] {
        let temp = tempfile::tempdir().unwrap();
        let path = fixture(temp.path(), "排队项目");
        let remote = local_remote(temp.path(), &path);
        let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
        let request = push(lifetime + u64::from(changed == "lifetime"), &path);
        let gate = crate::store::mutation_gate::for_common_dir(request.target().common_dir.clone());
        let guard = gate.write().unwrap();
        dispatch(&store, id, &request);
        wait_until("queued push registered", || {
            request.operation_id().is_some()
        });
        assert_eq!(
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .unwrap()
                .push_in_flight,
            1
        );
        match changed {
            "branch" => {
                git(&path, &["checkout", "-qb", "feature/另一分支"]);
            }
            "head" => {
                git(&path, &["commit", "--allow-empty", "-qm", "changed"]);
            }
            "pushurl" => {
                git(
                    &path,
                    &[
                        "config",
                        "remote.origin.pushurl",
                        "https://example.invalid/changed.git",
                    ],
                );
            }
            _ => {}
        }
        drop(guard);
        assert_eq!(
            finished(&store, id, &request),
            GitHookOperationStatus::Failed,
            "{changed}"
        );
        assert!(
            git(&remote, &["for-each-ref", "--format=%(refname)"]).is_empty(),
            "{changed}"
        );
        store.shutdown_for_test().recv().unwrap();
    }
}

#[test]
fn checked_network_cancel_before_dispatch_and_while_queued_never_pushes() {
    for queued in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let path = fixture(temp.path(), "取消项目");
        let remote = local_remote(temp.path(), &path);
        let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
        let request = push(lifetime, &path);
        let gate = crate::store::mutation_gate::for_common_dir(request.target().common_dir.clone());
        let guard = gate.write().unwrap();
        if !queued {
            request.cancel();
        }
        dispatch(&store, id, &request);
        wait_until("cancellable push registered", || {
            request.operation_id().is_some()
        });
        request.cancel();
        drop(guard);
        assert_eq!(
            finished(&store, id, &request),
            GitHookOperationStatus::Cancelled
        );
        assert!(git(&remote, &["for-each-ref", "--format=%(refname)"]).is_empty());
        store.shutdown_for_test().recv().unwrap();
    }
}

#[test]
fn checked_network_auth_replay_keeps_request_identity_and_cancellation() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "凭据重试");
    for pull in [false, true] {
        let request = if pull {
            CheckedNetworkCommand::pull(7, read(&path), PullMode::FastForwardOnly).unwrap()
        } else {
            push(7, &path)
        };
        let kind = if pull {
            RepoCommandKind::Pull {
                mode: PullMode::FastForwardOnly,
                checked: Some(Arc::clone(&request)),
            }
        } else {
            RepoCommandKind::Push {
                checked: Some(Arc::clone(&request)),
            }
        };
        let retry =
            crate::store::reducer::repo_command_replay_msg_for_test(RepoId(9), kind).unwrap();
        let checked = match retry {
            Msg::Pull { checked, .. } | Msg::Push { checked, .. } => checked.unwrap(),
            _ => panic!("unexpected retry"),
        };
        assert!(Arc::ptr_eq(&request, &checked));
        request.cancel();
        assert!(checked.check_cancelled(&CancellationToken::new()).is_err());
    }
}

#[test]
fn checked_network_push_and_cancellation_leave_a_previously_visited_parked_project_unloaded() {
    let temp = tempfile::tempdir().unwrap();
    let paths: Vec<_> = ["后台项目", "项目二", "项目三", "项目四"]
        .into_iter()
        .map(|name| fixture(temp.path(), name))
        .collect();
    let path = &paths[0];
    let remote = local_remote(temp.path(), path);
    git(path, &["checkout", "-qb", "feature/审批"]);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    for path in &paths {
        store.dispatch(Msg::OpenRepo(path.clone()));
        wait_until("visited project opened", || {
            store
                .snapshot()
                .repos
                .iter()
                .any(|repo| repo.spec.workdir == *path && matches!(repo.open, Loadable::Ready(())))
        });
    }
    wait_until("oldest project released its backend", || {
        store
            .snapshot()
            .repos
            .iter()
            .any(|repo| repo.spec.workdir == *path && repo.is_backend_parked())
    });
    let (id, lifetime) = {
        let snapshot = store.snapshot();
        let repo = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == *path)
            .unwrap();
        assert!(matches!(repo.open, Loadable::Ready(())));
        assert!(matches!(repo.history_state.log, Loadable::NotLoaded));
        (repo.id, repo.lifetime())
    };
    let request = push(lifetime, path);
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/feature/审批"]),
        git(path, &["rev-parse", "HEAD"])
    );
    let request = push(lifetime, path);
    request.cancel();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Cancelled
    );
    let snapshot = store.snapshot();
    let repo = snapshot.repos.iter().find(|repo| repo.id == id).unwrap();
    assert!(repo.is_backend_parked());
    assert!(!repo.loads_in_flight.any_in_flight());
    store.shutdown_for_test().recv().unwrap();
}
