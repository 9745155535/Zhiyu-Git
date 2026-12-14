//! V3 settings layout. Geometry scales with zoom; typography also respects
//! the user's UI font size. No preference is changed to obtain this layout.
use super::{SettingsCategory, SettingsWindowView};
use crate::theme::AppTheme;
use gpui::{FontWeight, SharedString, Stateful, div, prelude::*, px};

impl SettingsWindowView {
    pub(super) fn settings_text(&self, theme: AppTheme, size: f32) -> gpui::Pixels {
        self.row_scale(theme).design_text(size)
    }

    pub(super) fn category_panel(&self, id: &'static str, theme: AppTheme) -> Stateful<gpui::Div> {
        let scale = self.row_scale(theme);
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .px(scale.px(20.0))
            .pt(scale.px(17.0))
            .pb(scale.px(6.0))
            .rounded(scale.px(8.0))
            .border_1()
            .border_color(theme.colors.stroke.default)
            .bg(theme.colors.surface.canvas)
            .text_size(scale.design_text(16.0))
            .line_height(scale.design_text(24.0))
    }

    pub(super) fn category_groups(&self, id: &'static str, theme: AppTheme) -> Stateful<gpui::Div> {
        let scale = self.row_scale(theme);
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .w_full()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(scale.px(20.0))
            .text_size(scale.design_text(16.0))
            .line_height(scale.design_text(24.0))
    }

    pub(super) fn preference_choice_row(
        &self,
        id: &'static str,
        label: &'static str,
        explanation: &'static str,
        control: impl IntoElement,
        theme: AppTheme,
    ) -> Stateful<gpui::Div> {
        let scale = self.row_scale(theme);
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .w_full()
            .min_w(px(0.0))
            .min_h(scale.px(72.0))
            .py(scale.px(14.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(scale.px(16.0))
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(
                div()
                    .flex_1()
                    .min_w(scale.px(140.0))
                    .flex()
                    .flex_col()
                    .gap(scale.px(4.0))
                    .child(
                        div()
                            .text_size(scale.design_text(16.0))
                            .line_height(scale.design_text(24.0))
                            .child(crate::i18n::tr(label)),
                    )
                    .child(
                        div()
                            .text_size(scale.design_text(14.0))
                            .line_height(scale.design_text(22.0))
                            .text_color(theme.colors.foreground.secondary)
                            .child(crate::i18n::tr(explanation)),
                    ),
            )
            .child(
                div()
                    .w(scale.px(320.0))
                    .max_w_full()
                    .min_w(px(0.0))
                    .child(control),
            )
    }

    pub(super) fn category_heading(
        &self,
        category: SettingsCategory,
        theme: AppTheme,
    ) -> gpui::Stateful<gpui::Div> {
        let scale = self.row_scale(theme);
        let title: SharedString = self
            .extension_page
            .as_ref()
            .filter(|_| self.expanded_section.is_none())
            .and_then(|(index, _)| self.extension_pages.get(*index))
            .map(|(_, page)| page.title.clone())
            .unwrap_or_else(|| crate::i18n::tr(category.label()).into());
        div()
            .id("settings_window_category_header")
            .debug_selector(|| "settings_window_category_header".to_owned())
            .min_h(scale.px(100.0))
            .flex_none()
            .w_full()
            .min_w(px(0.0))
            .px(scale.px(32.0))
            .py(scale.px(18.0))
            .flex()
            .flex_col()
            .justify_center()
            .gap(scale.px(6.0))
            .border_b_1()
            .border_color(theme.colors.stroke.control)
            .bg(theme.colors.surface.canvas)
            .child(
                div()
                    .debug_selector(|| "settings_window_category_heading".to_owned())
                    .text_size(scale.design_text(26.0))
                    .line_height(scale.design_text(34.0))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(scale.design_text(14.0))
                    .line_height(scale.design_text(22.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(crate::i18n::format!(
                        "Preferences · Each setting explains when changes take effect",
                        "偏好设置 · 各项说明保存方式及生效时机"
                    )),
            )
    }

    pub(super) fn nav_heading(&self, theme: AppTheme) -> gpui::Div {
        let scale = self.row_scale(theme);
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(scale.px(16.0))
            .p(scale.px(20.0))
            .child(
                div()
                    .text_size(scale.design_text(26.0))
                    .line_height(scale.design_text(36.0))
                    .font_weight(FontWeight::BOLD)
                    .child(crate::i18n::tr("Settings")),
            )
            .child(
                div()
                    .id("settings_window_nav_search")
                    .w_full()
                    .min_w(px(0.0))
                    .child(self.search_input.clone()),
            )
    }
}
