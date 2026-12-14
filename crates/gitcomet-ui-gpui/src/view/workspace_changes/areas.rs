//! The index and worktree are separate projections of the same physical files.
//! Commit authorization remains keyed by FileKey, not by a displayed row.
use super::{TreeRow, WorkspaceChangesView, components};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gitcomet_core::domain::DiffArea;
use gitcomet_state::{session::WorkspaceChangesUiState, store::WorkspaceFile};
use gpui::{AnyElement, Context, div, prelude::*};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct AreaTreeState {
    pub(super) collapsed: FxHashSet<(PathBuf, DiffArea)>,
    folders: FxHashMap<(PathBuf, DiffArea), Vec<PathBuf>>,
}

impl AreaTreeState {
    pub(super) fn ui_for(
        &self,
        workdir: &Path,
        area: DiffArea,
        ui: &WorkspaceChangesUiState,
    ) -> WorkspaceChangesUiState {
        let mut result = ui.clone();
        if let Some(paths) = self.folders.get(&(workdir.to_path_buf(), area)) {
            result
                .collapsed_folders
                .retain(|(owner, _)| owner != workdir);
            result.collapsed_folders.extend(
                paths
                    .iter()
                    .cloned()
                    .map(|path| (workdir.to_path_buf(), path)),
            );
        }
        result
    }
}

pub(super) fn includes(file: &WorkspaceFile, area: DiffArea) -> bool {
    match area {
        DiffArea::Staged => file.staged,
        DiffArea::Unstaged => file.unstaged,
    }
}

pub(super) fn project_file(file: &WorkspaceFile, area: DiffArea) -> WorkspaceFile {
    let mut projected = file.clone();
    match area {
        DiffArea::Staged => {
            projected.unstaged = false;
            projected.unstaged_kind = None;
            projected.kind = file.staged_kind.unwrap_or(file.kind);
            projected.staged_kind = Some(projected.kind);
        }
        DiffArea::Unstaged => {
            projected.staged = false;
            projected.staged_kind = None;
            projected.kind = file.unstaged_kind.unwrap_or(file.kind);
            projected.unstaged_kind = Some(projected.kind);
        }
    }
    if file.kind == gitcomet_core::domain::FileStatusKind::Conflicted {
        projected.kind = file.kind;
        match area {
            DiffArea::Staged => projected.staged_kind = Some(file.kind),
            DiffArea::Unstaged => projected.unstaged_kind = Some(file.kind),
        }
    }
    // A staged rename's old path belongs to HEAD↔index. An additional worktree
    // edit of its new name must compare index↔worktree at that new name.
    if projected.kind != gitcomet_core::domain::FileStatusKind::Renamed {
        projected.old_path = None;
    }
    projected
}

impl WorkspaceChangesView {
    pub(super) fn toggle_area(&mut self, repo: usize, area: DiffArea, cx: &mut Context<Self>) {
        let key = (self.repositories[repo].workdir.clone(), area);
        if !self.area_state.collapsed.remove(&key) {
            self.area_state.collapsed.insert(key);
        }
        self.rebuild_rows();
        cx.notify();
    }

