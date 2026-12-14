use super::super::GitCometTooltipExt as _;
use super::{Outcome, SyncMode, SyncRow, WorkspaceSyncView, components, tr};
use crate::theme::AppTheme;
use crate::ui_scale::UiScale;
use gitcomet_core::services::PullMode;
use gpui::{AnyElement, Render, Window, div, prelude::*, px};
use std::ops::Range;

impl Render for WorkspaceSyncView {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let destination_editor = self.destination_panel(theme, cx);
        div()
            .debug_selector(|| "workspace_sync_panel".to_owned())
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.0))
            .track_focus(&self.focus)
            .bg(theme.colors.surface.canvas)
            .text_color(theme.colors.foreground.primary)
            .text_size(theme.design_text(16.0))
            .child(self.controls(theme, cx))
            .when_some(destination_editor, |panel, editor| panel.child(editor))
            .child(
                gpui::uniform_list(
                    "workspace_sync_rows",
                    self.rows.len(),
                    cx.processor(Self::render_rows),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h(px(0.0)),
            )
            .when(self.rows.is_empty(), |d| {
                d.child(
                    div()
                        .p_3()
                        .child(tr("Add projects to this workspace before synchronizing.")),
                )
            })
            .child(self.footer(theme, cx))
    }
}

impl WorkspaceSyncView {
    fn controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let busy = self.running || self.scanning || self.destination_editor.is_some();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p(UiScale::current(cx).px(24.0))
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(self.scope_heading(theme, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(
                        [
                            (SyncMode::Update, "workspace_sync_update", "Update projects"),
                            (SyncMode::Push, "workspace_sync_push", "Push projects"),
                        ]
                        .into_iter()
                        .map(|(mode, id, label)| {
                            components::Button::new(id, tr(label))
                                .style(components::ButtonStyle::Subtle)
                                .selected(self.mode == mode)
                                .disabled(busy)
                                .on_click(theme, cx, move |this, _, _, cx| {
                                    this.switch_mode(mode, cx)
                                })
                        }),
                    )
                    .child(div().flex_1())
                    .child(
                        components::Button::new("workspace_sync_refresh", tr("Refresh"))
                            .busy(self.scanning)
                            .disabled(busy)
                            .on_click(theme, cx, |this, _, _, cx| this.refresh(false, cx)),
                    ),
            )
            .when(self.mode == SyncMode::Update, |d| {
                d.child(self.update_modes(theme, cx))
            })
            .child(
                div()
                    .text_size(theme.design_text(14.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(crate::i18n::format!(
                        "Only checked projects run, one at a time. Unchecked and unavailable projects are skipped; see each project's branch, destination and reason below.",
                        "仅执行已勾选的项目，逐项处理；未勾选和暂不可操作的项目不会执行。各项目的分支、实际目标和原因见下方。"
                    )),
            )
            .into_any_element()
    }

    fn update_modes(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(tr("Update method"))
            .children(
                [
                    (
                        PullMode::FastForwardOnly,
                        "workspace_sync_ff",
                        "Fast-forward only",
                    ),
                    (PullMode::Merge, "workspace_sync_merge", "Merge"),
                    (PullMode::Rebase, "workspace_sync_rebase", "Rebase"),
                ]
                .into_iter()
                .map(|(mode, id, label)| {
                    components::Button::new(id, tr(label))
                        .style(components::ButtonStyle::Subtle)
                        .selected(self.pull_mode == mode)
                        .disabled(
                            self.running || self.scanning || self.destination_editor.is_some(),
                        )
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.pull_mode = mode;
                            cx.notify();
                        })
                }),
            )
            .into_any_element()
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<AnyElement> {
        range.map(|index| self.render_row(index, cx)).collect()
    }

    fn render_row(&self, index: usize, cx: &mut gpui::Context<Self>) -> AnyElement {
        let row = &self.rows[index];
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let unavailable = Self::review_error(row, self.mode);
        let disabled = self.running
            || self.scanning
            || self.destination_editor.is_some()
            || row.outcome == Outcome::Succeeded
            || unavailable.is_some();
        let selected = row.selected;
        let (direction, first_push) = self.direction(row);
        let status = self.status(row, unavailable.as_deref());
        let path = row.project.workdir.clone();
        let line_height = scale.design_text(24.0);
        let text_height = line_height * 4.0 + scale.px(12.0);
        let tooltip = format!(
            "{}\n{direction}\n{}\n{status}",
            row.project.name,
            path.display()
        );
        div()
            .id(("workspace_sync_row", index))
            .debug_selector(move || format!("workspace_sync_row_{index}"))
            .h(scale
                .row_height(120.0, 128.0)
                .max(text_height + scale.px(16.0)))
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap_3()
            .px(scale.px(24.0))
            .bg(if selected {
                crate::theme::with_alpha(theme.colors.accent.foreground, 0.04)
            } else {
                theme.colors.surface.canvas
            })
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(
                components::Button::new(format!("workspace_sync_select_{index}"), "")
                    .style(components::ButtonStyle::Subtle)
                    .disabled(disabled)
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
                        this.rows[index].selected = !this.rows[index].selected;
                        cx.notify();
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(text_height)
                    .line_height(line_height)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .h(line_height)
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(row.project.name.clone()),
                            )
                            .when(first_push, |d| {
                                d.child(
                                    div()
                                        .text_size(theme.design_text(14.0))
                                        .text_color(theme.colors.foreground.secondary)
                                        .child(tr("First push")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("workspace_sync_direction_{index}"))
                            .h(line_height)
                            .flex_none()
                            .truncate()
                            .text_size(theme.design_text(14.0))
                            .text_color(theme.colors.foreground.secondary)
                            .child(direction),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("workspace_sync_path_{index}"))
                            .h(line_height)
                            .flex_none()
                            .truncate()
                            .text_size(theme.design_text(14.0))
                            .text_color(theme.colors.foreground.secondary)
                            .child(path.to_string_lossy().into_owned()),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("workspace_sync_status_{index}"))
                            .h(line_height)
                            .flex_none()
                            .truncate()
                            .text_size(theme.design_text(14.0))
                            .text_color(theme.colors.foreground.secondary)
                            .child(status),
                    ),
            )
            .child(self.destination_button(index, theme, cx))
            .when(matches!(row.outcome, Outcome::Failed(_)), |d| {
                d.child(
                    components::Button::new(
                        format!("workspace_sync_details_{index}"),
                        tr("Open project"),
                    )
                    .style(components::ButtonStyle::Subtle)
                    .on_click(theme, cx, move |this, _, window, cx| {
                        this.open_project(index, window, cx);
                    }),
                )
            })
            .gitcomet_tooltip(theme, tooltip.into())
            .into_any_element()
    }

