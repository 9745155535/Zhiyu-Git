//! Settings page building blocks: cards, headings, and the label/value rows a
//! settings page is made of, plus the navigation item that selects a page.
//!
//! Rows are plain elements; callers attach activation (`on_activate`) where a
//! row does something.

use crate::icons::svg_icon;
use crate::interaction::{ControlInteractionExt, InteractionState, InteractionStyle};
use crate::theme::{AppTheme, with_alpha};
use crate::ui_scale::UiScale;
use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, Rgba, SharedString, Stateful, div, px};

const TOGGLE_TRACK_WIDTH_PX: f32 = 28.0;
const TOGGLE_TRACK_COMFORTABLE_WIDTH_PX: f32 = 36.0;
const TOGGLE_TRACK_HEIGHT_PX: f32 = 16.0;
const TOGGLE_TRACK_COMFORTABLE_HEIGHT_PX: f32 = 20.0;
const TOGGLE_TRACK_INSET_PX: f32 = 2.0;
const TOGGLE_KNOB_SIZE_PX: f32 = 12.0;
const TOGGLE_KNOB_COMFORTABLE_SIZE_PX: f32 = 16.0;
/// Width of the navigation column that lists settings pages.
pub const SETTINGS_NAV_COLUMN_WIDTH_PX: f32 = 200.0;

