use super::*;
use crate::view::branch_sidebar::BranchMenuTarget;
use gitcomet_core::domain::HistoryFocus;

#[gpui::test]
fn workspace_branch_single_click_keeps_multibranch_author_and_find_filters(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    let focus = HistoryFocusSet::from_iter([
        HistoryFocus::local_branch("dev"),
        HistoryFocus::local_branch("功能/排班"),
    ]);
    let preference =
        WorkspaceHistoryView::new(HistoryMode::FirstParent, focus.clone(), Some("Test".into()));
    let snapshot = scene.store.snapshot();
    let repo = &snapshot.repos[0];
    let repo_id = repo.id;
    scene.store.dispatch(HistoryFilterMsg::SetView {
        repo_id,
        lifetime: repo.lifetime(),
        owner: repo.history_state.workspace_history_owner,
        view: preference.clone(),
    });
    pump(
        cx,
        &scene.root,
        "selected branches and author were not applied",
        |cx| {
            publish(&scene.root, cx);
            let state = scene.store.snapshot();
            state.repos[0].history_state.history_focus == focus && subjects(&scene, cx).len() == 3
        },
    );
    let history = cx.update(|_, app| {
        scene
            .root
            .read(app)
            .main_pane
            .read(app)
            .history_view
            .clone()
    });
    cx.update(|window, app| {
        history.update(app, |history, cx| history.open_history_find(window, cx))
    });
    cx.simulate_input("dev-only");
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(200));
    publish(&scene.root, cx);

    for target in [
        BranchMenuTarget::local("功能/审批"),
        BranchMenuTarget::remote("origin", "审批"),
        BranchMenuTarget::local("dev"),
    ] {
        let name = target.display_name();
        let outside = name != "dev";
        let (row, bounds) = super::branch_checkout::branch_row(&scene, cx, target);
        let pane = cx.update(|_, app| scene.root.read(app).sidebar_pane.clone());
        let scroll = cx.update(|_, app| pane.read(app).list_scroll_for_test());
        let viewport = scroll.bounds();
        let offset = scroll.offset();
        let next_y = (offset.y + viewport.center().y - bounds.center().y)
            .clamp(-scroll.max_offset().y, gpui::px(0.0));
        scroll.set_offset(gpui::point(offset.x, next_y));
        cx.update(|_, app| pane.update(app, |_, cx| cx.notify()));
        publish(&scene.root, cx);
        let bounds = cx
            .debug_bounds(row)
            .expect("the scrolled branch row is drawn");
        assert!(
            viewport.contains(&bounds.center()),
            "click the branch inside its actual viewport: {bounds:?} in {viewport:?}"
        );
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        publish(&scene.root, cx);
        if outside {
            pump(
                cx,
                &scene.root,
                &format!("filtered-out branch {name} did not explain the preserved filters"),
                |cx| {
                    publish(&scene.root, cx);
                    cx.update(|_, app| {
                        scene
                            .root
                            .read(app)
                            .toast_host
                            .read(app)
                            .toasts_for_tests(app)
                            .iter()
                            .any(|(_, message)| {
                                message.contains(&name)
                                    && (message.contains("当前筛选范围")
                                        || message.contains("current history filters"))
                            })
                    })
                },
            );
        }
        let state = scene.store.snapshot();
        assert_eq!(state.repos.len(), 1);
        assert_eq!(state.active_repo, Some(repo_id));
        assert_eq!(
            state.repos[0].history_state.history_scope,
            HistoryMode::FirstParent
        );
        assert_eq!(state.repos[0].history_state.history_focus, focus);
        assert_eq!(
            state.repos[0]
                .history_state
                .history_author_filter
                .as_deref(),
            Some("Test")
        );
        cx.update(|_, app| {
            assert_eq!(
                history
                    .read(app)
                    .history_find_query()
                    .map(|query| query.text()),
                Some("dev-only")
            );
            assert_eq!(
                crate::workspaces::workspace(app, scene.spaces[0].id)
                    .unwrap()
                    .projects
                    .unwrap()[0]
                    .history
                    .as_ref(),
                Some(&preference)
            );
        });
        assert_eq!(reviewed_files(&scene), original);
    }
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.adopt_workspace(scene.spaces[1].clone(), cx)
        })
    });
    pump(
        cx,
        &scene.root,
        "the other workspace did not restore its own filter",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0].history_state.history_focus
                == scene.spaces[1].projects.as_ref().unwrap()[0]
                    .history
                    .as_ref()
                    .unwrap()
                    .focus()
        },
    );
    let saved = cx.update(|_, app| crate::workspaces::workspace(app, scene.spaces[0].id).unwrap());
    cx.update(|_, app| {
        scene
            .root
            .update(app, |root, cx| root.adopt_workspace(saved, cx))
    });
    pump(
        cx,
        &scene.root,
        "branch navigation changed the saved workspace filter",
        |cx| {
            publish(&scene.root, cx);
            let state = scene.store.snapshot();
            state.repos[0].history_state.history_focus == focus
                && state.repos[0]
                    .history_state
                    .history_author_filter
                    .as_deref()
                    == Some("Test")
        },
    );
    assert_eq!(reviewed_files(&scene), original);
    scene.store.shutdown_for_test().recv().unwrap();
}
