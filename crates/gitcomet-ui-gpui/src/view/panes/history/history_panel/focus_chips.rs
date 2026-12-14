//! Small, bounded focus labels. The range picker remains the full editor.

use super::{HistoryView, history_chip_height, history_filter_height};
use crate::{
    theme::AppTheme,
    view::{GitCometTooltipExt as _, components, history_branch_filter, svg_icon},
};
use gpui::{AnyElement, Div, Font, Pixels, Stateful, TextRun, Window, div, prelude::*, px};

fn text_width(window: &Window, text: &str, font: &Font, size: Pixels) -> Pixels {
    let text = text.replace(['\n', '\r'], " ");
    window
        .text_system()
        .shape_line(
            text.to_owned().into(),
            size,
            &[TextRun {
                len: text.len(),
                font: font.clone(),
                ..Default::default()
            }],
        )
        .width
}

impl HistoryView {
    pub(super) fn history_filter_is_stacked(&self) -> bool {
        self.history_find_is_open() && self.history_content_width < self.ui_scale().px(600.0)
    }

    pub(super) fn history_filter_toolbar_height(&self) -> Pixels {
        let scale = self.ui_scale();
        if self.history_filter_is_stacked() {
            history_chip_height(scale) * 2.0 + scale.px(26.0) + px(1.0)
        } else {
            history_filter_height(scale)
        }
    }

    pub(super) fn history_stacked_search_toolbar(
        &self,
        search: AnyElement,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let scale = self.ui_scale();
        let theme = AppTheme::current(cx);
        div()
            .id("history_filter_toolbar")
            .debug_selector(|| "history_filter_toolbar".to_owned())
            .flex()
            .flex_col()
            .gap(scale.px(10.0))
            .px(scale.px(16.0))
            .py(scale.px(8.0))
            .min_w(px(0.0))
            .w_full()
            .h(self.history_filter_toolbar_height())
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(
                div()
                    .id("history_filter_range_and_mode")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(scale.px(10.0))
                    .w_full()
                    .min_w(px(0.0))
                    .h(history_chip_height(scale))
                    .overflow_x_scroll()
                    .child(self.branch_filter_header(cx))
                    .child(self.history_mode_filter(cx)),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .min_w(px(0.0))
                    .h(history_chip_height(scale))
                    .child(search),
            )
    }

    pub(super) fn history_mode_caption(&self) -> String {
        let mode = self
            .active_repo()
            .map(|repo| repo.history_state.history_scope)
            .unwrap_or_default();
        let mode = if mode == gitcomet_core::domain::HistoryMode::AllBranches {
            gitcomet_core::domain::HistoryMode::FullReachable
        } else {
            mode
        };
        crate::view::history_mode::history_mode_label(mode).to_owned()
    }

    fn focus_chip_budget(&self, font: &Font, find_open: bool, window: &Window) -> Pixels {
        let scale = self.ui_scale();
        let size = scale.design_text(16.0);
        let range = self
            .active_repo()
            .map(history_branch_filter::range_label)
            .unwrap_or_default();
        let author = self
            .active_repo()
            .and_then(|repo| repo.history_state.history_author_filter.clone())
            .unwrap_or_else(|| crate::i18n::tr("Author").to_owned());
        let chrome = components::control_pad_x(scale) * 2.0 + scale.px(20.0) + px(2.0);
        let range_width = (text_width(window, &range, font, size) + chrome)
            .max(scale.px(100.0))
            .min(scale.px(210.0));
        let custom_chrome = scale.px(44.0) + px(2.0);
        let mode_width = (text_width(window, &self.history_mode_caption(), font, size)
            + custom_chrome)
            .min(scale.px(190.0));
        let author_width =
            (text_width(window, &author, font, size) + custom_chrome).min(scale.px(190.0));
        // Toolbar padding, four inter-control gaps, and the existing search
        // field's minimum. Names are measured in the actual selected UI font.
        (self.history_content_width
            - scale.px(72.0)
            - range_width
            - mode_width
            - author_width
            - scale.px(if find_open { 300.0 } else { 190.0 }))
        .max(px(0.0))
    }

