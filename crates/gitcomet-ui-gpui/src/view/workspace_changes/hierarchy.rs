//! Reuse the original changed-file tree, including folded directory chains.
use super::{TreeRow, WorkspaceChangesView};
use crate::kit::interaction::ControlInteractionExt as _;
use crate::view::rows::{
    CollapsedDirs, CommitFileSort, FileListPlan, FileListRow, FileTree, FileTreeItem,
};
use crate::{
    theme::AppTheme,
    ui_scale::UiScale,
    view::{GitCometTooltipExt as _, components, icons::svg_icon},
};
use gitcomet_state::{session::WorkspaceChangesUiState, store::WorkspaceFile};
use gpui::{div, prelude::*};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct FolderRow {
    pub(super) area: gitcomet_core::domain::DiffArea,
    pub(super) path: PathBuf,
    pub(super) label: gpui::SharedString,
    pub(super) depth: usize,
    pub(super) collapsed: bool,
    pub(super) chain: Arc<[Arc<Path>]>,
    ordered: Arc<[usize]>,
    subtree: std::ops::Range<usize>,
}

#[cfg(test)]
pub(super) fn rows(
    repo: usize,
    workdir: &Path,
    files: &[WorkspaceFile],
    ui: &WorkspaceChangesUiState,
) -> Vec<TreeRow> {
    projected_rows(
        repo,
        workdir,
        files,
        ui,
        gitcomet_core::domain::DiffArea::Unstaged,
        (0..files.len()).collect(),
    )
}

pub(super) fn rows_in_area(
    repo: usize,
    workdir: &Path,
    files: &[WorkspaceFile],
    ui: &WorkspaceChangesUiState,
    area: gitcomet_core::domain::DiffArea,
) -> Vec<TreeRow> {
    projected_rows(
        repo,
        workdir,
        files,
        ui,
        area,
        files
            .iter()
            .enumerate()
            .filter(|(_, file)| super::areas::includes(file, area))
            .map(|(index, _)| index)
            .collect(),
    )
}

fn projected_rows(
    repo: usize,
    workdir: &Path,
    files: &[WorkspaceFile],
    ui: &WorkspaceChangesUiState,
    area: gitcomet_core::domain::DiffArea,
    mut projection: Vec<usize>,
) -> Vec<TreeRow> {
    let mut collapsed = CollapsedDirs::default();
    collapsed.collapse_all(
        ui.collapsed_folders
            .iter()
            .filter(|(owner, _)| owner == workdir)
            .map(|(_, path)| Arc::<Path>::from(path.as_path())),
    );
    projection.sort_unstable_by(|a, b| files[*a].path.cmp(&files[*b].path));
    let tree = FileTree::build(
        projection.iter().map(|index| FileTreeItem {
            path: &files[*index].path,
            additions: None,
            deletions: None,
        }),
        CommitFileSort::PathAscending,
    );
    let FileListPlan::Tree { rows, ordered, .. } = tree.flatten(&collapsed) else {
        return Vec::new();
    };
    let ordered: Arc<[usize]> = ordered.iter().map(|ordinal| projection[*ordinal]).collect();
    rows.iter()
        .cloned()
        .filter_map(|row| match row {
            FileListRow::Directory {
                key,
                label,
                depth,
                collapsed,
                chain,
                subtree,
                ..
            } => Some(TreeRow::Folder(
                repo,
                FolderRow {
                    area,
                    path: key.to_path_buf(),
                    label,
                    depth,
                    collapsed,
                    chain,
                    ordered: ordered.clone(),
                    subtree,
                },
            )),
            FileListRow::File { ordinal, depth } => {
                Some(TreeRow::File(repo, projection[ordinal.0], depth, area))
            }
            FileListRow::Group { .. } => None,
        })
        .collect()
}

