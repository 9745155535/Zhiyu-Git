use super::*;
use crate::{
    session::{
        self,
        workspace_recovery::{WorkspaceReceiptState, read_receipt, receipt_path, write_receipt},
    },
    store::workspace_projects::WorkspaceProjectRequest,
};
use std::sync::Arc;
mod copy_location;
mod corrupt_receipts;
mod host_copy;
mod legacy;
mod nested_copy;
mod save_gate;

fn git(path: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("原始 中文项目");
    fs::create_dir(&source).unwrap();
    let source = canonical_path(&source).unwrap();
    git(&source, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "验收用户"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&source, &["config", key, value]);
    }
    fs::write(source.join("说明.txt"), "base\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    git(&source, &["commit", "-qm", "base"]);
    fs::write(source.join("说明.txt"), "staged\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    fs::write(source.join("说明.txt"), "source working 🧪\n").unwrap();
    let root = temp.path().join("空间 独立文件");
    (temp, source, root)
}

fn request(source: &Path, branch: &str) -> WorkspaceProjectRequest {
    WorkspaceProjectRequest {
        source: source.to_path_buf(),
        name: "IDEA 后端别名".to_owned(),
        branch: Some(branch.to_owned()),
        create_branch: true,
    }
}

#[test]
fn independent_recovery_does_not_require_the_original_source_to_still_exist() {
    let (temp, source, root) = fixture();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let workspace = Workspace::native("独立恢复");
    let project = store
        .prepare_workspace_project(
            workspace.id,
            &WorkspaceProjectRequest {
                source: source.clone(),
                name: "独立项目".into(),
                branch: None,
                create_branch: false,
            },
            &root,
            &CancellationToken::new(),
        )
        .unwrap();
    let relocated = temp.path().join("moved-original");
    fs::rename(&source, &relocated).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.candidates.len(), 1);
    assert_eq!(scan.candidates[0].project, project);
    assert_eq!(git(&project.workdir, &["show", ":说明.txt"]), "base");
    assert_eq!(
        fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "base\n"
    );
    assert!(relocated.join(".git/index").is_file());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_recovery_validates_git_drift_and_durable_retirement_without_touching_files() {
    let (temp, source, root) = fixture();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let mut workspace = Workspace::native("功能开发");
    let index = fs::read(source.join(".git/index")).unwrap();
    let head = git(&source, &["rev-parse", "HEAD"]);
    let project = store
        .prepare_workspace_project(
            workspace.id,
            &request(&source, "feature/审批"),
            &root,
            &CancellationToken::new(),
        )
        .unwrap();
    fs::write(project.workdir.join("说明.txt"), "recovered edits 🧪\r\n").unwrap();
    let scan = |workspace: &Workspace, retired: &BTreeSet<PathBuf>| {
        store
            .scan_workspace_recovery(
                &[workspace.clone()],
                workspace.id,
                &root,
                retired,
                &CancellationToken::new(),
            )
            .unwrap()
    };
    let first = scan(&workspace, &BTreeSet::new()).candidates.remove(0);
    assert_eq!(first.project, project);
    git(&project.workdir, &["checkout", "-q", "-b", "恢复/当前分支"]);
    assert!(
        store
            .validate_workspace_recovery(
                &first,
                &[workspace.clone()],
                &root,
                &BTreeSet::new(),
                &CancellationToken::new()
            )
            .is_err()
    );
    let current = scan(&workspace, &BTreeSet::new()).candidates.remove(0);
    assert!(current.branch_changed);
    assert_eq!(current.project.branch.as_deref(), Some("恢复/当前分支"));
    let path = receipt_path(&canonical_path(&root).unwrap(), &project.workdir).unwrap();
    let pending = read_receipt(&canonical_path(&root).unwrap(), &path)
        .unwrap()
        .receipt;
    workspace.repositories.push(current.project.workdir.clone());
    workspace
        .projects
        .as_mut()
        .unwrap()
        .push(current.project.clone());
    let session = temp.path().join("session.json");
    session::persist_workspaces_to_path(&[workspace.clone()], &session).unwrap();
    assert!(
        session::workspace_recovery::acknowledge_workspace_receipts(
            &root,
            &[workspace.clone()],
            &BTreeSet::new()
        )
        .is_empty()
    );
    assert!(scan(&workspace, &BTreeSet::new()).candidates.is_empty());
    workspace.repositories.clear();
    workspace.projects = Some(vec![]);
    let retired = BTreeSet::from([project.workdir.clone()]);
    session::workspace_recovery::persist_workspaces_with_retirements_to_path(
        &[workspace.clone()],
        &retired,
        &session,
    )
    .unwrap();
    // Late completion overwrites the file after removal, just as a worker
    // finishing during window teardown can do. The session still suppresses it.
    write_receipt(&canonical_path(&root).unwrap(), &pending).unwrap();
    let retired =
        session::workspace_recovery::workspace_checkout_retirements_from_path(&session).unwrap();
    assert!(scan(&workspace, &retired).candidates.is_empty());
    assert_eq!(
        fs::read(project.workdir.join("说明.txt")).unwrap(),
        b"recovered edits \xf0\x9f\xa7\xaa\r\n"
    );
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&source, &["branch", "--show-current"]), "dev");
    assert_eq!(
        fs::read_to_string(source.join("说明.txt")).unwrap(),
        "source working 🧪\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_recovery_preserves_repair_identity_and_observes_current_project_metadata() {
    let (_temp, source, root) = fixture();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let mut workspace = Workspace::new(vec![source.clone()]);
    workspace.enable_project_catalog();
    workspace.changes_ui.draft = "功能草稿\r\n".to_owned();
    let original = workspace.projects.as_ref().unwrap()[0].clone();
    let project = store
        .prepare_workspace_project_replacing(
            workspace.id,
            &WorkspaceProjectRequest {
                source: source.clone(),
                name: original.name.clone(),
                branch: None,
                create_branch: false,
            },
            &root,
            &CancellationToken::new(),
            Some(&original),
        )
        .unwrap();
    assert_eq!(project.id, original.id);
    assert_ne!(
        project.workdir.file_name().unwrap().to_string_lossy(),
        original.id.to_string()
    );
    workspace.projects.as_mut().unwrap()[0].name = "新中文别名".into();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    let candidate = &scan.candidates[0];
    assert!(candidate.original_changed);
    assert_eq!(candidate.project.name, "新中文别名");
    assert_eq!(candidate.project.id, original.id);
    assert!(candidate.replaces.is_some());
    workspace.projects.as_mut().unwrap()[0].name = "再次改名".into();
    assert!(
        store
            .validate_workspace_recovery(
                candidate,
                &[workspace.clone()],
                &root,
                &BTreeSet::new(),
                &CancellationToken::new()
            )
            .is_err()
    );
    workspace.repositories.clear();
    workspace.projects = Some(vec![]);
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates.is_empty());
    assert!(!scan.issues.is_empty());
    assert!(project.workdir.is_dir());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_recovery_reports_interruption_rejects_foreign_git_and_never_recreates_deleted_spaces()
{
    let (temp, source, root) = fixture();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let workspace = Workspace::native("功能开发");
    let project = store
        .prepare_workspace_project(
            workspace.id,
            &request(&source, "feature/中断"),
            &root,
            &CancellationToken::new(),
        )
        .unwrap();
    let root = canonical_path(&root).unwrap();
    let path = receipt_path(&root, &project.workdir).unwrap();
    let mut receipt = read_receipt(&root, &path).unwrap().receipt;
    receipt.state = WorkspaceReceiptState::Preparing;
    write_receipt(&root, &receipt).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates.is_empty());
    assert!(scan.issues.is_empty());
    assert_eq!(scan.failed_preparations.len(), 1);
    assert!(scan.failed_preparations[0].has_workdir);
    assert!(project.workdir.join("说明.txt").is_file());
    assert!(
        store
            .scan_workspace_recovery(
                &[],
                workspace.id,
                &root,
                &BTreeSet::new(),
                &CancellationToken::new()
            )
            .unwrap()
            .candidates
            .is_empty()
    );
    let other = temp.path().join("其他 Git 仓库");
    fs::create_dir(&other).unwrap();
    git(&other, &["init", "-q", "-b", "dev"]);
    receipt.project.source = canonical_path(&other).unwrap();
    receipt.state = WorkspaceReceiptState::Prepared;
    write_receipt(&root, &receipt).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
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
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        store
            .scan_workspace_recovery(
                &[workspace.clone()],
                workspace.id,
                &root,
                &BTreeSet::new(),
                &cancelled
            )
            .is_err()
    );
    assert_eq!(
        git(&project.workdir, &["branch", "--show-current"]),
        "feature/中断"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn failed_copy_with_no_directory_is_not_reported_as_a_missing_receipt() {
    let (_temp, source, root) = fixture();
    let workspace = Workspace::native("创建失败");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    git(
        &source,
        &[
            "config",
            "remote.origin.url",
            "https://example.invalid/a\nhttps://example.invalid/b",
        ],
    );
    let result = store.prepare_workspace_project(
        workspace.id,
        &WorkspaceProjectRequest {
            source: source.clone(),
            name: "后端".into(),
            branch: None,
            create_branch: false,
        },
        &root,
        &CancellationToken::new(),
    );
    assert!(result.is_err());
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert!(scan.candidates.is_empty());
    assert_eq!(scan.failed_preparations.len(), 1);
    let failed = &scan.failed_preparations[0];
    assert!(!failed.has_workdir);
    assert_eq!(failed.seed, source);
    assert_eq!(failed.failure.as_ref().unwrap().phase, "create_copy");
    assert!(!failed.failure.as_ref().unwrap().message.is_empty());
    assert!(!failed.project.workdir.exists());
    assert!(
        receipt_path(&canonical_path(&root).unwrap(), &failed.project.workdir)
            .unwrap()
            .is_file()
    );
    let index = fs::read(source.join(".git/index")).unwrap();
    let original = store
        .prepare_original_workspace_project(
            &WorkspaceProjectRequest {
                source: source.clone(),
                name: "仍可直接用".into(),
                branch: None,
                create_branch: false,
            },
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(original.workdir, source);
    assert!(!original.uses_independent_copy());
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
}
