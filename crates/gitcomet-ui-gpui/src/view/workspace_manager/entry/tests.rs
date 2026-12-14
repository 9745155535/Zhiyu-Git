use super::*;
mod directory;
use gitcomet_state::{session::Workspace, store::AppStore};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .into()
}

#[gpui::test]
fn first_validated_import_uses_original_and_keeps_the_idea_alias_in_a_new_implicit_workspace(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("真实 中文来源");
    std::fs::create_dir(&source).unwrap();
    let source = gitcomet_core::path_utils::canonicalize_or_original(source);
    git(&source, &["init", "-q", "--template=", "-b", "dev"]);
    std::fs::write(source.join("未跟踪.txt"), "中文内容\n").unwrap();
    cx.update(|app| crate::workspaces::initialize_for_test(app, Vec::new()));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.open_workspace_manager(window, cx);
            root.repositories
                .manager
                .view
                .as_ref()
                .unwrap()
                .update(cx, |manager, _| {
                    manager.managed_root = Some(temp.path().join("managed"))
                });
            root.open_repo_path_locally(source.clone(), cx);
            root.remember_imported_project_names(
                [(source.clone(), "IDEA 中文映射名".into())]
                    .into_iter()
                    .collect(),
                cx,
            );
            assert!(
                root.workspace_id.is_none(),
                "source validation must precede implicit workspace persistence"
            );
            assert!(crate::workspaces::workspaces(cx).is_empty());
            assert!(root.workspace_source_requests().contains(&source));
        })
    });
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            crate::workspaces::workspaces(app)
                .iter()
                .any(|space| space.repositories.len() == 1)
        })
    });
    let project = cx.update(|_, app| {
        crate::workspaces::workspaces(app)
            .remove(0)
            .projects
            .unwrap()
            .remove(0)
    });
    assert_eq!(project.name, "IDEA 中文映射名");
    assert_eq!(project.source, source);
    assert!(!project.uses_independent_copy() && !project.managed);
    assert_eq!(project.workdir, project.source);
    assert_eq!(
        std::fs::read_to_string(project.workdir.join("未跟踪.txt")).unwrap(),
        "中文内容\n"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("未跟踪.txt")).unwrap(),
        "中文内容\n"
    );
    retained.shutdown_for_test().recv().unwrap();
}

fn wait(
    cx: &mut gpui::VisualTestContext,
    root: &gpui::Entity<GitCometView>,
    ready: impl Fn(&mut gpui::VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready(cx) {
        cx.run_until_parked();
        if Instant::now() >= deadline {
            let diagnostic = cx.update(|_, app| {
                let root = root.read(app);
                format!(
                    "workspace={:?}, preparing={:?}, waiting={:?}, Git={:?}, notices={:?}",
                    root.workspace_id,
                    root.repositories.manager.preparing,
                    root.repositories.manager.waiting_for_git,
                    &root.store.snapshot().git_runtime,
                    root.toast_host.read(app).toasts_for_tests(app)
                )
            });
            panic!("independent workspace entry did not finish: {diagnostic}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn normal_open_and_drop_share_original_without_copies_in_two_spaces(cx: &mut gpui::TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("中文 来源");
    std::fs::create_dir(&source).unwrap();
    let source = gitcomet_core::path_utils::canonicalize_or_original(source);
    git(&source, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&source, &["config", key, value]);
    }
    std::fs::write(source.join("文件.txt"), "base\n").unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-qm", "base"]);
    std::fs::write(source.join("文件.txt"), "staged\n").unwrap();
    git(&source, &["add", "."]);
    std::fs::write(source.join("文件.txt"), "unstaged\n").unwrap();
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let a = Workspace::native("日常");
    let b = Workspace::native("功能");
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![a.clone(), b.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(a.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories
                .manager
                .view
                .as_ref()
                .unwrap()
                .update(cx, |manager, _| {
                    manager.managed_root = Some(temp.path().join("managed"))
                });
            root.open_repo_path_locally(source.clone(), cx);
            root.open_repo_path_locally(source.clone(), cx); // Duplicate pending entry.
            // Switch before either copy has completed. Each completion must
            // retain the workspace identity captured by its original request.
            root.adopt_workspace(b.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories
                .manager
                .view
                .as_ref()
                .unwrap()
                .update(cx, |manager, _| {
                    manager.managed_root = Some(temp.path().join("managed"))
                });
            root.open_dropped_repo_locally(source.clone(), cx);
        })
    });
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            crate::workspaces::workspace(app, a.id)
                .unwrap()
                .repositories
                .len()
                == 1
                && crate::workspaces::workspace(app, b.id)
                    .unwrap()
                    .repositories
                    .len()
                    == 1
        })
    });
    let first = cx.update(|_, app| {
        crate::workspaces::workspace(app, a.id)
            .unwrap()
            .projects
            .unwrap()
            .remove(0)
    });
    assert!(!first.uses_independent_copy() && !first.managed);
    assert_eq!(first.source, source);
    assert_eq!(first.workdir, source);
    assert_eq!(git(&first.workdir, &["show", ":文件.txt"]), "staged");
    assert_eq!(
        std::fs::read_to_string(first.workdir.join("文件.txt")).unwrap(),
        "unstaged\n"
    );
    let second = cx.update(|_, app| {
        crate::workspaces::workspace(app, b.id)
            .unwrap()
            .projects
            .unwrap()
            .remove(0)
    });
    assert_eq!(first.workdir, second.workdir);
    assert_eq!(first.branch.as_deref(), Some("dev"));
    assert_eq!(second.branch.as_deref(), Some("dev"));
    assert!(!second.uses_independent_copy());
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    std::fs::write(first.workdir.join("文件.txt"), "shared original edit\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(second.workdir.join("文件.txt")).unwrap(),
        "shared original edit\n"
    );
    cx.update(|_, app| {
        root.update(app, |root, cx| {
            root.open_repo_path_locally(source.clone(), cx)
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, b.id)
                .unwrap()
                .repositories,
            vec![second.workdir]
        )
    });
    retained.shutdown_for_test().recv().unwrap();
}
