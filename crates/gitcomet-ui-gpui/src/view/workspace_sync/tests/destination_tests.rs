use super::*;
use gitcomet_core::domain::Upstream;

pub(super) fn native_root<'a>(
    cx: &'a mut gpui::TestAppContext,
    paths: &[PathBuf],
) -> (Entity<GitCometView>, &'a mut VisualTestContext, AppStore) {
    let mut workspace = Workspace::native("远程目标");
    workspace.repositories = paths.to_vec();
    workspace.active_repository = paths.first().cloned();
    workspace.projects = Some(paths.iter().cloned().map(private_project).collect());
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1400.0), gpui::px(1000.0)));
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        root.update(app, |root, cx| root.adopt_workspace(workspace, cx));
    });
    until(&root, cx, "project toolbar ready", |cx| {
        cx.update(|_, app| {
            root.read(app).active_repo().is_some_and(|repo| {
                repo.spec.workdir == paths[0]
                    && matches!(repo.branches, Loadable::Ready(_))
                    && matches!(repo.remotes, Loadable::Ready(_))
            })
        })
    });
    cx.update(|window, app| root.update(app, |root, cx| root.show_workspace_log(window, cx)));
    tick(&root, cx);
    (root, cx, retained)
}

#[gpui::test]
fn workspace_sync_destination_editor_and_toolbar_use_only_the_reviewed_push_target(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, origin) = fixture(temp.path(), "目标 后端");
    let (second, second_remote) = fixture(temp.path(), "目标 前端");
    let backup = temp.path().join("备份.git");
    std::fs::create_dir(&backup).unwrap();
    git(&backup, &["init", "--bare", "-q", "-b", "main"]);
    git(
        &first,
        &["remote", "add", "backup", backup.to_str().unwrap()],
    );
    git(&first, &["push", "-q", "-u", "origin", "feature/审批"]);
    git(
        &first,
        &["config", "branch.feature/审批.pushRemote", "backup"],
    );
    let index = git(&first, &["ls-files", "--stage"]);
    let (root, cx, store) = native_root(cx, &[first.clone(), second]);
    click(cx, "push_main");
    wait_for_review(&root, cx, SyncMode::Push);
    let sync = cx.update(|_, app| root.read(app).repositories.changes.sync.clone().unwrap());
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(view.rows[0].selected && !view.rows[1].selected);
        assert_eq!(
            view.rows[0].destination,
            Some(Upstream {
                remote: "backup".into(),
                branch: "feature/审批".into()
            })
        );
    });
    click(cx, "workspace_sync_destination_0");
    click(cx, "workspace_sync_start");
    cx.update(|_, app| assert!(!sync.read(app).running));
    assert!(git(&backup, &["for-each-ref"]).is_empty());
    click(cx, "workspace_sync_destination_remote");
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    cx.update(|window, app| {
        window.focus(
            &sync.read(app).destination_branch.read(app).focus_handle(),
            app,
        )
    });
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("review/审批");
    click(cx, "workspace_sync_destination_save");
    cx.update(|_, app| {
        assert_eq!(
            sync.read(app).rows[0].destination,
            Some(Upstream {
                remote: "origin".into(),
                branch: "review/审批".into()
            })
        );
        assert!(!sync.read(app).rows[0].save_tracking);
    });
    assert!(git(&origin, &["for-each-ref", "refs/heads/review/审批"]).is_empty());
    click(cx, "workspace_sync_start");
    until(&root, cx, "explicit push completed", |cx| {
        cx.update(|_, app| {
            !sync.read(app).running && sync.read(app).rows[0].outcome == Outcome::Succeeded
        })
    });
    assert_eq!(
        git(&origin, &["rev-parse", "refs/heads/review/审批"]),
        git(&first, &["rev-parse", "HEAD"])
    );
    assert!(git(&backup, &["for-each-ref"]).is_empty());
    assert!(git(&second_remote, &["for-each-ref"]).is_empty());
    assert_eq!(
        git(&first, &["config", "branch.feature/审批.remote"]),
        "origin"
    );
    assert_eq!(
        git(&first, &["config", "branch.feature/审批.merge"]),
        "refs/heads/feature/审批"
    );
    assert_eq!(
        git(&first, &["config", "branch.feature/审批.pushRemote"]),
        "backup"
    );
    assert_eq!(git(&first, &["ls-files", "--stage"]), index);
    assert_eq!(
        std::fs::read_to_string(first.join("审批.txt")).unwrap(),
        "中文草稿 🙂\n"
    );
    close_operation_feedback(&root, cx);
    click(cx, "workspace_sync_refresh");
    wait_for_review(&root, cx, SyncMode::Push);
    cx.update(|_, app| {
        assert_eq!(
            sync.read(app).rows[0].destination.as_ref().unwrap().remote,
            "origin"
        )
    });
    git(&first, &["config", "push.followTags", "true"]);
    click(cx, "workspace_sync_refresh");
    wait_for_review(&root, cx, SyncMode::Push);
    cx.update(|_, app| {
        assert!(sync.read(app).rows[0].destination.is_none());
        assert!(!sync.read(app).rows[0].selected);
    });
    store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}

