use crate::view::{GitCometView, test_support::TestBackend};
use gitcomet_state::store::AppStore;
use std::sync::Arc;

#[gpui::test]
fn empty_manager_creates_a_native_workspace_through_the_disclosed_form(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(900.0)));
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        root.update(app, |root, cx| root.open_workspace_manager(window, cx));
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_create_native").is_none());
    let begin = cx
        .debug_bounds("workspace_begin_create")
        .expect("new workspace entry without a current workspace");
    cx.simulate_click(begin.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.simulate_input("测试环境 中文");
    crate::test_support::refresh_and_draw(cx);
    let create = cx
        .debug_bounds("workspace_create_native")
        .expect("explicit create action");
    cx.simulate_click(create.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| {
        let spaces = crate::workspaces::workspaces(app);
        assert_eq!(spaces.len(), 1);
        assert_eq!(spaces[0].custom_name.as_deref(), Some("测试环境 中文"));
        assert!(spaces[0].projects.as_ref().is_some_and(Vec::is_empty));
        assert!(spaces[0].repositories.is_empty());
    });
    assert!(
        retained.snapshot().repos.is_empty(),
        "creation must not open or initialize a repository"
    );
    retained.shutdown_for_test().recv().unwrap();
}
