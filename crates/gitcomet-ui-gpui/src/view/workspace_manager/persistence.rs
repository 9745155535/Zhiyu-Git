//! A native inline error, mounted even while empty so save results repaint it.
use crate::{
    i18n::tr,
    theme::AppTheme,
    ui_scale::UiScale,
    view::{GitCometTooltipExt, components, icons::svg_icon},
};
use gpui::{AnyElement, Render, Window, div, prelude::*};

pub(super) struct WorkspacePersistenceBanner {
    _subscription: gpui::Subscription,
}

impl WorkspacePersistenceBanner {
    pub(super) fn new(cx: &mut gpui::Context<Self>) -> Self {
        Self {
            _subscription: cx
                .observe_global::<crate::workspaces::WorkspaceManager>(|_, cx| cx.notify()),
        }
    }
}

impl Render for WorkspacePersistenceBanner {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        workspace_save_feedback(cx)
    }
}

pub(in crate::view) fn workspace_save_feedback<Owner: 'static>(
    cx: &mut gpui::Context<Owner>,
) -> AnyElement {
    let Some(error) = crate::workspaces::workspace_save_error(cx) else {
        return div()
            .flex_none()
            .w_full()
            .min_h(gpui::px(0.0))
            .into_any_element();
    };
    let theme = AppTheme::current(cx);
    let scale = UiScale::current(cx);
    let retrying = crate::workspaces::workspace_save_retrying(cx);
    let details = error.clone();
    div().id("workspace_save_failure").flex_none().w_full().px_3().py_2()
        .debug_selector(|| "workspace_save_failure".to_owned())
        .flex().items_center().flex_wrap().gap_2()
        .bg(theme.colors.surface.panel).border_b_1().border_color(theme.colors.stroke.subtle)
        .child(svg_icon("icons/warning.svg", theme.colors.status.danger.foreground, scale.px(14.0)))
        .child(div().flex_1().min_w(scale.px(0.0)).text_size(theme.design_text(16.0)).text_color(theme.colors.status.danger.foreground)
            .child(tr("Workspace configuration is not saved. Check configuration folder write access and retry.")))
        .child(components::Button::new("workspace_save_retry", tr(if retrying { "Saving…" } else { "Retry save" }))
            .style(components::ButtonStyle::Outlined).disabled(retrying)
            .on_click(theme, cx, |_, _, _, cx| crate::workspaces::retry_workspace_save(cx)))
        .child(components::Button::new("workspace_save_copy_details", tr("Copy details"))
            .style(components::ButtonStyle::Subtle)
            .on_click(theme, cx, move |_, _, _, cx| crate::clipboard::write_text(cx, details.clone(), crate::clipboard::CopySource::ErrorDetails)))
        .gitcomet_tooltip(theme, error.into())
        .into_any_element()
}
