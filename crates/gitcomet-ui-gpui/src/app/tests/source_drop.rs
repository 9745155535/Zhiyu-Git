//! Source drops use original directories, including across separate windows.
use super::*;
use crate::view::test_support::configure_workspace_storage_for_test;

fn git(root: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(root, args))
        .unwrap()
        .trim()
        .into()
}

fn settle(cx: &mut gpui::VisualTestContext, ready: impl Fn(&mut gpui::VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(25);
    while !ready(cx) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "source drop did not complete");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn check_source_drop(cx: &mut gpui::TestAppContext, succeeds: bool) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("中文 原目录");
    std::fs::create_dir(&source).unwrap();
    let source = normalize_repository_open_path(source);
    git(&source, &["init", "-q", "--template=", "-b", "dev"]);
    std::fs::write(source.join("file.txt"), "original\n").unwrap();
    let first_space = session::Workspace::native("日常开发");
    let second_space = session::Workspace::native("功能开发");
    cx.update(|app| {
        crate::workspaces::initialize_for_test(app, vec![first_space.clone(), second_space.clone()])
    });
    let (first_store, first_events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    first_store.disable_repo_monitors_for_test();
    let retained_a = first_store.clone();
    let (second_store, second_events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    second_store.disable_repo_monitors_for_test();
    let retained_b = second_store.clone();
    let first =
        cx.add_window(|window, cx| GitCometView::new(first_store, first_events, None, window, cx));
    let second = cx
        .add_window(|window, cx| GitCometView::new(second_store, second_events, None, window, cx));
    let mut cx = gpui::VisualTestContext::from_window(first.into(), cx);
    first
        .update(&mut cx.cx, |view, window, cx| {
            view.adopt_workspace(first_space.clone(), cx);
            configure_workspace_storage_for_test(view, temp.path().join("managed"), window, cx);
            view.open_repo_path_locally(source.clone(), cx);
        })
        .unwrap();
    settle(&mut cx, |cx| {
        cx.update(|_, app| {
            crate::workspaces::workspace(app, first_space.id)
                .unwrap()
                .repositories
                .len()
                == 1
        })
    });
    let original_copy = cx.update(|_, app| {
        crate::workspaces::workspace(app, first_space.id)
            .unwrap()
            .projects
            .unwrap()
            .remove(0)
    });
    assert!(!original_copy.uses_independent_copy() && !original_copy.managed);
    assert_eq!(original_copy.source, source);
    assert_eq!(original_copy.workdir, source);
    let destination = if succeeds {
        temp.path().join("managed")
    } else {
        let path = temp.path().join("storage-is-a-file");
        std::fs::write(&path, "keep this file").unwrap();
        path
    };
    second
        .update(&mut cx.cx, |view, window, cx| {
            view.adopt_workspace(second_space.clone(), cx);
            configure_workspace_storage_for_test(view, destination.clone(), window, cx);
        })
        .unwrap();
    second
        .update(&mut cx.cx, |_, _, cx| {
            open_dropped_repository_from_view(cx, second.window_id(), source.clone())
        })
        .unwrap();
    settle(&mut cx, |cx| {
        cx.update(|_, app| {
            crate::workspaces::workspace(app, second_space.id)
                .unwrap()
                .repositories
                .len()
                == 1
        })
    });
    let (saved_a, saved_b) = cx.update(|_, app| {
        (
            crate::workspaces::workspace(app, first_space.id).unwrap(),
            crate::workspaces::workspace(app, second_space.id).unwrap(),
        )
    });
    assert_eq!(saved_a.repositories, vec![original_copy.workdir.clone()]);
    assert_eq!(
        std::fs::read_to_string(source.join("file.txt")).unwrap(),
        "original\n"
    );
    assert_eq!(
        std::fs::read_to_string(original_copy.workdir.join("file.txt")).unwrap(),
        "original\n"
    );
    let copy_b = &saved_b.projects.as_ref().unwrap()[0];
    assert!(!copy_b.uses_independent_copy());
    assert_eq!(copy_b.source, source);
    assert_eq!(copy_b.workdir, original_copy.workdir);
    assert_eq!(
        git(&copy_b.workdir, &["symbolic-ref", "--short", "HEAD"]),
        "dev"
    );
    std::fs::write(copy_b.workdir.join("file.txt"), "shared B\n").unwrap();
    git(&copy_b.workdir, &["add", "."]);
    assert_eq!(
        git(&original_copy.workdir, &["diff", "--cached", "--name-only"]),
        "file.txt"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("file.txt")).unwrap(),
        "shared B\n"
    );
    second
        .update(&mut cx.cx, |_, _, cx| {
            open_dropped_repository_from_view(cx, second.window_id(), source.clone())
        })
        .unwrap();
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, second_space.id)
                .unwrap()
                .repositories,
            saved_b.repositories
        )
    });
    if !succeeds {
        assert_eq!(
            std::fs::read_to_string(destination).unwrap(),
            "keep this file"
        );
    }
    retained_a.shutdown_for_test().recv().unwrap();
    retained_b.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn source_drop_uses_original_in_both_workspaces(cx: &mut gpui::TestAppContext) {
    check_source_drop(cx, true);
}

#[gpui::test]
fn original_workspace_drop_does_not_require_copy_storage(cx: &mut gpui::TestAppContext) {
    check_source_drop(cx, false);
}
