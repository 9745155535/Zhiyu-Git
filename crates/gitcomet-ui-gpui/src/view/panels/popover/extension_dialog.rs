//! A dialog whose body an extension supplies. The host owns the frame, the
//! Close button, Escape, click-away, and focus restoration.

use super::*;
use crate::kit::click::PointerClickExt as _;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::view) enum ExtensionDialogPresentation {
    #[default]
    Modal,
    /// A modal whose flex body needs the frame's definite available height.
    FillModal,
    WorkspaceDrawer,
}

/// The open extension dialog's title and content.
pub(in crate::view) struct ExtensionDialog {
    pub(super) id: u64,
    pub(super) title: SharedString,
    presentation: ExtensionDialogPresentation,
    pub(super) content: Option<gpui::AnyView>,
    pub(super) menu: Option<ContextMenuModel>,
    /// Told when the dialog goes, with it.
    pub(super) on_closed: Option<OnClosed>,
    _cancel_on_close: Option<CancelOnClose>,
}

struct CancelOnClose(gitcomet_core::services::CancellationToken);

impl Drop for CancelOnClose {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// What an extension runs once its menu closes, however it closes: chosen
/// from, dismissed, replaced by another popover, or gone with its window.
/// It runs on the app's next turn after the dialog holding it is dropped,
/// never inside the update that dropped it.
pub(in crate::view) struct OnClosed {
    run: Option<gitcomet_extension_api::OnMenuClosed>,
    cx: gpui::AsyncApp,
}

impl OnClosed {
    pub(in crate::view) fn new(run: gitcomet_extension_api::OnMenuClosed, cx: &App) -> Self {
        Self {
            run: Some(run),
            cx: cx.to_async(),
        }
    }
}

impl Drop for OnClosed {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            let cx = self.cx.clone();
            self.cx
                .foreground_executor()
                .spawn(async move { cx.update(run) })
                .detach();
        }
    }
}

pub(super) fn panel(
    this: &mut PopoverHost,
    dialog_id: u64,
    window: &Window,
    cx: &mut gpui::Context<PopoverHost>,
) -> gpui::Div {
    let theme = AppTheme::current(cx);
    let Some(dialog) = this
        .extension_dialog
        .as_ref()
        .filter(|dialog| dialog.id == dialog_id)
    else {
        return div();
    };
    let title = dialog.title.clone();
    let Some(content) = dialog.content.clone() else {
        return div();
    };
    let scale = popover_ui_scale(cx);
    let surface = crate::kit::window_chrome::window_surface_bounds(window);
    // The host starts centered prompts below its fixed top offset. Leave that
    // offset, the frame's 8px padding and a 16px bottom margin outside the body.
    // The title and Close action stay reachable even when an extension's
    // content is taller than the current window or a larger saved UI font.
    let max_height =
        (surface.size.height - scale.px(CENTERED_PROMPT_TOP_OFFSET_PX + 24.0)).max(px(0.0));
    div()
        .flex()
        .flex_col()
        .min_h(px(0.0))
        .max_h(max_height)
        .when(
            dialog.presentation == ExtensionDialogPresentation::FillModal,
            // The centered frame adds p_1 inside this same height cap. A full
            // height child leaves the scaled padding and two 1px borders to
            // its frame; otherwise wheel events can move the entire dialog.
            |panel| panel.h((max_height - scale.px(8.0) - px(2.0)).max(px(0.0))),
        )
        .min_w(DIALOG_440_WIDTH.preferred_px(scale))
        .max_w(DIALOG_440_WIDTH.max_px(scale))
        .p(scale.px(28.0))
        .gap(scale.px(14.0))
        .child(popover_title(theme, title).flex_none())
        .child(popover_rule(theme).flex_none())
        .child(
            div()
                .id("extension_dialog_content")
                .debug_selector(|| "extension_dialog_content".to_string())
                .min_h(px(0.0))
                .flex_1()
                .when(
                    dialog.presentation == ExtensionDialogPresentation::FillModal,
                    |body| body.overflow_hidden(),
                )
                .when(
                    dialog.presentation != ExtensionDialogPresentation::FillModal,
                    |body| body.overflow_y_scroll().px_2().py_1(),
                )
                .child(content),
        )
        .child(popover_rule(theme).flex_none())
        .child(prompt_footer_row().flex_none().justify_end().child(
            components::Button::new("extension_dialog_close", crate::i18n::tr("Close")).on_click(
                theme,
                cx,
                |this, _e, window, cx| {
                    this.close_popover_and_restore_focus(window, cx);
                },
            ),
        ))
}