    pub(super) fn toggle_area_folder(
        &mut self,
        repo: usize,
        folder: PathBuf,
        area: DiffArea,
        cx: &mut Context<Self>,
    ) {
        let owner = self.repositories[repo].workdir.clone();
        let chain = self
            .rows
            .iter()
            .find_map(|row| match row {
                TreeRow::Folder(index, entry)
                    if *index == repo && entry.area == area && entry.path == folder =>
                {
                    Some(entry.chain.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| vec![std::sync::Arc::<Path>::from(folder.as_path())].into());
        // Old sessions save a common folder list. Materialize it for both
        // projections before changing one, so expanding index cannot also fold
        // the worktree. The common list remains a backward-compatible fallback
        // on restart; these independent visual overrides are view-local.
        let legacy: Vec<_> = self
            .ui_state
            .collapsed_folders
            .iter()
            .filter(|(path, _)| path == &owner)
            .map(|(_, path)| path.clone())
            .collect();
        for scope in [DiffArea::Staged, DiffArea::Unstaged] {
            self.area_state
                .folders
                .entry((owner.clone(), scope))
                .or_insert_with(|| legacy.clone());
        }
        let paths = self
            .area_state
            .folders
            .get_mut(&(owner.clone(), area))
            .unwrap();
        let collapsed = paths
            .iter()
            .any(|path| chain.iter().any(|part| part.as_ref() == path));
        paths.retain(|path| !chain.iter().any(|part| part.as_ref() == path));
        if !collapsed {
            paths.push(folder);
        }
        self.ui_state
            .collapsed_folders
            .retain(|(path, _)| path != &owner);
        self.ui_state
            .collapsed_folders
            .extend(paths.iter().cloned().map(|path| (owner.clone(), path)));
        self.rebuild_rows();
        self.save_ui_state(cx);
        cx.notify();
    }

    pub(super) fn toggle_area_selection(
        &mut self,
        repo: usize,
        area: DiffArea,
        cx: &mut Context<Self>,
    ) {
        if self.committing || self.ui_state.commit_staged {
            return;
        }
        let keys = self.area_scope(repo, area);
        let all = keys.iter().all(|key| self.selected.contains(key));
        if !all && !self.scope_is_fresh(&keys) {
            return;
        }
        for key in keys {
            if all {
                self.selected.remove(&key);
            } else {
                self.selected.insert(key);
            }
        }
        cx.notify();
    }

    pub(super) fn area_scope(&self, repo: usize, area: DiffArea) -> Vec<super::FileKey> {
        let repo = &self.repositories[repo];
        self.displayed_changes(repo)
            .into_iter()
            .flat_map(|changes| changes.files.iter())
            .filter(|file| {
                includes(file, area)
                    && file.kind != gitcomet_core::domain::FileStatusKind::Conflicted
            })
            .map(|file| Self::key(repo, file))
            .collect()
    }

    pub(super) fn render_area_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        repo: usize,
        area: DiffArea,
        index: usize,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let owner = &self.repositories[repo];
        let count = self.displayed_changes(owner).map_or(0, |changes| {
            changes
                .files
                .iter()
                .filter(|file| includes(file, area))
                .count()
        });
        let scope = self.area_scope(repo, area);
        let checked = scope
            .iter()
            .filter(|key| self.selected.contains(*key))
            .count();
        let mark = if checked == 0 {
            components::SelectionMark::Unchecked
        } else if checked == scope.len() {
            components::SelectionMark::Checked
        } else {
            components::SelectionMark::Mixed
        };
        let collapsed = self
            .area_state
            .collapsed
            .contains(&(owner.workdir.clone(), area));
        let Some(cursor) = self.row_key(index) else {
            return base.into_any_element();
        };
        let check_cursor = cursor.clone();
        let label = crate::i18n::tr(if area == DiffArea::Staged {
            "Staged"
        } else {
            "Unstaged"
        });
        let selector = format!(
            "workspace_area_{}_{}",
            if area == DiffArea::Staged {
                "staged"
            } else {
                "unstaged"
            },
            owner.repo_id.0
        );
        base.pl(scale.px(20.0)).gap_2()
            .when(!self.row_is_current(index), |base| base.bg(theme.colors.surface.panel))
            .child(components::Button::new(format!("workspace_check_area_{index}"), "")
                .no_focus().style(components::ButtonStyle::Subtle)
                .start_slot(components::ButtonSlot::custom(move |disabled| components::selection_mark(theme, scale, mark, disabled)))
                .disabled(self.committing || self.ui_state.commit_staged || scope.is_empty() || owner.changes.is_err())
                .on_click(theme, cx, move |this, _, window, cx| { this.activate_stable_tree_row(&check_cursor, true, gpui::Modifiers::default(), window, cx); })
                .h(components::in_row_control_height(scale))
                .gitcomet_tooltip(theme, crate::i18n::format!("Commit checkboxes select whole files; a file shown in both areas is counted once.", "提交勾选按整个文件计算，同一文件在两个区域出现也只计算一次。").into()))
            .child(div().debug_selector(move || selector.clone()).flex_1().min_w(scale.px(0.0)).child(components::Button::new(format!("workspace_toggle_area_{index}"), format!("{label}  {count}"))
                .style(components::ButtonStyle::Subtle).no_focus().borderless()
                .start_slot(crate::view::icons::svg_icon(if collapsed { "icons/chevron_right.svg" } else { "icons/chevron_down.svg" }, theme.colors.foreground.secondary, scale.px(12.0)))
                .on_click(theme, cx, move |this, _, window, cx| { this.activate_stable_tree_row(&cursor, false, gpui::Modifiers::default(), window, cx); })
                .h(components::in_row_control_height(scale).max(scale.design_text(20.0) * 1.3)).w_full().justify_start().text_size(scale.design_text(20.0)).font_weight(gpui::FontWeight::SEMIBOLD)))
            .into_any_element()
    }
}
