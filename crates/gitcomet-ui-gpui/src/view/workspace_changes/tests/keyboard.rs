use super::super::{TreeRow, hierarchy};
use super::*;

fn changes(files: &[(&str, FileStatusKind)]) -> WorkspaceRepositoryStatus {
    let mut repo = status(1, "feature/审批", "a");
    repo.changes.as_mut().unwrap().files = files
        .iter()
        .map(|(path, kind)| WorkspaceFile {
            path: (*path).into(),
            old_path: None,
            staged: false,
            unstaged: true,
            staged_kind: None,
            unstaged_kind: Some(*kind),
            kind: *kind,
        })
        .collect();
    repo
}

#[test]
fn workspace_tree_reuses_native_directory_chains_sorting_and_collapse() {
    let data = changes(&[
        ("src/审批/z.rs", FileStatusKind::Modified),
        ("说明.txt", FileStatusKind::Modified),
        ("src/审批/a.rs", FileStatusKind::Modified),
    ]);
    let files = &data.changes.as_ref().unwrap().files;
    let mut ui = WorkspaceChangesUiState::default();
    let rows = hierarchy::rows(0, &data.workdir, files, &ui);
    assert!(
        matches!(&rows[0], TreeRow::Folder(0, folder) if folder.path == std::path::Path::new("src/审批") && folder.depth == 0 && folder.chain.len() == 2)
    );
    assert!(matches!(&rows[1], TreeRow::File(0, 2, 1, _)));
    assert!(matches!(&rows[2], TreeRow::File(0, 0, 1, _)));
    assert!(matches!(&rows[3], TreeRow::File(0, 1, 0, _)));
    ui.collapsed_folders
        .push((data.workdir.clone(), "src".into()));
    let collapsed = hierarchy::rows(0, &data.workdir, files, &ui);
    assert_eq!(collapsed.len(), 2);
    assert!(matches!(&collapsed[0], TreeRow::Folder(_, folder) if folder.collapsed));
    assert!(matches!(&collapsed[1], TreeRow::File(0, 1, 0, _)));
}

pub(in crate::view::workspace_changes) fn setup(
    cx: &mut gpui::TestAppContext,
) -> (
    Entity<GitCometView>,
    Entity<WorkspaceChangesView>,
    &mut gpui::VisualTestContext,
) {
    setup_with_keymap(cx, crate::keymap::Keymap::Original)
}

pub(in crate::view::workspace_changes) fn setup_with_keymap(
    cx: &mut gpui::TestAppContext,
    scheme: crate::keymap::Keymap,
) -> (
    Entity<GitCometView>,
    Entity<WorkspaceChangesView>,
    &mut gpui::VisualTestContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("键盘操作"), vec![]);
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1200.0)));
    let tree = cx.update(|window, app| {
        app.set_global(scheme);
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            ["项目1", "项目2"]
                .map(|path| super::prepared_project(path.into()))
                .to_vec(),
        );
        root.update(app, |root, _| root.repositories.manager.open = false);
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            let first = changes(&[
                ("src/审批/a.rs", FileStatusKind::Modified),
                ("src/审批/b.rs", FileStatusKind::Modified),
                ("src/审批/冲突.rs", FileStatusKind::Conflicted),
            ]);
            let mut clean = status(2, "dev", "b");
            clean.changes.as_mut().unwrap().files.clear();
            view.receive_status(vec![first, clean], cx);
            window.focus(&view.navigation.focus, cx);
        });
        tree
    });
    crate::test_support::refresh_and_draw(cx);
    (root, tree, cx)
}

