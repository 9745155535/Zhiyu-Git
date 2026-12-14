//! Compact discovery rows keep project names separate from branch controls.
use super::{WorkspaceManagerView, components, tr};
use crate::view::GitCometTooltipExt;
use crate::{theme::AppTheme, ui_scale::UiScale, view::icons::svg_icon};
use gpui::{AnyElement, Pixels, Window, div, prelude::*};

#[cfg(test)]
mod tests;

pub(super) fn candidate_row_height(scale: UiScale) -> Pixels {
    (components::control_height(scale) * 2.0 + scale.design_text(16.0) * 3.0 + scale.px(28.0))
        .max(scale.px(144.0))
}

pub(super) fn project_row_height(scale: UiScale) -> Pixels {
    ((scale.design_text(22.0) * 1.4).max(scale.px(30.0))
        + (scale.design_text(18.0) * 1.4).max(scale.px(25.0)) * 2.0
        + scale.px(67.0))
    .max(scale.px(150.0))
        + scale.px(12.0)
}

impl WorkspaceManagerView {
    pub(super) fn candidate_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<AnyElement> {
        let scale = UiScale::current(cx);
        let theme = AppTheme::current(cx);
        range
            .map(|index| self.candidate_row(index, theme, scale, cx))
            .collect()
    }

    fn candidate_row(
        &self,
        index: usize,
        theme: AppTheme,
        scale: UiScale,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let row = &self.candidates[index];
        let state = if row.selected {
            components::SelectionMark::Checked
        } else {
            components::SelectionMark::Unchecked
        };
        let independent = row.independent;
        div()
            .debug_selector(move || format!("workspace_candidate_row_{index}"))
            .h(self.candidate_list_row_height(scale))
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w(scale.px(0.0))
                    .child(
                        components::Button::new(
                            format!("workspace_candidate_{index}"),
                            row.project.name.clone(),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .truncate_label()
                        .start_slot(components::ButtonSlot::custom(move |disabled| {
                            components::selection_mark(theme, scale, state, disabled)
                        }))
                        .disabled(self.busy)
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.candidates[index].selected = !this.candidates[index].selected;
                            cx.notify();
                        })
                        .flex_1()
                        .min_w(scale.px(0.0))
                        .justify_start()
                        .gitcomet_tooltip(
                            theme,
                            format!("{}\n{}", row.project.name, row.project.directory.display())
                                .into(),
                        ),
                    )
                    .when(row.name_import.is_none(), |d| {
                        d.child(
                            components::Button::new(format!("workspace_usage_{index}"), tr(if independent { "Independent copy" } else { "Use original directory" }))
                                .style(components::ButtonStyle::Outlined)
                                .disabled(self.busy || row.retry.is_some() || (row.required && row.replaces.is_some()))
                                .on_click(theme, cx, move |this, _, _, cx| {
                                    this.candidates[index].independent = !independent;
                                    cx.notify();
                                })
                                .gitcomet_tooltip(theme, tr("Click to switch between the original directory and an independent copy.").into())
                                .into_any_element(),
                        )
                    })
                    .when(row.name_import.is_some(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(theme.design_text(16.0))
                                .text_color(theme.colors.foreground.secondary)
                                .child(tr("Update project name")),
                        )
                    }),
            )
            .child(
                div()
                    .debug_selector(move || format!("workspace_candidate_path_{index}"))
                    .text_size(theme.design_text(16.0))
                    .text_color(theme.colors.foreground.secondary)
                    .truncate()
                    .child(row.project.directory.display().to_string()),
            )
            .when(independent, |d| {
                let destination = self.candidate_copy_destination(row, cx);
                d.child(div().id(format!("workspace_candidate_destination_{index}")).text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary).truncate()
                    .child(format!("{}: {destination}", tr("New working directory")))
                    .gitcomet_tooltip(theme, destination.into()))
            })
            .when(independent && (row.replaces.is_none() || row.retry.is_some()), |d| {
                d.child(self.candidate_branch_controls(index, theme, scale, cx))
            })
            .when(row.retry.is_none() && row.name_import.is_none() && (!independent || row.replaces.is_some()), |d| {
                d.child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary)
                    .child(tr(if independent { "Use committed content of the local branch; leave local changes in the source directory." } else { "Edits and branch changes affect this original directory and every workspace sharing it." })))
            })
            .when(row.retry.is_some(), |d| d.child(self.retry_review(index, theme, scale, cx)))
            .when_some(row.name_import.as_ref(), |d, import| {
                d.child(
                    div()
                        .id(("workspace_import_current_name", index))
                        .debug_selector(move || format!("workspace_import_current_name_{index}"))
                        .text_size(theme.design_text(16.0))
                        .text_color(theme.colors.foreground.secondary)
                        .truncate()
                        .child(format!("{}: {}", tr("Current name"), import.expected.name))
                        .gitcomet_tooltip(theme, import.expected.name.clone().into()),
                )
            })
            .into_any_element()
    }

    fn candidate_branch_controls(
        &self,
        index: usize,
        theme: AppTheme,
        scale: UiScale,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        if self.candidates[index].retry.is_some() {
            return self.retry_branch_controls(index, theme, cx);
        }
        let row = &self.candidates[index];
        let create = row.create_branch;
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w(scale.px(0.0))
            .child(svg_icon(
                "icons/git_branch.svg",
                theme.colors.foreground.secondary,
                scale.px(14.0),
            ))
            .child(
                div()
                    .debug_selector(move || format!("workspace_branch_{index}"))
                    .flex_1()
                    .min_w(scale.px(0.0))
                    .child(row.branch.clone()),
            )
            .child(
                components::Button::new(
                    format!("workspace_create_branch_{index}"),
                    tr(if create {
                        "Create branch"
                    } else {
                        "Existing branch"
                    }),
                )
                .style(components::ButtonStyle::Outlined)
                .selected(create)
                .disabled(self.busy || (row.required && row.replaces.is_some()))
                .on_click(theme, cx, move |this, _, _, cx| {
                    this.candidates[index].create_branch = !create;
                    cx.notify();
                }),
            )
            .into_any_element()
    }
}
