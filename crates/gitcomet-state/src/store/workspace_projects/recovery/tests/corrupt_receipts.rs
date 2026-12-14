use super::fixture;
use crate::session::workspace_recovery::{
    canonical_path, persist_workspaces_with_retirements_to_path, read_receipt, receipt_path,
    workspace_checkout_retirements_from_path,
};
use crate::session::{Workspace, WorkspaceCopyLocation};
use crate::store::{AppStore, workspace_projects::WorkspaceProjectRequest};
use gitcomet_core::services::CancellationToken;
use std::{collections::BTreeSet, fs, sync::Arc};

#[test]
fn corrupt_v1_receipt_keeps_verified_unavailable_path_and_honors_retirement_without_removing_files()
{
    let (temp, source, root) = fixture();
    let workspace = Workspace::native("旧副本记录损坏");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let project = store
        .prepare_workspace_project(
            workspace.id,
            &WorkspaceProjectRequest {
                source: source.clone(),
                name: "旧目录".into(),
                branch: None,
                create_branch: false,
            },
            &root,
            &CancellationToken::new(),
        )
        .unwrap();
    let root = canonical_path(&root).unwrap();
    let record = receipt_path(&root, &project.workdir).unwrap();
    assert_eq!(read_receipt(&root, &record).unwrap().receipt.version, 1);
    fs::write(project.workdir.join("说明.txt"), "kept working changes\n").unwrap();
    fs::write(project.workdir.join("未跟踪.txt"), "kept untracked\n").unwrap();
    let index = fs::read(project.workdir.join(".git/index")).unwrap();
    fs::write(&record, b"{ damaged v1 receipt").unwrap();
    let scan = |workspaces: &[Workspace], retired: &BTreeSet<_>| {
        store
            .scan_workspace_recovery(
                workspaces,
                workspace.id,
                &root,
                retired,
                &CancellationToken::new(),
            )
            .unwrap()
    };
    let pending = scan(&[workspace.clone()], &BTreeSet::new());
    assert!(pending.candidates.is_empty() && pending.failed_preparations.is_empty());
    assert_eq!(pending.issues.len(), 1);
    assert_eq!(pending.unavailable_workdirs, vec![project.workdir.clone()]);
    let file = temp.path().join("session.json");
    let retired = BTreeSet::from([project.workdir.clone()]);
    persist_workspaces_with_retirements_to_path(&[workspace.clone()], &retired, &file).unwrap();
    let retired = workspace_checkout_retirements_from_path(&file).unwrap();
    let ignored = scan(&[workspace.clone()], &retired);
    assert!(ignored.issues.is_empty() && ignored.unavailable_workdirs.is_empty());
    let mut live_elsewhere = Workspace::native("另一空间仍在使用");
    live_elsewhere.repositories.push(project.workdir.clone());
    let live = scan(&[workspace.clone(), live_elsewhere], &BTreeSet::new());
    assert!(live.issues.is_empty() && live.unavailable_workdirs.is_empty());
    assert_eq!(
        fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "kept working changes\n"
    );
    assert_eq!(
        fs::read_to_string(project.workdir.join("未跟踪.txt")).unwrap(),
        "kept untracked\n"
    );
    assert_eq!(fs::read(project.workdir.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(&record).unwrap(), b"{ damaged v1 receipt");
    assert!(source.join(".git/index").is_file());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn corrupt_v2_receipt_does_not_infer_uuid_neighbor_or_external_workdir() {
    let (temp, source, root) = fixture();
    let workspace = Workspace::native("外部副本记录损坏");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let project = store
        .prepare_workspace_project_at(
            workspace.id,
            &WorkspaceProjectRequest {
                source,
                name: "外部副本".into(),
                branch: None,
                create_branch: false,
            },
            &root,
            Some(&WorkspaceCopyLocation {
                root: temp.path().join("外部根"),
                workspace_name: workspace.display_name(),
            }),
            &CancellationToken::new(),
        )
        .unwrap();
    let root = canonical_path(&root).unwrap();
    let record = fs::read_dir(root.join(workspace.id.to_string()))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".project.json"))
        .unwrap();
    let receipt = read_receipt(&root, &record).unwrap().receipt;
    assert_eq!(receipt.version, 2);
    let neighbor = record.with_file_name(receipt.checkout.to_string());
    fs::create_dir_all(neighbor.join(".git")).unwrap();
    fs::write(neighbor.join("keep.txt"), "not a v1 copy\n").unwrap();
    fs::copy(
        project.workdir.join(".git/workspace-copy.json"),
        neighbor.join(".git/workspace-copy.json"),
    )
    .unwrap();
    fs::write(
        project.workdir.join("未提交.txt"),
        "external changes stay\n",
    )
    .unwrap();
    fs::write(&record, b"{ damaged v2 receipt").unwrap();
    for retired in [
        BTreeSet::new(),
        BTreeSet::from([neighbor.clone(), project.workdir.clone()]),
    ] {
        let scan = store
            .scan_workspace_recovery(
                &[workspace.clone()],
                workspace.id,
                &root,
                &retired,
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(scan.candidates.is_empty() && scan.failed_preparations.is_empty());
        assert!(scan.unavailable_workdirs.is_empty());
        assert_eq!(scan.issues.len(), 1);
    }
    assert_eq!(
        fs::read_to_string(neighbor.join("keep.txt")).unwrap(),
        "not a v1 copy\n"
    );
    assert_eq!(
        fs::read_to_string(project.workdir.join("未提交.txt")).unwrap(),
        "external changes stay\n"
    );
    assert_eq!(fs::read(&record).unwrap(), b"{ damaged v2 receipt");
    store.shutdown_for_test().recv().unwrap();
}