fn key(cx: &mut gpui::VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn workspace_tree_keyboard_moves_folds_and_checks_without_selecting_conflicts(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = setup(cx);
    key(cx, "down");
    cx.update(|_, app| {
        let tree = tree.read(app);
        assert_eq!(tree.cursor_row(), Some(0));
        assert!(tree.selected.is_empty());
    });
    key(cx, "right");
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(matches!(
            &view.rows[view.cursor_row().unwrap()],
            TreeRow::Area(_, gitcomet_core::domain::DiffArea::Unstaged)
        ));
    });
    key(cx, "right");
    cx.update(|_, app| {
        assert!(matches!(
            &tree.read(app).rows[tree.read(app).cursor_row().unwrap()],
            TreeRow::Folder(..)
        ))
    });
    key(cx, "space");
    cx.update(|_, app| assert_eq!(tree.read(app).selected.len(), 2));
    key(cx, "right");
    key(cx, "space");
    cx.update(|_, app| assert_eq!(tree.read(app).selected.len(), 1));
    key(cx, "down");
    key(cx, "down");
    cx.update(|_, app| {
        let view = tree.read(app);
        let TreeRow::File(repo, file, _, _) = view.rows[view.cursor_row().unwrap()] else {
            panic!("expected conflict row")
        };
        assert_eq!(
            view.repositories[repo].changes.as_ref().unwrap().files[file].kind,
            FileStatusKind::Conflicted
        );
    });
    key(cx, "space");
    cx.update(|_, app| assert_eq!(tree.read(app).selected.len(), 1));
    key(cx, "left");
    key(cx, "left");
    cx.update(|_, app| { let view=tree.read(app); assert!(matches!(&view.rows[view.cursor_row().unwrap()], TreeRow::Folder(_, folder) if folder.collapsed)); });
    key(cx, "left");
    key(cx, "left");
    key(cx, "left");
    key(cx, "left");
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(
            view.ui_state
                .collapsed_repositories
                .contains(&PathBuf::from("项目1"))
        );
    });
    key(cx, "right");
    key(cx, "end");
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(matches!(
            &view.rows[view.cursor_row().unwrap()],
            TreeRow::Repository(1)
        ));
    });
    key(cx, "home");
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            view.message
                .update(cx, |input, cx| input.set_text("待提交但树仍有焦点", cx));
        })
    });
    key(cx, "ctrl-enter");
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(!view.committing && view.failed.is_empty() && view.outcomes.is_empty());
    });
}

#[gpui::test]
fn workspace_tree_cursor_tracks_paths_after_refresh_and_does_not_capture_commit_input(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = setup(cx);
    key(cx, "down");
    key(cx, "right");
    key(cx, "right");
    key(cx, "right");
    key(cx, "down");
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            view.receive_status(
                vec![changes(&[
                    ("src/审批/0.rs", FileStatusKind::Modified),
                    ("src/审批/b.rs", FileStatusKind::Modified),
                    ("src/审批/a.rs", FileStatusKind::Modified),
                ])],
                cx,
            );
            let TreeRow::File(repo, file, _, _) = view.rows[view.cursor_row().unwrap()] else {
                panic!("expected tracked file")
            };
            assert_eq!(
                view.repositories[repo].changes.as_ref().unwrap().files[file].path,
                PathBuf::from("src/审批/b.rs")
            );
        })
    });
    // The two commit modes and help button precede the message in visual Tab
    // order. The message must remain reachable without escaping the dock.
    for _ in 0..4 {
        key(cx, "tab");
        if cx.update(|window, app| {
            tree.read(app)
                .message
                .read(app)
                .focus_handle()
                .is_focused(window)
        }) {
            break;
        }
    }
    cx.update(|window, app| {
        assert!(
            tree.read(app)
                .message
                .read(app)
                .focus_handle()
                .is_focused(window),
            "Tab must reach the message after the three visible commit controls"
        )
    });
    cx.simulate_input("中文 提交说明");
    key(cx, "down");
    cx.simulate_input(" ");
    cx.update(|_, app| {
        let view = tree.read(app);
        assert!(view.selected.is_empty());
        assert_eq!(view.message.read(app).text(), "中文 提交说明 ");
    });
    cx.update(|window, app| {
        tree.update(app, |view, cx| {
            window.focus(&view.navigation.focus, cx);
            view.receive_status(
                vec![changes(&[("src/审批/a.rs", FileStatusKind::Modified)])],
                cx,
            );
            assert!(matches!(
                &view.rows[view.cursor_row().unwrap()],
                TreeRow::Folder(..)
            ));
            view.abandon();
        })
    });
    key(cx, "space");
    cx.update(|_, app| assert!(tree.read(app).selected.is_empty()));
}

