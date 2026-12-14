use super::{
    dedicated_copy_owner, hooks_only_git_directory, read_receipt, receipt_file, validate_receipt,
    write_receipt,
};
use crate::session::workspace_recovery::{
    WorkspaceProjectReceipt, WorkspaceReceiptState, canonical_path, validate_independent_identity,
    write_independent_identity,
};
use crate::session::{Workspace, WorkspaceCopyLayout, WorkspaceCopyLocation, WorkspaceProject};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

fn owner(path: &Path) {
    fs::create_dir_all(path).unwrap();
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["init", "-q", "-b", "dev"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fixture() -> (tempfile::TempDir, PathBuf, WorkspaceProjectReceipt) {
    let temp = tempfile::tempdir().unwrap();
    let base = canonical_path(temp.path()).unwrap();
    let source = base.join("真实 中文源仓库");
    owner(&source);
    let workspace = Workspace::native("独立空间");
    let checkout = Uuid::new_v4();
    let mut project = WorkspaceProject::existing(source.clone());
    project.managed = true;
    project.independent = true;
    let layout = WorkspaceCopyLayout::new(
        &WorkspaceCopyLocation {
            root: source.join(".zhiyu/workspaces"),
            workspace_name: workspace.display_name(),
        },
        &project.name,
    );
    project.workdir = layout.workdir(workspace.id, project.id, checkout).unwrap();
    fs::create_dir_all(project.workdir.join(".git")).unwrap();
    let root = base.join("AppData/workspaces");
    fs::create_dir_all(root.join(workspace.id.to_string())).unwrap();
    let mut receipt =
        WorkspaceProjectReceipt::new(workspace.id, checkout, project, None).at(layout);
    receipt.seed = Some(source);
    receipt.state = WorkspaceReceiptState::Prepared;
    write_receipt(&root, &receipt).unwrap();
    write_independent_identity(&root, &receipt).unwrap();
    (temp, root, receipt)
}

#[test]
fn nested_v2_records_require_the_exact_reserved_layout_and_matching_private_identity() {
    let (_temp, root, receipt) = fixture();
    let file = receipt_file(&root, receipt.workspace, receipt.checkout);
    assert_eq!(read_receipt(&root, &file).unwrap().receipt, receipt);
    validate_independent_identity(&root, &receipt).unwrap();
    for relative in [
        "copies",
        ".zhiyu/other",
        ".zhiyu/workspaces/extra",
        ".git/.zhiyu/workspaces",
    ] {
        let mut changed = receipt.clone();
        let layout = changed.copy_layout.as_mut().unwrap();
        layout.root = changed.project.source.join(relative);
        changed.project.workdir = layout
            .workdir(changed.workspace, changed.project.id, changed.checkout)
            .unwrap();
        assert!(
            validate_receipt(&root, &changed).is_err(),
            "accepted {relative}"
        );
    }
    let mut changed = receipt.clone();
    changed.project.id = Uuid::new_v4();
    assert!(validate_independent_identity(&root, &changed).is_err());
    assert!(
        receipt
            .project
            .workdir
            .join(".git/workspace-copy.json")
            .is_file()
    );
    assert_eq!(read_receipt(&root, &file).unwrap().receipt, receipt);
}

#[test]
fn nested_record_rejects_redirected_checkout_parent_and_keeps_its_files() {
    let (temp, root, receipt) = fixture();
    let container = receipt.project.workdir.parent().unwrap();
    let retained = temp.path().join("保留的真实目录");
    fs::rename(container, &retained).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&retained, container).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(container)
            .arg(&retained)
            .output()
            .unwrap()
            .status
            .success()
    );
    let file = receipt_file(&root, receipt.workspace, receipt.checkout);
    assert!(read_receipt(&root, &file).is_err());
    assert!(
        retained
            .join(receipt.project.workdir.file_name().unwrap())
            .join(".git/workspace-copy.json")
            .is_file()
    );
    assert!(file.is_file());
}

#[test]
fn dedicated_owner_accepts_plain_git_ancestors_but_rejects_shared_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let base = canonical_path(temp.path()).unwrap();
    let outer = base.join("外层仓库");
    owner(&outer);
    let inner = outer.join("内层仓库");
    owner(&inner);
    let root = inner.join(".zhiyu/workspaces");
    assert_eq!(dedicated_copy_owner(&root).unwrap(), Some(inner.clone()));
    assert!(!root.exists());
    let independent = base.join("普通仓库");
    owner(&independent);
    fs::write(independent.join(".git/commondir"), "../shared").unwrap();
    assert!(dedicated_copy_owner(&independent.join(".zhiyu/workspaces")).is_err());
    assert!(!independent.join(".zhiyu").exists());
}

