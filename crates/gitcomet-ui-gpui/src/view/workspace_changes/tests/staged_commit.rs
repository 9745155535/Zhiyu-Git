use super::{
    commit_scope::{git, pump_until},
    *,
};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{model::Loadable, msg::Msg};

#[gpui::test]
fn staged_mode_uses_index_without_commit_checkboxes_and_retries_only_the_failed_project(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("后端 中文"), temp.path().join("前端 中文")]
        .map(gitcomet_core::path_utils::canonicalize_or_original);
    for path in &roots {
        std::fs::create_dir(path).unwrap();
        git(path, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(path, &["config", key, value]);
        }
        std::fs::write(path.join("说明.txt"), "base\n").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-qm", "base"]);
        std::fs::write(path.join("说明.txt"), "仅暂存内容\n").unwrap();
        git(path, &["add", "."]);
        std::fs::write(path.join("说明.txt"), "后续未暂存内容\n").unwrap();
        std::fs::write(path.join("新文件.txt"), "不提交\n").unwrap();
    }
    let hook = roots[1].join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho rejected >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let heads = roots
        .each_ref()
        .map(|path| git(path, &["rev-parse", "HEAD"]));
    let workspace = Workspace::native("暂存提交");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let for_view = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(for_view, events, None, window, cx));
    cx.update(|_, app| root.update(app, |root, cx| root.adopt_workspace(workspace, cx)));
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1200.0)));
    cx.update(|_, app| {
        crate::workspaces::register_workspace_projects(
            app,
            id,
            roots.iter().cloned().map(super::prepared_project).collect(),
        );
    });
    store.dispatch(Msg::RestoreSession {
        open_repos: roots.to_vec(),
        active_repo: Some(roots[0].clone()),
    });
    pump_until(cx, "projects did not open", |_| {
        store.snapshot().repos.len() == 2
            && store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == roots[0] && matches!(repo.open, Loadable::Ready(()))
            })
    });
    let scan = store.workspace_status(&CancellationToken::new());
    let tree = cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |root, cx| {
            root.apply_state_snapshot(store.snapshot(), cx);
            root.repositories.manager.open = false;
        });
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            view.receive_status(scan, cx);
            view.message
                .update(cx, |input, cx| input.set_text("中文暂存提交", cx));
        });
        tree
    });
    crate::test_support::refresh_and_draw(cx);
    let mode = cx.debug_bounds("workspace_commit_mode_staged").unwrap();
    cx.simulate_click(mode.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(view.ui_state.commit_staged);
        assert!(view.selected.is_empty());
        assert_eq!(view.submissions().len(), 2);
        assert!(
            crate::workspaces::workspace(app, id)
                .unwrap()
                .changes_ui
                .commit_staged
        );
    });
    let submit = cx.debug_bounds("workspace_commit").unwrap();
    cx.simulate_click(submit.center(), gpui::Modifiers::default());
    pump_until(cx, "staged commits did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
    });
    let first = git(&roots[0], &["rev-parse", "HEAD"]);
    assert_ne!(first, heads[0]);
    assert_eq!(git(&roots[1], &["rev-parse", "HEAD"]), heads[1]);
    assert_eq!(git(&roots[0], &["show", "HEAD:说明.txt"]), "仅暂存内容");
    cx.update(|_, app| assert_eq!(tree.read(app).failed.len(), 1));
    std::fs::remove_file(hook).unwrap();
    crate::test_support::refresh_and_draw(cx);
    let retry = cx.debug_bounds("workspace_retry_failed").unwrap();
    cx.simulate_click(retry.center(), gpui::Modifiers::default());
    pump_until(cx, "retry did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
    });
    assert_eq!(
        git(&roots[0], &["rev-parse", "HEAD"]),
        first,
        "successful project must not be recommitted"
    );
    assert_ne!(git(&roots[1], &["rev-parse", "HEAD"]), heads[1]);
    for path in &roots {
        assert_eq!(git(path, &["show", "HEAD:说明.txt"]), "仅暂存内容");
        assert_eq!(git(path, &["diff", "--cached", "--name-only"]), "");
        assert_eq!(
            std::fs::read_to_string(path.join("说明.txt")).unwrap(),
            "后续未暂存内容\n"
        );
        assert_eq!(
            std::fs::read_to_string(path.join("新文件.txt")).unwrap(),
            "不提交\n"
        );
    }
    cx.update(|_, app| {
        assert!(tree.read(app).failed.is_empty());
        assert_eq!(tree.read(app).message.read(app).text(), "中文暂存提交");
    });
}

#[gpui::test]
fn staged_mode_keeps_checkbox_selection_separate_and_rejects_replaced_projects_and_stale_retries(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("提交目标"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        let path = PathBuf::from("项目1");
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project(path.clone())],
        );
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            let mut repo = status(1, "dev", "a");
            let changes = repo.changes.as_mut().unwrap();
            changes.staged_fingerprint = Some("index1".into());
            changes.files[0].staged = true;
            view.receive_status(vec![repo.clone()], cx);
            let key = WorkspaceChangesView::key(&repo, &repo.changes.as_ref().unwrap().files[0]);
            view.selected.insert(key.clone());
            view.ui_state.commit_staged = true;
            view.toggle_file(key.clone(), cx);
            assert!(view.selected.contains(&key));
            let mut plans = view.submissions();
            view.bind_submission_projects(&mut plans, cx);
            let plan = plans.remove(0);
            assert_eq!(plan.staged_fingerprint.as_deref(), Some("index1"));
            assert!(view.plan_is_owned(&plan, cx));
            view.failed.insert(plan.repo_id, plan.clone());
            repo.changes.as_mut().unwrap().staged_fingerprint = Some("index2".into());
            view.receive_status(vec![repo], cx);
            assert!(view.failed.is_empty());
            assert!(view.outcomes[&plan.repo_id].contains(crate::i18n::tr(
                "Staged content changed. Refresh and review it before committing"
            )));
            crate::workspaces::remove_workspace_project(cx, id, &path);
            crate::workspaces::register_workspace_projects(cx, id, vec![prepared_project(path)]);
            assert!(!view.plan_is_owned(&plan, cx));
        });
    });
}
