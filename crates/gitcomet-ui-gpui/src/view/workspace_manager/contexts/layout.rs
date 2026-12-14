use super::super::{WorkspaceManagerView, components};
use crate::{theme::AppTheme, ui_scale::UiScale};
use gpui::{AnyElement, div, prelude::*};

impl WorkspaceManagerView {
    pub(in crate::view::workspace_manager) fn context_section(
        &self,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        div()
            .id("workspace_context_section")
            .debug_selector(|| "workspace_context_section".into())
            .w_full()
            .min_w(scale.px(0.0))
            .flex()
            .flex_col()
            .gap_3()
            .p(scale.px(16.0))
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .rounded(scale.px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child("工作空间上下文"))
                    .child(
                        div()
                            .text_color(theme.colors.foreground.secondary)
                            .text_size(scale.design_text(14.0))
                            .child("自动保存"),
                    )
                    .child(
                        components::Button::new("workspace_context_new", "新建文本")
                            .style(components::ButtonStyle::Filled)
                            .disabled(self.current(cx).is_none())
                            .on_click(theme, cx, |this, _, window, cx| {
                                this.create_context(window, cx)
                            }),
                    ),
            )
            .child(
                div()
                    .text_color(theme.colors.foreground.secondary)
                    .text_size(scale.design_text(14.0))
                    .child("自由填写名称和内容，AI 读取所选工作空间时可使用这些文本。"),
            )
            .child(super::super::persistence::workspace_save_feedback(cx))
            .child(
                div()
                    .flex()
                    .gap(scale.px(16.0))
                    .min_w(scale.px(0.0))
                    .child(self.context_list(theme, cx))
                    .child(self.context_editor(theme, cx)),
            )
            .child(self.context_feedback(theme, cx))
            .into_any_element()
    }

    fn context_list(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        let texts = self
            .current(cx)
            .map(|space| space.contexts)
            .unwrap_or_default();
        div()
            .id("workspace_context_list")
            .w(scale.px(210.0))
            .flex_none()
            .max_h(scale.px(320.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .when(texts.is_empty(), |list| {
                list.child(
                    div()
                        .text_color(theme.colors.foreground.secondary)
                        .child("暂无上下文"),
                )
            })
            .children(texts.into_iter().enumerate().map(|(index, text)| {
                let selected = self
                    .contexts
                    .expected
                    .as_ref()
                    .is_some_and(|selected| selected.id == text.id);
                components::Button::new(format!("workspace_context_row_{index}"), text.name.clone())
                    .style(components::ButtonStyle::Subtle)
                    .selected(selected)
                    .truncate_label()
                    .on_click(theme, cx, move |this, _, _, cx| {
                        this.select_context(&text, cx)
                    })
                    .w_full()
                    .justify_start()
            }))
            .into_any_element()
    }

    fn context_editor(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        div()
            .flex_1()
            .min_w(scale.px(0.0))
            .flex()
            .flex_col()
            .gap_2()
            .when(self.contexts.expected.is_none(), |editor| {
                editor.child(
                    div()
                        .text_color(theme.colors.foreground.secondary)
                        .child("新建或选择一条文本"),
                )
            })
            .when(self.contexts.expected.is_some(), |editor| {
                editor
                    .child(div().child("名称"))
                    .child(
                        div()
                            .debug_selector(|| "workspace_context_name".into())
                            .child(self.contexts.name.clone()),
                    )
                    .child(div().child("内容"))
                    .child(
                        div()
                            .debug_selector(|| "workspace_context_body".into())
                            .child(self.contexts.content.clone()),
                    )
                    .child(
                        components::Button::new("workspace_context_delete", "删除文本")
                            .style(components::ButtonStyle::Outlined)
                            .on_click(theme, cx, |this, _, _, cx| {
                                this.contexts.deleting = this.contexts.expected.clone();
                                cx.notify();
                            }),
                    )
            })
            .into_any_element()
    }

    fn context_feedback(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when_some(self.contexts.deleting.as_ref(), |body, text| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(format!("删除“{}”？", text.name))
                        .child(
                            components::Button::new("workspace_context_confirm_delete", "确认删除")
                                .style(components::ButtonStyle::Filled)
                                .on_click(theme, cx, |this, _, _, cx| this.delete_context(cx)),
                        )
                        .child(
                            components::Button::new("workspace_context_cancel_delete", "取消")
                                .style(components::ButtonStyle::Subtle)
                                .on_click(theme, cx, |this, _, _, cx| {
                                    this.contexts.deleting = None;
                                    cx.notify();
                                }),
                        ),
                )
            })
            .when_some(self.contexts.notice.as_ref(), |body, notice| {
                body.child(div().child(notice.clone())).child(
                    components::Button::new("workspace_context_reload", "重新载入已保存文本")
                        .style(components::ButtonStyle::Subtle)
                        .on_click(theme, cx, |this, _, _, cx| {
                            let space = this.current(cx);
                            let selected = this.contexts.expected.as_ref().map(|text| text.id);
                            let text = space
                                .as_ref()
                                .and_then(|space| {
                                    space.contexts.iter().find(|text| Some(text.id) == selected)
                                })
                                .cloned();
                            this.load_context(space.map(|space| space.id), text, cx);
                            cx.notify();
                        }),
                )
            })
            .into_any_element()
    }
}