#[gpui::test]
fn workspace_sync_destination_editor_rejects_a_removed_project_without_changing_tracking(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, remote) = fixture(temp.path(), "尚未设置上游");
    let (second, _) = fixture(temp.path(), "其他项目");
    let config = std::fs::read(first.join(".git/config")).unwrap();
    let (root, cx, store) = native_root(cx, &[first.clone(), second]);
    click(cx, "pull_main");
    wait_for_review(&root, cx, SyncMode::Update);
    let sync = cx.update(|_, app| root.read(app).repositories.changes.sync.clone().unwrap());
    click(cx, "workspace_sync_destination_0");
    cx.update(|_, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::remove_workspace_project(app, id, &first);
    });
    cx.run_until_parked();
    click(cx, "workspace_sync_destination_save");
    assert!(
        cx.debug_bounds("workspace_sync_destination_error")
            .is_some()
    );
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(view.destination_editor.is_some());
        assert!(view.rows[0].destination.is_none());
        assert!(!view.running);
    });
    assert_eq!(std::fs::read(first.join(".git/config")).unwrap(), config);
    assert!(git(&remote, &["for-each-ref"]).is_empty());
    store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}

#[gpui::test]
fn workspace_sync_multiple_untracked_remotes_require_a_real_choice_before_start(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, origin) = fixture(temp.path(), "未配置目标 后端");
    let (second, second_origin) = fixture(temp.path(), "单远程 前端");
    let backup = temp.path().join("明确选择的备份.git");
    std::fs::create_dir(&backup).unwrap();
    git(&backup, &["init", "--bare", "-q", "-b", "main"]);
    git(
        &first,
        &["remote", "add", "backup", backup.to_str().unwrap()],
    );
    let config = std::fs::read(first.join(".git/config")).unwrap();
    let index = std::fs::read(first.join(".git/index")).unwrap();
    let draft = std::fs::read(first.join("审批.txt")).unwrap();
    let head = git(&first, &["rev-parse", "HEAD"]);
    let (root, cx, store) = native_root(cx, &[first.clone(), second]);
    click(cx, "push_main");
    wait_for_review(&root, cx, SyncMode::Push);
    let sync = cx.update(|_, app| root.read(app).repositories.changes.sync.clone().unwrap());
    cx.update(|_, app| {
        let view = sync.read(app);
        let target = view.rows[0]
            .preview
            .as_ref()
            .unwrap()
            .target
            .as_ref()
            .unwrap();
        assert_eq!(target.remotes, vec!["backup", "origin"]);
        assert!(target.upstream.is_none() && target.default_push == Ok(None));
        assert!(view.rows[0].destination.is_none() && !view.rows[0].selected);
        assert_eq!(
            view.rows[1].destination.as_ref().unwrap().remote,
            "origin",
            "a sole remote remains convenient"
        );
        assert!(
            !view.rows[1].selected,
            "project toolbar push must not select other projects"
        );
    });
    click(cx, "workspace_sync_start");
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(!view.running && view.current.is_none());
        assert!(view.rows.iter().all(|row| row.outcome == Outcome::Ready));
    });

    click(cx, "workspace_sync_destination_0");
    assert!(
        cx.debug_bounds("workspace_sync_choose_remote_hint")
            .is_some()
    );
    click(cx, "workspace_sync_destination_save");
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(
            view.destination_editor.is_some(),
            "Apply must wait for a remote choice"
        );
        assert!(view.rows[0].destination.is_none());
    });
    click(cx, "workspace_sync_destination_remote");
    // The real menu is sorted backup/origin; Home activates backup explicitly.
    cx.simulate_keystrokes("home enter");
    cx.run_until_parked();
    click(cx, "workspace_sync_destination_save");
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(view.destination_editor.is_none());
        assert!(view.rows[0].selected && !view.rows[1].selected);
        assert_eq!(
            view.rows[0].destination,
            Some(Upstream {
                remote: "backup".into(),
                branch: "feature/审批".into(),
            })
        );
        let request = super::super::WorkspaceSyncView::request_for(
            &view.rows[0],
            SyncMode::Push,
            view.pull_mode,
        )
        .unwrap();
        assert_eq!(request.destination().remote, "backup");
        assert_eq!(request.target().workdir, first);
        assert_eq!(request.target().branch, "feature/审批");
    });
    assert_eq!(
        std::fs::read(first.join(".git/config")).unwrap(),
        config,
        "applying a destination is a local review, not a tracking write"
    );

    // A stale catalog entry must fail before any transport can be queued.
    cx.update(|_, app| {
        let id = root.read(app).workspace_id.unwrap();
        assert!(crate::workspaces::remove_workspace_project(app, id, &first));
    });
    cx.run_until_parked();
    click(cx, "workspace_sync_start");
    until(
        &root,
        cx,
        "removed push target must fail without transport",
        |cx| {
            cx.update(|_, app| {
                let view = sync.read(app);
                !view.running
                    && view.current.is_none()
                    && matches!(view.rows[0].outcome, Outcome::Failed(_))
            })
        },
    );
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(!view.rows[1].selected && view.rows[1].outcome == Outcome::Ready);
    });
    for remote in [&origin, &backup, &second_origin] {
        assert!(git(remote, &["for-each-ref"]).is_empty());
    }
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), head);
    assert_eq!(std::fs::read(first.join(".git/index")).unwrap(), index);
    assert_eq!(std::fs::read(first.join("审批.txt")).unwrap(), draft);
    assert_eq!(std::fs::read(first.join(".git/config")).unwrap(), config);
    store.shutdown_for_test().recv().unwrap();
}