/// One choice in a settings list: a check mark when selected, the label, and
/// an optional one-line detail. The caller attaches activation.
pub fn settings_option_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    detail: Option<SharedString>,
    selected: bool,
    theme: AppTheme,
    ui_scale: impl Into<UiScale>,
) -> Stateful<Div> {
    let ui_scale = ui_scale.into().with_appearance(theme.metrics);
    let id: SharedString = id.into();
    let debug_id = id.clone();
    let has_detail = detail.is_some();
    let text_color = if selected {
        theme.colors.foreground.primary
    } else {
        theme.colors.foreground.secondary
    };
    let selected_bg = with_alpha(
        theme.colors.accent.foreground,
        if theme.is_dark { 0.16 } else { 0.10 },
    );

    div()
        .id(id)
        .debug_selector(move || debug_id.to_string())
        .w_full()
        .min_h(ui_scale.px(if has_detail { 64.0 } else { 44.0 }))
        .px(ui_scale.px(12.0))
        .py(ui_scale.px(8.0))
        .flex()
        .items_start()
        .gap_2()
        .rounded(px(theme.radii.row))
        .control_interaction(
            InteractionStyle::new(theme).selection_outline(false),
            InteractionState::default().selected(selected, selected_bg),
        )
        .child(
            div()
                .w(ui_scale.px(16.0))
                // Match the label's line box so the check mark centers on
                // the first text line instead of hugging the row's top.
                .h(ui_scale.design_text(24.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| {
                    d.child(svg_icon(
                        "icons/check.svg",
                        theme.colors.accent.foreground,
                        ui_scale.px(12.0),
                    ))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_size(ui_scale.design_text(16.0))
                        .line_height(ui_scale.design_text(24.0))
                        .text_color(text_color)
                        .child(label.into()),
                )
                .when_some(detail, |this, detail| {
                    this.child(
                        div()
                            .text_size(ui_scale.design_text(14.0))
                            .text_color(theme.colors.foreground.secondary)
                            .line_clamp(1)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(detail),
                    )
                }),
        )
}

pub fn settings_row_separator_color(theme: AppTheme) -> Rgba {
    theme.colors.stroke.subtle
}

pub fn settings_dropdown_background(theme: AppTheme) -> Rgba {
    theme.colors.surface.canvas
}

pub fn settings_dropdown_border_color(theme: AppTheme) -> Rgba {
    if theme.is_dark {
        with_alpha(theme.colors.stroke.default, 0.98)
    } else {
        theme.colors.stroke.default
    }
}

fn selector(id: &SharedString, part: &str) -> impl Fn() -> String + 'static {
    let selector = format!("{id}_{part}");
    move || selector.clone()
}

/// The shell every label/value row shares: padding, separator, and overflow.
fn row_shell(id: &SharedString, theme: AppTheme) -> Stateful<Div> {
    let debug = id.to_string();
    div()
        .id(id.clone())
        .debug_selector(move || debug.clone())
        .w_full()
        .min_h(gpui::rems(72.0 / 16.0))
        .py(gpui::rems(14.0 / 16.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap_4()
        .border_b_1()
        .border_color(settings_row_separator_color(theme))
        .overflow_hidden()
}

fn row_label(id: &SharedString, label: SharedString, theme: AppTheme) -> Div {
    div()
        .debug_selector(selector(id, "label"))
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .child(
            div()
                .text_size(theme.design_text(16.0))
                .line_height(theme.design_text(24.0))
                .line_clamp(1)
                .whitespace_nowrap()
                .overflow_hidden()
                .child(label),
        )
}

fn card_shell(id: SharedString, theme: AppTheme) -> Stateful<Div> {
    let debug = id.to_string();
    div()
        .id(id)
        .debug_selector(move || debug.clone())
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .px(gpui::rems(20.0 / 16.0))
        .pt(gpui::rems(17.0 / 16.0))
        .pb(gpui::rems(6.0 / 16.0))
        .rounded(gpui::rems(8.0 / 16.0))
        .border_1()
        .border_color(theme.colors.stroke.default)
        .bg(theme.colors.surface.canvas)
}

fn card_title(title: SharedString, theme: AppTheme) -> Div {
    div()
        .text_size(theme.design_text(18.0))
        .line_height(theme.design_text(26.0))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.colors.foreground.primary)
        .child(title)
}

/// A titled group of rows.
pub fn settings_card(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    theme: AppTheme,
) -> Stateful<Div> {
    card_shell(id.into(), theme).child(card_title(title.into(), theme).pb_2())
}

/// A card whose title row ends in one compact action.
pub fn settings_card_with_action(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    action: impl IntoElement,
    theme: AppTheme,
) -> Stateful<Div> {
    card_shell(id.into(), theme).child(
        div()
            .w_full()
            .min_w(px(0.0))
            .pb_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                card_title(title.into(), theme)
                    .flex_1()
                    .min_w(px(0.0))
                    .line_clamp(1)
                    .whitespace_nowrap()
                    .overflow_hidden(),
            )
            .child(div().flex_none().pr_2().child(action)),
    )
}

pub fn settings_subsection_heading(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    let id = id.into();
    let debug = id.to_string();
    div()
        .id(id)
        .debug_selector(move || debug.clone())
        .w_full()
        .pt(ui_scale.px(24.0))
        .pb(ui_scale.px(10.0))
        .text_size(theme.design_text(18.0))
        .line_height(theme.design_text(26.0))
        .font_weight(FontWeight::BOLD)
        .text_color(theme.colors.foreground.primary)
        .child(title.into())
}

/// A bordered container for option lists and details below a row.
pub fn settings_detail_container(id: impl Into<SharedString>, theme: AppTheme) -> Stateful<Div> {
    let id = id.into();
    let debug = id.to_string();
    div()
        .id(id)
        .debug_selector(move || debug.clone())
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .rounded(px(theme.radii.row))
        .border_1()
        .border_color(settings_dropdown_border_color(theme))
        .bg(settings_dropdown_background(theme))
        .overflow_hidden()
}

/// A row that opens a list of choices; `value` is the current choice.
pub fn settings_summary_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    expanded: bool,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    settings_summary_row_with_value_prefix(id, label, None, value, expanded, theme, ui_scale)
}

/// A summary row whose value leads with a small visual, such as a theme orb.
pub fn settings_summary_row_with_value_prefix(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    prefix: Option<AnyElement>,
    value: impl Into<SharedString>,
    expanded: bool,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    let id = id.into();
    row_shell(&id, theme)
        .rounded(px(theme.radii.row))
        .control_interaction(InteractionStyle::new(theme), InteractionState::default())
        .child(row_label(&id, label.into(), theme))
        .child(
            div()
                .debug_selector(selector(&id, "value"))
                .w(ui_scale.px(320.0))
                .max_w_full()
                .min_w(px(0.0))
                .flex_none()
                .min_h(super::control_height(ui_scale))
                .px(ui_scale.px(12.0))
                .rounded(ui_scale.px(6.0))
                .border_1()
                .border_color(theme.colors.stroke.default)
                .bg(theme.colors.surface.input)
                .flex()
                .items_center()
                .gap_2()
                .text_size(ui_scale.design_text(16.0))
                .line_height(ui_scale.design_text(24.0))
                .text_color(theme.colors.foreground.primary)
                .overflow_hidden()
                .children(prefix.map(|prefix| div().flex_shrink_0().child(prefix)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .line_clamp(1)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(value.into()),
                )
                .child(div().flex_shrink_0().child(svg_icon(
                    if expanded {
                        "icons/chevron_up.svg"
                    } else {
                        "icons/chevron_down.svg"
                    },
                    theme.colors.foreground.secondary,
                    ui_scale.px(12.0),
                ))),
        )
}

/// A row with an on/off switch; the whole row is the click target.
pub fn settings_toggle_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    toggle_row(
        id.into(),
        label.into(),
        enabled,
        InteractionState::default(),
        theme,
        ui_scale,
    )
}

