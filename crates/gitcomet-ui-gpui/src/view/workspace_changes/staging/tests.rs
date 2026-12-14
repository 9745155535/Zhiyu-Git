use super::*;
use crate::view::workspace_changes::{TreeRow, tests::keyboard::setup};

#[gpui::test]
fn navigation_multiselection_is_independent_and_right_click_keeps_its_scope(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = setup(cx);
    cx.update(|_, app| {
        tree.update(app, |view, cx| {
            let indices: Vec<_> = view
                .rows
                .iter()
                .enumerate()
                .filter_map(|(ix, row)| matches!(row, TreeRow::File(..)).then_some(ix))
                .collect();
            view.select_navigation_files(indices[0], gpui::Modifiers::default(), false);
            view.select_navigation_files(
                indices[1],
                gpui::Modifiers {
                    control: true,
                    ..Default::default()
                },
                false,
            );
            view.select_navigation_files(indices[0], gpui::Modifiers::default(), true);
            assert_eq!(view.navigation.files.len(), 2);
            assert!(view.selected.is_empty());
            assert_eq!(view.row_file_scope(indices[0]).len(), 2);
            let plans = view.index_plans(
                &view.row_file_scope(indices[0]),
                WorkspaceIndexOperation::Stage,
            );
            assert_eq!(plans.len(), 1);
            assert_eq!(
                plans[0].selection.paths,
                vec![
                    std::path::PathBuf::from("src/审批/a.rs"),
                    "src/审批/b.rs".into()
                ]
            );
            view.toggle_file(
                (plans[0].repo_id, plans[0].lifetime, "src/审批/a.rs".into()),
                cx,
            );
            assert_eq!(view.navigation.files.len(), 2);
            assert_eq!(view.selected.len(), 1);
            view.select_navigation_files(indices[2], gpui::Modifiers::default(), true);
            assert_eq!(view.navigation.files.len(), 1);
            assert!(
                view.index_plans(
                    &view.row_file_scope(indices[2]),
                    WorkspaceIndexOperation::Stage
                )
                .is_empty()
            );
        })
    });
}

#[gpui::test]
fn folder_and_project_index_scopes_keep_rename_pairs_and_partial_stage_semantics(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = setup(cx);
    cx.update(|_, app| {
        tree.update(app, |view, _| {
            let changes = view.repositories[0].changes.as_mut().unwrap();
            changes.files[0].staged = true;
            changes.files[0].staged_kind = Some(FileStatusKind::Renamed);
            changes.files[0].unstaged_kind = Some(FileStatusKind::Modified);
            changes.files[0].old_path = Some("src/审批/旧名.rs".into());
            view.rebuild_rows();
            let folder = view
                .rows
                .iter()
                .position(|row| matches!(row, TreeRow::Folder(..)))
                .unwrap();
            let scope = view.row_file_scope(folder);
            let plans = view.index_plans(&scope, WorkspaceIndexOperation::Unstage);
            assert_eq!(plans.len(), 1);
            assert_eq!(
                plans[0].selection.paths,
                vec![
                    std::path::PathBuf::from("src/审批/a.rs"),
                    "src/审批/旧名.rs".into()
                ]
            );
            assert!(
                !plans[0]
                    .selection
                    .paths
                    .iter()
                    .any(|path| path.to_string_lossy().contains("冲突"))
            );
            assert_eq!(view.row_file_scope(0).len(), 3);
            assert_eq!(
                view.index_plans(&view.row_file_scope(0), WorkspaceIndexOperation::Stage)[0]
                    .selection
                    .paths,
                vec![
                    std::path::PathBuf::from("src/审批/a.rs"),
                    "src/审批/b.rs".into()
                ]
            );
        })
    });
}

#[test]
fn filename_status_colors_remain_readable_in_bundled_themes_and_selection_backgrounds() {
    fn luminance(color: gpui::Rgba) -> f32 {
        fn linear(channel: f32) -> f32 {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
    }
    for (key, _) in crate::theme::bundled_theme_keys() {
        let theme = AppTheme::from_key(&key).unwrap();
        for kind in [
            FileStatusKind::Added,
            FileStatusKind::Untracked,
            FileStatusKind::Modified,
            FileStatusKind::Deleted,
            FileStatusKind::Renamed,
            FileStatusKind::Conflicted,
        ] {
            let foreground = luminance(filename_color(kind, &theme));
            for background in [
                theme.colors.surface.canvas,
                crate::theme::composite_over(
                    theme.colors.surface.canvas,
                    theme.colors.accent.subtle_background,
                ),
            ] {
                let background = luminance(background);
                let contrast =
                    (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05);
                assert!(
                    contrast >= 4.5,
                    "{key} {kind:?} filename contrast {contrast}"
                );
            }
        }
    }
}
