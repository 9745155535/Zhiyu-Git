use super::*;
use crate::view::{GitCometView, test_support::TestBackend, workspace_manager::Candidate};
use gitcomet_state::{session::Workspace, store::AppStore};
use std::sync::Arc;

#[gpui::test]
fn workspace_discovery_keeps_chinese_names_paths_and_branch_controls_separate(
    cx: &mut gpui::TestAppContext,
) {
    let workspace = Workspace::native("中文空间");
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(workspace, cx);
            root.open_workspace_manager(window, cx);
            let manager = root.repositories.manager.view.clone().unwrap();
            manager.update(cx, |manager, cx| {
                let branch = cx.new(|cx| {
                    components::TextInput::new_inert(components::TextInputOptions::default(), cx)
                });
                branch.update(cx, |input, cx| input.set_text("feature/审批与排班配置", cx));
                manager.candidates.push(Candidate {
                    project: gitcomet_core::workspace_discovery::DiscoveredProject {
                        name: "业务后端 · 审批、排班与运营工作台".into(),
                        directory: "D:/中文 项目/业务后端服务/审批与排班配置".into(),
                    },
                    selected: true,
                    branch,
                    independent: true,
                    required: false,
                    create_branch: false,
                    replaces: None,
                    name_import: None,
                    retry: None,
                });
            });
            manager
        })
    });
    for ((width, height, percent), density) in [
        (1100.0, 900.0, 100),
        (1366.0, 1000.0, 125),
        (1600.0, 1200.0, 150),
        (1920.0, 1440.0, 200),
    ]
    .into_iter()
    .flat_map(|viewport| crate::appearance::UiDensity::ALL.map(move |density| (viewport, density)))
    {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        cx.update(|window, app| {
            app.set_global(crate::appearance::Appearance {
                density,
                ui_font_size_px: 20,
                ..Default::default()
            });
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx)
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let mut bounds = |name| {
            cx.debug_bounds(name)
                .unwrap_or_else(|| panic!("missing {name} at {percent}%"))
        };
        let row = bounds("workspace_candidate_row_0");
        let name = bounds("workspace_candidate_0");
        let mode = bounds("workspace_usage_0");
        let path = bounds("workspace_candidate_path_0");
        let branch = bounds("workspace_branch_0");
        let create = bounds("workspace_create_branch_0");
        let tolerance = gpui::px(0.5);
        assert!(name.size.width > gpui::px(0.0) && name.right() <= mode.left() + tolerance);
        assert!(name.bottom() <= path.top() + tolerance);
        assert!(path.bottom() <= branch.top() + tolerance);
        assert!(
            branch.size.width >= gpui::px(100.0) && branch.right() <= create.left() + tolerance
        );
        assert!(
            mode.right() <= row.right() + tolerance && create.right() <= row.right() + tolerance
        );
        assert!(branch.bottom() <= row.bottom() + tolerance);
    }
    let check = cx.debug_bounds("workspace_candidate_0").unwrap();
    cx.simulate_click(check.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, app| assert!(!manager.read(app).candidates[0].selected));
    retained.shutdown_for_test().recv().unwrap();
}
