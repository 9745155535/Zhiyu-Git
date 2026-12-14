use super::keyboard::setup_with_keymap;
use crate::keymap::Keymap;

fn key(cx: &mut gpui::VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn idea_keymap_opens_workspace_commit_and_preserves_chinese_input_and_project_catalog(
    cx: &mut gpui::TestAppContext,
) {
    let (root, tree, cx) = setup_with_keymap(cx, Keymap::Idea);
    key(cx, "ctrl-k");
    cx.update(|window, app| {
        let view = tree.read(app);
        assert!(root.read(app).repositories.changes.open);
        assert!(view.message.read(app).focus_handle().is_focused(window));
        assert!(!view.committing && view.outcomes.is_empty());
    });
    cx.simulate_input("审批 🙂 提交说明");
    key(cx, "ctrl-k alt-9");
    cx.update(|window, app| {
        assert!(
            root.read(app).repositories.changes.open,
            "text input keeps its keys"
        );
        assert_eq!(tree.read(app).message.read(app).text(), "审批 🙂 提交说明");
        tree.update(app, |view, cx| view.focus_tree_row(0, window, cx));
    });
    key(cx, "alt-9");
    cx.update(|_, app| {
        assert!(!root.read(app).repositories.changes.open);
        assert!(!tree.read(app).active);
        let id = root.read(app).workspace_id.unwrap();
        assert_eq!(
            crate::workspaces::workspace(app, id)
                .unwrap()
                .projects
                .as_ref()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(tree.read(app).message.read(app).text(), "审批 🙂 提交说明");
    });
}

#[gpui::test]
fn idea_keymap_commit_alias_and_find_actions_use_their_own_entry_points(
    cx: &mut gpui::TestAppContext,
) {
    let (root, tree, cx) = setup_with_keymap(cx, Keymap::Idea);
    key(cx, "alt-0");
    cx.update(|window, app| {
        assert!(root.read(app).repositories.changes.open);
        assert!(
            tree.read(app)
                .message
                .read(app)
                .focus_handle()
                .is_focused(window)
        );
        tree.update(app, |view, cx| view.focus_tree_row(0, window, cx));
    });
    key(cx, "ctrl-shift-a");
    cx.update(|_, app| {
        assert!(root.read(app).command_palette_open);
        assert!(!tree.read(app).committing);
    });
}
