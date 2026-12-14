use super::{Operation, WorkspaceImport, components};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gpui::{AnyElement, Render, Window, div, prelude::*, uniform_list};

fn candidate_row_height(scale: UiScale) -> gpui::Pixels {
    (components::control_height(scale) + scale.design_text(16.0) * 4.5 + scale.px(36.0))
        .max(scale.px(124.0))
        + scale.px(12.0)
}

impl Render for WorkspaceImport {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let height = (window.viewport_size().height - scale.px(500.0))
            .clamp(scale.px(160.0), scale.px(430.0))
            .min(candidate_row_height(scale) * self.entries.len().max(1) as f32);
        let chosen = self
            .entries
            .iter()
            .filter(|entry| entry.selected && entry.status.selectable())
            .count();
        div().id("workspace_import_content").debug_selector(|| "workspace_import_dialog".into())
            .size_full().min_w(scale.px(0.0)).min_h(scale.px(0.0))
            .flex().flex_col().text_color(theme.colors.foreground.primary).text_size(theme.design_text(16.0))
            .bg(theme.colors.surface.canvas)
            .child(div().id("workspace_import_scroll_body").debug_selector(|| "workspace_import_scroll_body".into()).flex_1().min_h(scale.px(0.0)).overflow_y_scroll()
                .p(scale.px(24.0)).flex().flex_col().gap(scale.px(16.0))
                .child(div().text_size(theme.design_text(18.0)).text_color(theme.colors.foreground.secondary)
                    .child(crate::i18n::format!("Choose a parent folder, then review the discovered workspace groups.", "选择父目录，发现并导入多个工作空间。")))
                .child(div().id("workspace_import_parent_path").min_w(scale.px(0.0)).p(scale.px(12.0))
                    .rounded(scale.px(6.0)).border_1().border_color(theme.colors.stroke.default).truncate()
                    .child(self.parent.display().to_string()).gitcomet_tooltip(theme, self.parent.display().to_string().into()))
                .child(self.scan_controls(theme, cx))
                .when_some(self.operation, |body, operation| body.child(div().text_color(theme.colors.foreground.secondary).child(match operation {
                    Operation::Scan => crate::i18n::format!("Scanning saved workspace manifests…", "正在扫描已有工作空间清单…"),
                    Operation::Import => crate::i18n::format!("Reading and importing selected workspaces…", "正在核对并导入所选工作空间…"),
                    Operation::Export => crate::i18n::format!("Writing the reviewed manifest…", "正在写入已确认的清单…"),
                })))
                .when(self.entries.is_empty() && self.operation.is_none(), |body| body.child(div().p(scale.px(16.0))
                    .rounded(scale.px(8.0)).bg(theme.colors.surface.panel).child(crate::i18n::format!(
                    "No saved workspace manifest was found. Use Scan parent folder in workspace management to create a workspace from Git projects, or export a workspace manifest first.",
                    "没有发现已有工作空间清单。可在工作空间管理中扫描父目录，从 Git 项目新建空间；或先导出已有空间清单。"))))
                .child(div().text_size(theme.design_text(20.0)).child(crate::i18n::format!("Found {} workspaces", "发现 {} 个工作空间", self.entries.len())))
                .child(uniform_list("workspace_import_candidates", self.entries.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx|
                    range.map(|index| this.candidate_row(index, cx)).collect::<Vec<_>>()))
                    .track_scroll(&self.scroll).h(height).flex_none().w_full())
                .when_some(self.detail, |body, index| body.child(self.project_details(index, cx)))
                .when(!self.issues.is_empty(), |body| body.child(div().id("workspace_import_issues").debug_selector(|| "workspace_import_issues".into())
                    .max_h(scale.px(140.0)).overflow_y_scroll().p(scale.px(12.0)).rounded(scale.px(6.0)).bg(theme.colors.surface.panel)
                    .text_color(theme.colors.foreground.secondary).children(self.issues.iter().map(|issue| div().child(crate::i18n::format!("Manifest not imported: {issue}", "未导入的清单：{issue}"))))))
                .when_some(self.notice.clone(), |body, message| body.child(div().debug_selector(|| "workspace_import_notice".into()).child(message)))
                .when_some(crate::workspaces::workspace_save_error(cx), |body, error| body.child(div().flex().flex_col().gap_2()
                    .child(div().id("workspace_import_save_error").text_color(theme.colors.status.danger.foreground).child(crate::i18n::format!("Workspace settings are not saved. Check folder access and retry.", "工作空间设置尚未保存，请检查目录权限后重试。"))
                        .gitcomet_tooltip(theme, error.into()))
                    .child(components::Button::new("workspace_import_retry_save", crate::i18n::format!("Retry save", "重试保存"))
                        .disabled(crate::workspaces::workspace_save_retrying(cx)).on_click(theme, cx, |_, _, _, cx| crate::workspaces::retry_workspace_save(cx)))))
                .child(self.export_review(theme, cx))
                .child(div().text_color(theme.colors.foreground.secondary).child(crate::i18n::format!(
                    "Existing directories and project groups are kept. Import does not copy code or switch branches.",
                    "保留已有项目分组与实际目录；导入不复制代码，也不切换分支。"))))
            .child(div().flex_none().p(scale.px(24.0)).border_t_1().border_color(theme.colors.stroke.subtle)
                .flex().flex_wrap().items_center().gap(scale.px(12.0))
                .child(div().flex_1().text_color(theme.colors.foreground.secondary).child(crate::i18n::format!("{chosen} workspaces selected", "已选择 {chosen} 个工作空间")))
                .child(components::Button::new("workspace_import_close", crate::i18n::tr("Close"))
                    .style(components::ButtonStyle::Outlined).on_click(theme, cx, |this, _, _, cx| this.close(cx)))
                .child(components::Button::new("workspace_import_apply", crate::i18n::format!("Import selected ({chosen})", "导入所选（{chosen}）"))
                    .style(components::ButtonStyle::Filled).disabled(self.operation.is_some() || chosen == 0)
                    .on_click(theme, cx, |this, _, _, cx| this.import_selected(cx))))
    }
}

