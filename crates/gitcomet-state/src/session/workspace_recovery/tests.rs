use super::*;
use crate::session::{load_from_path, persist_workspaces_to_path};
use std::collections::BTreeSet;
mod copy_location;

fn fixture() -> (
    tempfile::TempDir,
    PathBuf,
    Workspace,
    WorkspaceProjectReceipt,
) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("独立 中文文件");
    fs::create_dir(&root).unwrap();
    let root = canonical_path(&root).unwrap();
    let mut workspace = Workspace::native("审批 🧪");
    let checkout = Uuid::new_v4();
    let workdir = root
        .join(workspace.id.to_string())
        .join(checkout.to_string());
    fs::create_dir_all(&workdir).unwrap();
    let mut project = WorkspaceProject::existing(workdir);
    project.source = canonical_path(temp.path()).unwrap().join("原始 项目");
    project.name = "中文后端".into();
    project.branch = Some("feature/审批".into());
    project.managed = true;
    workspace.repositories = vec![project.workdir.clone()];
    workspace.projects = Some(vec![project.clone()]);
    workspace.changes_ui.draft = "草稿 🧪\r\n".into();
    let mut receipt = WorkspaceProjectReceipt::new(workspace.id, checkout, project, None);
    receipt.state = WorkspaceReceiptState::Prepared;
    write_receipt(&root, &receipt).unwrap();
    (temp, root, workspace, receipt)
}

#[test]
fn durable_catalog_acceptance_and_removal_tombstones_survive_late_worker_records() {
    let (temp, root, mut workspace, receipt) = fixture();
    let file = temp.path().join("session.json");
    fs::write(
        &file,
        r#"{"version":6,"ui_language":"zh-CN","theme_mode":"light"}"#,
    )
    .unwrap();
    let workdir = receipt.project.workdir.clone();
    let path = receipt_path(&root, &workdir).unwrap();
    persist_workspaces_to_path(&[workspace.clone()], &file).unwrap();
    assert!(
        acknowledge_workspace_receipts(&root, &[workspace.clone()], &BTreeSet::new()).is_empty()
    );
    assert_eq!(
        read_receipt(&root, &path).unwrap().receipt.state,
        WorkspaceReceiptState::Accepted
    );
    assert_eq!(
        load_from_path(&file).workspaces[0].changes_ui.draft,
        "草稿 🧪\r\n"
    );
    let retired = BTreeSet::from([workdir.clone()]);
    // An older writer may see the later removal intent. Its snapshot still owns
    // the checkout, so it must not persist a premature tombstone.
    assert!(
        persist_workspaces_with_retirements_to_path(&[workspace.clone()], &retired, &file)
            .unwrap()
            .is_empty()
    );
    workspace.repositories.clear();
    workspace.projects = Some(vec![]);
    let persisted =
        persist_workspaces_with_retirements_to_path(&[workspace.clone()], &retired, &file).unwrap();
    assert_eq!(persisted, retired);
    assert!(acknowledge_workspace_receipts(&root, &[workspace.clone()], &persisted).is_empty());
    assert_eq!(
        read_receipt(&root, &path).unwrap().receipt.state,
        WorkspaceReceiptState::Retired
    );
    // A creator which finishes later can replace the receipt; the independently
    // durable session tombstone still suppresses it on the next startup.
    write_receipt(&root, &receipt).unwrap();
    persist_workspaces_to_path(&[workspace], &file).unwrap();
    assert_eq!(
        workspace_checkout_retirements_from_path(&file).unwrap(),
        retired
    );
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["ui_language"], "zh-CN");
    assert_eq!(saved["theme_mode"], "light");
    assert!(workdir.is_dir());
}

