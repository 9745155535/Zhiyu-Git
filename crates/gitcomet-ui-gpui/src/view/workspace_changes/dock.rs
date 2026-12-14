//! A fixed commit dock; only the message and expanded help may scroll.
use super::{WorkspaceChangesView, components};
use crate::kit::interaction::ControlInteractionExt as _;
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gpui::{AnyElement, div, prelude::*};

impl WorkspaceChangesView {
    pub(super) fn submission_controls(
        &self,
        theme: AppTheme,
        can_submit: bool,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let extra = if self.commit_help_open { 80.0 } else { 0.0 }
            + if self.failed.is_empty() { 0.0 } else { 44.0 };
        let font_growth = (scale.design_text(22.0) - scale.px(22.0)).max(gpui::px(0.0));
        div()
            .id("workspace_submission_controls")
            .debug_selector(|| "workspace_submission_controls".into())
            .h(scale.px(260.0 + extra) + font_growth * 2.5)
            .max_h(gpui::relative(0.7))
            .min_h(gpui::px(0.0))
            .flex_none()
            .border_t_1()
            .border_color(theme.colors.stroke.default)
            .px(scale.px(20.0))
            .pt(scale.px(20.0))
            .pb(scale.px(16.0))
            .flex()
            .flex_col()
            .gap(scale.px(10.0))
            .child(self.commit_dock_header(theme, scale, cx))
            .child(self.commit_message_viewport(theme, scale, cx))
            .when(self.commit_help_open, |dock| {
                dock.child(
                    div()
                        .id("workspace_commit_help")
                        .max_h(scale.px(70.0))
                        .flex_none()
                        .overflow_y_scroll()
                        .text_size(scale.design_text(14.0))
                        .text_color(theme.colors.foreground.secondary)
                        .child(self.commit_mode_help()),
                )
            })
            .child(self.commit_dock_footer(theme, scale, can_submit, cx))
            .into_any_element()
    }

    fn commit_message_viewport(
        &self,
        theme: AppTheme,
        scale: UiScale,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let view = cx.entity();
        div()
            .id("workspace_commit_message_viewport")
            .debug_selector(|| "workspace_commit_message_viewport".into())
            .h(scale.px(104.0))
            .min_h(gpui::px(0.0))
            .p(scale.px(8.0))
            .border_1()
            .border_color(theme.colors.stroke.default)
            .rounded(scale.px(6.0))
            .overflow_hidden()
            .on_activate(
                false,
                components::ControlActivation::Composite,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.message.read(cx).focus_handle(), cx)
                }),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .min_h(gpui::px(0.0))
                    .child(
                        gpui::canvas(
                            move |bounds, _, cx| {
                                view.update(cx, |this, cx| {
                                    let height =
                                        scale.design_units_from_pixels(bounds.size.height).max(1.0);
                                    if (height - this.message_viewport_height).abs() > 0.5 {
                                        this.message_viewport_height = height;
                                        let scroll = this.message_scroll.clone();
                                        this.message.update(cx, |input, cx| {
                                            input.set_scrollable(scroll, height, cx)
                                        });
                                    }
                                    this.message.update(cx, |input, cx| {
                                        input.set_line_height(Some(scale.design_text(22.0)), cx)
                                    });
                                });
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(self.message.clone()),
            )
            .into_any_element()
    }

    fn commit_dock_header(
        &self,
        theme: AppTheme,
        scale: UiScale,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(scale.px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w(gpui::px(0.0))
                    .truncate()
                    .text_size(scale.design_text(22.0))
                    .line_height(scale.design_text(28.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::i18n::format!("Commit", "提交说明")),
            )
            .children(
                [
                    (
                        false,
                        "workspace_commit_mode_files",
                        crate::i18n::format!("Selected files", "勾选文件"),
                    ),
                    (
                        true,
                        "workspace_commit_mode_staged",
                        crate::i18n::format!("Staged", "已暂存"),
                    ),
                ]
                .into_iter()
                .map(|(staged, id, label)| {
                    components::Button::new(id, label)
                        .style(components::ButtonStyle::Subtle)
                        .selected(self.ui_state.commit_staged == staged)
                        .disabled(self.committing)
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.set_commit_mode(staged, cx)
                        })
                        .h(scale.px(28.0))
                        .px(scale.px(7.0))
                        .text_size(scale.design_text(13.0))
                }),
            )
            .child(
                components::Button::new("workspace_commit_help_toggle", "?")
                    .style(components::ButtonStyle::Subtle)
                    .selected(self.commit_help_open)
                    .on_click(theme, cx, |this, _, _, cx| {
                        this.commit_help_open = !this.commit_help_open;
                        cx.notify();
                    })
                    .size(scale.px(26.0))
                    .gitcomet_tooltip(
                        theme,
                        crate::i18n::format!("Explain commit scope", "说明提交范围").into(),
                    ),
            )
            .into_any_element()
    }

    fn commit_dock_footer(
        &self,
        theme: AppTheme,
        scale: UiScale,
        can_submit: bool,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        div()
            .id("workspace_commit_footer")
            .debug_selector(|| "workspace_commit_footer".into())
            .mt_auto()
            .flex_none()
            .flex()
            .flex_col()
            .gap(scale.px(10.0))
            .child(
                div()
                    .id("workspace_commit_scope_summary")
                    .text_size(scale.design_text(16.0))
                    .line_height(scale.design_text(20.0))
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(self.commit_scope_summary())
                    .gitcomet_tooltip(theme, self.commit_mode_help().into()),
            )
            .child(
                components::Button::new(
                    "workspace_commit",
                    crate::i18n::tr(if self.committing {
                        "Committing…"
                    } else if self.ui_state.commit_staged {
                        "Commit all staged content"
                    } else {
                        "Commit selected files"
                    }),
                )
                .style(components::ButtonStyle::Filled)
                .disabled(!can_submit || !self.has_commit_content())
                .on_click(theme, cx, |this, _, _, cx| this.submit(false, cx))
                .w_full()
                .h(scale.px(40.0))
                .text_size(scale.design_text(18.0))
                .gitcomet_tooltip(theme, self.commit_action_hint(cx).into()),
            )
            .when(!self.failed.is_empty(), |footer| {
                footer.child(
                    components::Button::new(
                        "workspace_retry_failed",
                        crate::i18n::tr("Retry failed repositories"),
                    )
                    .disabled(!can_submit)
                    .on_click(theme, cx, |this, _, _, cx| this.submit(true, cx)),
                )
            })
            .into_any_element()
    }

    pub(super) fn commit_mode_help(&self) -> String {
        if self.ui_state.commit_staged {
            crate::i18n::format!(
                "Commits only staged content in the listed projects. Unstaged edits stay in the working directory; checkboxes do not apply.",
                "仅提交这些项目的已暂存内容。未暂存更改保留在工作目录；文件勾选不参与此模式。"
            )
        } else {
            crate::i18n::format!(
                "Commits all local changes in the checked files, including their unstaged changes. Each repository creates its own commit; other staged files are preserved.",
                "提交勾选文件的全部本地更改，包含这些文件的未暂存部分。各项目分别提交，其他已暂存文件保持原样。"
            )
        }
    }
}