pub(super) fn drawer_id(this: &PopoverHost, kind: &PopoverKind) -> Option<u64> {
    let PopoverKind::Hosted { id, menu: false } = kind else {
        return None;
    };
    this.extension_dialog
        .as_ref()
        .filter(|dialog| {
            dialog.id == *id
                && dialog.presentation == ExtensionDialogPresentation::WorkspaceDrawer
                && dialog.content.is_some()
        })
        .map(|dialog| dialog.id)
}

/// Uses the same host model, tab scope and dismissal path as a modal. Only the
/// explicitly selected presentation changes placement; titles never select it.
pub(super) fn drawer_layer(
    this: &mut PopoverHost,
    id: u64,
    window: &Window,
    cx: &mut gpui::Context<PopoverHost>,
) -> gpui::AnyElement {
    let theme = AppTheme::current(cx);
    let scale = popover_ui_scale(cx);
    let surface = crate::kit::window_chrome::window_surface_bounds(window);
    let Some(dialog) = this
        .extension_dialog
        .as_ref()
        .filter(|dialog| dialog.id == id)
    else {
        return div().into_any_element();
    };
    let title = dialog.title.clone();
    let Some(content) = dialog.content.clone() else {
        return div().into_any_element();
    };
    let top = px(48.0) + scale.px(54.0);
    let bottom = scale.px(38.0);
    let height = (surface.size.height - top - bottom).max(px(0.0));
    let width = scale.px(516.0).min(surface.size.width).max(px(0.0));
    let header = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(scale.px(12.0))
        .px(scale.px(24.0))
        .py(scale.px(22.0))
        .border_b_1()
        .border_color(theme.colors.stroke.subtle)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(scale.design_text(26.0))
                .line_height(scale.design_text(34.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            components::Button::new("workspace_drawer_close", "×")
                .on_click(theme, cx, |this, _, window, cx| {
                    this.close_popover_and_restore_focus(window, cx);
                })
                .size(scale.px(30.0)),
        );
    let drawer = div()
        .id("workspace_drawer")
        .debug_selector(|| "workspace_drawer".to_owned())
        .absolute()
        .top(surface.top() + top)
        .right_0()
        .w(width)
        .h(height)
        .flex()
        .flex_col()
        .min_h(px(0.0))
        .bg(theme.colors.surface.canvas)
        .border_l_1()
        .border_color(theme.colors.stroke.subtle)
        .shadow_md()
        .text_size(scale.design_text(16.0))
        .text_color(theme.colors.foreground.primary)
        .on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()))
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            let _ = this
                .tooltip_host
                .update(cx, |host, cx| host.on_mouse_moved(event.position, cx));
        }))
        .occlude()
        .child(header)
        .child(
            div()
                .id("extension_dialog_content")
                .debug_selector(|| "extension_dialog_content".to_owned())
                .flex_1()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .overflow_hidden()
                .child(content),
        );
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .key_context("PopoverPrompt")
        .on_action(cx.listener(PopoverHost::dismiss_prompt))
        .child(
            components::modal_scrim(theme)
                .id("workspace_drawer_scrim")
                .on_pointer_click(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.close_popover_and_restore_focus(window, cx);
                    }),
                ),
        )
        .child(this.tab_scope.wrap(drawer))
        .into_any_element()
}

impl PopoverHost {
    pub(in crate::view) fn workspace_drawer_is_open(&self) -> bool {
        self.popover
            .as_ref()
            .is_some_and(|kind| drawer_id(self, kind).is_some())
    }

    pub(in crate::view) fn set_dialog_presentation(
        &mut self,
        id: u64,
        presentation: ExtensionDialogPresentation,
    ) {
        if let Some(dialog) = self
            .extension_dialog
            .as_mut()
            .filter(|dialog| dialog.id == id)
        {
            dialog.presentation = presentation;
        }
    }

