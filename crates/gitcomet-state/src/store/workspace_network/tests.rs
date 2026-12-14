use crate::model::Loadable;
use crate::msg::Msg;
use crate::store::AppStore;
use gitcomet_core::network_target::NetworkTarget;
use gitcomet_core::path_utils::canonicalize_or_original;
use gitcomet_core::services::{CancellationToken, GitBackend};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn git(path: &Path, args: &[&str]) -> String {
    let output = gitcomet_core::test_support::git_fixture::git_command()
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

pub(super) fn fixture(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    std::fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-q", "-b", "main"]);
    git(&path, &["config", "user.name", "Test"]);
    git(&path, &["config", "user.email", "test@example.invalid"]);
    git(&path, &["config", "commit.gpgsign", "false"]);
    git(&path, &["config", "core.autocrlf", "false"]);
    std::fs::write(path.join("审批.txt"), "原文\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "initial"]);
    git(
        &path,
        &["remote", "add", "origin", "https://example.invalid/one.git"],
    );
    git(&path, &["config", "branch.main.remote", "origin"]);
    git(&path, &["config", "branch.main.merge", "refs/heads/main"]);
    canonicalize_or_original(path)
}

pub(super) fn read(path: &Path) -> NetworkTarget {
    let repo = gitcomet_git_gix::GixBackend.open(path).unwrap();
    NetworkTarget::read(repo.as_ref(), &CancellationToken::new()).unwrap()
}

#[test]
fn workspace_sync_review_is_local_preserves_dirty_files_and_rejects_changed_destinations() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "中文 项目");
    let target = read(&path);
    let before_head = git(&path, &["rev-parse", "HEAD"]);
    std::fs::write(path.join("审批.txt"), "未提交 中文 🙂\n").unwrap();
    let before_index = git(&path, &["ls-files", "--stage"]);
    let validate = || {
        let repo = gitcomet_git_gix::GixBackend.open(&path).unwrap();
        target.validate(repo.as_ref(), &CancellationToken::new())
    };
    assert!(
        validate().is_ok(),
        "dirty working files are not a changed push destination"
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), before_head);
    assert_eq!(git(&path, &["ls-files", "--stage"]), before_index);
    assert_eq!(
        std::fs::read_to_string(path.join("审批.txt")).unwrap(),
        "未提交 中文 🙂\n"
    );
    git(&path, &["checkout", "-qb", "feature/审批"]);
    assert!(
        validate().is_err(),
        "same HEAD on a different branch is stale"
    );
    git(&path, &["checkout", "-q", "main"]);
    assert!(validate().is_ok());
    git(
        &path,
        &["config", "branch.main.merge", "refs/heads/another"],
    );
    assert!(validate().is_err());
    git(&path, &["config", "branch.main.merge", "refs/heads/main"]);
    assert!(validate().is_ok());
    git(
        &path,
        &[
            "config",
            "remote.origin.pushurl",
            "https://example.invalid/different.git",
        ],
    );
    assert!(
        validate().is_err(),
        "push URL is part of the remote signature"
    );
    git(&path, &["config", "--unset", "remote.origin.pushurl"]);
    assert!(validate().is_ok());
    git(&path, &["add", "审批.txt"]);
    git(&path, &["commit", "-qm", "changed"]);
    assert!(
        validate().is_err(),
        "new local commits require a fresh review"
    );
}

#[test]
fn workspace_sync_review_keeps_untracked_branches_available_for_explicit_publication() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "待首次推送");
    git(&path, &["checkout", "-qb", "feature/审批"]);
    let target = read(&path);
    assert_eq!(target.branch, "feature/审批");
    assert_eq!(target.upstream, None);
    assert_eq!(target.remotes, vec!["origin"]);
    git(&path, &["checkout", "--detach", "-q"]);
    let repo = gitcomet_git_gix::GixBackend.open(&path).unwrap();
    assert!(NetworkTarget::read(repo.as_ref(), &CancellationToken::new()).is_err());
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(NetworkTarget::read(repo.as_ref(), &cancelled).is_err());
}

#[test]
fn workspace_sync_preview_reads_unvisited_projects_without_loading_their_history() {
    let temp = tempfile::tempdir().unwrap();
    let first = fixture(temp.path(), "后端");
    let second = fixture(temp.path(), "前端");
    let missing = temp.path().join("离线项目");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    store.dispatch(Msg::RestoreSession {
        open_repos: vec![first.clone(), second.clone(), missing.clone()],
        active_repo: Some(first.clone()),
    });
    crate::store::tests::worktree_redirect::wait_until("active workspace project", || {
        store
            .snapshot()
            .repos
            .iter()
            .any(|repo| repo.spec.workdir == first && matches!(repo.open, Loadable::Ready(())))
    });
    let rows = store.preview_workspace_sync(&CancellationToken::new());
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .find(|row| row.workdir == second)
            .unwrap()
            .target
            .is_ok()
    );
    assert!(
        rows.iter()
            .find(|row| row.workdir == missing)
            .unwrap()
            .target
            .is_err()
    );
    let snapshot = store.snapshot();
    let inactive = snapshot
        .repos
        .iter()
        .find(|repo| repo.spec.workdir == second)
        .unwrap();
    assert!(matches!(inactive.open, Loadable::NotLoaded));
    assert!(matches!(inactive.history_state.log, Loadable::NotLoaded));
    assert!(
        store
            .attached_repository(inactive.id, inactive.lifetime())
            .is_none()
    );
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(store.preview_workspace_sync(&cancelled).is_empty());
    store.shutdown_for_test().recv().unwrap();
}