#[gpui::test]
fn workspace_tree_legacy_folded_chain_expands_and_folder_checkbox_selects_descendants(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = setup(cx);
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            view.ui_state.collapsed_folders = vec![("项目1".into(), "src".into())];
            view.save_ui_state(cx);
            view.rebuild_rows();
        })
    });
    key(cx, "down");
    key(cx, "right");
    key(cx, "right");
    key(cx, "right");
    cx.update(|_, app| {let view=tree.read(app); assert!(view.ui_state.collapsed_folders.is_empty()); assert!(matches!(&view.rows[view.cursor_row().unwrap()], TreeRow::Folder(_, folder) if !folder.collapsed));});
    let checkbox = cx
        .debug_bounds("workspace_check_folder_2")
        .expect("folder checkbox");
    cx.simulate_click(checkbox.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| assert_eq!(tree.read(app).selected.len(), 2));
}

#[gpui::test]
fn workspace_tree_ctrl_d_opens_the_current_chinese_file_in_a_real_repository(
    cx: &mut gpui::TestAppContext,
) {
    use std::time::{Duration, Instant};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("中文 工作项目");
    std::fs::create_dir(&path).unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(path);
    let git = |args: &[&str]| {
        String::from_utf8(crate::test_support::git(&path, args))
            .unwrap()
            .trim()
            .to_owned()
    };
    git(&["init", "-q", "-b", "dev"]);
    for (name, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&["config", name, value]);
    }
    std::fs::write(path.join("说明.txt"), "基础\r\n").unwrap();
    git(&["add", "--", "说明.txt"]);
    git(&["commit", "-qm", "base"]);
    std::fs::write(path.join("说明.txt"), "中文 变更 🧪\r\n").unwrap();
    let bytes = std::fs::read(path.join("说明.txt")).unwrap();
    let head = git(&["rev-parse", "HEAD"]);
    let mut space = Workspace::native("真实键盘预览");
    space.repositories = vec![path.clone()];
    space.projects = Some(vec![gitcomet_state::session::WorkspaceProject::existing(
        path.clone(),
    )]);
    // This fixture is already a private repository; source preparation is
    // covered separately by the real source-entry integration tests.
    space.projects.as_mut().unwrap()[0].independent = true;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![space.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        root.update(app, |root, cx| root.adopt_workspace(space, cx));
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        cx.update(|window, app| {
            root.update(app, |root, cx| {
                crate::view::test_support::pump_store_events(root, window, cx)
            })
        });
        cx.executor().advance_clock(Duration::from_millis(2));
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        if cx.update(|_, app| {
            root.read(app)
                .state
                .repos
                .iter()
                .any(|repo| matches!(repo.open, gitcomet_state::model::Loadable::Ready(())))
        }) {
            break;
        }
        assert!(Instant::now() < deadline, "real repository did not open");
        std::thread::sleep(Duration::from_millis(10));
    }
    let statuses = retained.workspace_status(&gitcomet_core::services::CancellationToken::new());
    let tree = cx.update(|window, app| {
        root.update(app, |root, _| root.repositories.manager.open = false);
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            view.receive_status(statuses, cx);
            window.focus(&view.navigation.focus, cx);
        });
        tree
    });
    key(cx, "down");
    key(cx, "down");
    key(cx, "down");
    cx.update(|_, app| {
        let view = tree.read(app);
        let index = view.cursor_row().expect("current file row");
        assert!(matches!(
            &view.rows[index],
            TreeRow::File(_, _, _, gitcomet_core::domain::DiffArea::Unstaged)
        ));
    });
    key(cx, "ctrl-d");
    cx.update(|_, app| {
        assert!(tree.read(app).selected.is_empty());
        let preview = root
            .read(app)
            .repositories
            .changes
            .preview
            .as_ref()
            .expect("workspace preview");
        assert!(preview.label.contains("说明.txt"));
        let pane = preview.pane.as_ref().expect("read-only diff pane");
        assert_eq!(
            pane.target(app),
            Some(gitcomet_core::domain::DiffTarget::working_tree(
                "说明.txt".into(),
                gitcomet_core::domain::DiffArea::Unstaged
            ))
        );
    });
    retained.shutdown_for_test().recv().unwrap();
    assert_eq!(std::fs::read(path.join("说明.txt")).unwrap(), bytes);
    assert_eq!(git(&["rev-parse", "HEAD"]), head);
}