    pub(in crate::view) fn close_for_gate(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self
            .popover
            .as_ref()
            .is_some_and(|kind| !kind.survives_gate())
        {
            self.close_popover_and_restore_focus(window, cx);
        }
    }

    pub(in crate::view) fn open_extension_dialog(
        &mut self,
        dialog_id: u64,
        title: SharedString,
        content: gpui::AnyView,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.extension_dialog = Some(ExtensionDialog {
            id: dialog_id,
            title,
            content: Some(content),
            menu: None,
            on_closed: None,
            _cancel_on_close: None,
            presentation: ExtensionDialogPresentation::Modal,
        });
        self.open_popover_centered(
            PopoverKind::Hosted {
                id: dialog_id,
                menu: false,
            },
            window,
            cx,
        );
    }

    pub(in crate::view) fn open_hosted_menu(
        &mut self,
        id: u64,
        items: Vec<gitcomet_extension_api::HostedMenuItem>,
        anchor: Point<Pixels>,
        on_closed: Option<OnClosed>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.set_hosted_menu(id, items);
        if let Some(dialog) = &mut self.extension_dialog {
            dialog.on_closed = on_closed;
        }
        self.open_popover_at(PopoverKind::Hosted { id, menu: true }, anchor, window, cx);
    }

    /// Holds `items` as hosted menu `id`, for a `PopoverKind::Hosted` menu
    /// the caller opens where it belongs.
    pub(in crate::view) fn set_hosted_menu(
        &mut self,
        id: u64,
        items: Vec<gitcomet_extension_api::HostedMenuItem>,
    ) {
        let (entries, tooltips) = hosted_menu_entries(items, 0);
        self.extension_dialog = Some(ExtensionDialog {
            id,
            presentation: ExtensionDialogPresentation::Modal,
            title: "".into(),
            content: None,
            menu: Some(ContextMenuModel::new(entries).with_entry_tooltips(tooltips)),
            on_closed: None,
            _cancel_on_close: None,
        });
    }

    pub(in crate::view) fn reanchor_hosted(
        &mut self,
        id: u64,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(kind @ PopoverKind::Hosted { id: current, .. }) = self.popover.clone()
            && id == current
        {
            self.open_popover_at(kind, anchor, window, cx);
        }
    }

    /// Revoke pending work when the dialog model closes, even if the renderer
    /// still retains the old content view until its next frame.
    pub(in crate::view) fn cancel_when_dialog_closes(
        &mut self,
        id: u64,
        cancellation: gitcomet_core::services::CancellationToken,
    ) {
        if let Some(dialog) = self
            .extension_dialog
            .as_mut()
            .filter(|dialog| dialog.id == id)
        {
            dialog._cancel_on_close = Some(CancelOnClose(cancellation));
        } else {
            cancellation.cancel();
        }
    }

    /// Closes dialog `dialog_id` if it is still the one showing.
    pub(in crate::view) fn close_extension_dialog(
        &mut self,
        dialog_id: u64,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if matches!(self.popover, Some(PopoverKind::Hosted { id, .. }) if id == dialog_id) {
            self.close_popover_and_restore_focus(window, cx);
        }
    }
}

/// An extension's menu items as context menu entries, and their tooltips by
/// entry index counted from `first`.
pub(in crate::view) fn hosted_menu_entries(
    items: Vec<gitcomet_extension_api::HostedMenuItem>,
    first: usize,
) -> (Vec<ContextMenuItem>, FxHashMap<usize, SharedString>) {
    use gitcomet_extension_api::HostedMenuItem;
    let mut entries = Vec::with_capacity(items.len());
    let mut tooltips = FxHashMap::default();
    for item in items {
        let entry = match item {
            HostedMenuItem::Action {
                action,
                icon,
                disabled,
                tooltip,
                ..
            } => {
                if let Some(tooltip) = tooltip {
                    tooltips.insert(first + entries.len(), tooltip);
                }
                ContextMenuItem::Entry {
                    label: action.label().clone(),
                    icon,
                    shortcut: None,
                    disabled,
                    action: Box::new(ContextMenuAction::Hosted(action)),
                }
            }
            HostedMenuItem::Header(label) => ContextMenuItem::Header(label.into()),
            HostedMenuItem::Separator => ContextMenuItem::Separator,
            _ => continue,
        };
        entries.push(entry);
    }
    (entries, tooltips)
}
