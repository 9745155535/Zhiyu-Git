use super::super::WorkspaceManagerView;
use crate::view::GitCometView;
use gitcomet_state::{
    session::{Workspace, workspace_ai_context as ai},
    store::AppStore,
};
use gpui::{TestAppContext, VisualTestContext};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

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
fn context_text_list_creates_edits_renames_confirms_delete_and_refreshes_only_its_space(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(directory.path().to_path_buf());
    let mut first = Workspace::native("开发");
    let mut second = Workspace::native("测试");
    first.directory = Some(path.clone());
    second.directory = Some(path.clone());
    let other = second.add_context();
    let other = second
        .update_context(&other, "环境说明", "另一个工作空间的内容")
        .unwrap();
    cx.update(|app| {
        crate::workspaces::initialize_for_test(app, vec![first.clone(), second.clone()])
    });
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1300.0)));
    let manager: gpui::Entity<WorkspaceManagerView> = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(first.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    cx.run_until_parked();
    click(cx, "workspace_context_toggle");
    click(cx, "workspace_context_new");
    let body = "测试数据库使用本地变量 ${DB_URL}\r\n\r\n启动说明：中文 🧪";
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            manager
                .contexts
                .name
                .update(cx, |input, cx| input.set_text("环境说明", cx));
            manager
                .contexts
                .content
                .update(cx, |input, cx| input.set_text(body, cx));
        })
    });
    cx.run_until_parked();
    let original = cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, first.id).unwrap();
        assert_eq!(saved.contexts.len(), 1);
        assert_eq!(saved.contexts[0].name, "环境说明");
        assert_eq!(saved.contexts[0].content, body);
        saved.contexts[0].clone()
    });
    click(cx, "workspace_context_new");
    click(cx, "workspace_context_row_0");
    click(cx, "workspace_context_delete");
    click(cx, "workspace_context_cancel_delete");
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, first.id)
                .unwrap()
                .contexts
                .len(),
            2
        )
    });
    click(cx, "workspace_context_delete");
    click(cx, "workspace_context_confirm_delete");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if !cx.update(|_, app| crate::workspaces::ai_context::is_running(app)) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "context index did not finish updating"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, first.id).unwrap();
        assert_eq!(saved.contexts.len(), 1);
        assert_ne!(saved.contexts[0].id, original.id);
        assert_eq!(
            crate::workspaces::workspace(app, second.id)
                .unwrap()
                .contexts,
            [other.clone()]
        );
        assert!(crate::workspaces::ai_context::errors(app).is_empty());
    });
    let index: serde_json::Value = serde_json::from_slice(
        &std::fs::read(path.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_INDEX_FILE)).unwrap(),
    )
    .unwrap();
    let records = index["workspaces"].as_array().unwrap();
    let record = records
        .iter()
        .find(|space| space["id"] == serde_json::to_value(first.id).unwrap())
        .unwrap();
    assert_eq!(record["contexts"].as_array().unwrap().len(), 1);
    assert!(!serde_json::to_string(record).unwrap().contains("${DB_URL}"));
    let record = records
        .iter()
        .find(|space| space["id"] == serde_json::to_value(second.id).unwrap())
        .unwrap();
    assert_eq!(record["contexts"][0]["content"], other.content);
    click(cx, "workspace_context_delete");
    click(cx, "workspace_context_confirm_delete");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if !cx.update(|_, app| crate::workspaces::ai_context::is_running(app)) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "last text deletion did not refresh index"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.update(|_, app| {
        assert!(
            crate::workspaces::workspace(app, first.id)
                .unwrap()
                .contexts
                .is_empty()
        );
        assert_eq!(
            crate::workspaces::workspace(app, second.id)
                .unwrap()
                .contexts,
            [other.clone()]
        );
    });
    let index: serde_json::Value = serde_json::from_slice(
        &std::fs::read(path.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_INDEX_FILE)).unwrap(),
    )
    .unwrap();
    let record = index["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["id"] == serde_json::to_value(first.id).unwrap())
        .unwrap();
    assert!(record.get("contexts").is_none());
    assert!(!path.join("AGENTS.md").exists());
    retained.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_context_texts_survive_portable_export_and_are_readable_in_ai_context() {
    let directory = tempfile::tempdir().unwrap();
    let mut space = Workspace::native("环境");
    let text = space.add_context();
    let text = space
        .update_context(&text, "运行说明", "中文正文\r\n${LOCAL_SETTING}")
        .unwrap();
    let bytes = gitcomet_state::session::workspace_manifest::encode_workspaces(
        &[space.clone()],
        directory.path(),
    )
    .unwrap();
    let restored = gitcomet_state::session::workspace_manifest::decode_manifest(
        &bytes,
        &directory.path().join(".zhiyu-workspaces.json"),
    )
    .unwrap();
    assert_eq!(restored[0].workspace.contexts, [text.clone()]);
    let bundle = ai::generate_ai_context(
        &[space.clone()],
        ai::AiContextRequest {
            entry: directory.path(),
            kind: ai::EntryKind::ParentDirectory,
            selected_workspace_ids: &[space.id],
            path_comparison: ai::PathComparison::Exact,
        },
    )
    .unwrap();
    let index: serde_json::Value = serde_json::from_slice(&bundle.json).unwrap();
    assert_eq!(index["workspaces"][0]["contexts"][0]["name"], text.name);
    assert_eq!(
        index["workspaces"][0]["contexts"][0]["content"],
        text.content
    );
    assert!(bundle.chinese_context.contains("LOCAL_SETTING"));
}
