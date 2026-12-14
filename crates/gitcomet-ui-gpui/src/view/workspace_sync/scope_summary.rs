//! The visible review scope is derived from the same rows the queue executes.
use super::{Outcome, WorkspaceSyncView};
use crate::{i18n, theme::AppTheme};
use gpui::{AnyElement, App, div, prelude::*};

#[derive(Default, Debug, Eq, PartialEq)]
pub(super) struct ScopeSummary {
    pub(super) total: usize,
    pub(super) selected: usize,
    pub(super) ready: usize,
    pub(super) unavailable: usize,
    pub(super) pending: usize,
    pub(super) completed: usize,
}

impl WorkspaceSyncView {
    pub(super) fn scope_summary(&self) -> ScopeSummary {
        let mut summary = ScopeSummary {
            total: self.rows.len(),
            ..Default::default()
        };
        for row in &self.rows {
            summary.selected += usize::from(row.selected);
            summary.completed += usize::from(row.outcome == Outcome::Succeeded);
            if self.scanning {
                summary.pending += 1;
            } else if row.outcome != Outcome::Succeeded
                && (Self::review_error(row, self.mode).is_some()
                    || matches!(row.outcome, Outcome::Failed(_) | Outcome::Cancelled))
            {
                summary.unavailable += 1;
            } else if row.selected && row.outcome == Outcome::Ready {
                summary.ready += 1;
            }
        }
        summary
    }

    pub(super) fn sync_workspace_name(&self, cx: &App) -> String {
        match self.workspace_id {
            Some(id) => crate::workspaces::workspace(cx, id)
                .map(|space| space.display_name())
                .unwrap_or_else(|| {
                    i18n::format!("Workspace no longer available", "工作空间已不可用")
                }),
            None => i18n::format!("Current project collection", "当前项目集合"),
        }
    }

    pub(super) fn scope_heading(&self, theme: AppTheme, cx: &App) -> AnyElement {
        let scope = self.scope_summary();
        let name = self.sync_workspace_name(cx);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .debug_selector(|| "workspace_sync_workspace_name".to_owned())
                    .text_size(theme.design_text(22.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(i18n::format!(
                        "Workspace sync · {name}",
                        "工作空间同步 · {name}"
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .text_size(theme.design_text(14.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(
                        div()
                            .debug_selector(|| "workspace_sync_scope_mode".to_owned())
                            .child(match self.mode {
                                super::SyncMode::Update => {
                                    i18n::format!("Mode: update", "当前模式：更新")
                                }
                                super::SyncMode::Push => {
                                    i18n::format!("Mode: push", "当前模式：推送")
                                }
                            }),
                    )
                    .child(
                        div()
                            .debug_selector(move || {
                                format!("workspace_sync_selected_count_{}", scope.selected)
                            })
                            .child(i18n::format!(
                                "Selected: {selected} / {total}",
                                "已勾选：{selected} / 共 {total} 个项目",
                                selected = scope.selected,
                                total = scope.total
                            )),
                    )
                    .child(
                        div()
                            .debug_selector(move || {
                                format!("workspace_sync_unavailable_count_{}", scope.unavailable)
                            })
                            .child(i18n::format!(
                                "Unavailable: {count}",
                                "暂不可操作：{count}",
                                count = scope.unavailable
                            )),
                    )
                    .when(scope.pending > 0, |line| {
                        line.child(i18n::format!(
                            "Checking: {count}",
                            "待检查：{count}",
                            count = scope.pending
                        ))
                    }),
            )
            .into_any_element()
    }
}
