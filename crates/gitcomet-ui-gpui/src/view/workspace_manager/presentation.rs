//! View-local disclosure state and the grouped project-discovery entry.
use super::{WorkspaceManagerView, tr};
use gitcomet_extension_api::{HostedAction, HostedMenuItem};
use gpui::Window;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct State {
    pub(super) create_open: bool,
    pub(super) settings_open: bool,
}

impl WorkspaceManagerView {
    pub(super) fn show_create_form(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        self.presentation.create_open = true;
        let focus = self.name.read(cx).focus_handle();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn open_add_options(&self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        let Some(workspace) = self.current(cx).map(|space| space.id) else {
            return;
        };
        let items = [
            (0, "Add existing projects"),
            (1, "Scan parent folder"),
            (2, "Import IDEA workspace"),
        ]
        .into_iter()
        .map(|(mode, label)| {
            let weak = cx.weak_entity();
            let handle = window.window_handle();
            HostedMenuItem::action(HostedAction::new(tr(label), move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if !this.busy && this.current(cx).is_some_and(|space| space.id == workspace)
                        {
                            this.choose(mode, window, cx);
                        }
                    });
                });
            }))
        })
        .collect();
        crate::view::gitcomet_view_requests::open_hosted_menu_deferred(
            self.root.clone(),
            items,
            "workspace_add_options".into(),
            window.mouse_position(),
            window,
            cx,
        );
    }
}