/// A switch the user cannot change: dimmed and inert.
pub fn settings_disabled_toggle_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    toggle_row(
        id.into(),
        label.into(),
        enabled,
        InteractionState::default().disabled(true),
        theme,
        ui_scale,
    )
}

fn toggle_row(
    id: SharedString,
    label: SharedString,
    enabled: bool,
    state: InteractionState,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    let interaction = InteractionStyle::new(theme).dim_when_disabled(true);
    let color = |color| interaction.color(color, state);
    let separator = color(settings_row_separator_color(theme));
    let text = color(theme.colors.foreground.primary);
    let track_fill = color(if enabled {
        theme.colors.accent.foreground
    } else {
        with_alpha(
            theme.colors.foreground.secondary,
            if theme.is_dark { 0.35 } else { 0.30 },
        )
    });
    let knob_fill = color(gpui::rgba(0xFFFFFFF2));
    row_shell(&id, theme)
        .border_color(separator)
        .rounded(px(theme.radii.row))
        .text_color(text)
        .control_interaction(interaction, state)
        .child(row_label(&id, label, theme))
        .child(
            div()
                .debug_selector(selector(&id, "value"))
                .flex_none()
                .flex()
                .items_center()
                .child(
                    // Toggle-switch visual; the whole row stays the click
                    // target, so this carries no handlers of its own.
                    div()
                        .debug_selector(selector(&id, "track"))
                        .w(ui_scale
                            .row_height(TOGGLE_TRACK_WIDTH_PX, TOGGLE_TRACK_COMFORTABLE_WIDTH_PX))
                        .h(ui_scale
                            .row_height(TOGGLE_TRACK_HEIGHT_PX, TOGGLE_TRACK_COMFORTABLE_HEIGHT_PX))
                        .rounded(px(theme.radii.pill))
                        .flex()
                        .items_center()
                        .p(ui_scale.px(TOGGLE_TRACK_INSET_PX))
                        .bg(track_fill)
                        .when(enabled, |track| track.justify_end())
                        .when(!enabled, |track| track.justify_start())
                        .child(
                            div()
                                .debug_selector(selector(&id, "knob"))
                                .size(ui_scale.row_height(
                                    TOGGLE_KNOB_SIZE_PX,
                                    TOGGLE_KNOB_COMFORTABLE_SIZE_PX,
                                ))
                                .rounded(px(theme.radii.pill))
                                .bg(knob_fill),
                        ),
                ),
        )
}

/// A read-only row: a label and a monospace value, text or an element such
/// as a selectable read-only input.
pub fn settings_info_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: impl IntoElement,
    theme: AppTheme,
) -> Stateful<Div> {
    let id = id.into();
    row_shell(&id, theme)
        .child(row_label(&id, label.into(), theme))
        .child(
            div()
                .debug_selector(selector(&id, "value"))
                .min_w(px(0.0))
                .flex()
                .items_center()
                .justify_end()
                .overflow_hidden()
                .child(
                    div()
                        .min_w(px(0.0))
                        .max_w_full()
                        .text_size(theme.design_text(16.0))
                        .font_family(crate::bundled_fonts::UI_MONOSPACE_FONT_FAMILY)
                        .text_color(theme.colors.foreground.secondary)
                        .line_clamp(1)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(value),
                ),
        )
}

