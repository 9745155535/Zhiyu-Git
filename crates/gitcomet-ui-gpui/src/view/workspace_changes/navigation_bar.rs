//! Shared production page navigation; actions retain the real workspace state.
use super::{GitCometView, components};
use gpui::{AnyElement, FontWeight, div, prelude::*};

#[derive(Clone, Copy)]
enum WorkspacePage {
    Changes,
    Log,
    Manage,
}

impl GitCometView {
    pub(super) fn workspace_navigation_bar(&mut self, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = self.theme;
        div()
            .id("workspace_navigation_bar")
            .overflow_x_scroll()
            .flex()
            .items_center()
            .h(self.scaled_px(54.0))
            .gap(self.scaled_px(6.0))
            .px(self.scaled_px(10.0))
            .bg(theme.colors.surface.canvas)
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(self.workspace_page_tab(WorkspacePage::Changes, cx))
            .child(self.workspace_page_tab(WorkspacePage::Log, cx))
            .child(self.workspace_page_tab(WorkspacePage::Manage, cx))
            .child(div().flex_1())
            .child(self.workspace_sync_button(cx))
            .child(
                components::Button::new("workspace_settings", crate::i18n::tr("Settings"))
                    .style(components::ButtonStyle::Subtle)
                    .borderless()
                    .start_slot(crate::view::icons::svg_icon(
                        "icons/cog.svg",
                        theme.colors.foreground.primary,
                        self.scaled_px(20.0),
                    ))
                    .on_click(theme, cx, |_, _, _, cx| {
                        cx.defer(crate::view::open_settings_window)
                    })
                    .px(self.scaled_px(20.0))
                    .text_size(theme.design_text(18.0)),
            )
            .when(self.repositories.manager.open, |d| {
                d.child(
                    components::Button::new("workspace_manager_back", "")
                        .style(components::ButtonStyle::Subtle)
                        .start_slot(crate::view::icons::svg_icon(
                            "icons/arrow_left.svg",
                            theme.colors.foreground.secondary,
                            self.scaled_px(20.0),
                        ))
                        .on_click(theme, cx, |this, _, window, cx| {
                            this.repositories.manager.open = false;
                            if this.repositories.changes.open
                                && let Some(changes) = &this.repositories.changes.view
                            {
                                changes.update(cx, |view, cx| {
                                    view.set_active(true);
                                    view.refresh(cx);
                                });
                            }
                            if this.is_home_screen_active() {
                                let focus = this.home.read(cx).search_focus_handle(cx);
                                window.focus(&focus, cx);
                            }
                            cx.notify();
                        }),
                )
            })
            .into_any_element()
    }

    fn workspace_page_tab(&self, page: WorkspacePage, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = self.theme;
        let (id, label, icon, active, disabled) = match page {
            WorkspacePage::Changes => (
                "workspace_mode_changes",
                "Workspace changes",
                "icons/git_branch.svg",
                self.repositories.changes.open && !self.repositories.manager.open,
                !self.has_repo_tabs()
                    && !crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
                        .is_some_and(|workspace| !workspace.repositories.is_empty()),
            ),
            WorkspacePage::Log => (
                "workspace_mode_log",
                "Git Log",
                "icons/history.svg",
                !self.repositories.changes.open
                    && !self.repositories.manager.open
                    && !self.workspace_sync_open(cx),
                !self.has_repo_tabs(),
            ),
            WorkspacePage::Manage => (
                "workspace_mode_manage",
                "Manage workspaces",
                "icons/folder_check.svg",
                self.repositories.manager.open,
                false,
            ),
        };
        let color = if active {
            theme.colors.accent.foreground
        } else {
            theme.colors.foreground.primary
        };
        components::Button::new(id, crate::i18n::tr(label))
            .disabled(disabled)
            .style(components::ButtonStyle::Subtle)
            .borderless()
            .text_color(color)
            .start_slot(
                crate::view::icons::svg_icon(icon, color, self.scaled_px(21.0))
                    .mr(self.scaled_px(4.0)),
            )
            .on_click(theme, cx, move |this, _, window, cx| match page {
                WorkspacePage::Changes => this.show_workspace_changes(window, cx),
                WorkspacePage::Log => this.show_workspace_log(window, cx),
                WorkspacePage::Manage => this.open_workspace_manager(window, cx),
            })
            .flex_none()
            .h(self.scaled_px(54.0))
            .px(self.scaled_px(26.0))
            .gap(self.scaled_px(12.0))
            .rounded(gpui::px(0.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(theme.design_text(18.0))
            .border_b(self.scaled_px(3.0))
            .border_color(if active {
                theme.colors.accent.solid
            } else {
                gpui::rgba(0x00000000)
            })
            .into_any_element()
    }
}
