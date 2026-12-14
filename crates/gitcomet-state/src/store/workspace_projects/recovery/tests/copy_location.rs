use super::{fixture, git};
use crate::session::workspace_recovery::{
    WorkspaceReceiptState, canonical_path, read_receipt, receipt_file, write_receipt,
};
use crate::session::{Workspace, WorkspaceCopyLocation, WorkspaceId};
use crate::store::{AppStore, workspace_projects::WorkspaceProjectRequest};
use gitcomet_core::services::CancellationToken;
use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

fn original_request(source: &Path) -> WorkspaceProjectRequest {
    WorkspaceProjectRequest {
        source: source.to_owned(),
        name: "后端 中文项目".into(),
        branch: None,
        create_branch: false,
    }
}

fn location(root: &Path, workspace: &Workspace) -> WorkspaceCopyLocation {
    WorkspaceCopyLocation {
        root: root.to_owned(),
        workspace_name: workspace.display_name(),
    }
}

#[test]
fn external_same_branch_copies_keep_private_files_refs_index_stash_and_original_provenance() {
    let (temp, source, receipts) = fixture();
    git(&source, &["stash", "push", "-qm", "private source stash"]);
    fs::write(source.join("说明.txt"), "private staged\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    fs::write(source.join("说明.txt"), "private unstaged\n").unwrap();
    fs::write(source.join("新文件.txt"), "source only\n").unwrap();
    git(
        &source,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/original.git",
        ],
    );
    let original_index = fs::read(source.join(".git/index")).unwrap();
    let original_refs = git(
        &source,
        &["for-each-ref", "--format=%(refname) %(objectname)"],
    );
    let original_head = git(&source, &["rev-parse", "HEAD"]);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let mut first_space = Workspace::native("日常开发 / 测试");
    let second_space = Workspace::native("紧急修复");
    let first_location = location(&temp.path().join("本地 副本"), &first_space);
    let second_location = location(&temp.path().join("另一个 根"), &second_space);
    let first = store
        .prepare_workspace_project_at(
            first_space.id,
            &original_request(&source),
            &receipts,
            Some(&first_location),
            &CancellationToken::new(),
        )
        .unwrap();
    let second = store
        .prepare_workspace_project_at(
            second_space.id,
            &original_request(&source),
            &receipts,
            Some(&second_location),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_ne!(first.workdir, second.workdir);
    for project in [&first, &second] {
        assert_eq!(project.source, source);
        assert_eq!(git(&project.workdir, &["branch", "--show-current"]), "dev");
        assert_eq!(git(&project.workdir, &["rev-parse", "HEAD"]), original_head);
        assert_eq!(git(&project.workdir, &["show", ":说明.txt"]), "base");
        assert!(git(&project.workdir, &["status", "--porcelain"]).is_empty());
        assert!(git(&project.workdir, &["stash", "list"]).is_empty());
        assert!(!project.workdir.join("新文件.txt").exists());
        assert_eq!(
            git(&project.workdir, &["remote", "get-url", "origin"]),
            "https://example.invalid/original.git"
        );
    }
    let second_index = fs::read(second.workdir.join(".git/index")).unwrap();
    fs::write(first.workdir.join("说明.txt"), "first private\n").unwrap();
    git(&first.workdir, &["add", "--", "说明.txt"]);
    git(&first.workdir, &["commit", "-qm", "first only"]);
    assert_eq!(git(&second.workdir, &["rev-parse", "HEAD"]), original_head);
    assert_eq!(
        fs::read(second.workdir.join(".git/index")).unwrap(),
        second_index
    );
    let first_path = first.workdir.clone();
    first_space.custom_name = Some("改名以后".into());
    first_space.copy_root = Some(temp.path().join("新选副本根"));
    let copied = store
        .prepare_workspace_project_at(
            first_space.id,
            &original_request(&first_path),
            &receipts,
            Some(&location(
                first_space.copy_root.as_ref().unwrap(),
                &first_space,
            )),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(copied.source, source);
    assert_eq!(
        git(&copied.workdir, &["show", ":说明.txt"]),
        "first private"
    );
    assert!(first_path.join("说明.txt").is_file());
    assert_ne!(copied.workdir.parent(), first_path.parent());
    let scan = store
        .scan_workspace_recovery(
            &[first_space.clone(), second_space],
            first_space.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.candidates.len(), 2);
    assert!(
        scan.candidates
            .iter()
            .any(|candidate| candidate.project.workdir == first_path)
    );
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), original_index);
    assert_eq!(
        git(
            &source,
            &["for-each-ref", "--format=%(refname) %(objectname)"]
        ),
        original_refs
    );
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), original_head);
    assert_eq!(
        fs::read_to_string(source.join("说明.txt")).unwrap(),
        "private unstaged\n"
    );
    assert_eq!(
        fs::read_to_string(source.join("新文件.txt")).unwrap(),
        "source only\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn missing_external_preparation_and_unavailable_prepared_copy_keep_receipts_and_real_paths() {
    let (temp, source, receipts) = fixture();
    let workspace = Workspace::native("外部失败恢复");
    let copy_location = location(&temp.path().join("外部根"), &workspace);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let project = store
        .prepare_workspace_project_at(
            workspace.id,
            &original_request(&source),
            &receipts,
            Some(&copy_location),
            &CancellationToken::new(),
        )
        .unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    let candidate = &scan.candidates[0];
    assert!(
        store
            .validate_workspace_recovery(
                candidate,
                &[workspace.clone()],
                &receipts,
                &BTreeSet::new(),
                &CancellationToken::new()
            )
            .is_ok()
    );
    let moved = temp.path().join("unmounted-root");
    fs::rename(&copy_location.root, &moved).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates.is_empty());
    assert_eq!(scan.unavailable_workdirs, vec![project.workdir.clone()]);
    assert_eq!(scan.issues.len(), 1);
    assert!(moved.is_dir());
    let root = canonical_path(&receipts).unwrap();
    let mut record = read_receipt(&root, &candidate.receipt_path)
        .unwrap()
        .receipt;
    record.state = WorkspaceReceiptState::Preparing;
    write_receipt(&root, &record).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty());
    assert_eq!(scan.failed_preparations.len(), 1);
    assert!(!scan.failed_preparations[0].has_workdir);
    assert_eq!(scan.failed_preparations[0].project.workdir, project.workdir);
    assert!(receipt_file(&root, workspace.id, record.checkout).is_file());
    assert_eq!(
        fs::read_to_string(source.join("说明.txt")).unwrap(),
        "source working 🧪\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn external_creation_failure_keeps_records_and_partial_directory_and_rejects_forged_identity() {
    let (temp, source, receipts) = fixture();
    let workspace = Workspace::native("副本失败");
    let copy_location = location(&temp.path().join("可识别目录"), &workspace);
    let index = fs::read(source.join(".git/index")).unwrap();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let mut request = original_request(&source);
    request.branch = Some("does-not-exist".into());
    assert!(
        store
            .prepare_workspace_project_at(
                workspace.id,
                &request,
                &receipts,
                Some(&copy_location),
                &CancellationToken::new()
            )
            .is_err()
    );
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.failed_preparations.len(), 1);
    let failed = &scan.failed_preparations[0];
    assert!(failed.has_workdir);
    assert_eq!(failed.failure.as_ref().unwrap().phase, "create_copy");
    let partial = failed.project.workdir.clone();
    let prepared = store
        .prepare_workspace_project_at(
            workspace.id,
            &original_request(&source),
            &receipts,
            Some(&copy_location),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_ne!(prepared.workdir, partial);
    assert!(partial.is_dir());
    let marker = prepared.workdir.join(".git/workspace-copy.json");
    let mut identity: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    identity["checkout"] = uuid::Uuid::new_v4().to_string().into();
    fs::write(&marker, serde_json::to_vec(&identity).unwrap()).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates.is_empty());
    assert!(
        scan.issues
            .iter()
            .any(|issue| issue.contains("identity does not match"))
    );
    assert!(
        store
            .prepare_workspace_project_at(
                WorkspaceId::new(),
                &original_request(&prepared.workdir),
                &receipts,
                Some(&copy_location),
                &CancellationToken::new()
            )
            .is_err()
    );
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
    assert!(prepared.workdir.join(".git/index").is_file());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn copy_root_rejects_source_git_ancestors_and_links_before_creating_a_copy() {
    let (temp, source, receipts) = fixture();
    let workspace = Workspace::native("安全目录");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let other = temp.path().join("其他仓库");
    fs::create_dir(&other).unwrap();
    git(&other, &["init", "-q", "-b", "dev"]);
    let bare = temp.path().join("bare.git");
    fs::create_dir(&bare).unwrap();
    git(&bare, &["init", "--bare", "-q"]);
    for invalid in [
        source.join("copies"),
        source.join(".git/copies"),
        other.join("copies"),
        bare.join("copies"),
    ] {
        let target = location(&invalid, &workspace);
        assert!(
            store
                .prepare_workspace_project_at(
                    workspace.id,
                    &original_request(&source),
                    &receipts,
                    Some(&target),
                    &CancellationToken::new()
                )
                .is_err()
        );
        assert!(!invalid.exists());
    }
    let actual = temp.path().join("真实根");
    fs::create_dir(&actual).unwrap();
    let alias = temp.path().join("链接根");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&alias)
            .arg(&actual)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        store
            .prepare_workspace_project_at(
                workspace.id,
                &original_request(&source),
                &receipts,
                Some(&location(&alias, &workspace)),
                &CancellationToken::new()
            )
            .is_err()
    );
    assert!(fs::read_dir(&actual).unwrap().next().is_none());
    assert!(!receipts.exists());
    store.shutdown_for_test().recv().unwrap();
}
