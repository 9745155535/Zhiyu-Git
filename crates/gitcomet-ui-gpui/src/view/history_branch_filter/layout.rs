use super::{BranchFilter, BranchRow, Range, components, tr};
use crate::{theme::AppTheme, ui_scale::UiScale, view::GitCometTooltipExt as _};
use gpui::{AnyElement, Render, Window, div, prelude::*, uniform_list};

impl Render for BranchFilter {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let repo = self.target.repository(&self.state, cx);
        let current = repo
            .and_then(|repo| repo.head_branch.ready())
            .map(String::as_str)
            .unwrap_or(tr("Branch not loaded"));
        let valid = repo.is_some() && !self.cancellation.is_cancelled();
        let range = self.range;
        let read_notice = repo.and_then(|repo| match (&repo.branches, &repo.remote_branches) {
            (gitcomet_state::model::Loadable::Error(_), _)
            | (_, gitcomet_state::model::Loadable::Error(_)) => {
                Some("Some branches could not be read. Refresh the project and reopen this filter.")
            }
            (
                gitcomet_state::model::Loadable::Ready(_),
                gitcomet_state::model::Loadable::Ready(_),
            ) => None,
            _ => Some("Branch lists are loading; available entries appear below."),
        });
        let body = div().id("history_filter_scroll_body").debug_selector(|| "history_filter_scroll_body".into())
            .flex_1().min_h(scale.px(0.0)).min_w(scale.px(0.0)).overflow_y_scroll()
            .flex().flex_col().gap(scale.px(12.0)).w_full()
            .text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.primary)
            .child(div().flex_none().child(format!("{}：{current}", tr("Actual current branch"))))
            .child(div().flex_none().text_size(theme.design_text(14.0)).line_height(scale.design_text(22.0)).text_color(theme.colors.foreground.secondary).child(tr("Filtering changes only the displayed history; it does not switch project branches.")))
            .child(div().flex_none().flex().flex_wrap().gap_2().children([
                (Range::Current, "history_range_current", "Current branch"),
                (Range::Selected, "history_range_selected", "Selected branches"),
                (Range::All, "history_range_all", "All branches"),
            ].into_iter().map(|(choice, id, label)| components::Button::new(id, tr(label))
                .style(components::ButtonStyle::Subtle).disabled(!valid)
                .start_slot(components::ButtonSlot::custom(move |disabled| components::selection_mark(theme, scale,
                    if range == choice { components::SelectionMark::Checked } else { components::SelectionMark::Unchecked }, disabled)))
                .on_click(theme, cx, move |this, _, _, cx| { this.range = choice; cx.notify(); }))))
            .child(div().flex_none().w_full().min_w(scale.px(0.0)).child(self.search.clone()))
            .when_some(read_notice, |body, notice| body.child(div().flex_none().text_color(theme.colors.foreground.secondary).child(tr(notice))))
            .child(uniform_list("history_filter_branches", self.rows.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx|
                range.map(|index| this.row(index, cx)).collect::<Vec<_>>())).track_scroll(&self.scroll)
                .debug_selector(|| "history_filter_branches".into())
                .flex_1().min_h(scale.px(60.0)).max_h(scale.px(320.0)).w_full().min_w(scale.px(0.0)))
            .when(self.rows.is_empty() && read_notice.is_none(), |body| body.child(tr("No matching branches")))
            .when(!valid, |body| body.child(tr("The project changed. Open its menu again.")))
            .when(self.range == Range::Selected, |body| body.child(div().flex_none().text_color(theme.colors.foreground.secondary).child(crate::i18n::format!("{} selected", "已选 {} 项", self.selected.len()))));
        div()
            .debug_selector(|| "history_branch_filter".into())
            .w_full()
            .h_full()
            .max_h_full()
            .min_h(scale.px(0.0))
            .min_w(scale.px(0.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(scale.px(12.0))
            .child(body)
            .child(
                div()
                    .debug_selector(|| "history_filter_footer".into())
                    .flex_none()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .pt(scale.px(8.0))
                    .border_t_1()
                    .border_color(theme.colors.stroke.subtle)
                    .child(
                        components::Button::new(
                            "history_filter_reset",
                            tr("Reset to current branch"),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .disabled(!valid)
                        .on_click(theme, cx, |this, _, _, cx| {
                            this.range = Range::Current;
                            this.apply(cx);
                        }),
                    )
                    .child(
                        components::Button::new("history_filter_apply", tr("Apply filter"))
                            .style(components::ButtonStyle::Filled)
                            .disabled(
                                !valid || self.range == Range::Selected && self.selected.is_empty(),
                            )
                            .on_click(theme, cx, |this, _, _, cx| this.apply(cx)),
                    ),
            )
    }
}

impl BranchFilter {
    fn row(&self, index: usize, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let height = components::control_height(scale);
        match &self.rows[index] {
            BranchRow::Header(group) => div()
                .h(height)
                .flex()
                .items_center()
                .text_color(theme.colors.foreground.secondary)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(group.clone())
                .into_any_element(),
            BranchRow::Branch {
                name,
                focus,
                current,
            } => {
                let selected = self.range == Range::Selected && self.selected.covers(focus);
                let focus = focus.clone();
                let button =
                    components::Button::new(format!("history_filter_branch_{index}"), name.clone())
                        .style(components::ButtonStyle::Subtle)
                        .truncate_label()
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
                        }));
                let button = if *current {
                    button.end_slot(components::ButtonSlot::custom(move |_| {
                        div()
                            .text_color(theme.colors.foreground.secondary)
                            .child(tr("Current"))
                    }))
                } else {
                    button
                };
                button
                    .on_click(theme, cx, move |this, _, _, cx| {
                        this.toggle(focus.clone(), cx)
                    })
                    .w_full()
                    .min_w(scale.px(0.0))
                    .h(height)
                    .gitcomet_tooltip(theme, name.clone().into())
                    .into_any_element()
            }
        }
    }
}
