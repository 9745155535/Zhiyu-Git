//! Actual local transports: failed reviewed operations must preserve user work.
use super::{dispatch, finished, fixture, git, local_remote, push, read, store_with_inactive};
use crate::model::{CheckedNetworkCommand, GitHookOperationStatus};
use gitcomet_core::{
    network_target::NetworkTarget,
    services::{CancellationToken, GitBackend, PullMode},
};
use std::path::{Path, PathBuf};

fn remote_pair(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let path = fixture(root, "功能 项目");
    let remote = local_remote(root, &path);
    git(&path, &["push", "-qu", "origin", "main"]);
    let other = root.join("远端协作目录");
    git(
        root,
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&other, &["config", key, value]);
    }
    (path, remote, other)
}

fn commit_file(path: &Path, file: &str, text: &str) {
    std::fs::write(path.join(file), text).unwrap();
    git(path, &["add", "--", file]);
    git(path, &["commit", "-qm", "fixture change"]);
}

fn drafts(path: &Path) {
    std::fs::write(path.join("未跟踪 草稿.txt"), "草稿 🙂\n").unwrap();
    std::fs::write(path.join("暂存.txt"), "已暂存\n").unwrap();
    git(path, &["add", "--", "暂存.txt"]);
    std::fs::write(path.join("暂存.txt"), "暂存后的修改\n").unwrap();
}

#[derive(Debug, PartialEq)]
struct LocalState {
    head: String,
    branch: String,
    index: String,
    staged: String,
    unstaged: String,
    files: Vec<Option<Vec<u8>>>,
}

fn local_state(path: &Path) -> LocalState {
    LocalState {
        head: git(path, &["rev-parse", "HEAD"]),
        branch: git(path, &["symbolic-ref", "--short", "HEAD"]),
        index: git(path, &["ls-files", "--stage"]),
        staged: git(path, &["diff", "--cached", "--binary"]),
        unstaged: git(path, &["diff", "--binary"]),
        files: ["审批.txt", "暂存.txt", "未跟踪 草稿.txt"]
            .into_iter()
            .map(|file| std::fs::read(path.join(file)).ok())
            .collect(),
    }
}

#[test]
fn checked_network_diverged_ff_pull_and_non_ff_push_preserve_head_index_and_chinese_drafts() {
    for pulling in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let (path, remote, other) = remote_pair(temp.path());
        commit_file(&other, "远端.txt", "远端提交\n");
        git(&other, &["push", "-q"]);
        commit_file(&path, "本地.txt", "本地提交\n");
        drafts(&path);
        let before = local_state(&path);
        let remote_head = git(&remote, &["rev-parse", "refs/heads/main"]);
        let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
        let request = if pulling {
            CheckedNetworkCommand::pull(lifetime, read(&path), PullMode::FastForwardOnly).unwrap()
        } else {
            push(lifetime, &path)
        };
        dispatch(&store, id, &request);
        assert_eq!(
            finished(&store, id, &request),
            GitHookOperationStatus::Failed
        );
        assert_eq!(local_state(&path), before, "pulling={pulling}");
        assert!(
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .unwrap()
                .feedback
                .command_log
                .last()
                .unwrap()
                .reviewed_network
        );
        assert_eq!(git(&remote, &["rev-parse", "refs/heads/main"]), remote_head);
        assert!(!path.join(".git/MERGE_HEAD").exists());
        assert!(!path.join(".git/rebase-merge").exists());
        assert!(
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .unwrap()
                .feedback
                .last_error
                .as_ref()
                .is_some_and(|error| !error.is_empty())
        );
        store.shutdown_for_test().recv().unwrap();
    }
}

#[test]
fn checked_network_pull_refuses_to_overwrite_staged_or_unstaged_chinese_files() {
    for mode in [PullMode::FastForwardOnly, PullMode::Merge, PullMode::Rebase] {
        for staged in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let (path, remote, other) = remote_pair(temp.path());
            commit_file(&other, "审批.txt", "远端审批\n");
            git(&other, &["push", "-q"]);
            drafts(&path);
            std::fs::write(path.join("审批.txt"), "本地未提交审批 🙂\n").unwrap();
            if staged {
                git(&path, &["add", "--", "审批.txt"]);
            }
            let before = local_state(&path);
            let remote_head = git(&remote, &["rev-parse", "refs/heads/main"]);
            let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
            let request = CheckedNetworkCommand::pull(lifetime, read(&path), mode).unwrap();
            dispatch(&store, id, &request);
            assert_eq!(
                finished(&store, id, &request),
                GitHookOperationStatus::Failed
            );
            assert_eq!(local_state(&path), before, "mode={mode:?}, staged={staged}");
            assert_eq!(git(&remote, &["rev-parse", "refs/heads/main"]), remote_head);
            assert!(!path.join(".git/MERGE_HEAD").exists());
            assert!(!path.join(".git/rebase-merge").exists());
            store.shutdown_for_test().recv().unwrap();
        }
    }
}

