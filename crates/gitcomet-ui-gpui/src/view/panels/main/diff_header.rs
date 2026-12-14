use super::{AnyElement, AppTheme, DiffRenderer, PopoverKind, SharedString, components, div, px};
use crate::i18n::tr;
use crate::kit::icons::svg_icon;
use crate::kit::tooltip::GitCometTooltipExt as _;
use crate::ui_scale::UiScale;
use crate::view::panes::diff::DiffBody;
use gpui::Div;
use gpui::prelude::*;

pub(super) fn view_mode_min_width(scale: UiScale) -> gpui::Pixels {
    scale.design_text(70.0) + scale.px(60.0)
}

impl DiffRenderer {
    pub(super) fn compact_diff_header(&self, scale: UiScale) -> bool {
        let scale = scale.with_appearance(self.theme.metrics);
        self.main_pane_content_width() < scale.px(960.0).max(scale.design_text(960.0))
    }

    fn stacked_diff_header(&self, scale: UiScale) -> bool {
        self.compact_diff_header(scale)
            && (self.store.policy.allow_edit || self.store.policy.allow_annotate)
    }

    fn compact_diff_controls_min_width(&self, scale: UiScale) -> gpui::Pixels {
        let scale = scale.with_appearance(self.theme.metrics);
        let surface = self.diff_surface();
        let icons = 1
            + usize::from(self.diff_search_available())
            + usize::from(self.store.policy.close_button)
            + usize::from(surface.supports_diff_content_toggle)
            + usize::from(!surface.markdown_preview && self.store.policy.allow_edit)
            + usize::from(!surface.markdown_preview && self.store.policy.allow_annotate);
        let icon_width = scale
            .px(scale.appearance.ramp(22.0, 30.0))
            .max(scale.px(26.0) + px(2.0));
        let track_width = if matches!(surface.body, DiffBody::FileDiff | DiffBody::Patch)
            && !surface.markdown_preview
            && !self.hosted_one_sided_diff()
        {
            view_mode_min_width(scale)
        } else {
            px(0.0)
        };
        icon_width * icons as f32 + track_width
    }

    fn diff_toolbar_control_rows(&self, scale: UiScale) -> f32 {
        if self.stacked_diff_header(scale)
            && self.main_pane_content_width() - scale.px(16.0)
                < self.compact_diff_controls_min_width(scale)
        {
            2.0
        } else {
            1.0
        }
    }

    pub(super) fn diff_toolbar_height(&self, scale: UiScale) -> gpui::Pixels {
        let row = components::content_header_height(scale.with_appearance(self.theme.metrics));
        if self.stacked_diff_header(scale) {
            row * (1.0 + self.diff_toolbar_control_rows(scale))
        } else {
            row
        }
    }

    /// The normal header centres navigation; compact headers give actions the
    /// full available width. Read-only hosted previews retain a single row.
    pub(super) fn diff_toolbar_header(
        &self,
        title: AnyElement,
        navigation: Option<gpui::Stateful<Div>>,
        controls: Div,
        scale: UiScale,
    ) -> Div {
        let scale = scale.with_appearance(self.theme.metrics);
        let row = components::content_header_height(scale);
        let compact = self.compact_diff_header(scale);
        let stacked = self.stacked_diff_header(scale);
        let has_navigation = navigation.is_some();
        let control_rows = self.diff_toolbar_control_rows(scale);
        let title = div()
            .flex_1()
            .min_w(px(0.0))
            .overflow_hidden()
            .when(has_navigation, |d| d.flex_basis(px(0.0)))
            .child(title);
        let controls = controls
            .when(compact, |d| d.flex_1().w_full().gap_0())
            .when(control_rows > 1.0, |d| d.flex_wrap().h_full())
            .when(!compact, |d| d.flex_none().gap_0());
        let frame = div()
            .debug_selector(|| "diff_file_header".to_string())
            .w_full()
            .flex()
            .items_center()
            .h(self.diff_toolbar_height(scale));
        if stacked {
            return frame
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .w_full()
                        .h(row)
                        .flex_none()
                        .child(title)
                        .children(navigation),
                )
                .child(
                    div()
                        .debug_selector(|| "diff_header_controls".to_string())
                        .flex()
                        .items_center()
                        .w_full()
                        .h(row * control_rows)
                        .min_w(px(0.0))
                        .child(controls),
                );
        }
        frame
            .justify_between()
            .child(title)
            .children(navigation)
            .child(
                div()
                    .debug_selector(|| "diff_header_controls".to_string())
                    .when(has_navigation || compact, |d| {
                        d.flex_1().flex_basis(px(0.0))
                    })
                    .when(compact, |d| d.flex_grow(4.0))
                    .min_w(px(0.0))
                    .when(compact, |d| {
                        d.min_w(self.compact_diff_controls_min_width(scale))
                    })
                    .flex()
                    .items_center()
                    .justify_end()
                    .when(!compact, |d| d.overflow_hidden())
                    .child(controls),
            )
    }

    pub(super) fn diff_content_mode_control(
        &self,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let compact = self.compact_diff_header(UiScale::current(cx));
        let invoker: SharedString = "diff_content_mode_header".into();
        let open = self.active_context_menu_invoker.as_ref() == Some(&invoker);
        let label = tr(self.diff_content_mode.label());
        let mut button =
            components::Button::new("diff_content_mode_header", if compact { "" } else { label })
                .style(components::ButtonStyle::Transparent)
                .open(open);
        if compact {
            button = button.start_slot(svg_icon(
                "icons/list_tree.svg",
                theme.colors.foreground.secondary,
                UiScale::current(cx).px(14.0),
            ));
        } else {
            button = button.end_slot(svg_icon(
                "icons/chevron_down.svg",
                theme.colors.foreground.secondary,
                UiScale::current(cx).px(12.0),
            ));
        }
        button
            .on_click(theme, cx, move |this, event, window, cx| {
                this.open_popover_at(
                    PopoverKind::DiffContentModeSettings.invoked_by(invoker.clone()),
                    event.position(),
                    window,
                    cx,
                );
            })
            .debug_selector(|| "diff_content_mode_header".to_string())
            .gitcomet_tooltip(theme, format!("{}: {label}", tr("Diff content")).into())
    }
}
