//! Bounded toolbar presentation and the same guarded view-only action as the picker.

use super::{GitCometView, HistoryFilterMsg, Target, WorkspaceHistoryView, model};
use gitcomet_core::domain::{HistoryFocus, HistoryFocusSet};
use gitcomet_state::model::RepoState;
use gpui::{App, WeakEntity, WindowId};

#[derive(Clone)]
pub(in crate::view) struct FocusChip {
    pub(in crate::view) label: String,
    focus: HistoryFocus,
    target: Target,
}

impl FocusChip {
    pub(in crate::view) fn tooltip(&self) -> String {
        let reference = self.focus.ref_name().unwrap_or_else(|| self.label.clone());
        crate::i18n::format!(
            "Remove {reference} from the history filter",
            "从日志筛选中移除 {reference}"
        )
    }
}

pub(in crate::view) fn range_label(repo: &RepoState) -> String {
    if model::range(repo) == model::Range::Selected {
        crate::i18n::format!(
            "{} selected",
            "已选 {} 项",
            repo.history_state.history_focus.len()
        )
    } else {
        super::label(repo)
    }
}

pub(in crate::view) fn selected_chips(
    repo: &RepoState,
    window: WindowId,
    app: &App,
) -> Vec<FocusChip> {
    if model::range(repo) != model::Range::Selected {
        return Vec::new();
    }
    let target = Target::capture(repo, window, app);
    if repo.history_state.workspace_history_owner != target.owner() {
        return Vec::new();
    }
    repo.history_state
        .history_focus
        .iter()
        .take(2)
        .map(|focus| FocusChip {
            label: focus.label(),
            focus: focus.clone(),
            target: target.clone(),
        })
        .collect()
}

pub(in crate::view) fn remove_chip(root: WeakEntity<GitCometView>, chip: FocusChip, app: &mut App) {
    app.defer(move |app| {
        let _ = root.update(app, |root, cx| {
            if root.window_handle.window_id() != chip.target.window
                || root.workspace_id != chip.target.workspace
                || root.active_repo_id() != Some(chip.target.repo)
            {
                return;
            }
            let state = root.store.snapshot();
            if state.active_repo != Some(chip.target.repo) {
                return;
            }
            let Some(repo) = chip.target.repository(&state, cx) else {
                return;
            };
            let history = &repo.history_state;
            if !history.history_focus.contains(&chip.focus) {
                return;
            }
            let focus = HistoryFocusSet::from_iter(
                history
                    .history_focus
                    .iter()
                    .filter(|focus| *focus != &chip.focus)
                    .cloned(),
            );
            root.store.dispatch(HistoryFilterMsg::SetView {
                repo_id: repo.id,
                lifetime: repo.lifetime(),
                owner: history.workspace_history_owner,
                view: WorkspaceHistoryView::new(
                    history.history_scope,
                    focus,
                    history.history_author_filter.clone(),
                ),
            });
        });
    });
}
