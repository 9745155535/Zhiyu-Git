use super::*;
use crate::store::workspace_projects::WorkspacePreparationFailure;

#[test]
fn workspace_save_gate_prevents_git_changes_until_the_workspace_is_saved() {
    let (temp, source, root) = fixture();
    let path = temp.path().join("中文配置/session.json");
    let _guard = session::push_test_session_file_path_override(Some(path.clone()));
    let space = Workspace::native("功能审批");
    session::persist_workspaces_to_path(&[Workspace::native("其他空间")], &path).unwrap();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let before = (
        fs::read(source.join(".git/index")).unwrap(),
        fs::read(source.join("说明.txt")).unwrap(),
        git(&source, &["rev-parse", "HEAD"]),
    );
    let prepare = |branch| {
        store.prepare_saved_workspace_project(
            space.id,
            &request(&source, branch),
            &root,
            &CancellationToken::new(),
            None,
        )
    };
    assert!(matches!(
        prepare("feature/未保存"),
        Err(WorkspacePreparationFailure::Save(_))
    ));
    assert!(!root.exists());
    assert!(git(&source, &["branch", "--list", "feature/未保存"]).is_empty());

    session::persist_workspaces_to_path(&[space.clone()], &path).unwrap();
    let project = prepare("feature/已保存").unwrap();
    assert_eq!(
        git(&project.workdir, &["branch", "--show-current"]),
        "feature/已保存"
    );
    assert_eq!(
        fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "base\n"
    );

    session::persist_workspaces_to_path(&[], &path).unwrap();
    assert!(matches!(
        prepare("feature/已删除空间"),
        Err(WorkspacePreparationFailure::Save(_))
    ));
    assert!(git(&source, &["branch", "--list", "feature/已删除空间"]).is_empty());
    assert_eq!(
        fs::read_dir(root.join(space.id.to_string()))
            .unwrap()
            .count(),
        2
    );
    assert_eq!(fs::read(source.join(".git/index")).unwrap(), before.0);
    assert_eq!(fs::read(source.join("说明.txt")).unwrap(), before.1);
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), before.2);
}
