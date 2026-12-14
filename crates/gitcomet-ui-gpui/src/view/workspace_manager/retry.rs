//! Failed receipts lack the original checkout kind; never infer a retry from HEAD.
use super::{Candidate, DiscoveredProject, WorkspaceManagerView, components};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gpui::{AnyElement, Context, Window, div, prelude::*};
use std::path::PathBuf;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) struct Review {
    pub(super) receipt_workdir: PathBuf,
    branch: Option<String>,
    head: Option<String>,
    mode: Option<bool>,
    acknowledged: Option<(String, bool)>,
}

impl Review {
    fn ready(&self, row: &Candidate, app: &gpui::App) -> bool {
        let branch = row.branch.read(app).text().trim();
        !branch.is_empty()
            && self.mode == Some(row.create_branch)
            && self
                .acknowledged
                .as_ref()
                .is_some_and(|(name, create)| name == branch && *create == row.create_branch)
    }
}

impl WorkspaceManagerView {
    pub(super) fn finish_prepared_candidate(
        &mut self,
        candidate: gpui::EntityId,
        receipt: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) {
        if let Some(receipt) = receipt {
            crate::workspaces::ignore_workspace_recovery(cx, receipt);
        }
        self.candidates
            .retain(|row| row.branch.entity_id() != candidate);
    }

    pub(super) fn pending_retry_reviews(&self, app: &gpui::App) -> bool {
        self.candidates.iter().any(|row| {
            row.selected
                && row
                    .retry
                    .as_ref()
                    .is_some_and(|review| !review.ready(row, app))
        })
    }

    pub(super) fn candidate_list_row_height(&self, scale: UiScale) -> gpui::Pixels {
        let base = super::rows::candidate_row_height(scale);
        if self.candidates.iter().any(|row| row.retry.is_some()) {
            base + components::control_height(scale)
                + scale.design_text(16.0) * 4.0
                + scale.px(16.0)
        } else {
            base
        }
    }

    pub(super) fn plan_failed_copy_retries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let failed = self.recovery.failed.clone();
        if failed.is_empty() {
            return;
        }
        let mut previous = std::mem::take(&mut self.candidates);
        let mut planned = Vec::new();
        for failed in failed {
            let known = previous.iter().position(|row| {
                row.retry
                    .as_ref()
                    .is_some_and(|review| review.receipt_workdir == failed.project.workdir)
                    || (row.retry.is_none()
                        && row.independent
                        && row.project.directory == failed.seed
                        && row.replaces == failed.replaces
                        && (row.branch.read(cx).text().trim().is_empty()
                            || Some(row.branch.read(cx).text().trim())
                                == failed.project.branch.as_deref()))
            });
            let (mut row, mode) = if let Some(index) = known {
                let row = previous.remove(index);
                let mode = row
                    .retry
                    .as_ref()
                    .map_or(Some(row.create_branch), |review| review.mode);
                (row, mode)
            } else {
                let branch = cx.new(|cx| {
                    components::TextInput::new(components::TextInputOptions::default(), window, cx)
                });
                self.subscriptions
                    .push(cx.observe(&branch, |_, _, cx| cx.notify()));
                (
                    Candidate {
                        project: DiscoveredProject {
                            name: failed.project.name.clone(),
                            directory: failed.seed.clone(),
                        },
                        selected: true,
                        branch,
                        independent: true,
                        required: true,
                        create_branch: false,
                        replaces: failed.replaces.clone(),
                        name_import: None,
                        retry: None,
                    },
                    None,
                )
            };
            if row.branch.read(cx).text().trim().is_empty() {
                row.branch.update(cx, |input, cx| {
                    input.set_text(failed.project.branch.clone().unwrap_or_default(), cx)
                });
            }
            row.selected = true;
            row.retry = Some(Review {
                receipt_workdir: failed.project.workdir,
                branch: failed.project.branch,
                head: failed.project.head,
                mode,
                acknowledged: None,
            });
            planned.push(row);
        }
        // Unrelated pending additions keep their selection and exact input entities.
        planned.extend(previous);
        self.candidates = planned;
        self.body_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.messages = vec![crate::i18n::format!(
            "Failed tasks were restored for review. No copy has been retried. Existing partial folders and source changes are kept.",
            "失败任务已恢复到待处理列表，尚未执行重试；原副本目录和来源目录的改动均保留。"
        )];
        cx.notify();
    }

    pub(super) fn retry_branch_controls(
        &self,
        index: usize,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &self.candidates[index];
        let mode = row.retry.as_ref().and_then(|review| review.mode);
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w(gpui::px(0.0))
            .child(
                div()
                    .debug_selector(move || format!("workspace_branch_{index}"))
                    .flex_1()
                    .min_w(gpui::px(0.0))
                    .child(row.branch.clone()),
            )
            .children([false, true].into_iter().map(|create| {
                components::Button::new(
                    format!("workspace_retry_mode_{index}_{create}"),
                    if create {
                        crate::i18n::format!("New branch", "新建分支")
                    } else {
                        crate::i18n::format!("Existing branch", "已有分支")
                    },
                )
                .style(components::ButtonStyle::Outlined)
                .selected(mode == Some(create))
                .disabled(self.busy)
                .on_click(theme, cx, move |this, _, _, cx| {
                    let row = &mut this.candidates[index];
                    row.create_branch = create;
                    if let Some(review) = &mut row.retry {
                        review.mode = Some(create);
                        review.acknowledged = None;
                    }
                    cx.notify();
                })
            }))
            .into_any_element()
    }

    pub(super) fn retry_review(
        &self,
        index: usize,
        theme: AppTheme,
        scale: UiScale,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &self.candidates[index];
        let Some(review) = row.retry.as_ref() else {
            return div().into_any_element();
        };
        let recorded = crate::i18n::format!(
            "Recorded branch: {} · starting commit: {} (reference only)",
            "上次分支：{} · 起点提交：{}（仅供核对）",
            review.branch.as_deref().unwrap_or("—"),
            review.head.as_deref().unwrap_or("—")
        );
        let ready = review.ready(row, cx);
        let disabled =
            self.busy || review.mode.is_none() || row.branch.read(cx).text().trim().is_empty();
        div().flex().flex_col().gap_1().min_w(scale.px(0.0))
            .child(div().id(format!("workspace_retry_recorded_{index}")).text_size(scale.design_text(14.0)).truncate().child(recorded.clone())
                .gitcomet_tooltip(theme, format!("{recorded}\n{}", review.receipt_workdir.display()).into()))
            .child(div().text_size(scale.design_text(14.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!(
                    "Existing: use that branch's current local commits. New: start from the source's current HEAD. Source edits stay in place.",
                    "已有分支使用该分支当前的本地提交；新分支从来源目录当前 HEAD 创建。未提交改动留在来源目录。")))
            .child(components::Button::new(format!("workspace_retry_review_{index}"), if ready {
                crate::i18n::format!("Branch and starting point reviewed", "已确认分支与起点")
            } else { crate::i18n::format!("Confirm branch and starting point", "确认本次分支与起点") })
                .style(components::ButtonStyle::Subtle).selected(ready).disabled(disabled)
                .on_click(theme, cx, move |this, _, _, cx| {
                    let row = &mut this.candidates[index];
                    let choice = (row.branch.read(cx).text().trim().to_owned(), row.create_branch);
                    if let Some(review) = &mut row.retry { review.acknowledged = Some(choice); }
                    cx.notify();
                })).into_any_element()
    }
}
