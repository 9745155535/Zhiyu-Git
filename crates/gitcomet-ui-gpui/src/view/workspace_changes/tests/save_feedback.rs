use super::*;

#[gpui::test]
fn workspace_save_failure_is_visible_copies_details_and_clears_after_success(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("保存提示"), vec![]);
    let details = "D:\\中文 配置\\session.json\n拒绝访问 🧪";
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_save_failure").is_none());
    cx.update(|_, app| {
        crate::workspaces::set_workspace_save_result_for_test(app, Err(details.to_owned()))
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    let banner = cx
        .debug_bounds("workspace_save_failure")
        .expect("mounted banner repaints after an asynchronous save failure");
    assert!(banner.size.height > gpui::px(0.0));
    let copy = cx.debug_bounds("workspace_save_copy_details").unwrap();
    cx.simulate_click(copy.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| {
        root.update(app, |_, cx| {
            assert_eq!(crate::clipboard::read_text(cx).as_deref(), Some(details))
        })
    });
    let retry = cx.debug_bounds("workspace_save_retry").unwrap();
    cx.simulate_click(retry.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| {
        assert!(crate::workspaces::workspace_save_error(app).is_some());
        crate::workspaces::set_workspace_save_result_for_test(app, Ok(()));
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_save_failure").is_none());
}