#[test]
fn failed_session_save_leaves_receipt_pending_and_preserves_files() {
    let (temp, root, workspace, receipt) = fixture();
    let obstacle = temp.path().join("not-a-directory");
    fs::write(&obstacle, b"keep").unwrap();
    assert!(
        persist_workspaces_with_retirements_to_path(
            &[workspace],
            &BTreeSet::new(),
            &obstacle.join("session.json")
        )
        .is_err()
    );
    let document = read_receipt(
        &root,
        &receipt_path(&root, &receipt.project.workdir).unwrap(),
    )
    .unwrap();
    assert_eq!(document.receipt.state, WorkspaceReceiptState::Prepared);
    assert_eq!(fs::read(obstacle).unwrap(), b"keep");
    assert!(receipt.project.workdir.is_dir());
}

#[test]
fn legacy_repair_identity_is_upgraded_only_after_a_matching_catalog_save() {
    let (temp, root, mut workspace, receipt) = fixture();
    let path = receipt_path(&root, &receipt.project.workdir).unwrap();
    let mut legacy = receipt.project.clone();
    legacy.id = receipt.checkout;
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert!(read_receipt(&root, &path).unwrap().legacy);
    workspace.projects.as_mut().unwrap()[0].id = Uuid::new_v4();
    persist_workspaces_to_path(&[workspace.clone()], &temp.path().join("session.json")).unwrap();
    assert!(
        acknowledge_workspace_receipts(&root, &[workspace.clone()], &BTreeSet::new()).is_empty()
    );
    let saved = read_receipt(&root, &path).unwrap();
    assert!(!saved.legacy);
    assert_eq!(saved.receipt.checkout, receipt.checkout);
    assert_eq!(
        saved.receipt.project.id,
        workspace.projects.as_ref().unwrap()[0].id
    );
    assert_eq!(saved.receipt.state, WorkspaceReceiptState::Accepted);
}

#[test]
fn malformed_retirement_entries_do_not_drop_other_tombstones() {
    let (temp, _, _, receipt) = fixture();
    let path = temp.path().join("session.json");
    fs::write(&path, serde_json::to_vec(&serde_json::json!({"version":6,"workspace_checkout_retirements":[receipt.project.workdir, false, "relative", ""]})).unwrap()).unwrap();
    assert_eq!(
        workspace_checkout_retirements_from_path(&path).unwrap(),
        BTreeSet::from([receipt.project.workdir])
    );
}

#[test]
fn recovery_records_reject_wrong_identity_unknown_version_oversize_and_linked_containers() {
    let (temp, root, _, receipt) = fixture();
    let path = receipt_path(&root, &receipt.project.workdir).unwrap();
    for change in [
        "version",
        "checkout",
        "workdir",
        "missing_id",
        "missing_replaces",
    ] {
        let mut value = serde_json::to_value(&receipt).unwrap();
        match change {
            "version" => value["version"] = 999.into(),
            "checkout" => value["checkout"] = Uuid::new_v4().to_string().into(),
            "missing_id" => {
                value["project"].as_object_mut().unwrap().remove("id");
            }
            "missing_replaces" => {
                value.as_object_mut().unwrap().remove("replaces");
            }
            _ => {
                value["project"]["workdir"] = temp
                    .path()
                    .join("outside")
                    .to_string_lossy()
                    .into_owned()
                    .into()
            }
        }
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(
            read_receipt(&root, &path).is_err(),
            "accepted invalid {change}"
        );
    }
    fs::write(&path, vec![b' '; MAX_RECEIPT_BYTES as usize + 1]).unwrap();
    assert!(read_receipt(&root, &path).is_err());
    let outside = temp.path().join("outside records");
    fs::create_dir(&outside).unwrap();
    let alias = root.join(WorkspaceId::new().to_string());
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &alias).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&alias)
            .arg(&outside)
            .output()
            .unwrap()
            .status
            .success()
    );
    let mut linked = receipt;
    linked.project.workdir = alias.join(linked.checkout.to_string());
    assert!(write_receipt(&root, &linked).is_err());
    assert!(fs::read_dir(outside).unwrap().next().is_none());
}
