use super::*;
use crate::store::workspace::tests::{git, init_fixture, restore_fixture};
use std::path::{Path, PathBuf};

fn selection(store: &AppStore, repo: RepoId, paths: &[&str]) -> SelectedCommit {
    let scan = store.workspace_status(&CancellationToken::new());
    let changes = scan
        .iter()
        .find(|state| state.repo_id == repo)
        .unwrap()
        .changes
        .as_ref()
        .unwrap();
    SelectedCommit {
        paths: paths.iter().map(PathBuf::from).collect(),
        expected_head: changes.head.clone(),
        expected_branch: changes.branch.clone(),
    }
}

fn update(
    store: &AppStore,
    id: RepoId,
    selection: &SelectedCommit,
    operation: WorkspaceIndexOperation,
) -> Result<()> {
    let lifetime = store
        .snapshot()
        .repos
        .iter()
        .find(|repo| repo.id == id)
        .unwrap()
        .lifetime();
    store.update_workspace_index(
        id,
        lifetime,
        selection,
        operation,
        &CancellationToken::new(),
    )
}

#[test]
fn staging_and_unstaging_keep_partial_worktree_changes_and_other_projects() {
    let temp = tempfile::tempdir().unwrap();
    let roots = [
        temp.path().join("中文 空间A"),
        temp.path().join("中文 空间B"),
    ];
    for root in &roots {
        init_fixture(root);
        std::fs::write(root.join("[审批].txt"), "base\n").unwrap();
        std::fs::write(root.join("other.txt"), "base\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "files"]);
        std::fs::write(root.join("[审批].txt"), "staged\n").unwrap();
        git(root, &["add", "--", "[审批].txt"]);
        std::fs::write(root.join("[审批].txt"), "later unstaged\n").unwrap();
        std::fs::write(root.join("other.txt"), "keep staged\n").unwrap();
        git(root, &["add", "other.txt"]);
    }
    let (store, _events) = restore_fixture(&roots);
    let id = store
        .snapshot()
        .repos
        .iter()
        .find(|repo| Path::new(&repo.spec.workdir) == roots[0])
        .unwrap()
        .id;
    let other_index = std::fs::read(roots[1].join(".git/index")).unwrap();
    let plan = selection(&store, id, &["[审批].txt"]);
    update(&store, id, &plan, WorkspaceIndexOperation::Unstage).unwrap();
    assert_eq!(
        git(&roots[0], &["diff", "--cached", "--name-only"]),
        "other.txt"
    );
    assert_eq!(
        std::fs::read_to_string(roots[0].join("[审批].txt")).unwrap(),
        "later unstaged\n"
    );
    update(&store, id, &plan, WorkspaceIndexOperation::Stage).unwrap();
    assert_eq!(git(&roots[0], &["show", ":[审批].txt"]), "later unstaged");
    assert_eq!(git(&roots[0], &["show", ":other.txt"]), "keep staged");
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        other_index
    );
    assert_eq!(git(&roots[1], &["show", ":[审批].txt"]), "staged");
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn staging_selection_handles_new_deleted_and_renamed_files_without_adding_neighbors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    init_fixture(&root);
    for name in ["old.txt", "deleted.txt", "keep.txt"] {
        std::fs::write(root.join(name), "base\n").unwrap();
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "files"]);
    std::fs::rename(root.join("old.txt"), root.join("新名.txt")).unwrap();
    std::fs::remove_file(root.join("deleted.txt")).unwrap();
    std::fs::write(root.join("新增.txt"), "new\n").unwrap();
    std::fs::write(root.join("keep.txt"), "keep staged\n").unwrap();
    git(&root, &["add", "keep.txt"]);
    let (store, _events) = restore_fixture(std::slice::from_ref(&root));
    let id = store.snapshot().repos[0].id;
    let plan = selection(
        &store,
        id,
        &["old.txt", "新名.txt", "deleted.txt", "新增.txt"],
    );
    update(&store, id, &plan, WorkspaceIndexOperation::Stage).unwrap();
    assert_eq!(git(&root, &["show", ":新名.txt"]), "base");
    assert_eq!(git(&root, &["show", ":新增.txt"]), "new");
    update(&store, id, &plan, WorkspaceIndexOperation::Unstage).unwrap();
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "keep.txt");
    assert!(!root.join("old.txt").exists());
    assert!(!root.join("deleted.txt").exists());
    assert!(root.join("新名.txt").exists() && root.join("新增.txt").exists());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn empty_escaping_folder_cancelled_and_stale_operations_leave_index_intact() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    init_fixture(&root);
    std::fs::create_dir(root.join("folder")).unwrap();
    std::fs::write(root.join("folder/keep.txt"), "keep\n").unwrap();
    git(&root, &["add", "."]);
    let (store, _events) = restore_fixture(std::slice::from_ref(&root));
    let id = store.snapshot().repos[0].id;
    let index = std::fs::read(root.join(".git/index")).unwrap();
    for paths in [
        &[][..],
        &["../outside"][..],
        &[".git/config"][..],
        &["folder"][..],
    ] {
        assert!(
            update(
                &store,
                id,
                &selection(&store, id, paths),
                WorkspaceIndexOperation::Unstage
            )
            .is_err()
        );
        assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    }
    let mut plan = selection(&store, id, &["folder/keep.txt"]);
    plan.expected_branch = Some("different".into());
    assert!(update(&store, id, &plan, WorkspaceIndexOperation::Unstage).is_err());
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert!(
        store
            .update_workspace_index(
                id,
                store.snapshot().repos[0].lifetime(),
                &plan,
                WorkspaceIndexOperation::Unstage,
                &cancellation
            )
            .is_err()
    );
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    store.shutdown_for_test().recv().unwrap();
}
