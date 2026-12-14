use super::*;
use crate::view::{GitCometView, test_support::TestBackend};
use gitcomet_state::{session::Workspace, store::AppStore};
use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;

struct Scene {
    _directory: tempfile::TempDir,
    root: Entity<GitCometView>,
    manager: Entity<WorkspaceManagerView>,
    store: AppStore,
    target: ProjectTarget,
}

fn scene(cx: &mut TestAppContext) -> (Scene, &mut VisualTestContext) {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("原始 项目");
    let workdir = directory.path().join("独立 空间").join("中文 后端");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&workdir).unwrap();
    let mut project = WorkspaceProject::existing(workdir.clone());
    project.source = source;
    project.independent = true;
    project.branch = Some("feature/审批与排班".into());
    let mut workspace = Workspace::native("功能开发");
    workspace.repositories = vec![workdir];
    workspace.projects = Some(vec![project.clone()]);
    let target = ProjectTarget {
        workspace: workspace.id,
        project,
        index: 0,
    };
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1200.0)));
    let manager = cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |root, cx| {
            root.adopt_workspace(workspace, cx);
            root.open_workspace_manager(window, cx);
        });
        window.activate();
        root.read(app).repositories.manager.view.clone().unwrap()
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    (
        Scene {
            _directory: directory,
            root,
            manager,
            store: retained,
            target,
        },
        cx,
    )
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

