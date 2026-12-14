use super::commit_scope::{git, pump_until};
use super::{GitCometView, Workspace, attach_changes};
use gitcomet_core::{
    domain::{DiffArea, DiffTarget},
    services::CancellationToken,
};
use gitcomet_state::{model::Loadable, msg::Msg, store::AppStore};
use std::sync::Arc;

#[gpui::test]
fn workspace_menu_stages_and_unstages_selected_same_named_files_across_projects(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("中文 后端"), temp.path().join("中文 前端")]
        .map(gitcomet_core::path_utils::canonicalize_or_original);
    for root in &roots {
        std::fs::create_dir(root).unwrap();
        git(root, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(root, &["config", key, value]);
        }
        std::fs::write(root.join("[审批].txt"), "base\n").unwrap();
        std::fs::write(root.join("keep.txt"), "base\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "base"]);
        std::fs::write(root.join("[审批].txt"), "selected staging\n").unwrap();
    }
    git(&roots[0], &["add", "--", "[审批].txt"]);
    std::fs::write(roots[0].join("[审批].txt"), "later worktree\n").unwrap();
    std::fs::write(roots[0].join("keep.txt"), "keep unrelated index\n").unwrap();
    git(&roots[0], &["add", "keep.txt"]);
    let heads = roots
        .each_ref()
        .map(|root| git(root, &["rev-parse", "HEAD"]));
    let workspace = Workspace::native("真实暂存操作");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let store_for_view = store.clone();
    let (root, cx) = cx
        .add_window_view(|window, cx| GitCometView::new(store_for_view, events, None, window, cx));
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
    pump_until(cx, "workspace projects did not open", |_| {
        store.snapshot().repos.len() == 2
            && store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == roots[0] && matches!(repo.open, Loadable::Ready(()))
            })
    });
    let scanned = store.workspace_status(&CancellationToken::new());
    let tree = cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |root, cx| {
            root.apply_state_snapshot(store.snapshot(), cx);
            root.repositories.manager.open = false;
        });
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| view.receive_status(scanned, cx));
        tree
    });
    crate::test_support::refresh_and_draw(cx);
    let indices = cx.update(|_, app| {
        tree.read(app)
            .rows
            .iter()
            .enumerate()
            .filter_map(|(ix, row)| {
                let super::super::TreeRow::File(repo, file, _, area) = row else {
                    return None;
                };
                ((*repo == 0 && *area == DiffArea::Staged
                    || *repo == 1 && *area == DiffArea::Unstaged)
                    && tree.read(app).repositories[*repo]
                        .changes
                        .as_ref()
                        .unwrap()
                        .files[*file]
                        .path
                        == std::path::Path::new("[审批].txt"))
                .then_some(ix)
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(indices, [2, 8]);
    // The same partially staged file has two real rows. Clicking each row must
    // choose HEAD↔index or index↔worktree, without falling back to the other area.
    for area in [DiffArea::Staged, DiffArea::Unstaged] {
        let index = cx.update(|_, app| {
            let view = tree.read(app);
            view.rows.iter().position(|row| matches!(row, super::super::TreeRow::File(0, file, _, scope)
                if *scope == area && view.repositories[0].changes.as_ref().unwrap().files[*file].path == std::path::Path::new("[审批].txt"))).unwrap()
        });
        let bounds = cx
            .debug_bounds(format!("workspace_row_{index}").leak())
            .unwrap();
        cx.simulate_click(
            gpui::point(bounds.left() + gpui::px(100.0), bounds.center().y),
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.update(|_, app| {
            assert_eq!(
                root.read(app)
                    .repositories
                    .changes
                    .preview
                    .as_ref()
                    .unwrap()
                    .pane
                    .as_ref()
                    .unwrap()
                    .target(app),
                Some(DiffTarget::working_tree("[审批].txt".into(), area))
            )
        });
    }
    for (position, index) in indices.iter().enumerate() {
        let bounds = cx
            .debug_bounds(format!("workspace_row_{index}").leak())
            .unwrap();
        cx.simulate_click(
            gpui::point(bounds.left() + gpui::px(100.0), bounds.center().y),
            gpui::Modifiers {
                control: position != 0,
                ..Default::default()
            },
        );
        cx.run_until_parked();
    }
    cx.update(|_, app| {
        assert_eq!(tree.read(app).navigation.files.len(), 2);
        assert!(tree.read(app).selected.is_empty());
    });
    let bounds = cx
        .debug_bounds(format!("workspace_row_{}", indices[0]).leak())
        .unwrap();
    let point = gpui::point(bounds.right() - gpui::px(12.0), bounds.center().y);
    cx.simulate_mouse_down(point, gpui::MouseButton::Right, gpui::Modifiers::default());
    cx.simulate_mouse_up(point, gpui::MouseButton::Right, gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.simulate_keystrokes("end up up enter");
    pump_until(cx, "unstage operation did not finish", |cx| {
        cx.update(|_, app| {
            !tree.read(app).committing
                && !tree.read(app).scanning
                && !tree.read(app).outcomes.is_empty()
        })
    });
    assert_eq!(
        git(&roots[0], &["diff", "--cached", "--name-only"]),
        "keep.txt"
    );
    assert_eq!(git(&roots[1], &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        std::fs::read_to_string(roots[0].join("[审批].txt")).unwrap(),
        "later worktree\n"
    );
    crate::test_support::refresh_and_draw(cx);
    cx.update(|window, app| {
        let view = tree.read(app);
        assert!(view.navigation.focus.is_focused(window));
        assert_eq!(view.navigation.files.len(), 2);
    });
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        assert!(matches!(
            root.read(app)
                .popover_host
                .read(app)
                .popover_kind_for_tests(),
            Some(crate::view::PopoverKind::Hosted { menu: true, .. })
        ))
    });
    cx.simulate_keystrokes("end up up enter");
    pump_until(cx, "stage operation did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
            && git(&roots[1], &["diff", "--cached", "--name-only", "-z"])
                .split('\0')
                .any(|path| path == "[审批].txt")
    });
    assert_eq!(git(&roots[0], &["show", ":[审批].txt"]), "later worktree");
    assert_eq!(
        git(&roots[0], &["show", ":keep.txt"]),
        "keep unrelated index"
    );
    assert_eq!(git(&roots[1], &["show", ":[审批].txt"]), "selected staging");
    for (index, root) in roots.iter().enumerate() {
        assert_eq!(git(root, &["rev-parse", "HEAD"]), heads[index]);
    }
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            let owner = view
                .repositories
                .iter()
                .position(|repo| repo.workdir == roots[0])
                .unwrap();
            let file = view.repositories[owner]
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .position(|file| file.path == std::path::Path::new("[审批].txt"))
                .unwrap();
            view.open_file_area(owner, file, DiffArea::Staged, cx);
        })
    });
    cx.update(|_, app| {
        assert_eq!(
            root.read(app)
                .repositories
                .changes
                .preview
                .as_ref()
                .unwrap()
                .pane
                .as_ref()
                .unwrap()
                .target(app),
            Some(DiffTarget::working_tree(
                "[审批].txt".into(),
                DiffArea::Staged
            ))
        )
    });
    // Toolbar operations use the visible commit checkboxes, independently of
    // the two-file navigation selection retained by the earlier menu actions.
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            view.selected = view
                .repositories
                .iter()
                .filter(|repo| repo.workdir == roots[0])
                .flat_map(|repo| {
                    repo.changes
                        .as_ref()
                        .unwrap()
                        .files
                        .iter()
                        .filter(|file| file.path == std::path::Path::new("[审批].txt"))
                        .map(|file| super::super::WorkspaceChangesView::key(repo, file))
                })
                .collect();
            cx.notify();
        })
    });
    crate::test_support::refresh_and_draw(cx);
    let second_before_toolbar = std::fs::read(roots[1].join(".git/index")).unwrap();
    let unstage = cx
        .debug_bounds("workspace_toolbar_unstage")
        .expect("global changes toolbar");
    cx.simulate_click(unstage.center(), gpui::Modifiers::default());
    pump_until(cx, "checkbox-scoped toolbar unstage did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
            && git(&roots[0], &["diff", "--cached", "--name-only"]) == "keep.txt"
    });
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        second_before_toolbar
    );
    assert_eq!(
        std::fs::read_to_string(roots[0].join("[审批].txt")).unwrap(),
        "later worktree\n"
    );
    crate::test_support::refresh_and_draw(cx);
    let stage = cx.debug_bounds("workspace_toolbar_stage").unwrap();
    cx.simulate_click(stage.center(), gpui::Modifiers::default());
    pump_until(cx, "checkbox-scoped toolbar stage did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
            && git(&roots[0], &["show", ":[审批].txt"]) == "later worktree"
    });
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        second_before_toolbar
    );
    verify_inline_index_scope(&tree, &roots, cx);
    // A menu captures every selected project's identity, including projects
    // other than the row where it was opened. Re-adding a path creates a new
    // project and must not inherit an old menu's unstage request.
    let first_index = std::fs::read(roots[0].join(".git/index")).unwrap();
    let other_index = std::fs::read(roots[1].join(".git/index")).unwrap();
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            let owner = view
                .repositories
                .iter()
                .position(|repo| repo.workdir == roots[1])
                .unwrap();
            let file = view.repositories[owner]
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .position(|file| file.path == std::path::Path::new("[审批].txt"))
                .unwrap();
            view.open_file_area(owner, file, DiffArea::Staged, cx);
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(
        cx.debug_bounds("workspace_preview_branch").is_some(),
        "the captured project's branch is initially available"
    );
    cx.update(|window, app| {
        tree.update(app, |view, cx| {
            view.navigation.files = view.repositories.iter().flat_map(|repo| {
                repo.changes.as_ref().unwrap().files.iter()
                    .filter(|file| file.path == std::path::Path::new("[审批].txt"))
                    .map(|file| super::super::navigation::FileRowKey { file: super::super::WorkspaceChangesView::key(repo, file), area: DiffArea::Staged })
            }).collect();
            let row = view.rows.iter().position(|row| matches!(row,
                super::super::TreeRow::File(repo, file, _, _) if *repo == 0
                    && view.repositories[*repo].changes.as_ref().unwrap().files[*file].path == std::path::Path::new("[审批].txt"))).unwrap();
            view.open_tree_menu(row, gpui::point(gpui::px(300.0), gpui::px(200.0)), window, cx);
        });
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        let old = crate::workspaces::workspace(app, id)
            .unwrap()
            .projects
            .unwrap()
            .into_iter()
            .find(|project| project.workdir == roots[1])
            .unwrap()
            .id;
        assert!(crate::workspaces::remove_workspace_project(
            app, id, &roots[1]
        ));
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![super::prepared_project(roots[1].clone())],
        );
        let new = crate::workspaces::workspace(app, id)
            .unwrap()
            .projects
            .unwrap()
            .into_iter()
            .find(|project| project.workdir == roots[1])
            .unwrap()
            .id;
        assert_ne!(old, new);
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert!(
        cx.debug_bounds("workspace_preview_branch").is_none(),
        "a re-added directory must not inherit the old Diff's branch action"
    );
    cx.update(|_, app| {
        if let Some(preview) = &root.read(app).repositories.changes.preview {
            let current = crate::workspaces::workspace(app, id)
                .unwrap()
                .projects
                .unwrap()
                .into_iter()
                .find(|project| project.workdir == roots[1])
                .unwrap();
            assert_ne!(preview.project.as_ref().unwrap().1.id, current.id);
        }
    });
    cx.simulate_keystrokes("end up up enter");
    pump_until(cx, "old menu did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
    });
    assert_eq!(
        std::fs::read(roots[0].join(".git/index")).unwrap(),
        first_index,
        "an invalidated multi-project selection must not partially execute"
    );
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        other_index
    );
    assert_eq!(
        git(&roots[0], &["show", ":keep.txt"]),
        "keep unrelated index"
    );
    // A fresh, explicit request for the unchanged project remains available.
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            let scope: Vec<_> = view
                .repositories
                .iter()
                .filter(|repo| repo.workdir == roots[0])
                .flat_map(|repo| {
                    repo.changes
                        .as_ref()
                        .unwrap()
                        .files
                        .iter()
                        .filter(|file| file.path == std::path::Path::new("[审批].txt"))
                        .map(|file| super::super::WorkspaceChangesView::key(repo, file))
                })
                .collect();
            let mut plans = view.index_plans(
                &scope,
                gitcomet_state::store::WorkspaceIndexOperation::Unstage,
            );
            view.bind_submission_projects(&mut plans, cx);
            view.update_index(
                plans,
                gitcomet_state::store::WorkspaceIndexOperation::Unstage,
                cx,
            );
        })
    });
    pump_until(cx, "fresh project request did not finish", |cx| {
        cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
            && git(&roots[0], &["show", ":[审批].txt"]) == "base"
    });
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        other_index
    );
    assert_eq!(
        git(&roots[0], &["show", ":keep.txt"]),
        "keep unrelated index"
    );
    store.shutdown_for_test().recv().unwrap();
}

