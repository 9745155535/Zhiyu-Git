use super::*;
use gitcomet_state::session::WorkspaceProject;
use gpui::TestAppContext;

#[gpui::test]
fn opened_folder_is_saved_only_after_the_project_is_registered(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let opened = temp.path().join("打开的文件夹");
    let occupied = temp.path().join("其他空间专用目录");
    let successful = temp.path().join("成功来源");
    for path in [&opened, &occupied, &successful] {
        std::fs::create_dir(path).unwrap();
    }
    let space = Workspace::native("尚未添加");
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![space.clone()]));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(space.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            manager.remember_discovery_directory(&space, opened.clone());
            assert_eq!(
                manager.project_copy_location(&space).unwrap().root,
                opened.join(".zhiyu/workspaces")
            );
            assert!(
                crate::workspaces::workspace(cx, space.id)
                    .unwrap()
                    .directory
                    .is_none()
            );
        });
        let mut project = WorkspaceProject::existing(occupied.clone());
        project.independent = true;
        let mut owner = Workspace::native("另一个空间");
        owner.repositories = vec![occupied.clone()];
        owner.projects = Some(vec![project.clone()]);
        assert!(crate::workspaces::register_native_workspace(app, owner));
        root.update(app, |root, cx| {
            root.repositories
                .manager
                .initial_sources
                .remember_directory_for(space.id, opened.clone());
            root.finish_source_preparation((space.id, occupied.clone()), Ok(project.clone()), cx);
            let saved = crate::workspaces::workspace(cx, space.id).unwrap();
            assert!(saved.directory.is_none() && saved.repositories.is_empty());
            let pending = root
                .repositories
                .manager
                .initial_sources
                .destination("IDEA初次打开");
            root.repositories
                .manager
                .initial_sources
                .remember_directory(opened.clone());
            assert!(
                root.repositories
                    .manager
                    .initial_sources
                    .ensure_registered(pending, cx)
            );
            assert!(
                crate::workspaces::workspace(cx, pending)
                    .unwrap()
                    .directory
                    .is_none()
            );
            root.finish_source_preparation((pending, occupied.clone()), Ok(project), cx);
            assert!(
                crate::workspaces::workspace(cx, pending)
                    .unwrap()
                    .directory
                    .is_none()
            );
            root.repositories
                .manager
                .initial_sources
                .remember_directory_for(space.id, opened.clone());
            root.finish_source_preparation(
                (space.id, successful.clone()),
                Ok(WorkspaceProject::existing(successful.clone())),
                cx,
            );
            let saved = crate::workspaces::workspace(cx, space.id).unwrap();
            assert_eq!(saved.directory, Some(opened.clone()));
            assert_eq!(saved.repositories, vec![successful.clone()]);
        });
    });
    retained.shutdown_for_test().recv().unwrap();
}
