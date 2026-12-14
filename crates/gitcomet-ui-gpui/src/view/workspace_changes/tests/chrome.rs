use super::*;
use gitcomet_state::model::{AppState, Loadable, RepoState};

#[gpui::test]
fn workspace_failure_feedback_stays_until_dismissed_and_keeps_other_project_results(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("结果反馈"), vec![]);
    let first = status(1, "dev", "a");
    let second = status(2, "dev", "b");
    let changes = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![
                prepared_project(first.workdir.clone()),
                prepared_project(second.workdir.clone()),
            ],
        );
        root.update(app, |root, _| root.repositories.manager.open = false);
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            view.receive_status(vec![first.clone(), second.clone()], cx);
            view.active = false;
            view.outcomes
                .insert(first.repo_id, "项目甲：回退失败，保留文件".into());
            view.outcomes
                .insert(second.repo_id, "项目乙：需要重试".into());
            view.rebuild_rows();
            cx.notify();
        });
        changes
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(30));
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    let row = cx.update(|_, app| {
        let view = changes.read(app);
        assert_eq!(view.outcomes.len(), 2);
        view.rows
            .iter()
            .position(|row| {
                matches!(row,
            super::super::TreeRow::Notice(_, message) if message == "项目甲：回退失败，保留文件")
            })
            .unwrap()
    });
    let selector = format!("workspace_dismiss_outcome_{row}").leak();
    let button = cx
        .debug_bounds(selector)
        .expect("failure feedback has an explicit close action");
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| {
        let view = changes.read(app);
        assert!(!view.outcomes.contains_key(&first.repo_id));
        assert_eq!(
            view.outcomes.get(&second.repo_id).map(String::as_str),
            Some("项目乙：需要重试")
        );
    });
}