/// A row that opens an external page; `value` names where it goes.
pub fn settings_link_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    let id = id.into();
    let debug = id.to_string();
    div()
        .id(id.clone())
        .debug_selector(move || debug.clone())
        .w_full()
        .px_2()
        .pt_1()
        .pb_3()
        .flex()
        .flex_col()
        .items_stretch()
        .gap_0p5()
        .rounded(px(theme.radii.row))
        .border_b_1()
        .border_color(settings_row_separator_color(theme))
        .control_interaction(InteractionStyle::new(theme), InteractionState::default())
        .child(
            div()
                .debug_selector(selector(&id, "label"))
                .min_w(px(0.0))
                .text_size(ui_scale.design_text(16.0))
                .child(label.into()),
        )
        .child(
            div()
                .debug_selector(selector(&id, "value"))
                .w_full()
                .min_w(px(0.0))
                .flex()
                .items_start()
                .gap_2()
                .text_size(ui_scale.design_text(16.0))
                .text_color(theme.colors.accent.foreground)
                .child(div().flex_1().min_w(px(0.0)).child(value.into()))
                .child(div().flex_shrink_0().child(svg_icon(
                    "icons/open_external.svg",
                    theme.colors.accent.foreground,
                    ui_scale.px(13.0),
                ))),
        )
}

/// A settings page in the navigation column. The caller attaches activation.
pub fn settings_nav_item(
    id: impl Into<SharedString>,
    _icon: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    theme: AppTheme,
    ui_scale: UiScale,
) -> Stateful<Div> {
    let id = id.into();
    let debug = id.to_string();
    let label_debug = selector(&id, "label");
    let text_color = if selected {
        theme.colors.accent.foreground
    } else {
        theme.colors.foreground.primary
    };
    div()
        .id(id)
        .debug_selector(move || debug.clone())
        .w_full()
        .min_h(
            ui_scale
                .px(36.0)
                .max(ui_scale.design_text(24.0) + ui_scale.px(8.0)),
        )
        .px(ui_scale.px(14.0))
        .py(ui_scale.px(4.0))
        .flex()
        .items_center()
        .rounded(ui_scale.px(6.0))
        .overflow_hidden()
        .control_interaction(
            InteractionStyle::new(theme)
                .selection_outline(false)
                .hover(gpui::StyleRefinement::default().bg(theme.colors.accent.subtle_background)),
            InteractionState::default().selected(selected, theme.colors.accent.subtle_background),
        )
        .child(
            div()
                .debug_selector(label_debug)
                .flex_1()
                .min_w(px(0.0))
                .text_size(ui_scale.design_text(17.0))
                .line_height(ui_scale.design_text(24.0))
                .when(selected, |d| d.font_weight(FontWeight::BOLD))
                .text_color(text_color)
                .line_clamp(1)
                .whitespace_nowrap()
                .overflow_hidden()
                .child(label.into()),
        )
}

#[cfg(test)]
mod option_row_tests {
    use super::*;

    struct Options {
        theme: AppTheme,
    }

    impl gpui::Render for Options {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let scale = UiScale::from_percent(100);
            div()
                .w(px(320.0))
                .child(settings_option_row(
                    "option_on",
                    "On",
                    Some("Detail".into()),
                    true,
                    self.theme,
                    scale,
                ))
                .child(settings_option_row(
                    "option_off",
                    "Off",
                    None,
                    false,
                    self.theme,
                    scale,
                ))
        }
    }

    /// Only the selected row is filled; both span their list.
    #[gpui::test]
    fn the_selected_option_row_alone_is_filled(cx: &mut gpui::TestAppContext) {
        let theme = AppTheme::gitcomet_dark();
        let (_view, cx) = cx.add_window_view(|_, _| Options { theme });
        crate::test_support::redraw(cx);
        let selected = with_alpha(theme.colors.accent.foreground, 0.16);
        let fill_of = |cx: &mut gpui::VisualTestContext, selector| {
            crate::test_support::painted_control_quads(cx, selector)
                .into_iter()
                .map(|(fill, _)| fill)
                .collect::<Vec<_>>()
        };
        assert!(fill_of(cx, "option_on").contains(&selected.into()));
        assert!(!fill_of(cx, "option_off").contains(&selected.into()));
        assert_eq!(
            cx.debug_bounds("option_on").unwrap().size.width,
            cx.debug_bounds("option_off").unwrap().size.width
        );
    }
}

#[cfg(test)]
mod toggle_row_tests {
    use super::*;
    use crate::test_support::{assert_color_close, painted_control_quads, redraw, solid_color};
    use palette::IntoColor;

    struct Toggles {
        theme: AppTheme,
    }

