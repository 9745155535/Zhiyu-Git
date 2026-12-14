use super::*;
use crate::test_support::{git_stdout, git_success, init_test_repo, open_repo, write_file};
use gitcomet_core::services::{GitRepository, SelectedCommit};
use std::{fs, path::PathBuf};

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    init_test_repo(root.path());
    write_file(root.path(), "[审批].txt", "base\n");
    write_file(root.path(), "删除.txt", "delete me\n");
    git_success(root.path(), &["add", "."]);
    git_success(root.path(), &["commit", "-m", "base"]);
    root
}

fn plan(repo: &GixRepo, paths: &[&str]) -> StagedCommit {
    let branch = repo.current_branch_impl().unwrap();
    StagedCommit {
        checkout: SelectedCommit {
            paths: paths.iter().map(PathBuf::from).collect(),
            expected_head: repo.head_commit_id_impl().unwrap(),
            expected_branch: (!branch.is_empty() && branch != "HEAD").then_some(branch),
        },
        index_fingerprint: repo.staged_commit_fingerprint().unwrap().unwrap(),
    }
}

#[test]
fn staged_commit_keeps_later_worktree_edits_and_commits_added_deleted_and_partial_files() {
    let root = fixture();
    let dir = root.path();
    write_file(dir, "[审批].txt", "已暂存 🧪\n");
    write_file(dir, "新增.txt", "新文件\n");
    git_success(dir, &["add", "--", "[审批].txt", "新增.txt"]);
    git_success(dir, &["rm", "--", "删除.txt"]);
    let repo = open_repo(dir);
    let selection = plan(&repo, &["[审批].txt", "新增.txt", "删除.txt"]);
    write_file(dir, "[审批].txt", "稍后未暂存\n");
    write_file(dir, "新增.txt", "新文件稍后修改\n");
    write_file(dir, "不提交.txt", "未跟踪\n");
    assert_eq!(
        repo.staged_commit_fingerprint().unwrap().as_ref(),
        Some(&selection.index_fingerprint)
    );
    let outcome = repo
        .commit_staged_with_hooks("提交暂存\n\n说明", &selection, None, GitHooks::Run)
        .unwrap();
    assert_ne!(outcome.pre_head, outcome.post_head);
    assert_eq!(git_stdout(dir, &["show", "HEAD:[审批].txt"]), "已暂存 🧪");
    assert_eq!(git_stdout(dir, &["show", "HEAD:新增.txt"]), "新文件");
    assert_eq!(
        git_stdout(dir, &["ls-tree", "HEAD", "--", "删除.txt", "不提交.txt"]),
        ""
    );
    assert_eq!(git_stdout(dir, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        fs::read_to_string(dir.join("[审批].txt")).unwrap(),
        "稍后未暂存\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("新增.txt")).unwrap(),
        "新文件稍后修改\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("不提交.txt")).unwrap(),
        "未跟踪\n"
    );
}

#[test]
fn changed_index_is_rejected_even_with_skip_hash_and_preserved_file_timestamp() {
    let root = fixture();
    let dir = root.path();
    git_success(dir, &["config", "index.skipHash", "true"]);
    write_file(dir, "[审批].txt", "first\n");
    git_success(dir, &["add", "--", "[审批].txt"]);
    let repo = open_repo(dir);
    let selection = plan(&repo, &["[审批].txt"]);
    let index = dir.join(".git/index");
    let stamp = index.metadata().unwrap().modified().unwrap();
    write_file(dir, "[审批].txt", "other\n");
    git_success(dir, &["add", "--", "[审批].txt"]);
    fs::File::options()
        .write(true)
        .open(&index)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(stamp))
        .unwrap();
    let bytes = fs::read(&index).unwrap();
    let error = repo
        .commit_staged_with_hooks("stale", &selection, None, GitHooks::Run)
        .unwrap_err();
    assert!(
        error.to_string().contains("Staged content changed"),
        "{error}"
    );
    assert_eq!(
        repo.head_commit_id_impl().unwrap(),
        selection.checkout.expected_head
    );
    assert_eq!(fs::read(index).unwrap(), bytes);
    assert_eq!(git_stdout(dir, &["show", ":[审批].txt"]), "other");
}

