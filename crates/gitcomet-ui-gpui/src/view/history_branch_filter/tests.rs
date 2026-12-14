use super::*;
use gitcomet_state::{
    msg::Msg,
    session::{Workspace, WorkspaceProject},
    store::AppStore,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

mod branch_checkout;
mod branch_navigation;
mod chips;

fn git(path: &Path, args: &[&str]) -> String {
    let result = gitcomet_core::test_support::git_fixture::git_command()
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn pump(
    cx: &mut gpui::VisualTestContext,
    root: &Entity<GitCometView>,
    description: &str,
    mut ready: impl FnMut(&mut gpui::VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(cx) {
        cx.run_until_parked();
        assert!(
            Instant::now() < deadline,
            "{description}: {}",
            diagnostics(root, cx)
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn diagnostics(root: &Entity<GitCometView>, cx: &mut gpui::VisualTestContext) -> String {
    cx.update(|window, app| {
        let view = root.read(app);
        let describe = |state: &AppState| state.repos.iter().map(|repo| format!(
            "id={:?} path={:?} open={:?} branch={:?} owner={:?} mode={:?} log={:?} remotes={:?} error={:?}",
            repo.id, repo.spec.workdir, repo.open, repo.head_branch, repo.history_state.workspace_history_owner,
            repo.history_state.history_scope, repo.history_state.log, repo.remote_branches, repo.feedback.last_error
        )).collect::<Vec<_>>();
        format!("workspace={:?} mapped={:?} git={:?} worker={:?} model={:?} view={:?} warnings={:?}",
            view.workspace_id, crate::workspaces::workspace_for_window(app, window.window_handle().window_id()).map(|space| (space.id, space.projects)),
            view.store.snapshot().git_runtime, describe(&view.store.snapshot()), describe(&view.ui_model.read(app).state), describe(&view.state),
            crate::view::test_support::entry_warnings_for_test(view, app))
    })
}

fn publish(root: &Entity<GitCometView>, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, app| {
        root.update(app, |view, cx| {
            crate::view::test_support::pump_store_events(view, window, cx)
        })
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(16));
    crate::test_support::refresh_and_draw(cx);
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    if selector.starts_with("history_filter_branch_") {
        reveal_filter_branch(cx, selector);
    }
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    if matches!(selector, "history_filter_apply" | "history_filter_reset") {
        let viewport = cx
            .debug_bounds("extension_dialog_content")
            .expect("dialog body viewport");
        assert!(
            bounds.top() >= viewport.top()
                && bounds.bottom() <= viewport.bottom()
                && bounds.left() >= viewport.left()
                && bounds.right() <= viewport.right(),
            "{selector} must be reachable inside the dialog viewport: {bounds:?} in {viewport:?}"
        );
    }
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn reveal_filter_branch(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let footer = cx
        .debug_bounds("history_filter_footer")
        .expect("fixed filter actions");
    let index: usize = selector.rsplit('_').next().unwrap().parse().unwrap();
    let later: Vec<&'static str> = (index + 1..index + 9)
        .map(|index| &*Box::leak(format!("history_filter_branch_{index}").into_boxed_str()))
        .collect();
    for _ in 0..24 {
        let list = cx
            .debug_bounds("history_filter_branches")
            .expect("branch list");
        let body = cx
            .debug_bounds("history_filter_scroll_body")
            .expect("filter content viewport");
        let top = list.top().max(body.top());
        let bottom = list.bottom().min(body.bottom());
        let target = cx.debug_bounds(selector);
        if target.is_some_and(|bounds| bounds.top() >= top && bounds.bottom() <= bottom) {
            assert_eq!(
                cx.debug_bounds("history_filter_footer"),
                Some(footer),
                "scrolling branches must not move Apply or Reset"
            );
            return;
        }
        let unseen_delta = if later
            .iter()
            .any(|selector| cx.debug_bounds(selector).is_some())
        {
            gpui::px(80.0)
        } else {
            gpui::px(-80.0)
        };
        let (position, delta) = if bottom > top {
            (
                gpui::point(list.center().x, top + (bottom - top) * 0.5),
                target.map_or(unseen_delta, |bounds| {
                    if bounds.bottom() > bottom {
                        bottom - bounds.bottom() - gpui::px(1.0)
                    } else {
                        top - bounds.top() + gpui::px(1.0)
                    }
                }),
            )
        } else {
            (
                body.center(),
                gpui::px(if list.top() >= body.bottom() {
                    -80.0
                } else {
                    80.0
                }),
            )
        };
        cx.simulate_event(gpui::ScrollWheelEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), delta)),
            ..Default::default()
        });
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
    }
    panic!("{selector} must be reachable by scrolling the real branch list");
}

struct Scene {
    _temp: tempfile::TempDir,
    path: PathBuf,
    root: Entity<GitCometView>,
    store: AppStore,
    spaces: [Workspace; 2],
}

fn scene(cx: &mut gpui::TestAppContext) -> (Scene, &mut gpui::VisualTestContext) {
    scene_with_history(cx, Some(WorkspaceHistoryView::default()))
}

fn scene_with_history(
    cx: &mut gpui::TestAppContext,
    history: Option<WorkspaceHistoryView>,
) -> (Scene, &mut gpui::VisualTestContext) {
    let temp = tempfile::tempdir().unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(temp.path().to_owned());
    git(&path, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&path, &["config", key, value]);
    }
    git(&path, &["commit", "--allow-empty", "-qm", "base"]);
    for (branch, subject) in [("功能/审批", "approval-only"), ("功能/排班", "roster-only")]
    {
        git(&path, &["checkout", "-qb", branch, "dev"]);
        git(&path, &["commit", "--allow-empty", "-qm", subject]);
    }
    git(&path, &["checkout", "-q", "dev"]);
    git(&path, &["commit", "--allow-empty", "-qm", "dev-only"]);
    let remote_url = if cfg!(windows) {
        format!(
            "file:///{}",
            temp.path().to_string_lossy().replace('\\', "/")
        )
    } else {
        temp.path().to_string_lossy().into_owned()
    };
    git(&path, &["remote", "add", "origin", &remote_url]);
    git(
        &path,
        &[
            "update-ref",
            "refs/remotes/origin/审批",
            "refs/heads/功能/审批",
        ],
    );
    std::fs::write(path.join("保留.txt"), "staged\n").unwrap();
    git(&path, &["add", "."]);
    std::fs::write(path.join("保留.txt"), "unstaged\n").unwrap();
    let mut spaces = [Workspace::native("日常开发"), Workspace::native("功能开发")];
    for space in &mut spaces {
        space.repositories = vec![path.clone()];
        space.active_repository = Some(path.clone());
        space.projects = Some(vec![WorkspaceProject::existing(path.clone())]);
    }
    spaces[0].projects.as_mut().unwrap()[0].history = history;
    spaces[1].projects.as_mut().unwrap()[0].history = Some(WorkspaceHistoryView::new(
        HistoryMode::FullReachable,
        HistoryFocusSet::from_iter([gitcomet_core::domain::HistoryFocus::local_branch(
            "功能/排班",
        )]),
        None,
    ));
    cx.update(|app| crate::workspaces::initialize_for_test(app, spaces.to_vec()));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) = cx.add_window_view(|window, cx| {
        window.activate();
        GitCometView::new(retained, events, None, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(799.0)));
    cx.update(|_, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |root, cx| root.adopt_workspace(spaces[0].clone(), cx));
    });
    store.dispatch(Msg::RestoreSession {
        open_repos: vec![path.clone()],
        active_repo: Some(path.clone()),
    });
    pump(cx, &root, "workspace history did not become ready", |cx| {
        publish(&root, cx);
        cx.update(|_, app| {
            root.read(app).state.repos.iter().any(|repo| {
                repo.history_state.workspace_history_owner.is_some()
                    && matches!(repo.history_state.log, Loadable::Ready(_))
                    && matches!(repo.remote_branches, Loadable::Ready(_))
            })
        })
    });
    cx.update(|window, app| root.update(app, |root, cx| root.show_workspace_log(window, cx)));
    crate::test_support::refresh_and_draw(cx);
    (
        Scene {
            _temp: temp,
            path,
            root,
            store,
            spaces,
        },
        cx,
    )
}

