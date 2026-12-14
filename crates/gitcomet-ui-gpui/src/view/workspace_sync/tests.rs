use super::{Outcome, SyncMode};
use crate::view::GitCometView;
use gitcomet_state::{
    model::Loadable,
    session::{Workspace, WorkspaceProject},
    store::AppStore,
};
use gpui::{Entity, VisualTestContext};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

mod destination_tests;
mod scope_tests;
mod update_tests;

fn private_project(path: PathBuf) -> WorkspaceProject {
    let mut project = WorkspaceProject::existing(path);
    project.independent = true;
    project
}

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn fixture(root: &Path, name: &str) -> (PathBuf, PathBuf) {
    let path = gitcomet_core::path_utils::canonicalize_or_original(root.join(name));
    let remote = root.join(format!("{name} remote.git"));
    std::fs::create_dir_all(&path).unwrap();
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "--bare", "-q", "-b", "main"]);
    git(&path, &["init", "-q", "-b", "main"]);
    for (name, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&path, &["config", name, value]);
    }
    std::fs::write(path.join("审批.txt"), "原文\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "initial"]);
    git(&path, &["checkout", "-qb", "feature/审批"]);
    git(
        &path,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    std::fs::write(path.join("审批.txt"), "中文草稿 🙂\n").unwrap();
    (path, remote)
}

fn tick(root: &Entity<GitCometView>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, app| {
        root.update(app, |root, cx| {
            crate::view::test_support::pump_store_events(root, window, cx)
        })
    });
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn until(
    root: &Entity<GitCometView>,
    cx: &mut VisualTestContext,
    description: &'static str,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(25);
    while !ready(cx) {
        tick(root, cx);
        assert!(
            Instant::now() < deadline,
            "{description}: {:?}",
            cx.update(|_, app| root
                .read(app)
                .repositories
                .changes
                .sync
                .as_ref()
                .map(|view| {
                    let view = view.read(app);
                    (
                        view.open,
                        view.scanning,
                        view.running,
                        view.rows
                            .iter()
                            .map(|row| {
                                (row.project.name.clone(), row.selected, row.outcome.clone())
                            })
                            .collect::<Vec<_>>(),
                    )
                }))
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn wait_for_review(root: &Entity<GitCometView>, cx: &mut VisualTestContext, mode: SyncMode) {
    until(root, cx, "sync entry opens a fresh review", |cx| {
        cx.update(|_, app| {
            root.read(app)
                .repositories
                .changes
                .sync
                .as_ref()
                .is_some_and(|view| {
                    let view = view.read(app);
                    view.open
                        && view.mode == mode
                        && !view.scanning
                        && view.rows.iter().all(|row| row.preview.is_some())
                })
        })
    });
}

fn close_operation_feedback(root: &Entity<GitCometView>, cx: &mut VisualTestContext) {
    let completed: Vec<_> = cx.update(|_, app| {
        root.read(app)
            .store
            .snapshot()
            .repos
            .iter()
            .flat_map(|repo| {
                repo.feedback
                    .hook_activity
                    .iter()
                    .filter(|operation| !operation.status.is_active())
                    .map(move |operation| (repo.id, operation.id, operation.status))
            })
            .collect()
    });
    until(
        root,
        cx,
        "completed operation feedback reached the UI",
        |cx| {
            cx.update(|_, app| {
                let state = &root.read(app).state;
                completed.iter().all(|(repo_id, operation_id, status)| {
                    state
                        .repos
                        .iter()
                        .find(|repo| repo.id == *repo_id)
                        .is_some_and(|repo| {
                            repo.feedback.hook_activity.iter().any(|operation| {
                                operation.id == *operation_id && operation.status == *status
                            })
                        })
                })
            })
        },
    );
    tick(root, cx);
    let activity_open = cx.update(|_, app| root.read(app).hook_activity_workflow_is_open(app));
    eprintln!("Native Activity dialog open: {activity_open}");
    if activity_open {
        click(cx, "hook_activity_close");
        until(root, cx, "native Activity dialog closes", |cx| {
            cx.update(|_, app| !root.read(app).hook_activity_workflow_is_open(app))
        });
    }
    for _ in 0..8 {
        let ids = cx.update(|_, app| root.read(app).toast_host.read(app).toast_ids_for_tests());
        if ids.is_empty() {
            break;
        }
        eprintln!("Closing native notifications before retry: {ids:?}");
        for id in ids.into_iter().rev() {
            let selector = Box::leak(format!("toast_close_{id}").into_boxed_str());
            if cx.debug_bounds(selector).is_some() {
                click(cx, selector);
            }
        }
        cx.executor().advance_clock(Duration::from_millis(500));
        tick(root, cx);
    }
    cx.update(|_, app| {
        assert!(
            root.read(app)
                .toast_host
                .read(app)
                .toast_ids_for_tests()
                .is_empty()
        )
    });
}

fn check_layout(root: &Entity<GitCometView>, cx: &mut VisualTestContext) {
    for appearance in [gpui::WindowAppearance::Dark, gpui::WindowAppearance::Light] {
        for (width, height, percent) in [
            (1100.0, 900.0, 100),
            (1366.0, 1000.0, 125),
            (1600.0, 1200.0, 150),
            (1920.0, 1440.0, 200),
        ] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
            cx.update(|window, app| {
                app.set_global(crate::appearance::Appearance {
                    ui_font_size_px: 20,
                    ..Default::default()
                });
                crate::ui_scale::set_window_percent(
                    app,
                    window.window_handle().window_id(),
                    Some(percent),
                );
                root.update(app, |root, cx| {
                    root.set_theme(
                        crate::theme::AppTheme::default_for_window_appearance(appearance),
                        cx,
                    );
                    root.apply_ui_scale_percent(percent, window, cx);
                });
            });
            crate::test_support::refresh_and_draw(cx);
            for (row, control, status) in [
                (
                    "workspace_sync_row_0",
                    "workspace_sync_select_0",
                    "workspace_sync_status_0",
                ),
                (
                    "workspace_sync_row_1",
                    "workspace_sync_select_1",
                    "workspace_sync_status_1",
                ),
            ] {
                let row = cx.debug_bounds(row).unwrap();
                let control = cx.debug_bounds(control).unwrap();
                let status = cx.debug_bounds(status).unwrap();
                assert!(
                    control.top() >= row.top() && control.bottom() <= row.bottom(),
                    "clipped selection at {percent}%"
                );
                assert!(
                    status.bottom() <= row.bottom() + gpui::px(0.5),
                    "clipped status at {percent}%: row={row:?}, status={status:?}"
                );
                assert!(row.right() <= gpui::px(width) + gpui::px(0.5));
            }
            let start = cx.debug_bounds("workspace_sync_start").unwrap();
            assert!(
                start.right() <= gpui::px(width) + gpui::px(0.5),
                "clipped action at {percent}%"
            );
        }
    }
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(900.0)));
    cx.update(|window, app| {
        app.set_global(crate::appearance::Appearance::default());
        crate::ui_scale::set_window_percent(app, window.window_handle().window_id(), Some(100));
        root.update(app, |root, cx| {
            root.set_theme(root.theme, cx);
            root.apply_ui_scale_percent(100, window, cx);
        });
    });
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn workspace_sync_push_review_keeps_all_projects_and_retries_only_failure(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, remote_a) = fixture(temp.path(), "中文 后端");
    let (second, remote_b) = fixture(temp.path(), "中文 前端");
    let mut workspace = Workspace::native("同时独立开发");
    workspace.repositories = vec![first.clone(), second.clone()];
    workspace.active_repository = Some(first.clone());
    let mut projects: Vec<_> = workspace
        .repositories
        .iter()
        .cloned()
        .map(private_project)
        .collect();
    projects[0].name = "业务后端（IDEA 名称）".to_owned();
    projects[1].name = "审批前端（IDEA 名称）".to_owned();
    workspace.projects = Some(projects);
    cx.update(|app| {
        crate::workspaces::initialize_for_test(app, vec![workspace.clone()]);
        app.set_global(crate::keymap::Keymap::Idea);
    });
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(900.0)));
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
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
    cx.simulate_keystrokes("ctrl-shift-k");
    wait_for_review(&root, cx, SyncMode::Push);
    cx.simulate_keystrokes("ctrl-t");
    wait_for_review(&root, cx, SyncMode::Update);
    cx.simulate_keystrokes("ctrl-shift-k");
    wait_for_review(&root, cx, SyncMode::Push);
    let sync = cx.update(|_, app| root.read(app).repositories.changes.sync.clone().unwrap());
    cx.update(|_, app| {
        let view = sync.read(app);
        assert_eq!(view.mode, SyncMode::Push);
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0].project.name, "业务后端（IDEA 名称）");
        assert!(
            view.rows
                .iter()
                .all(|row| row.selected && row.outcome == Outcome::Ready)
        );
        assert!(!view.running);
    });
    assert!(git(&remote_a, &["for-each-ref", "--format=%(refname)"]).is_empty());
    assert!(git(&remote_b, &["for-each-ref", "--format=%(refname)"]).is_empty());
    check_layout(&root, cx);
    // Altering the second target after review must fail before any transport.
    git(
        &second,
        &[
            "config",
            "remote.origin.pushurl",
            "https://example.invalid/stale.git",
        ],
    );
    click(cx, "workspace_sync_start");
    until(
        &root,
        cx,
        "first push succeeded and stale second failed",
        |cx| {
            cx.update(|_, app| {
                let view = sync.read(app);
                !view.running
                    && view.rows[0].outcome == Outcome::Succeeded
                    && matches!(view.rows[1].outcome, Outcome::Failed(_))
            })
        },
    );
    assert_eq!(
        git(&remote_a, &["rev-parse", "refs/heads/feature/审批"]),
        git(&first, &["rev-parse", "HEAD"])
    );
    assert!(git(&remote_b, &["for-each-ref", "--format=%(refname)"]).is_empty());
    git(&second, &["config", "--unset", "remote.origin.pushurl"]);
    close_operation_feedback(&root, cx);
    cx.update(|_, app| assert!(matches!(sync.read(app).rows[1].outcome, Outcome::Failed(_))));
    click(cx, "workspace_sync_retry");
    until(&root, cx, "failed review refreshed", |cx| {
        cx.update(|_, app| {
            !sync.read(app).scanning && sync.read(app).rows[1].outcome == Outcome::Ready
        })
    });
    cx.update(|_, app| {
        let view = sync.read(app);
        assert_eq!(view.rows[0].outcome, Outcome::Succeeded);
        assert_eq!(view.rows[1].outcome, Outcome::Ready);
        assert!(view.rows[1].selected);
    });
    click(cx, "workspace_sync_start");
    until(&root, cx, "retried project succeeded", |cx| {
        cx.update(|_, app| {
            let view = sync.read(app);
            !view.running
                && view
                    .rows
                    .iter()
                    .all(|row| row.outcome == Outcome::Succeeded)
        })
    });
    assert_eq!(
        git(&remote_b, &["rev-parse", "refs/heads/feature/审批"]),
        git(&second, &["rev-parse", "HEAD"])
    );
    for path in [&first, &second] {
        assert_eq!(
            std::fs::read_to_string(path.join("审批.txt")).unwrap(),
            "中文草稿 🙂\n"
        );
    }
    close_operation_feedback(&root, cx);
    click(cx, "workspace_sync_refresh");
    until(
        &root,
        cx,
        "all projects refreshed for another batch",
        |cx| cx.update(|_, app| !sync.read(app).scanning),
    );
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(
            view.rows
                .iter()
                .all(|row| row.selected && row.outcome == Outcome::Ready)
        );
        assert!(view.rows.iter().all(|row| {
            row.preview
                .as_ref()
                .unwrap()
                .target
                .as_ref()
                .unwrap()
                .upstream
                .is_some()
        }));
    });
    click(cx, "workspace_sync_select_1");
    cx.update(|_, app| {
        let id = root.read(app).workspace_id.unwrap();
        let mut project = WorkspaceProject::existing(temp.path().join("暂时离线的 中文项目"));
        project.name = "离线项目（保存名称）".into();
        assert!(crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![project]
        ));
    });
    click(cx, "workspace_sync_refresh");
    until(
        &root,
        cx,
        "refresh preserves selection and includes the full catalog",
        |cx| {
            cx.update(|_, app| {
                let view = sync.read(app);
                !view.scanning && view.rows.len() == 3
            })
        },
    );
    cx.update(|_, app| {
        let view = sync.read(app);
        assert!(view.rows[0].selected);
        assert!(
            !view.rows[1].selected,
            "refresh must preserve the unchecked project"
        );
        assert_eq!(view.rows[2].project.name, "离线项目（保存名称）");
        assert!(!view.rows[2].selected);
        assert!(super::WorkspaceSyncView::review_error(&view.rows[2], SyncMode::Push).is_some());
    });
    // Inspecting a failed project uses the existing view without nested entity borrows.
    cx.update(|_, app| {
        sync.update(app, |view, cx| {
            view.rows[1].outcome = Outcome::Failed("冲突待处理".into());
            cx.notify();
        })
    });
    tick(&root, cx);
    click(cx, "workspace_sync_details_1");
    tick(&root, cx);
    cx.update(|_, app| assert!(!root.read(app).workspace_sync_open(app)));
    click(cx, "workspace_mode_sync");
    tick(&root, cx);
    cx.update(|_, app| {
        let current = root.read(app).repositories.changes.sync.as_ref().unwrap();
        assert_eq!(current.entity_id(), sync.entity_id());
        let view = current.read(app);
        assert!(view.open);
        assert_eq!(view.mode, SyncMode::Push);
        assert_eq!(view.rows.len(), 3);
        assert!(matches!(view.rows[1].outcome, Outcome::Failed(_)));
        assert!(!view.rows[1].selected);
    });
    retained.shutdown_for_test().recv().unwrap();
}
