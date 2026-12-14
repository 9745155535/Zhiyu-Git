use super::{Scene, click, git, publish, pump, reviewed_files, scene, subjects};
use crate::view::history_branch_filter::{remove_chip, selected_chips};
use gitcomet_core::domain::{HistoryFocus, HistoryFocusSet, HistoryMode};
use gitcomet_state::{history_filter::HistoryFilterMsg, session::WorkspaceHistoryView};
use gpui::{VisualTestContext, px};

fn wide(scene: &Scene, cx: &mut VisualTestContext, width: f32) {
    cx.simulate_resize(gpui::size(px(width), px(992.0)));
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.set_sidebar_width_from_pixels(px(326.0));
            root.set_details_width_from_pixels(px(496.0));
            cx.notify();
        })
    });
    publish(&scene.root, cx);
    // Column bounds publish during prepaint; settle the next native frame.
    publish(&scene.root, cx);
}

fn focus(scene: &Scene, cx: &mut VisualTestContext, names: &[&str]) {
    let focus = HistoryFocusSet::from_iter(names.iter().map(HistoryFocus::local_branch));
    let snapshot = scene.store.snapshot();
    let repo = &snapshot.repos[0];
    scene.store.dispatch(HistoryFilterMsg::SetView {
        repo_id: repo.id,
        lifetime: repo.lifetime(),
        owner: repo.history_state.workspace_history_owner,
        view: WorkspaceHistoryView::new(
            HistoryMode::FirstParent,
            focus.clone(),
            Some("Test".into()),
        ),
    });
    pump(
        cx,
        &scene.root,
        "selected focus chips did not become ready",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0].history_state.history_focus == focus
                && cx.update(|_, app| {
                    scene
                        .root
                        .read(app)
                        .main_pane
                        .read(app)
                        .history_view
                        .read(app)
                        .active_repo()
                        .is_some_and(|repo| repo.history_state.history_focus == focus)
                })
        },
    );
}

#[gpui::test]
fn workspace_history_chip_click_changes_the_real_walk_without_checkout_or_index_changes(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    wide(&scene, cx, 1586.0);
    focus(&scene, cx, &["dev", "功能/排班"]);
    pump(cx, &scene.root, "both histories did not load", |cx| {
        publish(&scene.root, cx);
        subjects(&scene, cx).len() == 3
    });
    let stale = cx.update(|window, app| {
        selected_chips(
            &scene.store.snapshot().repos[0],
            window.window_handle().window_id(),
            app,
        )
        .into_iter()
        .nth(1)
        .unwrap()
    });
    click(cx, "history_focus_chip_0");
    pump(
        cx,
        &scene.root,
        "removing dev did not change the actual walk",
        |cx| {
            publish(&scene.root, cx);
            subjects(&scene, cx) == vec!["roster-only", "base"]
        },
    );
    let state = scene.store.snapshot();
    let history = &state.repos[0].history_state;
    assert_eq!(
        history.history_focus,
        HistoryFocusSet::from_iter([HistoryFocus::local_branch("功能/排班")])
    );
    assert_eq!(history.history_scope, HistoryMode::FirstParent);
    assert_eq!(history.history_author_filter.as_deref(), Some("Test"));
    assert_eq!(reviewed_files(&scene), original);

    click(cx, "history_focus_chip_0");
    pump(
        cx,
        &scene.root,
        "removing the last focus did not restore current-branch history",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0]
                .history_state
                .history_focus
                .is_empty()
                && subjects(&scene, cx) == vec!["dev-only", "base"]
        },
    );
    let state = scene.store.snapshot();
    assert_eq!(
        state.repos[0].history_state.history_scope,
        HistoryMode::FirstParent
    );
    assert_eq!(
        state.repos[0]
            .history_state
            .history_author_filter
            .as_deref(),
        Some("Test")
    );

    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.adopt_workspace(scene.spaces[1].clone(), cx)
        })
    });
    pump(
        cx,
        &scene.root,
        "the second workspace did not restore its own focus",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0]
                .history_state
                .workspace_history_owner
                .is_some_and(|owner| owner.0 == scene.spaces[1].id.as_uuid().as_u128())
        },
    );
    let expected = scene.store.snapshot().repos[0]
        .history_state
        .history_focus
        .clone();
    assert!(
        expected.contains(&HistoryFocus::local_branch("功能/排班")),
        "the stale action must target a ref that is still selected in the new space"
    );
    cx.update(|_, app| remove_chip(scene.root.downgrade(), stale, app));
    publish(&scene.root, cx);
    assert_eq!(
        scene.store.snapshot().repos[0].history_state.history_focus,
        expected
    );
    assert_eq!(reviewed_files(&scene), original);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_history_chips_fit_beside_mode_and_search_and_collapse_at_narrow_width(
    cx: &mut gpui::TestAppContext,
) {
    gitcomet_ui_kit::test_support::use_real_text_backend(cx);
    let (scene, cx) = scene(cx);
    let original = reviewed_files(&scene);
    git(&scene.path, &["branch", "release", "dev"]);
    wide(&scene, cx, 1586.0);
    focus(&scene, cx, &["dev", "release"]);
    let bar = cx.debug_bounds("history_filter_toolbar").unwrap();
    let range = cx.debug_bounds("history_branch_filter_toggle").unwrap();
    let first = cx.debug_bounds("history_focus_chip_0").unwrap();
    let second = cx.debug_bounds("history_focus_chip_1").unwrap();
    let mode = cx.debug_bounds("history_mode_header").unwrap();
    let search = cx.debug_bounds("history_find_toggle").unwrap();
    assert!(range.right() <= first.left() && first.right() <= second.left());
    assert!(second.right() <= mode.left() && mode.right() <= search.left());
    assert!(search.size.width >= px(190.0) && search.right() <= bar.right());
    assert!(cx.debug_bounds("history_focus_chip_2").is_none());
    assert!(cx.debug_bounds("history_focus_more").is_none());

    focus(&scene, cx, &["dev", "release", "功能/审批"]);
    wide(&scene, cx, 2100.0);
    assert!(cx.debug_bounds("history_focus_chip_1").is_some());
    assert!(cx.debug_bounds("history_focus_chip_2").is_none());
    assert!(cx.debug_bounds("history_focus_more").is_some());
    wide(&scene, cx, 1282.0);
    assert!(cx.debug_bounds("history_focus_chips").is_none());
    let range = cx.debug_bounds("history_branch_filter_toggle").unwrap();
    let bar = cx.debug_bounds("history_filter_toolbar").unwrap();
    assert!(range.left() >= bar.left() && range.right() <= bar.right());
    assert!(cx.debug_bounds("history_mode_header").is_some());
    assert_eq!(
        scene.store.snapshot().repos[0]
            .history_state
            .history_focus
            .len(),
        3
    );
    assert_eq!(reviewed_files(&scene), original);
    scene.store.shutdown_for_test().recv().unwrap();
}
