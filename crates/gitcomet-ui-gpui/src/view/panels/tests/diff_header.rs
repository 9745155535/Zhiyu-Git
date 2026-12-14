use super::{
    AppStore, TestBackend, app_state_with_repo, diff_renderer, opening_repo_state, push_test_state,
    set_test_file_status, simulate_counted_click,
};
use crate::view::{DiffContentMode, DiffViewMode, GitCometView};
use gitcomet_core::domain::{Diff, DiffArea, FileDiffText, FileStatusKind, RepositoryMode};
use gitcomet_state::model::{Loadable, RepoId};
use gpui::{Bounds, Entity, Pixels, VisualTestContext, px};
use std::sync::Arc;

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    for _ in 0..3 {
        crate::test_support::refresh_and_draw(cx);
    }
}

fn install_fixture(
    cx: &mut VisualTestContext,
    view: &Entity<GitCometView>,
    path: &std::path::Path,
) {
    let repo_id = RepoId(88021);
    let mut repo = opening_repo_state(repo_id, path);
    repo.open = Loadable::Ready(());
    repo.repository_mode = Some(RepositoryMode::WorkingTree);
    set_test_file_status(
        &mut repo,
        "file.rs",
        FileStatusKind::Modified,
        DiffArea::Unstaged,
    );
    let target = repo.diff_state.diff_target.clone().unwrap();
    repo.diff_state.diff = Loadable::Ready(Arc::new(Diff::from_unified(
        target,
        "diff --git a/file.rs b/file.rs\n--- a/file.rs\n+++ b/file.rs\n@@ -1 +1 @@\n-old\n+new\n",
    )));
    repo.diff_state.diff_file = Loadable::Ready(Some(Arc::new(FileDiffText::new(
        "file.rs".into(),
        Some("old\n".into()),
        Some("new\n".into()),
    ))));
    repo.diff_state.diff_state_rev = 1;
    repo.diff_state.diff_rev = 1;
    repo.diff_state.diff_file_rev = 1;
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            push_test_state(view, app_state_with_repo(repo, repo_id), cx);
        })
    });
    draw(cx);
}

fn contained(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    let header = cx
        .debug_bounds("diff_file_header")
        .expect("actual Diff header");
    let control = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    assert!(control.size.width > px(0.0), "{selector}: {control:?}");
    assert!(
        control.left() >= header.left() && control.right() <= header.right(),
        "{selector} must be fully inside {header:?}, got {control:?}"
    );
    assert!(
        control.top() >= header.top() && control.bottom() <= header.bottom(),
        "{selector} must be vertically reachable: {control:?}, {header:?}"
    );
    control
}

#[gpui::test]
fn narrow_diff_header_keeps_full_controls_and_real_mode_switches(cx: &mut gpui::TestAppContext) {
    gitcomet_ui_kit::test_support::use_real_text_backend(cx);
    cx.update(|app| {
        let appearance = crate::appearance::current(app);
        app.set_global(crate::appearance::Appearance {
            ui_font_size_px: 16,
            ..appearance
        });
        crate::ui_scale::set_default(app, 150);
    });
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let (view, cx) = cx.add_window_view(|window, cx| {
        window.activate();
        GitCometView::new(store, events, None, window, cx)
    });
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("file.rs"), "new\n").unwrap();
    cx.simulate_resize(gpui::size(px(1282.0), px(900.0)));
    install_fixture(cx, &view, directory.path());
    let pane = diff_renderer(cx, &view);
    for selector in [
        "diff_edit",
        "diff_annotate",
        "diff_inline",
        "diff_split",
        "diff_content_mode_header",
        "diff_search_toggle",
        "diff_action_menu",
        "diff_close",
    ] {
        contained(cx, selector);
    }
    for (selector, mode) in [
        ("diff_inline", DiffViewMode::Inline),
        ("diff_split", DiffViewMode::Split),
    ] {
        let bounds = contained(cx, selector);
        simulate_counted_click(cx, bounds.center(), 1);
        draw(cx);
        cx.update(|_, app| assert_eq!(pane.read(app).diff_view, mode));
    }
    let search = contained(cx, "diff_search_toggle");
    simulate_counted_click(cx, search.center(), 1);
    draw(cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(150));
    draw(cx);
    cx.update(|_, app| assert!(pane.read(app).diff_search_active));
    let header = cx.debug_bounds("diff_file_header").unwrap();
    let overlay = cx.debug_bounds("diff_search_overlay").unwrap();
    assert!(
        (overlay.top() - header.bottom()).abs() <= px(1.0),
        "{header:?} {overlay:?}"
    );
    let body = cx.debug_bounds("diff_body_container").unwrap();
    assert!(
        body.top() >= header.bottom(),
        "body must follow actual header: {body:?}"
    );
    let mode = contained(cx, "diff_content_mode_header");
    simulate_counted_click(cx, mode.center(), 1);
    draw(cx);
    cx.update(|window, app| {
        let host = view.read(app).popover_host.clone();
        assert!(host.read(app).has_open_popover());
        host.update(app, |host, cx| {
            host.context_menu_activate_action(
                crate::view::panels::ContextMenuAction::SetDiffContentMode {
                    mode: DiffContentMode::Collapsed,
                },
                window,
                cx,
            )
        });
    });
    draw(cx);
    cx.update(|_, app| assert_eq!(pane.read(app).diff_content_mode, DiffContentMode::Collapsed));
    let cog = contained(cx, "diff_action_menu");
    simulate_counted_click(cx, cog.center(), 1);
    draw(cx);
    cx.update(|_, app| assert!(view.read(app).popover_host.read(app).has_open_popover()));
}