#[gpui::test]
fn workspace_background_refresh_keeps_the_header_selection_and_row_positions_stable(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("安静刷新"), vec![]);
    let repo = status(1, "dev", "a");
    let changes = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project(repo.workdir.clone())],
        );
        root.update(app, |root, _| root.repositories.manager.open = false);
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            view.receive_status(vec![repo.clone()], cx);
            view.selected.insert(WorkspaceChangesView::key(
                &repo,
                &repo.changes.as_ref().unwrap().files[0],
            ));
            cx.notify();
        });
        changes
    });
    crate::test_support::refresh_and_draw(cx);
    let button = cx.debug_bounds("workspace_refresh").unwrap();
    let file = cx.debug_bounds("workspace_row_2").unwrap();
    let summary = cx.update(|_, app| changes.read(app).commit_summary());
    cx.update(|_, app| {
        changes.update(app, |view, cx| {
            view.scanning = true;
            view.refresh_state.manual = false;
            assert_eq!(view.commit_summary(), summary);
            assert_eq!(
                view.preview_placeholder(cx),
                "Select a file on the left to view its diff."
            );
            cx.notify();
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert_eq!(cx.debug_bounds("workspace_refresh"), Some(button));
    assert_eq!(cx.debug_bounds("workspace_row_2"), Some(file));
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        let view = changes.read(app);
        assert!(view.scanning && view.refresh_state.manual);
        assert_eq!(view.selected.len(), 1);
        assert_eq!(view.commit_summary(), summary);
    });
    assert_eq!(cx.debug_bounds("workspace_refresh"), Some(button));
    assert_eq!(cx.debug_bounds("workspace_row_2"), Some(file));
    cx.update(|_, app| {
        changes.update(app, |view, cx| {
            view.receive_status(vec![repo.clone()], cx);
            assert!(!view.scanning && !view.refresh_state.manual);
            assert_eq!(view.selected.len(), 1);
            assert_eq!(view.commit_summary(), summary);
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert_eq!(cx.debug_bounds("workspace_refresh"), Some(button));
    assert_eq!(cx.debug_bounds("workspace_row_2"), Some(file));
    cx.update(|_, app| {
        changes.update(app, |view, cx| {
            let mut failed = repo;
            failed.changes = Err("读取失败，需重试".into());
            view.scanning = true;
            view.receive_status(vec![failed], cx);
            assert!(!view.scanning && !view.refresh_state.manual);
            assert!(view.rows.iter().any(|row| matches!(row,
            super::super::TreeRow::Notice(_, message) if message.contains("读取失败，需重试"))));
            assert_eq!(
                view.preview_placeholder(cx),
                "Some projects could not be read. Check the project list."
            );
        })
    });
}

#[gpui::test]
fn workspace_preview_placeholder_distinguishes_clean_loading_unselected_and_failed_projects(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("空白提示"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            view.scanning = true;
            assert_eq!(view.preview_placeholder(cx), "Checking workspace changes…");
            let mut repo = status(1, "dev", "a");
            view.receive_status(vec![repo.clone()], cx);
            assert_eq!(
                view.preview_placeholder(cx),
                "Select a file on the left to view its diff."
            );
            repo.changes.as_mut().unwrap().files.clear();
            view.receive_status(vec![repo.clone()], cx);
            assert_eq!(
                view.preview_placeholder(cx),
                "The current workspace has no uncommitted changes."
            );
            repo.changes = Err("repository unavailable".into());
            view.receive_status(vec![repo], cx);
            assert_eq!(
                view.preview_placeholder(cx),
                "Some projects could not be read. Check the project list."
            );
            view.receive_status(vec![], cx);
            assert_eq!(
                view.preview_placeholder(cx),
                "Some projects could not be read. Check the project list."
            );
        });
    });
}

#[gpui::test]
fn native_workspace_hides_repository_tabs_but_keeps_workspace_and_project_controls(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(directory.path().to_path_buf());
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1400.0), gpui::px(1000.0)));
    let repo_id = RepoId(1);
    let mut repo = RepoState::new_opening(
        repo_id,
        gitcomet_core::domain::RepoSpec {
            workdir: path.clone(),
        },
    );
    repo.open = Loadable::Ready(());
    repo.head_branch = Loadable::Ready("dev".into());
    let state = Arc::new(AppState {
        active_repo: Some(repo_id),
        repos: vec![repo],
        ..AppState::test_default()
    });
    retained.replace_snapshot_for_test(state.clone());
    cx.update(|_, app| {
        root.update(app, |root, cx| {
            root.ui_model
                .update(cx, |model, cx| model.set_state(state.clone(), cx));
            root.apply_state_snapshot(state, cx);
        })
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert!(
        cx.debug_bounds("add_repo_menu").is_some(),
        "legacy tabs keep their add button"
    );
    let tab_selector: &'static str = Box::leak(format!("repo_tab_{}", repo_id.0).into_boxed_str());
    assert!(cx.debug_bounds(tab_selector).is_some());
    let mut workspace = Workspace::native("中文工作空间");
    workspace.repositories = vec![path.clone()];
    workspace.active_repository = Some(path.clone());
    workspace.projects = Some(vec![gitcomet_state::session::WorkspaceProject::existing(
        path.clone(),
    )]);
    cx.update(|window, app| {
        crate::workspaces::initialize_for_test(app, vec![workspace.clone()]);
        root.update(app, |root, cx| {
            root.adopt_workspace(workspace.clone(), cx);
            root.open_workspace_manager(window, cx);
        });
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds(tab_selector).is_none());
    assert!(cx.debug_bounds("add_repo_menu").is_none());
    assert!(cx.debug_bounds("repo_picker_toggle").is_some());
    assert!(
        cx.debug_bounds("repo_external_folder_drop_target")
            .is_some()
    );
    assert!(cx.debug_bounds("workspace_project_0").is_some());
    assert!(cx.debug_bounds("workspace_add_existing").is_some());
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, workspace.id)
                .unwrap()
                .repositories,
            vec![path]
        )
    });
    retained.shutdown_for_test().recv().unwrap();
}