#[gpui::test]
fn workspace_project_path_buttons_copy_and_open_the_correct_chinese_directories(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = scene(cx);
    crate::view::platform_open::take_recorded_launches();
    for (button, path) in [
        ("workspace_copy_workdir_0", &scene.target.project.workdir),
        ("workspace_copy_source_0", &scene.target.project.source),
    ] {
        click(cx, button);
        cx.update(|_, app| {
            assert_eq!(
                app.read_from_clipboard().and_then(|item| item.text()),
                Some(path.display().to_string())
            )
        });
    }
    click(cx, "workspace_open_workdir_0");
    click(cx, "workspace_open_source_0");
    assert_eq!(
        crate::view::platform_open::take_recorded_launches(),
        vec![
            crate::view::platform_open::Launch::Directory(scene.target.project.workdir.clone()),
            crate::view::platform_open::Launch::Directory(scene.target.project.source.clone()),
        ]
    );
    assert!(scene.target.project.workdir.is_dir() && scene.target.project.source.is_dir());
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_project_confirmation_and_paths_reject_replaced_project_identity(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = scene(cx);
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| assert!(scene.manager.read(app).remove_confirm.is_some()));
    let mut replacement = scene.target.project.clone();
    replacement.id = WorkspaceProject::existing(replacement.workdir.clone()).id;
    cx.update(|_, app| {
        crate::workspaces::remove_workspace_project(
            app,
            scene.target.workspace,
            &scene.target.project.workdir,
        );
        crate::workspaces::register_workspace_projects(
            app,
            scene.target.workspace,
            vec![replacement.clone()],
        );
        app.write_to_clipboard(ClipboardItem::new_string("保留剪贴板".into()));
        scene.manager.update(app, |manager, cx| {
            manager.project_path_action(scene.target.clone(), PathKind::Working, false, cx)
        });
        assert_eq!(
            app.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("保留剪贴板")
        );
    });
    click(cx, "workspace_remove_project_0");
    cx.update(|_, app| {
        let current = crate::workspaces::workspace(app, scene.target.workspace)
            .unwrap()
            .projects
            .unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].id, replacement.id);
        assert!(!scene.manager.read(app).messages.is_empty());
    });
    click(cx, "workspace_cancel_remove_0");
    cx.update(|_, app| assert!(scene.manager.read(app).remove_confirm.is_none()));
    assert!(scene.target.project.workdir.is_dir());
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_feedback_is_compact_and_preserves_full_details_for_copying(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    let message = format!(
        "完成：中文后端\n来源：{}\n工作：{}\n诊断详情原文",
        scene.target.project.source.display(),
        scene.target.project.workdir.display()
    );
    cx.update(|_, app| {
        scene.manager.update(app, |manager, cx| {
            manager.messages = vec![message.clone()];
            cx.notify();
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_operation_details").is_none());
    click(cx, "workspace_message_details");
    assert!(cx.debug_bounds("workspace_operation_details").is_some());
    click(cx, "workspace_message_copy");
    cx.update(|_, app| {
        assert_eq!(
            app.read_from_clipboard().and_then(|item| item.text()),
            Some(message)
        )
    });
    click(cx, "workspace_message_dismiss");
    assert!(cx.debug_bounds("workspace_message_details").is_none());
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, scene.target.workspace)
                .unwrap()
                .projects
                .unwrap()[0]
                .id,
            scene.target.project.id
        );
        assert!(scene.root.read(app).repositories.manager.open);
    });
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_removal_confirmation_is_visible_above_a_long_project_list(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(799.0)));
    cx.update(|window, app| {
        let projects = (1..5)
            .map(|index| {
                let mut project = WorkspaceProject::existing(
                    scene._directory.path().join(format!("独立项目 {index}")),
                );
                project.independent = true;
                project
            })
            .collect();
        crate::workspaces::register_workspace_projects(app, scene.target.workspace, projects);
        app.set_global(crate::appearance::Appearance {
            ui_font_size_px: 20,
            ..Default::default()
        });
        crate::ui_scale::set_window_percent(app, window.window_handle().window_id(), Some(125));
        scene.root.update(app, |root, cx| {
            root.set_theme(root.theme, cx);
            root.apply_ui_scale_percent(125, window, cx);
        });
    });
    crate::test_support::refresh_and_draw(cx);
    let more = cx
        .debug_bounds("workspace_project_more_0")
        .expect("more button");
    let viewport = cx.update(|window, _| window.viewport_size());
    let surface = cx.debug_bounds("workspace_manager_surface");
    let contents = cx.debug_bounds("workspace_manager_contents");
    assert!(
        more.right() <= gpui::px(1282.0) && more.bottom() <= gpui::px(799.0),
        "project menu must stay in the viewport: more={more:?}, viewport={viewport:?}, surface={surface:?}, contents={contents:?}"
    );
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    let state = cx.update(|_, app| {
        format!(
            "target={:?}, menu_open={}",
            scene
                .manager
                .read(app)
                .remove_confirm
                .as_ref()
                .map(|target| &target.project.name),
            scene
                .root
                .read(app)
                .popover_host
                .read(app)
                .popover_kind_for_tests()
                .is_some()
        )
    });
    let confirm = cx
        .debug_bounds("workspace_remove_project_0")
        .unwrap_or_else(|| panic!("confirmation button: {state}"));
    assert!(
        confirm.top() >= gpui::px(0.0) && confirm.bottom() <= gpui::px(799.0),
        "confirmation must not be hidden below the project list"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_v3_cards_keep_both_paths_readable_and_twelve_pixel_spacing(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    let mut second = scene.target.project.clone();
    second.name = "中文 前端项目".into();
    second.workdir = scene._directory.path().join("另一个实际 目录");
    second.id = WorkspaceProject::existing(second.workdir.clone()).id;
    std::fs::create_dir(&second.workdir).unwrap();
    cx.update(|_, app| {
        assert!(crate::workspaces::register_workspace_projects(
            app,
            scene.target.workspace,
            vec![second]
        ));
        app.set_global(crate::appearance::Appearance {
            ui_font_size_px: 16,
            ..Default::default()
        });
    });
    for (percent, width, height) in [
        (100, 1584.0, 991.0),
        (125, 1920.0, 1200.0),
        (150, 2400.0, 1600.0),
    ] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        cx.update(|window, app| {
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            scene.root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx);
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let scale = percent as f32 / 100.0;
        let sidebar = cx.debug_bounds("workspace_manager_sidebar").unwrap();
        let first = cx.debug_bounds("workspace_project_card_0").unwrap();
        let second = cx.debug_bounds("workspace_project_card_1").unwrap();
        let source = cx.debug_bounds("workspace_project_source_0").unwrap();
        let actual = cx.debug_bounds("workspace_project_path_0").unwrap();
        assert!((sidebar.size.width - gpui::px(310.0 * scale)).abs() <= gpui::px(1.0));
        assert!(first.size.height >= gpui::px(150.0 * scale));
        assert!(second.top() - first.bottom() >= gpui::px(12.0 * scale - 1.0));
        assert!(source.bottom() <= actual.top() + gpui::px(0.5));
        assert!(actual.bottom() <= first.bottom() && source.left() >= first.left());
    }
    scene.store.shutdown_for_test().recv().unwrap();
}