fn subjects(scene: &Scene, cx: &mut gpui::VisualTestContext) -> Vec<String> {
    cx.update(|_, app| {
        scene.root.read(app).state.repos[0]
            .history_state
            .log
            .ready()
            .into_iter()
            .flat_map(|page| page.commits.iter())
            .map(|commit| commit.summary.to_string())
            .collect()
    })
}

fn reviewed_files(scene: &Scene) -> (String, Vec<u8>, Vec<u8>) {
    (
        git(&scene.path, &["rev-parse", "HEAD"]),
        std::fs::read(scene.path.join(".git/index")).unwrap(),
        std::fs::read(scene.path.join("保留.txt")).unwrap(),
    )
}

#[gpui::test]
fn workspace_history_filter_legacy_catalog_keeps_the_existing_repository_view(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene_with_history(cx, None);
    assert_eq!(
        scene.store.snapshot().repos[0].history_state.history_scope,
        HistoryMode::FullReachable,
        "a missing catalog preference must preserve the previous repository mode"
    );
    pump(cx, &scene.root, "legacy view was not recorded", |cx| {
        publish(&scene.root, cx);
        cx.update(|_, app| {
            crate::workspaces::workspace(app, scene.spaces[0].id)
                .unwrap()
                .projects
                .unwrap()[0]
                .history
                .as_ref()
                .is_some_and(|view| view.mode() == HistoryMode::FullReachable)
        })
    });
    assert_eq!(subjects(&scene, cx), vec!["dev-only", "base"]);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_filter_search_multiselect_and_reset_change_the_real_walk_without_checkout(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    assert_eq!(subjects(&scene, cx), vec!["dev-only", "base"]);
    cx.update(|_, app| {
        assert_eq!(
            scene.root.read(app).state.repos[0]
                .history_state
                .history_scope,
            HistoryMode::FirstParent
        )
    });
    click(cx, "history_branch_filter_toggle");
    cx.simulate_input("审批");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    reveal_filter_branch(cx, "history_filter_branch_1");
    assert!(cx.debug_bounds("history_filter_branch_1").is_some());
    reveal_filter_branch(cx, "history_filter_branch_3");
    assert!(cx.debug_bounds("history_filter_branch_3").is_some());
    assert!(cx.debug_bounds("history_filter_branch_5").is_none());
    click(cx, "history_filter_branch_1");
    click(cx, "history_filter_branch_3");
    click(cx, "history_filter_apply");
    pump(
        cx,
        &scene.root,
        "selected branch history did not replace current history",
        |cx| {
            publish(&scene.root, cx);
            let snapshot = scene.store.snapshot();
            snapshot.repos[0].history_state.history_focus.len() == 2
                && subjects(&scene, cx) == vec!["approval-only", "base"]
        },
    );
    assert_eq!(reviewed_files(&scene), original);
    cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, scene.spaces[0].id).unwrap();
        assert_eq!(
            saved.projects.as_ref().unwrap()[0].branch.as_deref(),
            Some("dev")
        );
        assert_eq!(
            saved.projects.unwrap()[0]
                .history
                .as_ref()
                .unwrap()
                .focus()
                .len(),
            2
        );
    });
    click(cx, "history_branch_filter_toggle");
    click(cx, "history_range_all");
    click(cx, "history_filter_apply");
    pump(cx, &scene.root, "all branch history did not load", |cx| {
        publish(&scene.root, cx);
        scene.store.snapshot().repos[0]
            .history_state
            .history_focus
            .is_all_branches()
            && subjects(&scene, cx).len() == 4
    });
    assert_eq!(reviewed_files(&scene), original);
    click(cx, "history_branch_filter_toggle");
    click(cx, "history_filter_reset");
    pump(
        cx,
        &scene.root,
        "reset did not restore current branch history",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0]
                .history_state
                .history_focus
                .is_empty()
                && subjects(&scene, cx) == vec!["dev-only", "base"]
        },
    );
    click(cx, "history_branch_filter_toggle");
    click(cx, "history_range_all");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(
        scene.store.snapshot().repos[0]
            .history_state
            .history_focus
            .is_empty()
    );
    assert_eq!(reviewed_files(&scene), original);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_filter_keeps_actions_fixed_while_real_branch_list_scrolls(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    cx.update(|window, app| {
        crate::ui_scale::set_window_percent(app, window.window_handle().window_id(), Some(150));
        scene
            .root
            .update(app, |root, cx| root.apply_ui_scale_percent(150, window, cx));
    });
    click(cx, "history_branch_filter_toggle");
    let footer = cx.debug_bounds("history_filter_footer").unwrap();
    reveal_filter_branch(cx, "history_filter_branch_5");
    assert_eq!(cx.debug_bounds("history_filter_footer"), Some(footer));
    for selector in ["history_filter_apply", "history_filter_reset"] {
        let bounds = cx.debug_bounds(selector).unwrap();
        let viewport = cx.debug_bounds("extension_dialog_content").unwrap();
        assert!(bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom());
    }
    assert_eq!(
        reviewed_files(&scene),
        original,
        "scrolling and previewing branch choices must not checkout or change the index"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_filter_restore_keeps_same_directory_spaces_separate(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    for index in [1, 0, 1, 0] {
        cx.update(|_, app| {
            scene.root.update(app, |root, cx| {
                root.adopt_workspace(scene.spaces[index].clone(), cx)
            })
        });
        pump(
            cx,
            &scene.root,
            "workspace did not restore its own history selection",
            |cx| {
                publish(&scene.root, cx);
                let snapshot = scene.store.snapshot();
                snapshot.repos[0]
                    .history_state
                    .workspace_history_owner
                    .map(|owner| owner.0)
                    == Some(scene.spaces[index].id.as_uuid().as_u128())
                    && subjects(&scene, cx)
                        == if index == 0 {
                            vec!["dev-only", "base"]
                        } else {
                            vec!["roster-only", "base"]
                        }
            },
        );
        assert_eq!(reviewed_files(&scene), original);
    }
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_filter_old_dialog_cannot_apply_to_a_readded_project(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    click(cx, "history_branch_filter_toggle");
    click(cx, "history_range_all");
    let next_project = WorkspaceProject::existing(scene.path.clone());
    let next_id = next_project.id;
    cx.update(|_, app| {
        assert!(crate::workspaces::remove_workspace_project(
            app,
            scene.spaces[0].id,
            &scene.path
        ));
        crate::workspaces::register_workspace_projects(app, scene.spaces[0].id, vec![next_project]);
    });
    pump(
        cx,
        &scene.root,
        "readded project did not receive its own history owner",
        |_| {
            scene.store.snapshot().repos[0]
                .history_state
                .workspace_history_owner
                .map(|owner| owner.1)
                == Some(next_id.as_u128())
        },
    );
    click(cx, "history_filter_apply");
    assert!(
        scene.store.snapshot().repos[0]
            .history_state
            .history_focus
            .is_empty()
    );
    assert_eq!(reviewed_files(&scene), original);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_filter_controls_remain_visible_at_windows_scales(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    for percent in [100, 125, 150] {
        cx.update(|window, app| {
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            assert_eq!(crate::ui_scale::current(app).percent, percent);
            scene.root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx)
            })
        });
        click(cx, "history_branch_filter_toggle");
        let viewport = cx.debug_bounds("extension_dialog_content").unwrap();
        let footer = cx.debug_bounds("history_filter_footer").unwrap();
        let body = cx.debug_bounds("history_filter_scroll_body").unwrap();
        assert!(
            body.bottom() <= footer.top() && footer.bottom() <= viewport.bottom(),
            "the filter body scrolls above fixed actions at {percent}%: body={body:?}, footer={footer:?}, viewport={viewport:?}"
        );
        for selector in [
            "history_range_current",
            "history_range_selected",
            "history_range_all",
            "history_filter_apply",
            "history_filter_reset",
            "extension_dialog_close",
        ] {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("missing {selector} at {percent}%"));
            assert!(
                bounds.left() >= gpui::px(0.0)
                    && bounds.right() <= gpui::px(1282.0)
                    && bounds.top() >= gpui::px(0.0)
                    && bounds.bottom() <= gpui::px(799.0),
                "{selector} outside window at {percent}%: {bounds:?}"
            );
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
    }
    scene.store.shutdown_for_test().recv().unwrap();
}