#[test]
fn checked_network_merge_and_rebase_conflicts_remain_resolvable_and_abort_restores_the_project() {
    for mode in [PullMode::Merge, PullMode::Rebase] {
        let temp = tempfile::tempdir().unwrap();
        let (path, remote, other) = remote_pair(temp.path());
        commit_file(&other, "审批.txt", "远端审批\n");
        git(&other, &["push", "-q"]);
        commit_file(&path, "审批.txt", "本地审批\n");
        std::fs::write(path.join("未跟踪 草稿.txt"), "草稿 🙂\n").unwrap();
        let before = local_state(&path);
        let remote_head = git(&remote, &["rev-parse", "refs/heads/main"]);
        let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
        let request = CheckedNetworkCommand::pull(lifetime, read(&path), mode).unwrap();
        dispatch(&store, id, &request);
        assert_eq!(
            finished(&store, id, &request),
            GitHookOperationStatus::Failed
        );
        let unmerged = git(&path, &["ls-files", "--unmerged"]);
        assert!(!unmerged.is_empty(), "mode={mode:?}");
        let conflicted = std::fs::read(path.join("审批.txt")).unwrap();
        let feedback = store.snapshot();
        let error = feedback
            .repos
            .iter()
            .find(|repo| repo.id == id)
            .unwrap()
            .feedback
            .last_error
            .as_ref()
            .unwrap();
        assert!(error.to_lowercase().contains("conflict"), "{error}");
        let text = std::str::from_utf8(&conflicted).unwrap();
        assert!(text.contains("<<<<<<<") && text.contains("本地审批") && text.contains("远端审批"));
        assert_eq!(
            std::fs::read_to_string(path.join("未跟踪 草稿.txt")).unwrap(),
            "草稿 🙂\n"
        );
        if mode == PullMode::Merge {
            assert!(path.join(".git/MERGE_HEAD").is_file());
            // Another reviewed update must not replace an existing conflict.
            let retry = CheckedNetworkCommand::pull(lifetime, read(&path), mode).unwrap();
            dispatch(&store, id, &retry);
            assert_eq!(finished(&store, id, &retry), GitHookOperationStatus::Failed);
            assert_eq!(std::fs::read(path.join("审批.txt")).unwrap(), conflicted);
            assert_eq!(git(&path, &["ls-files", "--unmerged"]), unmerged);
            git(&path, &["merge", "--abort"]);
        } else {
            assert!(path.join(".git/rebase-merge").is_dir());
            let repo = gitcomet_git_gix::GixBackend.open(&path).unwrap();
            assert!(NetworkTarget::read(repo.as_ref(), &CancellationToken::new()).is_err());
            drop(repo);
            git(&path, &["rebase", "--abort"]);
        }
        assert_eq!(local_state(&path), before, "mode={mode:?}");
        assert_eq!(git(&remote, &["rev-parse", "refs/heads/main"]), remote_head);
        store.shutdown_for_test().recv().unwrap();
    }
}

#[test]
fn checked_network_offline_transport_fails_without_mutation_then_a_fresh_review_can_retry() {
    let temp = tempfile::tempdir().unwrap();
    let (path, remote, other) = remote_pair(temp.path());
    commit_file(&other, "远端.txt", "远端新增\n");
    git(&other, &["push", "-q"]);
    drafts(&path);
    let before = local_state(&path);
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    let request =
        CheckedNetworkCommand::pull(lifetime, read(&path), PullMode::FastForwardOnly).unwrap();
    let offline = temp.path().join("离线 remote.git");
    std::fs::rename(&remote, &offline).unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Failed
    );
    assert_eq!(local_state(&path), before);
    std::fs::rename(&offline, &remote).unwrap();
    let retry =
        CheckedNetworkCommand::pull(lifetime, read(&path), PullMode::FastForwardOnly).unwrap();
    assert_ne!(request.id(), retry.id());
    dispatch(&store, id, &retry);
    assert_eq!(
        finished(&store, id, &retry),
        GitHookOperationStatus::Succeeded
    );
    let after = local_state(&path);
    assert_eq!(after.head, git(&other, &["rev-parse", "HEAD"]));
    assert_eq!(after.branch, before.branch);
    assert_eq!(after.staged, before.staged);
    assert_eq!(after.unstaged, before.unstaged);
    assert_eq!(after.files, before.files);
    assert_eq!(
        std::fs::read_to_string(path.join("远端.txt")).unwrap(),
        "远端新增\n"
    );
    store.shutdown_for_test().recv().unwrap();
}