    pub(super) fn history_selected_focus_chips(
        &self,
        window: &Window,
        find_open: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        let repo = self.active_repo()?;
        let total = repo.history_state.history_focus.len();
        let chips =
            history_branch_filter::selected_chips(repo, window.window_handle().window_id(), cx);
        if chips.is_empty() {
            return None;
        }
        let scale = self.ui_scale();
        let font = crate::font_preferences::current_ui_font(cx);
        let size = scale.design_text(16.0);
        let budget = self.focus_chip_budget(&font, find_open, window);
        let widths: Vec<_> = chips
            .iter()
            .map(|chip| {
                (text_width(window, &chip.label, &font, size) + scale.px(36.0) + px(2.0))
                    .max(scale.px(42.0))
                    .min(scale.px(110.0))
            })
            .collect();
        let shown = (1..=chips.len()).rev().find(|shown| {
            let hidden = total.saturating_sub(*shown);
            let overflow = if hidden == 0 {
                px(0.0)
            } else {
                text_width(window, &format!("+{hidden}"), &font, size) + scale.px(16.0) + px(2.0)
            };
            widths[..*shown]
                .iter()
                .copied()
                .fold(px(0.0), |sum, width| sum + width)
                + overflow
                + scale.px(6.0) * (shown - 1 + usize::from(hidden > 0)) as f32
                <= budget
        })?;
        let mut group = div()
            .id("history_focus_chips")
            .debug_selector(|| "history_focus_chips".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(scale.px(6.0));
        for (index, (chip, width)) in chips.into_iter().zip(widths).take(shown).enumerate() {
            group = group.child(self.history_selected_focus_chip(index, chip, width, cx));
        }
        if total > shown {
            group = group.child(self.history_focus_overflow(total - shown, repo.id, cx));
        }
        Some(group.into_any_element())
    }

    fn history_selected_focus_chip(
        &self,
        index: usize,
        chip: history_branch_filter::FocusChip,
        width: Pixels,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        let tooltip = chip.tooltip();
        components::Button::new(format!("history_focus_chip_{index}"), chip.label.clone())
            .style(components::ButtonStyle::Subtle)
            .selected(true)
            .selected_bg(theme.colors.accent.subtle_background)
            .text_color(theme.colors.accent.foreground)
            .truncate_label()
            .end_slot(svg_icon(
                "icons/generic_close.svg",
                theme.colors.accent.foreground,
                scale.px(12.0),
            ))
            .on_click_handler(
                theme,
                scale,
                cx.listener(move |this, _, _, cx| {
                    history_branch_filter::remove_chip(this.root_view.clone(), chip.clone(), cx);
                }),
            )
            .w(width)
            .h(history_chip_height(scale))
            .px(scale.px(8.0))
            .gitcomet_tooltip(theme, tooltip.into())
            .into_any_element()
    }

    fn history_focus_overflow(
        &self,
        hidden: usize,
        repo: gitcomet_state::model::RepoId,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        components::Button::new("history_focus_more", format!("+{hidden}"))
            .style(components::ButtonStyle::Subtle)
            .selected(true)
            .selected_bg(theme.colors.accent.subtle_background)
            .text_color(theme.colors.accent.foreground)
            .on_click_handler(
                theme,
                scale,
                cx.listener(move |this, _, window, cx| {
                    if this.active_repo_id() == Some(repo) {
                        history_branch_filter::open(this.root_view.clone(), repo, window, cx);
                    }
                }),
            )
            .px(scale.px(8.0))
            .h(history_chip_height(scale))
            .gitcomet_tooltip(
                theme,
                crate::i18n::format!(
                    "{hidden} more selected refs; open branch filter",
                    "另有 {hidden} 项，打开分支筛选查看"
                )
                .into(),
            )
            .into_any_element()
    }
}
