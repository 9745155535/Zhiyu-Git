use super::super::{
    initialize_for_test, record_workspace_project_branch, register_workspace_projects,
    release_window_workspace, remove_workspace_project, sync_window,
};
use super::*;

#[gpui::test]
fn project_write_leases_revoke_before_observers_and_do_not_transfer_to_readded_paths(
    cx: &mut gpui::TestAppContext,
) {
    let first = cx.add_window(|_, _| gpui::Empty);
    let second = cx.add_window(|_, _| gpui::Empty);
    cx.update(|app| {
        let a = Workspace::native("日常");
        let b = Workspace::native("功能");
        initialize_for_test(app, vec![a.clone(), b.clone()]);
        let project = WorkspaceProject::existing("/原目录/后端".into());
        register_workspace_projects(app, a.id, vec![project.clone()]);
        register_workspace_projects(app, b.id, vec![project.clone()]);
        sync_window(app, first.window_id(), Some(a.id), vec![], None);
        sync_window(app, second.window_id(), Some(b.id), vec![], None);
        let one = lease_project_changes(app, first.window_id(), a.id, &project).unwrap();
        let two = lease_project_changes(app, second.window_id(), b.id, &project).unwrap();
        record_workspace_project_branch(app, a.id, &project.workdir, Some("dev".into()));
        assert!(
            !one.is_cancelled(),
            "branch display updates must not revoke the same project"
        );
        assert!(remove_workspace_project(app, a.id, &project.workdir));
        assert!(
            one.is_cancelled(),
            "revocation is synchronous, before any GPUI observer runs"
        );
        assert!(!two.is_cancelled());
        let replacement = WorkspaceProject::existing(project.workdir.clone());
        register_workspace_projects(app, a.id, vec![replacement.clone()]);
        assert!(lease_project_changes(app, first.window_id(), a.id, &project).is_none());
        let fresh = lease_project_changes(app, first.window_id(), a.id, &replacement).unwrap();
        assert!(!fresh.is_cancelled());
        assert!(one.is_cancelled());
        release_window_workspace(app, first.window_id());
        assert!(fresh.is_cancelled());
        assert!(!two.is_cancelled());
    });
}
