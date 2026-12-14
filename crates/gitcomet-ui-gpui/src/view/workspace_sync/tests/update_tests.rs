//! Drive the actual dialog and local remotes through divergence and conflicts.
use super::*;
use gitcomet_core::services::PullMode;

fn commit_file(path: &Path, file: &str, text: &str) {
    std::fs::write(path.join(file), text).unwrap();
    git(path, &["add", "--", file]);
    git(path, &["commit", "-qm", "fixture change"]);
}

fn collaborator(root: &Path, path: &Path, remote: &Path, name: &str) -> PathBuf {
    git(path, &["config", "core.editor", "true"]);
    git(path, &["push", "-qu", "origin", "feature/审批"]);
    let other = root.join(name);
    git(
        root,
        &[
            "clone",
            "-q",
            "--branch",
            "feature/审批",
            remote.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&other, &["config", key, value]);
    }
    commit_file(&other, "远端新增.txt", "远端新增\n");
    git(&other, &["push", "-q"]);
    other
}

#[gpui::test]
fn workspace_sync_real_update_failure_continues_other_projects_and_retry_keeps_successes(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, remote_a) = fixture(temp.path(), "分歧 后端");
    let (second, remote_b) = fixture(temp.path(), "正常 前端");
    let other_a = collaborator(temp.path(), &first, &remote_a, "后端协作者");
    let other_b = collaborator(temp.path(), &second, &remote_b, "前端协作者");
    commit_file(&first, "本地新增.txt", "本地新增\n");
    let first_head = git(&first, &["rev-parse", "HEAD"]);
    let first_index = git(&first, &["ls-files", "--stage"]);
    let mut workspace = Workspace::native("批量更新冲突验收");
    workspace.repositories = vec![first.clone(), second.clone()];
    workspace.active_repository = Some(first.clone());
    workspace.projects = Some(
        workspace
            .repositories
            .iter()
            .cloned()
            .map(private_project)
            .collect(),
    );
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(900.0)));
    cx.update(|window, app| {
        window.activate();
        root.update(app, |root, cx| root.adopt_workspace(workspace, cx));
    });
    until(&root, cx, "initial repository ready", |cx| {
        cx.update(|_, app| {
            root.read(app)
                .state
                .repos
                .iter()
                .any(|repo| matches!(repo.open, Loadable::Ready(())))
        })
    });
    cx.update(|window, app| root.update(app, |root, cx| root.show_workspace_log(window, cx)));
    tick(&root, cx);
    click(cx, "workspace_mode_sync");
    wait_for_review(&root, cx, SyncMode::Update);
    let sync = cx.update(|_, app| root.read(app).repositories.changes.sync.clone().unwrap());
    cx.update(|_, app| assert_eq!(sync.read(app).pull_mode, PullMode::FastForwardOnly));
    click(cx, "workspace_sync_start");
    until(
        &root,
        cx,
        "diverged first fails while second updates",
        |cx| {
            cx.update(|_, app| {
                let view = sync.read(app);
                !view.running
                    && matches!(&view.rows[0].outcome, Outcome::Failed(error) if !error.is_empty())
                    && view.rows[1].outcome == Outcome::Succeeded
            })
        },
    );
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), first_head);
    assert_eq!(git(&first, &["ls-files", "--stage"]), first_index);
    assert_eq!(
        git(&second, &["rev-parse", "HEAD"]),
        git(&other_b, &["rev-parse", "HEAD"])
    );
    assert!(!first.join("远端新增.txt").exists());
    close_operation_feedback(&root, cx);
    assert!(cx.debug_bounds("pull_reconcile_merge").is_none());
    assert!(cx.debug_bounds("pull_reconcile_rebase").is_none());
    let successful_activity = retained
        .snapshot()
        .repos
        .iter()
        .find(|repo| repo.spec.workdir == second)
        .unwrap()
        .feedback
        .hook_activity
        .len();
    click(cx, "workspace_sync_retry");
    until(&root, cx, "only failed update is reviewed again", |cx| {
        cx.update(|_, app| {
            !sync.read(app).scanning && sync.read(app).rows[0].outcome == Outcome::Ready
        })
    });
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(view.rows[0].selected);
        assert_eq!(view.rows[1].outcome, Outcome::Succeeded);
    });
    click(cx, "workspace_sync_merge");
    cx.update(|_, app| assert_eq!(sync.read(app).pull_mode, PullMode::Merge));
    click(cx, "workspace_sync_start");
    until(&root, cx, "explicit merge retry completes", |cx| {
        cx.update(|_, app| {
            let view = sync.read(app);
            !view.running
                && view
                    .rows
                    .iter()
                    .all(|row| row.outcome == Outcome::Succeeded)
        })
    });
    assert_eq!(git(&first, &["rev-parse", "HEAD^1"]), first_head);
    assert_eq!(
        git(&first, &["rev-parse", "HEAD^2"]),
        git(&other_a, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        retained
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == second)
            .unwrap()
            .feedback
            .hook_activity
            .len(),
        successful_activity,
        "completed project must not execute twice"
    );
    for path in [&first, &second] {
        assert_eq!(
            std::fs::read_to_string(path.join("审批.txt")).unwrap(),
            "中文草稿 🙂\n"
        );
    }

    // A later explicit merge with a real same-file conflict must remain a failure,
    // leave Git's conflict data available, and still continue the other project.
    close_operation_feedback(&root, cx);
    commit_file(&first, "审批.txt", "本地已提交审批\n");
    let before_conflict = git(&first, &["rev-parse", "HEAD"]);
    commit_file(&other_a, "审批.txt", "远端已提交审批\n");
    git(&other_a, &["push", "-q"]);
    commit_file(&other_b, "第二次新增.txt", "第二次更新\n");
    git(&other_b, &["push", "-q"]);
    click(cx, "workspace_sync_refresh");
    until(&root, cx, "fresh review includes both projects", |cx| {
        cx.update(|_, app| {
            let view = sync.read(app);
            !view.scanning
                && view
                    .rows
                    .iter()
                    .all(|row| row.selected && row.outcome == Outcome::Ready)
        })
    });
    click(cx, "workspace_sync_start");
    until(
        &root,
        cx,
        "merge conflict is reported and other project completes",
        |cx| {
            cx.update(|_, app| {
                let view = sync.read(app);
                !view.running
                    && matches!(&view.rows[0].outcome, Outcome::Failed(error) if !error.is_empty())
                    && view.rows[1].outcome == Outcome::Succeeded
            })
        },
    );
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), before_conflict);
    assert!(first.join(".git/MERGE_HEAD").is_file());
    assert!(!git(&first, &["ls-files", "--unmerged"]).is_empty());
    let conflicted = std::fs::read_to_string(first.join("审批.txt")).unwrap();
    cx.update(|_, app| {
        let Outcome::Failed(error) = &sync.read(app).rows[0].outcome else {
            panic!("conflicted project must remain a failure");
        };
        assert!(error.to_lowercase().contains("conflict"), "{error}");
    });
    assert!(
        conflicted.contains("<<<<<<<")
            && conflicted.contains("本地已提交审批")
            && conflicted.contains("远端已提交审批")
    );
    assert_eq!(
        git(&second, &["rev-parse", "HEAD"]),
        git(&other_b, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        std::fs::read_to_string(second.join("审批.txt")).unwrap(),
        "中文草稿 🙂\n"
    );
    assert_eq!(
        std::fs::read_to_string(second.join("第二次新增.txt")).unwrap(),
        "第二次更新\n"
    );
    assert_eq!(
        git(&remote_a, &["rev-parse", "refs/heads/feature/审批"]),
        git(&other_a, &["rev-parse", "HEAD"])
    );
    git(&first, &["merge", "--abort"]);
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), before_conflict);
    assert_eq!(
        std::fs::read_to_string(first.join("审批.txt")).unwrap(),
        "本地已提交审批\n"
    );
    retained.shutdown_for_test().recv().unwrap();
}
