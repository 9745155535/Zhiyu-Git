use super::*;

#[gpui::test]
fn commit_dock_keeps_actions_visible_when_the_draft_scrolls_and_modes_change(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("提交区布局"), vec![]);
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(900.0)));
    let tree = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        root.update(app, |root, _| root.repositories.manager.open = false);
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| {
            view.receive_status(vec![status(1, "dev", "a")], cx)
        });
        tree
    });
    for percent in [100, 125, 150] {
        cx.update(|window, app| {
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            root.update(app, |root, cx| {
                root.apply_ui_scale_percent(percent, window, cx)
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let before = cx
            .debug_bounds("workspace_commit")
            .expect("fixed submit action");
        cx.update(|_, app| {
            tree.update(app, |view, cx| {
                view.message.update(cx, |message, cx| {
                    message.set_text("较长的提交说明\n".repeat(100), cx)
                });
            })
        });
        crate::test_support::refresh_and_draw(cx);
        let after = cx.debug_bounds("workspace_commit").unwrap();
        assert_eq!(
            before, after,
            "draft growth must not move the fixed action at {percent}%"
        );
        let panel = cx.debug_bounds("workspace_changes_panel").unwrap();
        assert!(after.top() >= panel.top() && after.bottom() <= panel.bottom());
        let message = cx
            .debug_bounds("workspace_commit_message_viewport")
            .unwrap();
        assert!(message.bottom() <= cx.debug_bounds("workspace_commit_footer").unwrap().top());
        // The frame padding is outside the chromeless input. Its completed
        // composite click must focus the editor without owning text gestures.
        cx.update(|window, _| window.activate());
        cx.simulate_click(
            gpui::point(
                message.left() + gpui::px(4.0),
                message.top() + gpui::px(4.0),
            ),
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.update(|window, app| {
            assert!(
                tree.read(app)
                    .message
                    .read(app)
                    .focus_handle()
                    .is_focused(window)
            )
        });
        let mode = cx.debug_bounds("workspace_commit_mode_staged").unwrap();
        cx.simulate_click(mode.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, app| {
            assert!(tree.read(app).ui_state.commit_staged);
            assert!(
                tree.read(app).selected.is_empty(),
                "changing the mode must not stage or check files"
            );
            tree.update(app, |view, cx| view.set_commit_mode(false, cx));
        });
        crate::test_support::refresh_and_draw(cx);
        let help = cx.debug_bounds("workspace_commit_help_toggle").unwrap();
        cx.simulate_click(help.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        let action = cx.debug_bounds("workspace_commit").unwrap();
        assert!(
            action.bottom() <= panel.bottom(),
            "expanded help must not hide submit"
        );
        cx.update(|_, app| {
            tree.update(app, |view, cx| {
                view.commit_help_open = false;
                cx.notify();
            })
        });
    }
}
