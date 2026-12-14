//! Checkbox-scoped actions share the same guarded plans as the file menu.
use super::{FileKey, WorkspaceChangesView, components, revert};
use crate::{theme::AppTheme, view::GitCometTooltipExt as _};
use gitcomet_state::store::WorkspaceIndexOperation;
use gpui::{AnyElement, div, prelude::*};

impl WorkspaceChangesView {
    pub(super) fn checked_scope_ready(&self, scope: &[FileKey]) -> bool {
        !self.ui_state.commit_staged
            && !self.scanning
            && !self.committing
            && !scope.is_empty()
            && self.scope_is_fresh(scope)
    }

    pub(super) fn checked_index_available(
        &self,
        scope: &[FileKey],
        operation: WorkspaceIndexOperation,
    ) -> bool {
        self.checked_scope_ready(scope) && !self.index_plans(scope, operation).is_empty()
    }

    fn checked_scope_help(&self) -> String {
        if self.ui_state.commit_staged {
            crate::i18n::format!(
                "Switch to Selected files mode to use checked-file actions. For highlighted files, use the context menu or the row's +/− button.",
                "请切换到“勾选文件”模式后使用这些操作；操作高亮文件请使用右键菜单或行尾 +/− 按钮。"
            )
        } else {
            crate::i18n::format!(
                "Applies only to checked files, independently of highlighted rows. Each action skips files without matching changes.",
                "仅操作勾选文件，与高亮行独立；各操作会跳过没有对应更改的文件。"
            )
        }
    }

    pub(in crate::view) fn toolbar(&mut self, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = crate::ui_scale::UiScale::current(cx);
        let scope: Vec<_> = self.selected.iter().cloned().collect();
        let disabled = !self.checked_scope_ready(&scope);
        let scope_help = self.checked_scope_help();
        div()
            .id("workspace_changes_toolbar")
            .overflow_x_scroll()
            .flex_none()
            .h(scale.px(64.0))
            .px(scale.px(20.0))
            .flex()
            .items_center()
            .gap(scale.px(12.0))
            .bg(theme.colors.surface.canvas)
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .text_size(theme.design_text(16.0))
            .child(format!(
                "{}：{}",
                crate::i18n::format!("Checked files", "勾选文件"),
                self.selected.len()
            ))
            .child(
                components::Button::new("workspace_refresh", crate::i18n::tr("Refresh"))
                    .style(components::ButtonStyle::Subtle)
                    .start_slot(if self.scanning && self.refresh_state.manual {
                        components::ButtonSlot::spinner(
                            "workspace_refresh_spinner",
                            theme.colors.foreground.secondary,
                            scale.px(16.0),
                        )
                    } else {
                        components::ButtonSlot::custom(move |_| {
                            super::super::icons::svg_icon(
                                "icons/refresh.svg",
                                theme.colors.foreground.secondary,
                                scale.px(16.0),
                            )
                        })
                    })
                    .disabled(self.committing || (self.scanning && self.refresh_state.manual))
                    .on_click(theme, cx, |this, _, _, cx| this.refresh_from_user(cx)),
            )
            .children(
                [
                    (
                        "workspace_toolbar_stage",
                        crate::i18n::format!("Stage checked files", "暂存勾选文件"),
                        WorkspaceIndexOperation::Stage,
                    ),
                    (
                        "workspace_toolbar_unstage",
                        crate::i18n::format!("Unstage checked files", "撤销暂存勾选文件"),
                        WorkspaceIndexOperation::Unstage,
                    ),
                ]
                .into_iter()
                .map(|(id, label, operation)| {
                    components::Button::new(id, label)
                        .style(components::ButtonStyle::Subtle)
                        .disabled(!self.checked_index_available(&scope, operation))
                        .on_click(theme, cx, move |this, _, _, cx| {
                            let scope: Vec<_> = this.selected.iter().cloned().collect();
                            if this.checked_index_available(&scope, operation) {
                                let mut plans = this.index_plans(&scope, operation);
                                this.bind_submission_projects(&mut plans, cx);
                                this.update_index(plans, operation, cx);
                            }
                        })
                        .gitcomet_tooltip(theme, scope_help.clone().into())
                        .into_any_element()
                }),
            )
            .child(
                components::Button::new(
                    "workspace_toolbar_revert",
                    crate::i18n::format!("Revert checked files…", "回退勾选文件…"),
                )
                .style(components::ButtonStyle::Subtle)
                .disabled(disabled)
                .on_click(theme, cx, |this, _, _, cx| {
                    let scope: Vec<_> = this.selected.iter().cloned().collect();
                    if !this.checked_scope_ready(&scope) {
                        return;
                    }
                    match this.revert_plans(&scope, cx) {
                        Ok(plans) => this.open_revert(plans, cx),
                        Err(error) => this.revert_notice(revert::error_text(&error), cx),
                    }
                })
                .gitcomet_tooltip(theme, scope_help.into()),
            )
            .into_any_element()
    }
}
