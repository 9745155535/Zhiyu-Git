//! Execution results stay separate from the editable discovery selection.
use super::{PreparedProjectOpenTarget, WorkspaceManagerView, components, tasks};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gitcomet_state::session::WorkspaceId;
use gpui::{AnyElement, div, prelude::*};

#[cfg(test)]
mod tests;

impl WorkspaceManagerView {
    pub(super) fn current_task_batch(&self, app: &gpui::App) -> Option<&tasks::Batch> {
        let workspace = self.current(app)?.id;
        self.tasks
            .batch()
            .filter(|batch| batch.workspace == workspace)
    }

    pub(super) fn batch_task_panel(
        &self,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        if self.busy && self.running_batch.is_none() {
            return None;
        }
        let batch = self.current_task_batch(cx)?;
        let scale = UiScale::current(cx);
        let counts = self.tasks.counts();
        let summary = crate::i18n::format!(
            "Finished {}/{} · succeeded {} · failed {} · cancelled {} · running {} · waiting {}",
            "已结束 {}/{} · 成功 {} · 失败 {} · 取消 {} · 进行中 {} · 待执行 {}",
            counts.settled(),
            counts.total,
            counts.succeeded,
            counts.failed,
            counts.cancelled,
            counts.running,
            counts.queued
        );
        Some(
            div()
                .id("workspace_batch_tasks")
                .debug_selector(|| "workspace_batch_tasks".into())
                .flex_none()
                .rounded(scale.px(6.0))
                .border_1()
                .border_color(theme.colors.stroke.subtle)
                .bg(theme.colors.surface.canvas)
                .flex()
                .flex_col()
                .child(self.task_panel_controls(batch, theme, cx))
                .child(
                    div()
                        .id("workspace_task_summary")
                        .debug_selector(|| "workspace_task_summary".into())
                        .px(scale.px(12.0))
                        .pb(scale.px(10.0))
                        .text_size(scale.design_text(14.0))
                        .text_color(theme.colors.foreground.secondary)
                        .child(summary),
                )
                .when(batch.expanded, |panel| {
                    panel.child(
                        div()
                            .id("workspace_task_rows")
                            .max_h(scale.px(240.0))
                            .overflow_y_scroll()
                            .children(batch.tasks.iter().enumerate().map(|(index, task)| {
                                self.task_panel_row(batch, index, task, theme, cx)
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    fn task_panel_controls(
        &self,
        batch: &tasks::Batch,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let id = batch.id;
        let workspace = batch.workspace;
        let expanded = batch.expanded;
        let counts = self.tasks.counts();
        div().flex().items_center().gap(scale.px(8.0)).p(scale.px(12.0))
            .child(div().flex_1().text_size(scale.design_text(16.0)).font_weight(gpui::FontWeight::SEMIBOLD)
                .child(crate::i18n::format!("Project tasks", "项目任务")))
            .when(!counts.finished(), |row| row.child(components::Button::new("workspace_task_cancel",
                if self.cancellation.is_cancelled() { crate::i18n::format!("Cancelling…", "正在取消…") }
                else { crate::i18n::format!("Cancel tasks", "取消任务") })
                .style(components::ButtonStyle::Subtle).disabled(self.cancellation.is_cancelled())
                .on_click(theme, cx, move |this, _, _, cx| {
                    if this.current_task_batch(cx).is_some_and(|batch| batch.id == id) {
                        this.cancellation.cancel();
                        this.tasks.cancel_remaining(id, workspace);
                        cx.notify();
                    }
                }).gitcomet_tooltip(theme, crate::i18n::format!(
                    "Request cancellation and skip waiting tasks. Successful projects are kept.",
                    "请求取消当前操作，跳过尚未开始的任务；已成功的项目保留。"
                ).into())))
            .when(self.running_batch == Some(id) && counts.finished(), |row| row.child(div()
                .text_size(scale.design_text(14.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!("Finishing tasks…", "正在结束任务…"))))
            .when(counts.finished() && !self.busy && counts.failed + counts.cancelled > 0, |row| row.child(
                components::Button::new("workspace_task_review", crate::i18n::format!("Review unfinished…", "复核未完成项…"))
                    .style(components::ButtonStyle::Subtle)
                    .on_click(theme, cx, move |this, _, _, cx| this.review_unfinished_tasks(id, workspace, cx))
                    .gitcomet_tooltip(theme, crate::i18n::format!(
                        "Select unfinished projects below for review, then confirm to retry. Successful projects stay unchanged.",
                        "在下方勾选未完成项目供你复核，确认后再重试；已成功的项目保持原样。"
                    ).into())))
            .child(components::Button::new("workspace_task_expand", if expanded {
                crate::i18n::format!("Collapse", "收起")
            } else { crate::i18n::format!("Show results", "展开结果") })
                .style(components::ButtonStyle::Subtle)
                .on_click(theme, cx, move |this, _, _, cx| {
                    if this.current_task_batch(cx).is_some_and(|batch| batch.id == id) {
                        this.tasks.set_expanded(id, workspace, !expanded);
                        cx.notify();
                    }
                }))
            .when(counts.finished() && !self.busy, |row| row.child(components::Button::new("workspace_task_dismiss", crate::i18n::format!("Dismiss", "关闭结果"))
                .style(components::ButtonStyle::Subtle).on_click(theme, cx, move |this, _, _, cx| {
                    if !this.busy && this.current_task_batch(cx).is_some_and(|batch| batch.id == id) {
                        this.tasks.dismiss(id, workspace);
                        cx.notify();
                    }
                })))
            .into_any_element()
    }

    fn task_panel_row(
        &self,
        batch: &tasks::Batch,
        index: usize,
        task: &tasks::Task,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let (label, color) = match &task.status {
            tasks::Status::Queued => (
                crate::i18n::format!("Waiting", "待执行"),
                theme.colors.foreground.secondary,
            ),
            tasks::Status::Running => (
                crate::i18n::format!("Running…", "进行中…"),
                theme.colors.accent.foreground,
            ),
            tasks::Status::Succeeded(_) => (
                crate::i18n::format!("Succeeded", "已完成"),
                theme.colors.status.success.foreground,
            ),
            tasks::Status::Failed(_) => (
                crate::i18n::format!("Failed", "失败"),
                theme.colors.status.danger.foreground,
            ),
            tasks::Status::Cancelled => (
                crate::i18n::format!("Cancelled", "已取消"),
                theme.colors.foreground.secondary,
            ),
        };
        let mut row = div()
            .id(format!("workspace_task_{index}"))
            .debug_selector(move || format!("workspace_task_{index}"))
            .border_t_1()
            .border_color(theme.colors.stroke.subtle)
            .p(scale.px(12.0))
            .flex()
            .flex_col()
            .gap(scale.px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(scale.px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(scale.px(0.0))
                            .truncate()
                            .child(task.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(scale.design_text(14.0))
                            .text_color(color)
                            .child(label),
                    ),
            );
        match &task.status {
            tasks::Status::Failed(error) => {
                let full = error.clone();
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(scale.px(8.0))
                        .child(
                            div()
                                .id(format!("workspace_task_error_{index}"))
                                .flex_1()
                                .min_w(scale.px(0.0))
                                .truncate()
                                .text_size(scale.design_text(14.0))
                                .text_color(color)
                                .child(error.lines().next().unwrap_or_default().to_owned())
                                .gitcomet_tooltip(theme, error.clone().into()),
                        )
                        .child(
                            components::Button::new(
                                format!("workspace_task_copy_{index}"),
                                crate::i18n::format!("Copy details", "复制详情"),
                            )
                            .style(components::ButtonStyle::Subtle)
                            .on_click(theme, cx, move |_, _, _, cx| {
                                crate::clipboard::write_text(
                                    cx,
                                    full.clone(),
                                    crate::clipboard::CopySource::ErrorDetails,
                                )
                            }),
                        ),
                );
            }
            tasks::Status::Succeeded(project) => {
                let target = self
                    .root
                    .read_with(cx, |root, app| {
                        PreparedProjectOpenTarget::capture(root, batch.workspace, project, app)
                    })
                    .ok()
                    .flatten();
                let id = batch.id;
                row = row.child(components::Button::new(format!("workspace_task_open_{index}"), crate::i18n::format!("Open project", "打开项目"))
                    .style(components::ButtonStyle::Subtle).disabled(target.is_none())
                    .on_click(theme, cx, move |this, _, _, cx| {
                        if this.current_task_batch(cx).is_none_or(|batch| batch.id != id) { return; }
                        let Some(target) = target.clone() else { return; };
                        let root = this.root.clone();
                        cx.defer(move |cx| { let _ = root.update(cx, |root, cx| {
                            if !target.open(root, cx) {
                                root.push_toast(components::ToastKind::Warning, crate::i18n::format!(
                                    "The project changed. Open it again from the project list.",
                                    "项目已变化，请从项目列表重新打开。"
                                ), cx);
                            }
                        }); });
                    }));
            }
            _ => {}
        }
        row.into_any_element()
    }

    fn review_unfinished_tasks(
        &mut self,
        id: tasks::BatchId,
        workspace: WorkspaceId,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(batch) = self
            .current_task_batch(cx)
            .filter(|batch| batch.id == id && batch.workspace == workspace)
        else {
            return;
        };
        let keys: std::collections::HashSet<_> = batch
            .tasks
            .iter()
            .filter(|task| {
                matches!(
                    task.status,
                    tasks::Status::Failed(_) | tasks::Status::Cancelled
                )
            })
            .map(|task| task.key)
            .collect();
        if self
            .candidates
            .iter()
            .all(|row| !keys.contains(&row.branch.entity_id()))
        {
            self.messages = vec![crate::i18n::format!(
                "The pending selection changed. Review failed copies in recovery or add the project again.",
                "待处理列表已变化，请在恢复区域复核失败副本，或重新添加项目。"
            )];
        } else {
            for row in &mut self.candidates {
                row.selected = keys.contains(&row.branch.entity_id());
            }
            self.tasks.set_expanded(id, workspace, false);
        }
        self.body_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        cx.notify();
    }
}
