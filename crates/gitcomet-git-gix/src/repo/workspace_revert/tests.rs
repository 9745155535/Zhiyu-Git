use super::*;
use crate::test_support::{git_stdout, git_success, init_test_repo, open_repo, write_file};
use gitcomet_core::services::{GitRepository, SelectedCommit};
use std::path::PathBuf;

fn selection(repo: &GixRepo, paths: &[&str]) -> StagedCommit {
    let branch = repo.current_branch_impl().unwrap();
    StagedCommit {
        checkout: SelectedCommit {
            paths: paths.iter().map(PathBuf::from).collect(),
            expected_head: repo.head_commit_id_impl().unwrap(),
            expected_branch: (branch != "HEAD").then_some(branch),
        },
        index_fingerprint: repo.staged_commit_fingerprint_impl().unwrap(),
    }
}

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    init_test_repo(root.path());
    git_success(root.path(), &["config", "core.autocrlf", "false"]);
    write_file(root.path(), ".gitattributes", "*.txt text eol=crlf\n");
    for name in ["[审批].txt", "keep.txt", "deleted.txt"] {
        write_file(root.path(), name, "base\n");
    }
    fs::write(root.path().join("binary.bin"), [0u8, 255, 2, 0, 13, 10]).unwrap();
    git_success(root.path(), &["add", "."]);
    git_success(root.path(), &["commit", "-m", "base"]);
    root
}

#[test]
fn revert_exports_preserve_work_files_index_and_unselected_staging() {
    let root = fixture();
    let dir = root.path();
    for name in ["[审批].txt", "keep.txt", "新增.txt"] {
        write_file(dir, name, "staged\n");
    }
    git_success(dir, &["add", "."]);
    write_file(dir, "[审批].txt", "working later\n");
    write_file(dir, "未跟踪.txt", "untracked\n");
    fs::remove_file(dir.join("deleted.txt")).unwrap();
    let repo = open_repo(dir);
    let selection = selection(
        &repo,
        &[
            "[审批].txt",
            "新增.txt",
            "未跟踪.txt",
            "deleted.txt",
            "binary.bin",
        ],
    );
    let before = fs::read(dir.join(".git/index")).unwrap();
    let head = git_stdout(dir, &["rev-parse", "HEAD"]);
    for mode in [
        WorkspaceRevertMode::KeepStaging,
        WorkspaceRevertMode::IncludeStaging,
    ] {
        let prepared = repo
            .prepare_workspace_revert(&selection, mode, &CancellationToken::new())
            .unwrap();
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), before);
        assert_eq!(git_stdout(dir, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            fs::read(dir.join("[审批].txt")).unwrap(),
            b"working later\n"
        );
        assert!(!dir.join("deleted.txt").exists());
        let exported = |name: &str| {
            prepared
                .files()
                .iter()
                .find(|file| file.path() == Path::new(name))
                .unwrap()
                .export()
        };
        assert_eq!(
            fs::read(exported("[审批].txt").unwrap()).unwrap(),
            if mode == WorkspaceRevertMode::KeepStaging {
                b"staged\r\n".as_slice()
            } else {
                b"base\r\n"
            }
        );
        assert_eq!(
            fs::read(exported("binary.bin").unwrap()).unwrap(),
            [0, 255, 2, 0, 13, 10]
        );
        assert_eq!(
            fs::read(exported("deleted.txt").unwrap()).unwrap(),
            b"base\r\n"
        );
        assert!(exported("未跟踪.txt").is_none());
        assert_eq!(
            exported("新增.txt").is_some(),
            mode == WorkspaceRevertMode::KeepStaging
        );
        let mut transaction = repo
            .begin_workspace_revert(Arc::clone(&prepared), &CancellationToken::new())
            .unwrap();
        let blocked = gitcomet_core::test_support::git_fixture::git_command()
            .arg("-C")
            .arg(dir)
            .args(["add", "--", "keep.txt"])
            .output()
            .unwrap();
        assert!(
            !blocked.status.success(),
            "the real index lock must protect the reviewed staging"
        );
        transaction.publish(&CancellationToken::new()).unwrap();
        assert!(transaction.publish(&CancellationToken::new()).is_err());
        drop(transaction);
        assert!(!dir.join(".git/index.lock").exists());
        assert_eq!(git_stdout(dir, &["show", ":keep.txt"]), "staged");
        assert_eq!(
            fs::read(dir.join("[审批].txt")).unwrap(),
            b"working later\n"
        );
        if mode == WorkspaceRevertMode::KeepStaging {
            assert_eq!(fs::read(dir.join(".git/index")).unwrap(), before);
        } else {
            assert_eq!(git_stdout(dir, &["show", ":[审批].txt"]), "base");
            assert!(!git_stdout(dir, &["ls-files", "-z"]).contains("新增.txt"));
        }
    }
}