impl WorkspaceChangesView {
    fn folder_mark(&self, repo_ix: usize, folder: &FolderRow) -> (components::SelectionMark, bool) {
        let repo = &self.repositories[repo_ix];
        let mut eligible = 0;
        let mut selected = 0;
        if let Some(changes) = self.displayed_changes(repo) {
            for index in &folder.ordered[folder.subtree.clone()] {
                let file = &changes.files[*index];
                if file.kind == gitcomet_core::domain::FileStatusKind::Conflicted {
                    continue;
                }
                eligible += 1;
                selected += usize::from(self.selected.contains(&Self::key(repo, file)));
            }
        }
        let mark = if selected == 0 {
            components::SelectionMark::Unchecked
        } else if selected == eligible {
            components::SelectionMark::Checked
        } else {
            components::SelectionMark::Mixed
        };
        (mark, eligible > 0 && (repo.changes.is_ok() || selected > 0))
    }

    pub(super) fn toggle_folder_selection(
        &mut self,
        repo_ix: usize,
        folder: &Path,
        area: gitcomet_core::domain::DiffArea,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.committing || self.ui_state.commit_staged {
            return;
        }
        if self.committing {
            return;
        }
        let repo = &self.repositories[repo_ix];
        let keys: Vec<_> = self
            .displayed_changes(repo)
            .map(|changes| {
                changes
                    .files
                    .iter()
                    .filter(|file| {
                        file.path.starts_with(folder)
                            && super::areas::includes(file, area)
                            && file.kind != gitcomet_core::domain::FileStatusKind::Conflicted
                    })
                    .map(|file| Self::key(repo, file))
                    .collect()
            })
            .unwrap_or_default();
        let all = repo.changes.is_err() || keys.iter().all(|key| self.selected.contains(key));
        for key in keys {
            if all {
                self.selected.remove(&key);
            } else {
                self.selected.insert(key);
            }
        }
        cx.notify();
    }

    pub(super) fn render_folder_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        repo: usize,
        folder: FolderRow,
        index: usize,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        let scale = UiScale::current(cx);
        let (mark, eligible) = self.folder_mark(repo, &folder);
        let Some(cursor) = self.row_key(index) else {
            return base.into_any_element();
        };
        let check_cursor = cursor.clone();
        base.pl(scale.px(14.0 * (folder.depth + 1) as f32))
            .child(
                components::Button::new(format!("workspace_check_folder_{index}"), "")
                    .no_focus()
                    .start_slot(components::ButtonSlot::custom(move |disabled| {
                        components::selection_mark(theme, scale, mark, disabled)
                    }))
                    .style(components::ButtonStyle::Subtle)
                    .disabled(self.committing || !eligible || self.ui_state.commit_staged)
                    .on_click(theme, cx, move |this, _, window, cx| {
                        this.activate_stable_tree_row(
                            &check_cursor,
                            true,
                            gpui::Modifiers::default(),
                            window,
                            cx,
                        );
                    })
                    .h(components::in_row_control_height(scale))
                    .gitcomet_tooltip(theme, crate::i18n::tr("Select folder files").into()),
            )
            .child(
                div()
                    .id(("workspace_folder_toggle", index))
                    .flex_1()
                    .min_w(scale.px(0.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(svg_icon(
                        if folder.collapsed {
                            "icons/chevron_right.svg"
                        } else {
                            "icons/chevron_down.svg"
                        },
                        theme.colors.foreground.secondary,
                        scale.px(12.0),
                    ))
                    .child(svg_icon(
                        "icons/folder.svg",
                        theme.colors.foreground.secondary,
                        scale.px(20.0),
                    ))
                    .child(
                        div()
                            .min_w(scale.px(0.0))
                            .truncate()
                            .text_size(scale.design_text(18.0))
                            .child(folder.label),
                    )
                    .on_activate(
                        false,
                        components::ControlActivation::Composite,
                        cx.listener(move |this, _, window, cx| {
                            this.activate_stable_tree_row(
                                &cursor,
                                false,
                                gpui::Modifiers::default(),
                                window,
                                cx,
                            );
                        }),
                    ),
            )
            .into_any_element()
    }
}