// Exercise the new row actions against the same real-Git fixture, with both
// navigation and commit selections present. Only the clicked area's file moves.
fn verify_inline_index_scope(
    tree: &gpui::Entity<super::super::WorkspaceChangesView>,
    roots: &[std::path::PathBuf; 2],
    cx: &mut gpui::VisualTestContext,
) {
    let other_index = std::fs::read(roots[1].join(".git/index")).unwrap();
    let checked = cx.update(|_, app| tree.read(app).selected.clone());
    for (area, staged) in [(DiffArea::Staged, false), (DiffArea::Unstaged, true)] {
        let index = cx.update(|_, app| {
            let view = tree.read(app);
            view.rows.iter().position(|row| matches!(row, super::super::TreeRow::File(repo, file, _, scope)
                if *scope == area && view.repositories[*repo].workdir == roots[0]
                && view.repositories[*repo].changes.as_ref().unwrap().files[*file].path == std::path::Path::new("[审批].txt"))).unwrap()
        });
        cx.update(|_, app| {
            tree.update(app, |view, cx| {
                view.scroll
                    .scroll_to_item_strict(index, gpui::ScrollStrategy::Center);
                cx.notify();
            })
        });
        crate::test_support::refresh_and_draw(cx);
        let button = cx
            .debug_bounds(format!("workspace_index_file_{index}").leak())
            .expect("row index action");
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        pump_until(cx, "inline file index action did not finish", |cx| {
            cx.update(|_, app| !tree.read(app).committing && !tree.read(app).scanning)
                && git(&roots[0], &["diff", "--cached", "--name-only", "-z"])
                    .split('\0')
                    .any(|path| path == "[审批].txt")
                    == staged
        });
        assert_eq!(
            std::fs::read(roots[1].join(".git/index")).unwrap(),
            other_index
        );
        assert_eq!(
            git(&roots[0], &["show", ":keep.txt"]),
            "keep unrelated index"
        );
        assert_eq!(
            std::fs::read_to_string(roots[0].join("[审批].txt")).unwrap(),
            "later worktree\n"
        );
        cx.update(|_, app| assert_eq!(tree.read(app).selected, checked));
    }
}
