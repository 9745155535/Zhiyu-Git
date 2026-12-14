//! The shell's check-box treatment, shared by workspace lists.
use crate::{
    theme::{AppTheme, with_alpha},
    ui_scale::UiScale,
};
use gpui::{Div, div, prelude::*};

#[derive(Clone, Copy)]
pub enum SelectionMark {
    Unchecked,
    Mixed,
    Checked,
}

pub fn selection_mark(
    theme: AppTheme,
    scale: UiScale,
    state: SelectionMark,
    disabled: bool,
) -> Div {
    let selected = !matches!(state, SelectionMark::Unchecked);
    let dim = |color: gpui::Rgba| {
        if disabled {
            with_alpha(color, color.alpha * 0.45)
        } else {
            color
        }
    };
    let foreground = dim(theme.colors.surface.canvas);
    div()
        .size(scale.px(14.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(scale.px(theme.radii.control.min(4.0)))
        .border_1()
        .border_color(dim(if selected {
            theme.colors.accent.foreground
        } else {
            theme.colors.stroke.default
        }))
        .when(selected, |d| d.bg(dim(theme.colors.accent.foreground)))
        .when(matches!(state, SelectionMark::Checked), |d| {
            d.child(crate::view::icons::svg_icon(
                "icons/check.svg",
                foreground,
                scale.px(10.0),
            ))
        })
        .when(matches!(state, SelectionMark::Mixed), |d| {
            d.child(div().w(scale.px(8.0)).h(scale.px(2.0)).bg(foreground))
        })
}