    impl gpui::Render for Toggles {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            let scale = UiScale::from_percent(100);
            let theme = self.theme;
            div()
                .w(px(320.0))
                .child(settings_toggle_row("live_on", "On", true, theme, scale))
                .child(settings_disabled_toggle_row(
                    "disabled_on",
                    "On",
                    true,
                    theme,
                    scale,
                ))
                .child(settings_toggle_row("live_off", "Off", false, theme, scale))
                .child(settings_disabled_toggle_row(
                    "disabled_off",
                    "Off",
                    false,
                    theme,
                    scale,
                ))
        }
    }

    #[gpui::test]
    fn a_disabled_toggle_row_paints_its_switch_dimmed(cx: &mut gpui::TestAppContext) {
        let theme = AppTheme::gitcomet_dark();
        let (_view, cx) = cx.add_window_view(|_, _| Toggles { theme });
        redraw(cx);
        let fill = |cx: &mut gpui::VisualTestContext, selector| {
            painted_control_quads(cx, selector)
                .first()
                .and_then(|(fill, _)| solid_color(fill))
        };
        for (live_selector, disabled_selector) in [
            ("live_on_track", "disabled_on_track"),
            ("live_on_knob", "disabled_on_knob"),
            ("live_off_track", "disabled_off_track"),
            ("live_off_knob", "disabled_off_knob"),
        ] {
            let live = fill(cx, live_selector);
            assert!(live.is_some(), "{live_selector}");
            assert_color_close(
                fill(cx, disabled_selector),
                live.map(|color| theme.disabled_color(color)),
            );
        }
    }

    #[test]
    fn a_disabled_toggle_row_dims_its_label_without_element_opacity() {
        let theme = AppTheme::gitcomet_dark();
        let scale = UiScale::from_percent(100);
        let mut live = settings_toggle_row("live", "Live", true, theme, scale);
        let mut disabled = settings_disabled_toggle_row("disabled", "On", true, theme, scale);
        let text = |row: &mut Stateful<Div>| row.style().text.color.map(|c| c.into_color());

        assert_eq!(disabled.style().opacity, None);
        assert_color_close(text(&mut live), Some(theme.colors.foreground.primary));
        assert_color_close(
            text(&mut disabled),
            Some(theme.disabled_color(theme.colors.foreground.primary)),
        );
    }
}

#[cfg(test)]
mod nav_row_tests {
    use super::*;

    struct Navigation {
        before: gpui::FocusHandle,
        activations: usize,
    }

    impl gpui::Render for Navigation {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let theme = AppTheme::gitcomet_light().with_appearance(crate::appearance::Appearance {
                ui_font_size_px: 16,
                ..Default::default()
            });
            let scale = UiScale::from_percent(100).with_appearance(theme.metrics);
            let mut row = settings_nav_item(
                "settings_nav_subject",
                "icons/folder.svg",
                "常规",
                true,
                theme,
                scale,
            );
            assert!(
                row.style().box_shadow.is_none(),
                "a selected page uses a fill, not a button outline"
            );
            div()
                .w(px(252.0))
                .child(
                    div()
                        .id("settings_nav_before")
                        .h(px(1.0))
                        .track_focus(&self.before),
                )
                .child(row.on_activate(
                    false,
                    crate::interaction::ControlActivation::Action,
                    cx.listener(|this, _, _, cx| {
                        this.activations += 1;
                        cx.notify();
                    }),
                ))
        }
    }

    #[gpui::test]
    fn settings_navigation_is_text_only_flat_and_keyboard_activatable(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = cx.add_window_view(|_, cx| Navigation {
            before: cx.focus_handle().tab_index(0).tab_stop(true),
            activations: 0,
        });
        crate::test_support::redraw(cx);
        let nav = cx.debug_bounds("settings_nav_subject").unwrap();
        let label = cx.debug_bounds("settings_nav_subject_label").unwrap();
        assert_eq!(nav.size.height, px(36.0));
        assert_eq!(label.left(), nav.left() + px(14.0));
        assert_eq!(
            label.size.width,
            nav.size.width - px(28.0),
            "the text has no leading icon column"
        );
        cx.update(|window, app| {
            let before = view.read(app).before.clone();
            window.focus(&before, app);
            window.focus_next(app);
        });
        cx.simulate_keystrokes("enter");
        cx.update(|window, app| {
            window.dispatch_event(
                gpui::PlatformInput::KeyUp(gpui::KeyUpEvent {
                    keystroke: gpui::Keystroke::parse("enter").unwrap(),
                }),
                app,
            );
        });
        crate::test_support::redraw(cx);
        cx.update(|_, app| assert_eq!(view.read(app).activations, 1));
    }
}
