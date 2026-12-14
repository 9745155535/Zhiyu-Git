use super::fixture;
use crate::session::workspace_recovery::{
    WorkspaceProjectReceipt, WorkspaceReceiptState, acknowledge_workspace_receipts, canonical_path,
    independent_source, persist_workspaces_with_retirements_to_path, read_receipt, receipt_file,
    receipt_path, validate_independent_identity, write_independent_identity, write_receipt,
};
use crate::session::{
    Workspace, WorkspaceCopyLayout, WorkspaceCopyLocation, WorkspaceProject,
    persist_workspaces_to_path,
};
use std::{collections::BTreeSet, fs, path::PathBuf};
use uuid::Uuid;

fn external_fixture() -> (
    tempfile::TempDir,
    PathBuf,
    Workspace,
    WorkspaceProjectReceipt,
) {
    let temp = tempfile::tempdir().unwrap();
    let base = canonical_path(temp.path()).unwrap();
    let root = base.join("AppData/workspaces");
    let mut workspace = Workspace::native("中文开发");
    let checkout = Uuid::new_v4();
    let mut project = WorkspaceProject::existing(base.join("来源 项目"));
    project.name = "后端".into();
    project.managed = true;
    project.independent = true;
    let layout = WorkspaceCopyLayout::new(
        &WorkspaceCopyLocation {
            root: base.join("代码副本"),
            workspace_name: workspace.display_name(),
        },
        &project.name,
    );
    project.workdir = layout.workdir(workspace.id, project.id, checkout).unwrap();
    fs::create_dir_all(project.workdir.join(".git")).unwrap();
    fs::create_dir_all(root.join(workspace.id.to_string())).unwrap();
    let mut receipt =
        WorkspaceProjectReceipt::new(workspace.id, checkout, project.clone(), None).at(layout);
    receipt.state = WorkspaceReceiptState::Prepared;
    write_receipt(&root, &receipt).unwrap();
    write_independent_identity(&root, &receipt).unwrap();
    workspace.repositories.push(project.workdir.clone());
    workspace.projects = Some(vec![project]);
    (temp, root, workspace, receipt)
}

#[test]
fn external_receipts_acknowledge_and_retire_even_when_the_copy_root_is_disconnected() {
    let (temp, root, mut workspace, receipt) = external_fixture();
    let path = receipt_file(&root, workspace.id, receipt.checkout);
    let workdir = receipt.project.workdir.clone();
    assert_eq!(read_receipt(&root, &path).unwrap().receipt, receipt);
    assert!(receipt_path(&root, &workdir).is_err());
    assert_eq!(
        independent_source(&root, &workdir).unwrap(),
        Some(receipt.project.source.clone())
    );
    workspace.custom_name = Some("已改名".into());
    workspace.copy_root = Some(temp.path().join("以后使用的新根"));
    workspace.projects.as_mut().unwrap()[0].name = "已改项目名".into();
    let file = temp.path().join("session.json");
    persist_workspaces_to_path(&[workspace.clone()], &file).unwrap();
    assert!(
        acknowledge_workspace_receipts(&root, &[workspace.clone()], &BTreeSet::new()).is_empty()
    );
    let accepted = read_receipt(&root, &path).unwrap().receipt;
    assert_eq!(accepted.state, WorkspaceReceiptState::Accepted);
    assert_eq!(accepted.copy_layout, receipt.copy_layout);
    assert_eq!(accepted.project.workdir, workdir);
    validate_independent_identity(&root, &accepted).unwrap();
    let old_root = receipt.copy_layout.as_ref().unwrap().root.clone();
    let disconnected = temp.path().join("temporarily-disconnected");
    fs::rename(&old_root, &disconnected).unwrap();
    assert!(!workdir.exists());
    // Record validation/retirement never requires the external disk to exist.
    assert!(read_receipt(&root, &path).is_ok());
    let retired = BTreeSet::from([workdir]);
    workspace.repositories.clear();
    workspace.projects = Some(vec![]);
    let saved =
        persist_workspaces_with_retirements_to_path(&[workspace.clone()], &retired, &file).unwrap();
    assert!(acknowledge_workspace_receipts(&root, &[workspace], &saved).is_empty());
    assert_eq!(
        read_receipt(&root, &path).unwrap().receipt.state,
        WorkspaceReceiptState::Retired
    );
    assert!(disconnected.is_dir());
}

#[test]
fn v2_requires_frozen_layout_and_matching_private_identity_while_v1_stays_strict() {
    let (temp, root, workspace, receipt) = external_fixture();
    let path = receipt_file(&root, workspace.id, receipt.checkout);
    for field in ["version", "root", "workdir", "project", "layout"] {
        let mut changed = serde_json::to_value(&receipt).unwrap();
        match field {
            "version" => changed["version"] = 1.into(),
            "root" => changed["copy_layout"]["root"] = "relative".into(),
            "workdir" => {
                changed["project"]["workdir"] = temp.path().to_string_lossy().to_string().into()
            }
            "project" => changed["project"]["id"] = Uuid::new_v4().to_string().into(),
            _ => {
                changed.as_object_mut().unwrap().remove("copy_layout");
            }
        }
        fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert!(
            read_receipt(&root, &path).is_err(),
            "accepted invalid {field}"
        );
    }
    write_receipt(&root, &receipt).unwrap();
    let mut changed = receipt.clone();
    changed.project.source = temp.path().join("不同来源");
    write_receipt(&root, &changed).unwrap();
    assert!(validate_independent_identity(&root, &changed).is_err());
    assert!(independent_source(&root, &receipt.project.workdir).is_err());
    assert!(
        receipt
            .project
            .workdir
            .join(".git/workspace-copy.json")
            .is_file()
    );
    let (_legacy_temp, legacy_root, _, mut legacy) = fixture();
    legacy.project.independent = true;
    fs::create_dir(legacy.project.workdir.join(".git")).unwrap();
    write_independent_identity(&legacy_root, &legacy).unwrap();
    let marker: serde_json::Value = serde_json::from_slice(
        &fs::read(legacy.project.workdir.join(".git/workspace-copy.json")).unwrap(),
    )
    .unwrap();
    assert!(marker.get("version").is_none());
    assert!(marker.get("workdir").is_none());
    validate_independent_identity(&legacy_root, &legacy).unwrap();
}