#[test]
fn other_git_host_is_derived_from_namespace_and_still_binds_the_private_receipt() {
    let (temp, root, mut receipt) = fixture();
    let host = canonical_path(temp.path()).unwrap().join("独立的父宿主");
    owner(&host);
    let source = receipt.project.source.clone();
    receipt.copy_layout.as_mut().unwrap().root = host.join(".zhiyu/workspaces");
    receipt.project.workdir = receipt
        .copy_layout
        .as_ref()
        .unwrap()
        .workdir(receipt.workspace, receipt.project.id, receipt.checkout)
        .unwrap();
    fs::create_dir_all(receipt.project.workdir.join(".git")).unwrap();
    write_receipt(&root, &receipt).unwrap();
    write_independent_identity(&root, &receipt).unwrap();
    assert_ne!(host, source);
    assert_eq!(
        dedicated_copy_owner(&receipt.copy_layout.as_ref().unwrap().root).unwrap(),
        Some(host.clone())
    );
    let file = receipt_file(&root, receipt.workspace, receipt.checkout);
    assert_eq!(read_receipt(&root, &file).unwrap().receipt, receipt);
    validate_independent_identity(&root, &receipt).unwrap();
    let mut wrong_source = receipt.clone();
    wrong_source.project.source = temp.path().join("错误来源不能决定宿主");
    assert!(validate_independent_identity(&root, &wrong_source).is_err());
    for invalid_root in [
        host.join("ordinary/nested"),
        host.join(".git/.zhiyu/workspaces"),
    ] {
        let mut changed = receipt.clone();
        let layout = changed.copy_layout.as_mut().unwrap();
        layout.root = invalid_root;
        changed.project.workdir = layout
            .workdir(changed.workspace, changed.project.id, changed.checkout)
            .unwrap();
        assert!(
            validate_receipt(&root, &changed).is_err(),
            "a different source cannot exempt an invalid host namespace"
        );
    }
    let nested_host = source.join("另一个子Git宿主");
    owner(&nested_host);
    let mut changed = receipt.clone();
    changed.copy_layout.as_mut().unwrap().root = nested_host.join(".zhiyu/workspaces");
    changed.project.workdir = changed
        .copy_layout
        .as_ref()
        .unwrap()
        .workdir(changed.workspace, changed.project.id, changed.checkout)
        .unwrap();
    assert!(
        validate_receipt(&root, &changed).is_err(),
        "host != source cannot bypass the source prefix boundary"
    );
    assert!(
        receipt
            .project
            .workdir
            .join(".git/workspace-copy.json")
            .is_file()
    );
}

#[test]
fn shared_hooks_exception_is_exact_and_never_accepts_empty_partial_or_bare_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let base = canonical_path(temp.path()).unwrap();
    let shared = base.join("共享 hooks 容器");
    fs::create_dir_all(shared.join(".git/hooks")).unwrap();
    fs::write(shared.join(".git/hooks/pre-commit"), b"keep hook bytes\n").unwrap();
    assert!(hooks_only_git_directory(&shared.join(".git")).unwrap());
    assert_eq!(
        dedicated_copy_owner(&shared.join(".zhiyu/workspaces")).unwrap(),
        None
    );
    let empty = base.join("空的git目录");
    fs::create_dir_all(empty.join(".git")).unwrap();
    assert!(!hooks_only_git_directory(&empty.join(".git")).unwrap());
    assert!(dedicated_copy_owner(&empty.join(".zhiyu/workspaces")).is_err());
    fs::write(shared.join(".git/extra"), b"not exempt").unwrap();
    assert!(!hooks_only_git_directory(&shared.join(".git")).unwrap());
    assert!(dedicated_copy_owner(&shared.join(".zhiyu/workspaces")).is_err());
    let bare = base.join("不允许的裸元数据");
    fs::create_dir_all(bare.join(".git/hooks")).unwrap();
    fs::create_dir(bare.join("objects")).unwrap();
    fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(bare.join("config"), "[core]\n bare = true\n").unwrap();
    assert!(dedicated_copy_owner(&bare.join(".zhiyu/workspaces")).is_err());
    assert_eq!(
        fs::read(shared.join(".git/hooks/pre-commit")).unwrap(),
        b"keep hook bytes\n"
    );
    assert!(!shared.join(".zhiyu").exists());
}

#[test]
fn shared_hooks_must_be_a_plain_directory_not_a_link() {
    let temp = tempfile::tempdir().unwrap();
    let base = canonical_path(temp.path()).unwrap();
    let host = base.join("hooks链接容器");
    fs::create_dir_all(host.join(".git")).unwrap();
    let target = base.join("真实hooks");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("pre-commit"), b"kept").unwrap();
    let link = host.join(".git").join("hooks");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let output = std::process::Command::new("cmd")
            .creation_flags(0x0800_0000)
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    assert!(!hooks_only_git_directory(&host.join(".git")).unwrap());
    assert!(dedicated_copy_owner(&host.join(".zhiyu/workspaces")).is_err());
    assert_eq!(fs::read(target.join("pre-commit")).unwrap(), b"kept");
    assert!(!host.join(".zhiyu").exists());
}
