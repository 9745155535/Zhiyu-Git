use super::{fixture, git};
use crate::{
    session::{
        Workspace, WorkspaceCopyLocation, workspace_recovery::validate_independent_identity,
    },
    store::{AppStore, workspace_projects::WorkspaceProjectRequest},
};
use gitcomet_core::services::CancellationToken;
use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

fn request(source: &Path) -> WorkspaceProjectRequest {
    WorkspaceProjectRequest {
        source: source.to_path_buf(),
        name: "内嵌项目副本".into(),
        branch: None,
        create_branch: false,
    }
}

fn location(root: &Path, space: &Workspace) -> WorkspaceCopyLocation {
    WorkspaceCopyLocation {
        root: root.to_path_buf(),
        workspace_name: space.display_name(),
    }
}

#[test]
fn reserved_source_copy_prepares_and_recovers_without_changing_source_index_or_files() {
    let (_temp, source, receipts) = fixture();
    fs::write(source.join("未跟踪.txt"), "untracked source only").unwrap();
    let before_status = git(&source, &["--no-optional-locks", "status", "--porcelain"]);
    let index = fs::read(source.join(".git/index")).unwrap();
    let head = git(&source, &["rev-parse", "HEAD"]);
    let space = Workspace::native("内嵌 中文空间");
    let selected = location(&source.join(".zhiyu/workspaces"), &space);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let project = store
        .prepare_workspace_project_at(
            space.id,
            &request(&source),
            &receipts,
            Some(&selected),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(project.workdir.starts_with(&selected.root));
    assert!(project.workdir.join(".git").is_dir());
    assert_eq!(project.source, source);
    assert_eq!(git(&project.workdir, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&project.workdir, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&project.workdir, &["show", ":说明.txt"]), "base");
    assert!(!project.workdir.join("未跟踪.txt").exists());
    let spaces = [space.clone()];
    let scan = store
        .scan_workspace_recovery(
            &spaces,
            space.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.candidates.len(), 1);
    let candidate = store
        .validate_workspace_recovery(
            &scan.candidates[0],
            &spaces,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_eq!(candidate.project.workdir, project.workdir);
    assert!(validate_independent_identity(&receipts, &scan.candidates[0].expected_receipt).is_ok());
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        fs::read_to_string(source.join("说明.txt")).unwrap(),
        "source working 🧪\n"
    );
    assert_eq!(
        fs::read_to_string(source.join("未跟踪.txt")).unwrap(),
        "untracked source only"
    );
    assert_eq!(
        git(&source, &["--no-optional-locks", "status", "--porcelain"]),
        before_status
    );
    assert!(!source.join(".gitignore").exists());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn reserved_exception_does_not_admit_other_nested_roots_git_metadata_or_receipts() {
    let (_temp, source, receipts) = fixture();
    let index = fs::read(source.join(".git/index")).unwrap();
    let space = Workspace::native("严格边界");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    for root in [
        source.join("copies"),
        source.join(".zhiyu/other"),
        source.join(".zhiyu/workspaces/extra"),
        source.join(".git/.zhiyu/workspaces"),
    ] {
        assert!(
            store
                .prepare_workspace_project_at(
                    space.id,
                    &request(&source),
                    &receipts,
                    Some(&location(&root, &space)),
                    &CancellationToken::new()
                )
                .is_err(),
            "{root:?}"
        );
        assert!(!root.exists(), "rejected path must not be created");
    }
    let embedded = source.join(".zhiyu/workspaces");
    assert!(
        store
            .prepare_workspace_project_at(
                space.id,
                &request(&source),
                &embedded,
                Some(&location(&embedded, &space)),
                &CancellationToken::new()
            )
            .is_err(),
        "receipt namespace never moves into the source"
    );
    assert!(!embedded.exists());
    assert!(!receipts.exists());
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn linked_worktree_owner_and_reserved_directory_link_are_rejected_before_writing() {
    let (temp, source, receipts) = fixture();
    let linked = temp.path().join("linked-owner");
    git(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked-owner",
            linked.to_str().unwrap(),
        ],
    );
    let space = Workspace::native("链接边界");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    assert!(
        store
            .prepare_workspace_project_at(
                space.id,
                &request(&linked),
                &receipts,
                Some(&location(&linked.join(".zhiyu/workspaces"), &space)),
                &CancellationToken::new()
            )
            .is_err()
    );
    let actual = temp.path().join("actual");
    fs::create_dir(&actual).unwrap();
    let alias = source.join(".zhiyu");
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
    let index = fs::read(source.join(".git/index")).unwrap();
    assert!(
        store
            .prepare_workspace_project_at(
                space.id,
                &request(&source),
                &receipts,
                Some(&location(&alias.join("workspaces"), &space)),
                &CancellationToken::new()
            )
            .is_err()
    );
    assert!(fs::read_dir(&actual).unwrap().next().is_none());
    assert!(!receipts.exists());
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), index);
    store.shutdown_for_test().recv().unwrap();
}