#[test]
fn failed_hook_can_modify_its_private_index_without_destroying_reviewed_index() {
    let root = fixture();
    let dir = root.path();
    write_file(dir, "[审批].txt", "staged\n");
    git_success(dir, &["add", "--", "[审批].txt"]);
    let repo = open_repo(dir);
    let selection = plan(&repo, &["[审批].txt"]);
    let index = fs::read(dir.join(".git/index")).unwrap();
    let hook = dir.join(".git/hooks/pre-commit");
    fs::write(
        &hook,
        "#!/bin/sh\ngit reset -q HEAD -- .\necho blocked >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(
        repo.commit_staged_with_hooks("blocked", &selection, None, GitHooks::Run)
            .is_err()
    );
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    assert_eq!(
        repo.head_commit_id_impl().unwrap(),
        selection.checkout.expected_head
    );
    assert!(!dir.join(".git/index.lock").exists());
    repo.commit_staged_with_hooks("skip explicitly", &selection, None, GitHooks::Skip)
        .unwrap();
    assert_eq!(git_stdout(dir, &["show", "HEAD:[审批].txt"]), "staged");
}

#[test]
fn staged_commit_rejects_branch_change_and_an_existing_index_lock() {
    let root = fixture();
    let dir = root.path();
    write_file(dir, "[审批].txt", "staged\n");
    git_success(dir, &["add", "--", "[审批].txt"]);
    let repo = open_repo(dir);
    let selection = plan(&repo, &["[审批].txt"]);
    let lock = dir.join(".git/index.lock");
    fs::write(&lock, "other writer").unwrap();
    assert!(
        repo.commit_staged_with_hooks("locked", &selection, None, GitHooks::Run)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&lock).unwrap(), "other writer");
    fs::remove_file(lock).unwrap();
    git_success(dir, &["switch", "-c", "other"]);
    assert!(
        repo.commit_staged_with_hooks("wrong branch", &selection, None, GitHooks::Run)
            .unwrap_err()
            .to_string()
            .contains("Branch or HEAD changed")
    );
    assert_eq!(git_stdout(dir, &["show", ":[审批].txt"]), "staged");
}

#[test]
fn unborn_and_linked_worktree_staged_commits_use_their_own_indexes() {
    let empty = tempfile::tempdir().unwrap();
    init_test_repo(empty.path());
    write_file(empty.path(), "首个.txt", "first\n");
    git_success(empty.path(), &["add", "."]);
    let repo = open_repo(empty.path());
    let selection = plan(&repo, &["首个.txt"]);
    assert!(selection.checkout.expected_head.is_none());
    repo.commit_staged_with_hooks("first", &selection, None, GitHooks::Run)
        .unwrap();
    let parent = tempfile::tempdir().unwrap();
    let worktree = parent.path().join("linked");
    git_success(
        empty.path(),
        &[
            "worktree",
            "add",
            "-b",
            "linked",
            worktree.to_str().unwrap(),
        ],
    );
    let original_index = fs::read(empty.path().join(".git/index")).unwrap();
    let original_head = repo.head_commit_id_impl().unwrap();
    write_file(&worktree, "首个.txt", "linked staged\n");
    git_success(&worktree, &["add", "."]);
    let linked = open_repo(&worktree);
    linked
        .commit_staged_with_hooks("linked", &plan(&linked, &["首个.txt"]), None, GitHooks::Run)
        .unwrap();
    assert_eq!(repo.head_commit_id_impl().unwrap(), original_head);
    assert_eq!(
        fs::read(empty.path().join(".git/index")).unwrap(),
        original_index
    );
    assert_eq!(
        fs::read_to_string(empty.path().join("首个.txt")).unwrap(),
        "first\n"
    );
}
