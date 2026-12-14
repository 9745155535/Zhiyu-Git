use super::{Detail, WorkspaceAi, components};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gitcomet_state::session::{WorkspaceProjectUsage, workspace_ai_context::EntryKind};
use gpui::{AnyElement, Render, Window, div, prelude::*};

impl Render for WorkspaceAi {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        div().id("workspace_ai_content").debug_selector(|| "workspace_ai_dialog".into())
            .size_full().min_w(scale.px(0.0)).min_h(scale.px(0.0))
            .flex().flex_col().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.primary)
            .bg(theme.colors.surface.canvas)
            .child(div().id("workspace_ai_scroll_body").flex_1().min_h(scale.px(0.0)).overflow_y_scroll()
                .p(scale.px(24.0)).flex().flex_col().gap(scale.px(20.0))
                .child(div().text_size(theme.design_text(18.0)).text_color(theme.colors.foreground.secondary)
                    .child("让 AI 从它打开的目录定位所选工作空间。先核对实际路径，再复制上下文或预览导出入口。"))
                .child(self.skill_controls(theme, cx))
                .child(self.kind_controls(theme, cx))
                .child(self.space_controls(theme, cx))
                .child(div().flex().flex_wrap().gap(scale.px(12.0))
                    .child(components::Button::new("workspace_ai_choose_entry", "选择入口目录并预览…")
                        .style(components::ButtonStyle::Filled).disabled(self.busy || self.selected.is_empty())
                        .on_click(theme, cx, |this, _, window, cx| this.choose_entry(window, cx)))
                    .child(components::Button::new("workspace_ai_refresh_preview", "重新预览")
                        .style(components::ButtonStyle::Outlined).disabled(self.busy || self.entry.is_none() || self.selected.is_empty())
                        .on_click(theme, cx, |this, _, _, cx| this.prepare(cx))))
                .when_some(self.entry.as_ref(), |body, entry| body.child(div().p(scale.px(12.0)).rounded(scale.px(6.0))
                    .border_1().border_color(theme.colors.stroke.default).child(format!("AI 打开的入口：{}", entry.display()))))
                .when(self.busy, |body| body.child(div().text_color(theme.colors.foreground.secondary).child("正在核对目录或写入已确认的文件…")))
                .when_some(self.preview.as_ref(), |body, preview| body
                    .child(self.mapping_preview(preview, theme, scale))
                    .child(self.file_review(preview, theme, cx)))
                .when_some(self.notice.clone(), |body, notice| body.child(div().id("workspace_ai_notice").child(notice)))
                .child(div().p(scale.px(12.0)).rounded(scale.px(6.0)).bg(theme.colors.surface.panel).text_color(theme.colors.foreground.secondary)
                    .child("AI 不一定自动读取专用文件。请复制 AI 上下文，或要求 AI 读取 .zhiyu/workspaces/zhiyu-ai-workspaces.md；需有实际目录权限。创建副本后自动更新同一入口下的多空间索引；其他配置变更可重新导出，不会自动切分支或切数据库/运行环境。")))
            .child(div().flex_none().p(scale.px(24.0)).border_t_1().border_color(theme.colors.stroke.subtle)
                .child(self.action_controls(theme, cx)))
    }
}

impl WorkspaceAi {
    fn action_controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        div()
            .flex()
            .flex_col()
            .gap(scale.px(12.0))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(scale.px(12.0))
                    .child(
                        components::Button::new("workspace_ai_close", "关闭")
                            .style(components::ButtonStyle::Outlined)
                            .on_click(theme, cx, |this, _, _, cx| this.close(cx)),
                    )
                    .child(
                        components::Button::new("workspace_ai_copy", "复制 AI 上下文")
                            .style(components::ButtonStyle::Outlined)
                            .disabled(self.busy || self.preview.is_none())
                            .on_click(theme, cx, |this, _, _, cx| this.copy_context(cx)),
                    ),
            )
            .child(
                components::Button::new("workspace_ai_export_confirm", "确认导出预览的两个文件")
                    .style(components::ButtonStyle::Filled)
                    .disabled(self.busy || self.preview.is_none())
                    .on_click(theme, cx, |this, _, _, cx| this.export_reviewed(cx))
                    .w_full(),
            )
            .into_any_element()
    }
}