    fn destination_button(
        &self,
        index: usize,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        components::Button::new(
            format!("workspace_sync_destination_{index}"),
            if self.rows[index].destination.is_none() {
                crate::i18n::format!("Choose target…", "选择目标…")
            } else {
                tr("Set target…").to_owned()
            },
        )
        .style(components::ButtonStyle::Outlined)
        .truncate_label()
        .disabled(
            self.running
                || self.scanning
                || self.destination_editor.is_some()
                || self.rows[index]
                    .preview
                    .as_ref()
                    .is_none_or(|preview| preview.target.is_err()),
        )
        .end_slot(super::super::icons::svg_icon(
            "icons/chevron_down.svg",
            theme.colors.foreground.secondary,
            UiScale::current(cx).px(12.0),
        ))
        .on_click(theme, cx, move |this, _, window, cx| {
            this.open_destination(index, window, cx)
        })
        .max_w(UiScale::current(cx).px(160.0))
        .into_any_element()
    }

    fn direction(&self, row: &SyncRow) -> (String, bool) {
        let Some(target) = row
            .preview
            .as_ref()
            .and_then(|preview| preview.target.as_ref().ok())
        else {
            return (
                row.project.branch.clone().unwrap_or_else(|| "—".to_owned()),
                false,
            );
        };
        let first = self.mode == SyncMode::Push && target.upstream.is_none();
        let remote = row
            .destination
            .as_ref()
            .map(|destination| format!("{}/{}", destination.remote, destination.branch))
            .unwrap_or_else(|| "—".to_owned());
        let tracking_note = if row.save_tracking {
            format!(" · {}", tr("Save tracking"))
        } else {
            String::new()
        };
        (
            match self.mode {
                SyncMode::Push => format!("{} → {remote}{tracking_note}", target.branch),
                SyncMode::Update => format!("{remote} → {}{tracking_note}", target.branch),
            },
            first,
        )
    }

    fn status(&self, row: &SyncRow, unavailable: Option<&str>) -> String {
        match &row.outcome {
            Outcome::Running => tr("Running…").to_owned(),
            Outcome::Succeeded => tr("Completed").to_owned(),
            Outcome::Failed(error) => error.clone(),
            Outcome::Cancelled => tr("Cancelled").to_owned(),
            Outcome::Ready => {
                if self.scanning {
                    tr("Loading…").to_owned()
                } else {
                    unavailable.unwrap_or_else(|| tr("Ready")).to_owned()
                }
            }
        }
    }

    fn footer(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scope = self.scope_summary();
        let selected = scope.ready;
        let failed = self
            .rows
            .iter()
            .any(|row| matches!(row.outcome, Outcome::Failed(_) | Outcome::Cancelled));
        div()
            .flex_none()
            .border_t_1()
            .border_color(theme.colors.stroke.default)
            .p(UiScale::current(cx).px(24.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .text_size(theme.design_text(14.0))
                    .child(crate::i18n::format!(
                        "Ready to run: {selected} · Completed: {completed}",
                        "待执行：{selected} · 已完成：{completed}",
                        completed = scope.completed
                    )),
            )
            .child(
                components::Button::new("workspace_sync_retry", tr("Review failed projects"))
                    .style(components::ButtonStyle::Subtle)
                    .disabled(
                        self.running
                            || self.scanning
                            || self.destination_editor.is_some()
                            || !failed,
                    )
                    .on_click(theme, cx, |this, _, _, cx| this.refresh(true, cx)),
            )
            .when(self.running, |d| {
                d.child(
                    components::Button::new("workspace_sync_cancel", tr("Cancel")).on_click(
                        theme,
                        cx,
                        |this, _, _, cx| {
                            this.stop();
                            cx.notify();
                        },
                    ),
                )
            })
            .when(!self.running, |d| {
                d.child(
                    components::Button::new(
                        "workspace_sync_start",
                        tr(match self.mode {
                            SyncMode::Update => "Update selected projects",
                            SyncMode::Push => "Push selected projects",
                        }),
                    )
                    .style(components::ButtonStyle::Filled)
                    .disabled(self.scanning || self.destination_editor.is_some() || selected == 0)
                    .on_click(theme, cx, |this, _, _, cx| this.start(cx)),
                )
            })
            .into_any_element()
    }
}