impl WorkspaceImport {
    fn scan_controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let available = self
            .entries
            .iter()
            .filter(|entry| entry.status.selectable())
            .count();
        let all_selected = available > 0
            && self
                .entries
                .iter()
                .filter(|entry| entry.status.selectable())
                .all(|entry| entry.selected);
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(
                components::Button::new(
                    "workspace_import_choose_parent",
                    crate::i18n::format!("Choose parent folder…", "选择父目录…"),
                )
                .style(components::ButtonStyle::Subtle)
                .disabled(self.operation.is_some())
                .on_click(theme, cx, |this, _, window, cx| {
                    this.choose_parent(window, cx)
                }),
            )
            .child(
                components::Button::new("workspace_import_rescan", crate::i18n::tr("Refresh"))
                    .style(components::ButtonStyle::Subtle)
                    .disabled(self.operation.is_some())
                    .on_click(theme, cx, |this, _, _, cx| this.scan(cx)),
            )
            .child(
                components::Button::new(
                    "workspace_import_select_all",
                    if all_selected {
                        crate::i18n::format!("Clear selection", "取消全选")
                    } else {
                        crate::i18n::format!("Select all available", "全选可导入项")
                    },
                )
                .style(components::ButtonStyle::Subtle)
                .disabled(self.operation.is_some() || available == 0)
                .on_click(theme, cx, |this, _, _, cx| {
                    let all = this
                        .entries
                        .iter()
                        .filter(|entry| entry.status.selectable())
                        .all(|entry| entry.selected);
                    for entry in &mut this.entries {
                        if entry.status.selectable() {
                            entry.selected = !all;
                        }
                    }
                    cx.notify();
                }),
            )
            .when(self.operation.is_some(), |body| {
                body.child(
                    components::Button::new(
                        "workspace_import_cancel_job",
                        crate::i18n::tr("Cancel"),
                    )
                    .style(components::ButtonStyle::Subtle)
                    .disabled(self.cancellation.is_cancelled())
                    .on_click(theme, cx, |this, _, _, cx| {
                        this.cancellation.cancel();
                        cx.notify();
                    }),
                )
            })
            .into_any_element()
    }

    fn candidate_row(&self, index: usize, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let entry = &self.entries[index];
        let selectable = entry.status.selectable() && self.operation.is_none();
        let selected = entry.selected;
        let projects = entry
            .candidate
            .workspace
            .projects
            .as_deref()
            .unwrap_or_default();
        let independent = projects
            .iter()
            .filter(|project| project.uses_independent_copy())
            .count();
        let originals = projects.len() - independent;
        let path = entry.candidate.source_file.display().to_string();
        let mut state = entry.status.label();
        if !entry.candidate.missing_workdirs.is_empty() {
            state.push_str(&crate::i18n::format!(
                " · {} missing directories",
                " · {} 个目录待修复",
                entry.candidate.missing_workdirs.len()
            ));
        }
        let description = format!(
            "{state}\n{}\n{}",
            entry.status.diagnostic().unwrap_or_default(),
            entry.candidate.warnings.join("\n")
        );
        let state_selector = format!("workspace_import_status_{index}_{}", entry.status.key());
        let card_height = candidate_row_height(scale) - scale.px(12.0);
        let card = div()
            .id(("workspace_import_candidate", index))
            .h(card_height)
            .w_full()
            .min_w(scale.px(0.0))
            .p(scale.px(12.0))
            .rounded(scale.px(8.0))
            .border_1()
            .border_color(theme.colors.stroke.default)
            .bg(if selected {
                theme.colors.accent.subtle_background
            } else {
                theme.colors.surface.canvas
            })
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        components::Button::new(
                            format!("workspace_import_select_{index}"),
                            entry.candidate.workspace.display_name(),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .truncate_label()
                        .disabled(!selectable)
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
                            this.entries[index].selected = !this.entries[index].selected;
                            this.detail = Some(index);
                            cx.notify();
                        })
                        .text_size(theme.design_text(18.0))
                        .flex_1()
                        .min_w(scale.px(0.0))
                        .justify_start(),
                    )
                    .child(
                        components::Button::new(
                            format!("workspace_import_details_{index}"),
                            crate::i18n::format!("Projects", "查看项目"),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.detail = Some(index);
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(crate::i18n::format!(
                        "{} projects · {originals} original / {independent} independent",
                        "{} 个项目 · 原目录 {originals}／独立副本 {independent}",
                        projects.len()
                    )),
            )
            .child(
                div()
                    .id(("workspace_import_candidate_path", index))
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(path.clone())
                    .gitcomet_tooltip(theme, path.into()),
            )
            .child(
                div()
                    .id(("workspace_import_candidate_status", index))
                    .debug_selector(move || state_selector.clone())
                    .truncate()
                    .child(state)
                    .gitcomet_tooltip(theme, description.into()),
            );
        div()
            .h(card_height + scale.px(12.0))
            .pb(scale.px(12.0))
            .w_full()
            .child(card)
            .into_any_element()
    }

    fn project_details(&self, index: usize, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        let Some(entry) = self.entries.get(index) else {
            return div().into_any_element();
        };
        let count = entry
            .candidate
            .workspace
            .projects
            .as_ref()
            .map_or(0, Vec::len);
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .min_w(scale.px(0.0))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(crate::i18n::format!(
                        "Projects in {}",
                        "{} 的项目",
                        entry.candidate.workspace.display_name()
                    )),
            )
            .child(
                uniform_list(
                    "workspace_import_project_details",
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|project| this.project_row(index, project, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .h(scale.px(120.0))
                .flex_none()
                .w_full()
                .track_scroll(&self.detail_scroll),
            )
            .into_any_element()
    }

    fn project_row(
        &self,
        workspace: usize,
        index: usize,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let Some(project) = self
            .entries
            .get(workspace)
            .and_then(|entry| entry.candidate.workspace.projects.as_ref())
            .and_then(|projects| projects.get(index))
        else {
            return div().into_any_element();
        };
        let mode = if project.uses_independent_copy() {
            crate::i18n::format!("Independent copy", "独立副本")
        } else {
            crate::i18n::format!(
                "Shared original directory",
                "共用原目录，分支与文件修改共享"
            )
        };
        let text = crate::i18n::format!(
            "{} · {mode}\nSource: {}\nWorking directory: {}",
            "{} · {mode}\n来源目录：{}\n工作目录：{}",
            project.name,
            project.source.display(),
            project.workdir.display()
        );
        div()
            .id(("workspace_import_project_path", index))
            .h((scale.design_text(16.0) * 4.5 + scale.px(12.0)).max(scale.row_height(66.0, 78.0)))
            .w_full()
            .min_w(scale.px(0.0))
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .child(div().truncate().child(format!("{} · {mode}", project.name)))
            .child(
                div()
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(crate::i18n::format!(
                        "Source: {}",
                        "来源目录：{}",
                        project.source.display()
                    )),
            )
            .child(
                div()
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(crate::i18n::format!(
                        "Working directory: {}",
                        "工作目录：{}",
                        project.workdir.display()
                    )),
            )
            .gitcomet_tooltip(theme, text.into())
            .into_any_element()
    }

    fn export_review(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let saved = crate::workspaces::workspaces(cx);
        let available = saved
            .iter()
            .filter(|space| space.projects.is_some())
            .count();
        let legacy = saved.len() - available;
        let count = self.export_spaces.len();
        let names = self
            .export_spaces
            .iter()
            .map(|space| space.display_name())
            .collect::<Vec<_>>()
            .join("、");
        div().flex().flex_col().gap_1()
            .child(components::Button::new("workspace_import_export_choose", crate::i18n::format!("Export saved native workspaces…", "导出已保存的原生工作空间清单…"))
                .style(components::ButtonStyle::Subtle).disabled(self.operation.is_some() || available == 0)
                .on_click(theme, cx, |this, _, window, cx| this.choose_export(window, cx)))
            .when(legacy > 0, |body| body.child(div().text_color(theme.colors.foreground.secondary).child(crate::i18n::format!(
                "{legacy} older repository sessions have no stable project catalog and are not included in this export.",
                "另有 {legacy} 个历史仓库会话尚无稳定的项目清单，未包含在本次导出中。"))))
            .when_some(self.export_target.as_ref(), |body, target| body
                .child(div().child(crate::i18n::format!("Write {count} workspaces to {}", "将 {count} 个工作空间写入 {}", target.display())))
                .child(div().child(names))
                .child(div().text_color(theme.colors.foreground.secondary).child(crate::i18n::format!(
                    "Only workspace names, project paths and usage modes are exported. Code and uncommitted changes are not included. Existing files are never overwritten.",
                    "仅保存空间名称、项目路径与使用模式，不包含代码或未提交内容，也不覆盖已有文件。")))
                .child(components::Button::new("workspace_import_export_write", crate::i18n::format!("Write new manifest", "写入新清单"))
                    .disabled(self.operation.is_some() || count == 0).on_click(theme, cx, |this, _, _, cx| this.export_reviewed(cx))))
            .into_any_element()
    }
}