impl WorkspaceAi {
    fn kind_controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().child("AI 通常打开哪一级目录？"))
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        (
                            EntryKind::ParentDirectory,
                            "workspace_ai_kind_parent",
                            "多项目父目录",
                        ),
                        (
                            EntryKind::SingleProject,
                            "workspace_ai_kind_single",
                            "单项目目录",
                        ),
                    ]
                    .into_iter()
                    .map(|(kind, id, label)| {
                        components::Button::new(id, label)
                            .style(if self.kind == kind {
                                components::ButtonStyle::Filled
                            } else {
                                components::ButtonStyle::Outlined
                            })
                            .disabled(self.busy)
                            .on_click(theme, cx, move |this, _, _, cx| {
                                if this.kind == kind {
                                    return;
                                }
                                this.invalidate();
                                this.kind = kind;
                                cx.notify();
                            })
                    }),
                ),
            )
            .child(div().text_color(theme.colors.foreground.secondary).child(
                if self.kind == EntryKind::ParentDirectory {
                    "父目录入口列出所选空间的完整项目清单，实际项目也可以位于其他目录。"
                } else {
                    "单项目入口仅列出来源或实际工作目录匹配的项目，不代表完整空间。"
                },
            ))
            .into_any_element()
    }

    fn space_controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        let spaces = crate::workspaces::workspaces(cx);
        let native: Vec<_> = spaces
            .iter()
            .filter(|space| space.projects.is_some())
            .collect();
        let all =
            !native.is_empty() && native.iter().all(|space| self.selected.contains(&space.id));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child("包含哪些工作空间？")
                    .child(
                        components::Button::new(
                            "workspace_ai_select_all",
                            if all { "取消全选" } else { "全选" },
                        )
                        .style(components::ButtonStyle::Subtle)
                        .disabled(self.busy || native.is_empty())
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.invalidate();
                            this.selected = if all {
                                vec![]
                            } else {
                                crate::workspaces::workspaces(cx)
                                    .into_iter()
                                    .filter(|space| space.projects.is_some())
                                    .map(|space| space.id)
                                    .collect()
                            };
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("workspace_ai_spaces")
                    .max_h(scale.px(140.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(native.iter().enumerate().map(|(index, space)| {
                        let id = space.id;
                        let selected = self.selected.contains(&id);
                        components::Button::new(
                            format!("workspace_ai_space_{index}"),
                            space.display_name(),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .truncate_label()
                        .disabled(self.busy)
                        .start_slot(components::ButtonSlot::custom(move |disabled| {
                            components::selection_mark(
                                theme,
                                scale,
                                if selected {
                                    components::SelectionMark::Checked
                                } else {
                                    components::SelectionMark::Unchecked
                                },
                                disabled,
                            )
                        }))
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.invalidate();
                            if this.selected.contains(&id) {
                                this.selected.retain(|current| *current != id);
                            } else {
                                this.selected.push(id);
                            }
                            cx.notify();
                        })
                        .w_full()
                        .justify_start()
                        .gitcomet_tooltip(theme, format!("工作空间 ID：{id}").into())
                    })),
            )
            .when(native.is_empty(), |body| {
                body.child(div().child("没有原生工作空间。请先创建或导入工作空间。"))
            })
            .when(native.len() != spaces.len(), |body| {
                body.child(div().text_color(theme.colors.foreground.secondary).child(
                    "历史仓库会话缺少稳定项目清单，未包含在这里；先保存为原生工作空间即可使用。",
                ))
            })
            .into_any_element()
    }

    fn mapping_preview(
        &self,
        preview: &super::io::Preview,
        theme: AppTheme,
        scale: UiScale,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .border_t_1()
            .border_color(theme.colors.stroke.subtle)
            .pt(scale.px(20.0))
            .child(
                div().child(if preview.bundle.index.target_selection_required {
                    "映射预览：多个空间或部分匹配，本次让 AI 操作时仍需明确目标空间和项目。"
                } else {
                    "映射预览：已选空间，本次让 AI 操作时仍需明确目标项目。"
                }),
            )
            .child(
                div()
                    .id("workspace_ai_mappings")
                    .max_h(scale.px(180.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(preview.bundle.index.workspaces.iter().map(|space| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().child(format!(
                                "{} · {} 个项目{}",
                                space.name,
                                space.projects.len(),
                                if space.partial {
                                    "（部分映射）"
                                } else {
                                    ""
                                }
                            )))
                            .children(space.projects.iter().map(|project| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().child(format!(
                                        "{} · {}",
                                        project.name,
                                        match project.usage {
                                            WorkspaceProjectUsage::Original =>
                                                "使用原目录（可能共享状态）",
                                            WorkspaceProjectUsage::Independent => "独立副本",
                                        }
                                    )))
                                    .child(
                                        div().text_color(theme.colors.foreground.secondary).child(
                                            format!("来源目录：{}", project.source.display()),
                                        ),
                                    )
                                    .child(div().child(format!(
                                        "实际工作目录：{}",
                                        project.workdir.display()
                                    )))
                            }))
                    })),
            )
            .when(!preview.warnings.is_empty(), |body| {
                body.child(
                    div()
                        .id("workspace_ai_warnings")
                        .max_h(scale.px(100.0))
                        .overflow_y_scroll()
                        .text_color(theme.colors.foreground.secondary)
                        .children(
                            preview
                                .warnings
                                .iter()
                                .map(|warning| div().child(warning.clone())),
                        ),
                )
            })
            .into_any_element()
    }

    fn file_review(
        &self,
        preview: &super::io::Preview,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let text = match self.detail {
            Detail::IndexBefore => preview
                .index_before_text()
                .ok()
                .flatten()
                .unwrap_or("文件不存在，将新建。"),
            Detail::IndexAfter => {
                std::str::from_utf8(&preview.bundle.json).unwrap_or("索引无法预览，请重新生成。")
            }
            Detail::GuideBefore => preview
                .guide
                .before
                .as_deref()
                .unwrap_or("文件不存在，将新建。"),
            Detail::GuideAfter => &preview.guide.after,
        }
        .to_owned();
        div().flex().flex_col().gap_1().border_t_1().border_color(theme.colors.stroke.subtle).pt(scale.px(20.0))
            .child(div().child("确认后仅写入以下两个专用文件，不修改 AGENTS.md 或 AGENTS.override.md；同名外部文件不会覆盖："))
            .child(div().child(preview.index_path().display().to_string()))
            .child(div().child(preview.guide_path().display().to_string()))
            .child(div().flex().flex_wrap().gap_1().children([
                (Detail::IndexBefore, "workspace_ai_index_before", "索引原文"),
                (Detail::IndexAfter, "workspace_ai_index_after", "索引将写内容"),
                (Detail::GuideBefore, "workspace_ai_guide_before", "说明原文"),
                (Detail::GuideAfter, "workspace_ai_guide_after", "说明将写内容"),
            ].into_iter().map(|(detail, id, label)| components::Button::new(id, label)
                .style(if self.detail == detail { components::ButtonStyle::Outlined } else { components::ButtonStyle::Subtle })
                .on_click(theme, cx, move |this, _, _, cx| { this.detail = detail; cx.notify(); }))))
            .child(div().id("workspace_ai_file_text").debug_selector(|| "workspace_ai_file_text".into()).max_h(scale.px(180.0)).overflow_y_scroll()
                .p_2().border_1().border_color(theme.colors.stroke.subtle).child(text))
            .child(div().text_color(theme.colors.foreground.secondary)
                .child("写入前会重读原文并核对入口目录；外部修改会阻止覆盖。两文件并非跨文件事务，中途失败会列出已写与未完成结果。"))
            .into_any_element()
    }
}
