use super::super::TreeRow;
use super::*;
use gitcomet_state::model::{AppState, Loadable, RepoState};
use gitcomet_state::store::WorkspaceIndexOperation;

#[gpui::test]
fn workspace_failed_scan_keeps_rows_checks_but_revokes_old_writes_until_recovery(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("读取失败"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(app, id,
            ["项目1", "项目2"].map(|path| prepared_project(path.into())).to_vec());
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            let first = status(1, "dev", "a");
            let second = status(2, "dev", "b");
            view.receive_status(vec![first.clone(), second.clone()], cx);
            let keys: Vec<_> = [&first, &second].into_iter()
                .map(|repo| WorkspaceChangesView::key(repo, &repo.changes.as_ref().unwrap().files[0])).collect();
            view.selected.extend(keys.iter().cloned());
            view.navigation.files.extend(keys.iter().cloned().map(|file| super::super::navigation::FileRowKey { file, area: gitcomet_core::domain::DiffArea::Unstaged }));
            let mut plans = view.submissions();
            view.bind_submission_projects(&mut plans, cx);
            let requests = view.capture_writes(plans, cx);
            assert!(requests.iter().all(|request| request.is_live()));
            let mut failed = first.clone();
            failed.changes = Err("fixture read failed".into());
            view.receive_status(vec![failed, second.clone()], cx);
            assert_eq!(view.selected.len(), 2);
            assert_eq!(view.navigation.files.len(), 2);
            assert!(view.repositories[0].changes.is_err());
            assert_eq!(view.displayed_changes(&view.repositories[0]).unwrap().files.len(), 1);
            assert_eq!(view.rows.iter().filter(|row| matches!(row, TreeRow::File(..))).count(), 2);
            assert!(view.rows.iter().any(|row| matches!(row, TreeRow::Notice(0, message)
                if message.contains("fixture read failed") && (message.contains("last successful") || message.contains("上次成功")))));
            assert!(!view.rows.iter().any(|row| matches!(row, TreeRow::Notice(0, message) if message == crate::i18n::tr("No changes"))));
            assert!(!requests[0].is_live());
            assert!(requests[1].is_live(), "other project authority survives");
            assert!(requests[0].update_index(&view.store, WorkspaceIndexOperation::Stage).is_err());
            assert!(requests[0].commit(&view.store, "must not write").is_err());
            assert!(!view.scope_is_fresh(&keys));
            assert!(view.index_plans(&keys[..1], WorkspaceIndexOperation::Stage).is_empty());
            assert!(view.revert_plans(&keys, cx).is_err());
            view.message.update(cx, |input, cx| input.set_text("保留勾选", cx));
            view.submit(false, cx);
            assert!(!view.committing, "do not silently submit only healthy projects");
            assert_eq!(view.selected.len(), 2);
            view.toggle_file(keys[0].clone(), cx);
            assert!(view.commit_scan_failures().is_empty(), "healthy project can be selected alone");
            view.toggle_file(keys[0].clone(), cx);
            assert!(!view.selected.contains(&keys[0]), "cannot newly select stale rows");
            let mut recovered = first;
            recovered.changes.as_mut().unwrap().files[0].path = "刷新后的文件.txt".into();
            view.receive_status(vec![recovered, second], cx);
            assert_eq!(view.displayed_changes(&view.repositories[0]).unwrap().files[0].path, PathBuf::from("刷新后的文件.txt"));
            assert!(!requests[0].is_live(), "old menus/reviews remain revoked after recovery");
            let key = WorkspaceChangesView::key(&view.repositories[0], &view.repositories[0].changes.as_ref().unwrap().files[0]);
            let mut plans = view.index_plans(&[key], WorkspaceIndexOperation::Stage);
            view.bind_submission_projects(&mut plans, cx);
            assert!(view.capture_writes(plans, cx).iter().all(|request| request.is_live()));
        });
    });
}

#[gpui::test]
fn workspace_cached_rows_ignore_display_preferences_but_not_project_identity(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("项目身份"), vec![]);
    let (tree, id, mut project) = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        let project = prepared_project("项目1".into());
        crate::workspaces::register_workspace_projects(app, id, vec![project.clone()]);
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            let repo = status(1, "dev", "a");
            view.receive_status(vec![repo.clone()], cx);
            view.selected.insert(WorkspaceChangesView::key(
                &repo,
                &repo.changes.as_ref().unwrap().files[0],
            ));
            let mut failed = repo;
            failed.changes = Err("offline".into());
            view.receive_status(vec![failed], cx);
        });
        (tree, id, project)
    });
    project.name = "新的显示名称".into();
    cx.update(|_, app| {
        assert!(crate::workspaces::set_workspace_project_name(
            app,
            id,
            &project.workdir,
            &project.name,
        ));
        let saved = crate::workspaces::workspace(app, id).unwrap();
        assert_eq!(saved.projects.as_ref().unwrap()[0].id, project.id);
        assert_eq!(saved.projects.as_ref().unwrap()[0].name, project.name);
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let view = tree.read(app);
        assert_eq!(view.selected.len(), 1);
        assert!(view.displayed_changes(&view.repositories[0]).is_some());
    });
    cx.update(|_, app| {
        assert!(crate::workspaces::remove_workspace_project(
            app,
            id,
            &project.workdir
        ));
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        let saved = crate::workspaces::workspace(app, id).unwrap();
        assert_ne!(saved.projects.as_ref().unwrap()[0].id, project.id);
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(view.selected.is_empty());
        assert!(
            view.repositories.is_empty(),
            "same path with a new project ID is a different owner"
        );
    });
}

#[gpui::test]
fn workspace_failed_cache_is_not_reused_after_runtime_branch_or_lifetime_change(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("运行实例"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            let mut runtime = RepoState::new_opening(
                RepoId(1),
                gitcomet_core::domain::RepoSpec {
                    workdir: "项目1".into(),
                },
            );
            runtime.head_branch = Loadable::Ready("dev".into());
            let mut state = AppState {
                repos: vec![runtime],
                ..AppState::test_default()
            };
            view.store
                .replace_snapshot_for_test(Arc::new(state.clone()));
            let mut good = status(1, "dev", "a");
            good.lifetime = state.repos[0].lifetime();
            view.receive_status(vec![good.clone()], cx);
            view.selected.insert(WorkspaceChangesView::key(
                &good,
                &good.changes.as_ref().unwrap().files[0],
            ));
            let mut failed = good.clone();
            failed.changes = Err("unreadable".into());
            view.receive_status(vec![failed], cx);
            state.repos[0].head_branch = Loadable::Ready("feature/other".into());
            view.reconcile_read_context(&state, cx);
            assert!(view.displayed_changes(&view.repositories[0]).is_none());
            assert!(view.selected.is_empty());
            view.receive_status(vec![good], cx);
            state.repos[0] = RepoState::new_opening(
                RepoId(1),
                gitcomet_core::domain::RepoSpec {
                    workdir: "项目1".into(),
                },
            );
            view.reconcile_read_context(&state, cx);
            assert!(
                view.repositories.is_empty(),
                "reopened same path must not inherit cached files"
            );
        });
    });
}
