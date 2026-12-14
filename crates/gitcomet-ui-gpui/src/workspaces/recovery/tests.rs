use super::super::{
    create_native_workspace, discard_workspace, initialize_for_test,
    register_prepared_workspace_project, register_workspace_projects, remove_workspace_project,
    replace_workspace_checkout, transfer_workspace_project, workspace,
};
use super::*;
use gitcomet_state::session::WorkspaceProject;

fn managed(path: PathBuf) -> WorkspaceProject {
    let mut project = WorkspaceProject::existing(path);
    project.source = PathBuf::from("/original/中文项目");
    project.managed = true;
    project
}

#[gpui::test]
fn workspace_recovery_retirement_captures_add_then_remove_before_any_writer_runs(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let mut project = managed(temp.path().join("独立项目"));
    // Generic Ctrl+O from an older version may not have set the managed flag.
    project.managed = false;
    std::fs::create_dir(&project.workdir).unwrap();
    std::fs::write(project.workdir.join("说明.txt"), "keep 🧪").unwrap();
    let space = Workspace::native("功能开发");
    cx.update(|app| {
        initialize_for_test(app, vec![space.clone()]);
        assert!(register_workspace_projects(
            app,
            space.id,
            vec![project.clone()]
        ));
        assert!(pending_checkout_retirements(app).is_empty());
        assert!(remove_workspace_project(app, space.id, &project.workdir));
        assert_eq!(
            pending_checkout_retirements(app),
            BTreeSet::from([project.workdir.clone()])
        );
        assert!(workspace(app, space.id).unwrap().repositories.is_empty());
    });
    assert_eq!(
        std::fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "keep 🧪"
    );
}

#[gpui::test]
fn workspace_recovery_transfer_keeps_receipts_live_and_deleting_the_owner_retires_them(
    cx: &mut gpui::TestAppContext,
) {
    let project = managed(PathBuf::from("/managed/中文项目"));
    let mut source = Workspace::native("日常开发");
    source.repositories = vec![project.workdir.clone()];
    source.projects = Some(vec![project.clone()]);
    let target = Workspace::native("功能开发");
    let first = gpui::WindowId::from(1);
    let second = gpui::WindowId::from(2);
    cx.update(|app| {
        initialize_for_test(app, vec![source.clone(), target.clone()]);
        {
            let mut state = app.global::<WorkspaceManager>().state.borrow_mut();
            state.window_workspaces.insert(first, source.id);
            state.window_workspaces.insert(second, target.id);
        }
        assert!(transfer_workspace_project(
            app,
            first,
            second,
            &project.workdir
        ));
        assert!(pending_checkout_retirements(app).is_empty());
        assert_eq!(
            workspace(app, target.id)
                .unwrap()
                .projects
                .as_ref()
                .unwrap()[0],
            project
        );
        discard_workspace(app, target.id);
        assert_eq!(
            pending_checkout_retirements(app),
            BTreeSet::from([project.workdir.clone()])
        );
    });
}

#[gpui::test]
fn workspace_recovery_replacement_retires_only_old_managed_files_and_ignore_rejects_live_projects(
    cx: &mut gpui::TestAppContext,
) {
    let original = managed(PathBuf::from("/managed/old"));
    let mut space = Workspace::native("功能开发");
    space.repositories = vec![original.workdir.clone()];
    space.projects = Some(vec![original.clone()]);
    let mut prepared = original.clone();
    prepared.workdir = "/managed/new".into();
    cx.update(|app| {
        initialize_for_test(app, vec![space.clone()]);
        assert!(!ignore_workspace_recovery(app, &original.workdir));
        assert!(replace_workspace_checkout(
            app,
            space.id,
            &original,
            prepared.clone()
        ));
        assert_eq!(
            pending_checkout_retirements(app),
            BTreeSet::from([original.workdir.clone()])
        );
        assert!(!ignore_workspace_recovery(app, &prepared.workdir));
        let orphan = PathBuf::from("/managed/orphan");
        assert!(ignore_workspace_recovery(app, &orphan));
        assert!(!ignore_workspace_recovery(app, &orphan));
        assert!(pending_checkout_retirements(app).contains(&orphan));
        assert!(
            !register_prepared_workspace_project(app, space.id, managed(orphan.clone()), None),
            "late creator must not resurrect an ignored checkout"
        );
        assert!(
            !workspace(app, space.id)
                .unwrap()
                .repositories
                .contains(&orphan)
        );
        let other = create_native_workspace(app, "空空间").unwrap();
        assert!(workspace(app, other.id).is_some());
    });
}