#[test]
fn revert_refuses_changed_index_branch_exports_and_revoked_requests() {
    let root = fixture();
    let dir = root.path();
    let repo = open_repo(dir);
    let initial = selection(&repo, &["[审批].txt"]);
    let prepared = repo
        .prepare_workspace_revert(
            &initial,
            WorkspaceRevertMode::KeepStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    write_file(dir, "keep.txt", "external staged\n");
    git_success(dir, &["add", "keep.txt"]);
    let changed = fs::read(dir.join(".git/index")).unwrap();
    assert!(
        repo.begin_workspace_revert(prepared, &CancellationToken::new())
            .is_err()
    );
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), changed);
    let fresh = selection(&repo, &["[审批].txt"]);
    let prepared = repo
        .prepare_workspace_revert(
            &fresh,
            WorkspaceRevertMode::KeepStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    fs::write(prepared.files()[0].export().unwrap(), "changed preparation").unwrap();
    assert!(
        repo.begin_workspace_revert(prepared, &CancellationToken::new())
            .is_err()
    );
    let prepared = repo
        .prepare_workspace_revert(
            &fresh,
            WorkspaceRevertMode::KeepStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    git_success(dir, &["switch", "-c", "feature/审批"]);
    assert!(
        repo.begin_workspace_revert(prepared, &CancellationToken::new())
            .is_err()
    );
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert!(
        repo.prepare_workspace_revert(
            &selection(&repo, &["[审批].txt"]),
            WorkspaceRevertMode::IncludeStaging,
            &cancellation
        )
        .is_err()
    );
    assert!(!dir.join(".git/index.lock").exists());
}

#[test]
fn revert_private_index_handles_unborn_additions_and_both_rename_paths() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    init_test_repo(dir);
    for name in ["新增.txt", "keep.txt"] {
        write_file(dir, name, "staged\n");
    }
    git_success(dir, &["add", "."]);
    let repo = open_repo(dir);
    let plan = selection(&repo, &["新增.txt"]);
    let prepared = repo
        .prepare_workspace_revert(
            &plan,
            WorkspaceRevertMode::IncludeStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(prepared.files()[0].export().is_none());
    repo.begin_workspace_revert(prepared, &CancellationToken::new())
        .unwrap()
        .publish(&CancellationToken::new())
        .unwrap();
    assert_eq!(git_stdout(dir, &["ls-files"]), "keep.txt");
    assert_eq!(fs::read(dir.join("新增.txt")).unwrap(), b"staged\n");
    let root = fixture();
    let dir = root.path();
    git_success(dir, &["mv", "--", "[审批].txt", "新名.txt"]);
    let repo = open_repo(dir);
    let plan = selection(&repo, &["[审批].txt", "新名.txt"]);
    let prepared = repo
        .prepare_workspace_revert(
            &plan,
            WorkspaceRevertMode::IncludeStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    let old = prepared
        .files()
        .iter()
        .find(|file| file.path() == Path::new("[审批].txt"))
        .unwrap();
    let new = prepared
        .files()
        .iter()
        .find(|file| file.path() == Path::new("新名.txt"))
        .unwrap();
    assert!(old.export().is_some());
    assert!(new.export().is_none() && new.indexed_before());
    repo.begin_workspace_revert(prepared, &CancellationToken::new())
        .unwrap()
        .publish(&CancellationToken::new())
        .unwrap();
    assert!(git_stdout(dir, &["ls-files", "-z"]).contains("[审批].txt"));
    assert!(!git_stdout(dir, &["ls-files", "-z"]).contains("新名.txt"));
    assert!(
        dir.join("新名.txt").is_file() && !dir.join("[审批].txt").exists(),
        "index publication alone must not overwrite files"
    );
}

#[test]
fn revert_rejects_unissued_preparations_and_head_changes_during_the_transaction() {
    let root = fixture();
    let dir = root.path();
    let repo = open_repo(dir);
    let current = git_stdout(dir, &["rev-parse", "HEAD"]);
    git_success(dir, &["commit", "--allow-empty", "-m", "next"]);
    let next = git_stdout(dir, &["rev-parse", "HEAD"]);
    git_success(dir, &["reset", "--soft", &current]);
    let selected = selection(&repo, &["[审批].txt"]);
    let prepared = repo
        .prepare_workspace_revert(
            &selected,
            WorkspaceRevertMode::IncludeStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    let private = tempfile::tempdir().unwrap();
    let files_root = private.path().join("files");
    fs::create_dir(&files_root).unwrap();
    let candidate = private.path().join("index");
    fs::copy(prepared.candidate(), &candidate).unwrap();
    let source = files_root.join("[审批].txt");
    fs::copy(prepared.files()[0].export().unwrap(), &source).unwrap();
    let forged = PreparedWorkspaceRevert::new(
        prepared.snapshot().clone(),
        vec![WorkspaceRevertFile::new("[审批].txt".into(), Some(source), true, false).unwrap()],
        private,
        candidate,
        (),
    )
    .unwrap();
    assert!(
        repo.begin_workspace_revert(Arc::new(forged), &CancellationToken::new())
            .is_err()
    );
    let before = fs::read(dir.join(".git/index")).unwrap();
    let mut transaction = repo
        .begin_workspace_revert(prepared, &CancellationToken::new())
        .unwrap();
    git_success(dir, &["update-ref", "HEAD", &next, &current]);
    assert!(transaction.publish(&CancellationToken::new()).is_err());
    drop(transaction);
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), before);
    assert_eq!(git_stdout(dir, &["rev-parse", "HEAD"]), next);
    assert!(!dir.join(".git/index.lock").exists());
}

#[test]
fn revert_export_preserves_gbk_checkout_bytes_and_later_working_edits() {
    let root = fixture();
    let dir = root.path();
    write_file(
        dir,
        ".gitattributes",
        "编码.txt text working-tree-encoding=GBK eol=crlf\n",
    );
    let original = [0xd6u8, 0xd0, 0xce, 0xc4, 13, 10];
    fs::write(dir.join("编码.txt"), original).unwrap();
    git_success(dir, &["add", "."]);
    git_success(dir, &["commit", "-m", "GBK base"]);
    let later = [0xb8u8, 0xfc, 0xb8, 0xc4, 13, 10];
    fs::write(dir.join("编码.txt"), later).unwrap();
    let repo = open_repo(dir);
    let plan = selection(&repo, &["编码.txt"]);
    let index = fs::read(dir.join(".git/index")).unwrap();
    let prepared = repo
        .prepare_workspace_revert(
            &plan,
            WorkspaceRevertMode::KeepStaging,
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(
        fs::read(prepared.files()[0].export().unwrap()).unwrap(),
        original
    );
    assert_eq!(fs::read(dir.join("编码.txt")).unwrap(), later);
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
}
