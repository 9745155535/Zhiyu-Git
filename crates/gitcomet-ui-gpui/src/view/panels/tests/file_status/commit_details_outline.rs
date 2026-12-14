//! Actual outline hit targets and virtual scrolling, alongside the preview.

use super::{Arc, Loadable, px};
use gitcomet_core::domain::{CommitFileChange, FileStatusKind};
use gitcomet_state::model::RepoId;
use gpui::{Entity, Modifiers, VisualTestContext};

fn fixture(
    cx: &mut gpui::TestAppContext,
    count: usize,
) -> (Entity<crate::view::GitCometView>, &mut VisualTestContext) {
    let (view, cx) = super::commit_card_chip_fixture(cx);
    super::click_selector(cx, "commit_card_more");
    cx.simulate_resize(gpui::size(px(1586.0), px(992.0)));
    cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_sidebar_width_from_pixels(px(326.0));
            view.set_details_width_from_pixels(px(496.0));
            let mut state = (*view.state).clone();
            let repo = state
                .repos
                .iter_mut()
                .find(|repo| repo.id == RepoId(41))
                .unwrap();
            let mut details = (**repo.history_state.commit_details.ready().unwrap()).clone();
            details.files = (0..count)
                .map(|ix| {
                    CommitFileChange::new(
                        format!("file_{ix:02}.rs").into(),
                        FileStatusKind::Modified,
                    )
                })
                .collect();
            repo.history_state.commit_details = Loadable::Ready(Arc::new(details));
            repo.history_state.commit_details_rev += 1;
            let state = Arc::new(state);
            view.store.replace_snapshot_for_test(Arc::clone(&state));
            super::push_test_state(view, state, cx);
            view.details_pane.update(cx, |pane, cx| {
                pane.set_list_file_layout(
                    RepoId(41),
                    crate::view::rows::FileListId::CommitFiles,
                    crate::view::FileListLayout::Flat,
                    cx,
                );
            });
        });
    });
    super::draw_and_drain_test_window(cx);
    (view, cx)
}

fn row(cx: &mut VisualTestContext, ix: usize) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(format!("commit_file_41_{ix}").into_boxed_str()))
}

#[gpui::test]
fn commit_outline_three_real_rows_keep_preview_visible_and_shift_selection_correct(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = fixture(cx, 3);
    assert!(cx.debug_bounds("commit_file_filter_tabs").is_none());
    assert!(
        cx.debug_bounds("commit_card_secondary_information")
            .is_none()
    );
    let author = cx.debug_bounds("commit_card_author").unwrap();
    let commit = cx.debug_bounds("commit_card_commit").unwrap();
    let branches = cx.debug_bounds("commit_card_branches").unwrap();
    assert!(commit.top() >= author.bottom() && branches.top() >= commit.bottom());
    let first = row(cx, 0).unwrap();
    let third = row(cx, 2).unwrap();
    assert_eq!(first.size.height, px(36.0));
    assert_eq!(third.bottom() - first.top(), px(108.0));
    let section = cx.debug_bounds("commit_details_file_section").unwrap();
    assert!(third.bottom() <= section.bottom());
    let preview = cx.debug_bounds("commit_file_preview").unwrap();
    let body = cx.debug_bounds("commit_details_body_container").unwrap();
    assert!(
        preview.top() >= section.bottom() && preview.top() + px(140.0) <= body.bottom() - px(16.0)
    );

    cx.simulate_click(third.center(), Modifiers::default());
    super::draw_and_drain_test_window(cx);
    let first = row(cx, 0).unwrap();
    cx.simulate_click(
        first.center(),
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    super::draw_and_drain_test_window(cx);
    cx.update(|_, app| {
        let pane = view.read(app).details_pane.read(app);
        let paths =
            pane.commit_list_selected_paths(RepoId(41), crate::view::rows::FileListId::CommitFiles);
        assert_eq!(
            paths.len(),
            3,
            "the actual third-row hit and Shift range must include every file"
        );
        assert_eq!(
            pane.commit_file_preview_target()
                .and_then(|target| target.file_path()),
            Some(std::path::Path::new("file_02.rs")),
            "Shift changes selection without moving the existing preview"
        );
        assert!(
            pane.state.repos[0].diff_state.diff_target.is_none(),
            "review clicks preserve the central log"
        );
    });
    let first = row(cx, 0).unwrap();
    cx.simulate_click(first.center(), Modifiers::default());
    super::draw_and_drain_test_window(cx);
    cx.update(|_, app| {
        let pane = view.read(app).details_pane.read(app);
        assert_eq!(
            pane.commit_file_preview_target()
                .and_then(|target| target.file_path()),
            Some(std::path::Path::new("file_00.rs")),
            "ordinary clicks move the preview"
        );
        assert!(
            pane.state.repos[0].diff_state.diff_target.is_none(),
            "preview navigation preserves the central log"
        );
    });
}

#[gpui::test]
fn commit_outline_long_list_scrolls_its_real_rows_without_moving_the_preview(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = fixture(cx, 40);
    let preview = cx.debug_bounds("commit_file_preview").unwrap();
    let section = cx.debug_bounds("commit_details_file_section").unwrap();
    let first = row(cx, 0).unwrap();
    let position = first.center();
    cx.simulate_event(gpui::ScrollWheelEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-500.0))),
        ..Default::default()
    });
    super::draw_and_drain_test_window(cx);
    assert_eq!(cx.debug_bounds("commit_file_preview").unwrap(), preview);
    let (ix, bounds) = (10..40)
        .find_map(|ix| {
            row(cx, ix)
                .filter(|bounds| bounds.top() >= first.top() && bounds.bottom() <= section.bottom())
                .map(|bounds| (ix, bounds))
        })
        .expect("the list must expose later files through its own scrolling");
    cx.simulate_click(bounds.center(), Modifiers::default());
    super::draw_and_drain_test_window(cx);
    cx.update(|_, app| {
        let pane = view.read(app).details_pane.read(app);
        assert_eq!(
            pane.commit_file_preview_target()
                .and_then(|target| target.file_path()),
            Some(std::path::Path::new(&format!("file_{ix:02}.rs")))
        );
        assert!(pane.state.repos[0].diff_state.diff_target.is_none());
    });
}
