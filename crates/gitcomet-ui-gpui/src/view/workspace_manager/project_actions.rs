//! Project actions retain their workspace and directory identity across menus.
use super::{WorkspaceManagerView, components, tr};
use crate::{theme::AppTheme, view::GitCometTooltipExt as _};
use gitcomet_extension_api::{HostedAction, HostedMenuItem};
use gitcomet_state::session::{WorkspaceId, WorkspaceProject};
use gpui::{AnyElement, Context, Window, WindowId, div, prelude::*};

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) struct ProjectTarget {
    pub(super) workspace: WorkspaceId,
    pub(super) project: WorkspaceProject,
    pub(super) index: usize,
}

#[derive(Clone, Copy)]
enum ProjectMenuAction {
    Branch,
    Remotes,
    Copy,
    Source,
}

impl ProjectTarget {
    fn resolve(&self, window: WindowId, cx: &gpui::App) -> Option<WorkspaceProject> {
        let space = crate::workspaces::workspace_for_window(cx, window)?;
        (space.id == self.workspace).then_some(())?;
        space.projects?.into_iter().find(|project| {
            project.id == self.project.id
                && project.source == self.project.source
                && project.workdir == self.project.workdir
                && project.usage() == self.project.usage()
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum PathKind {
    Working,
    Source,
}

impl PathKind {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Working => "workdir",
            Self::Source => "source",
        }
    }
    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Working => "Working directory",
            Self::Source => "Source directory",
        })
    }
    pub(super) fn path(self, project: &WorkspaceProject) -> std::path::PathBuf {
        match self {
            Self::Working => project.workdir.clone(),
            Self::Source => project.source.clone(),
        }
    }
    pub(super) fn copy_label(self) -> &'static str {
        tr(match self {
            Self::Working => "Copy working directory",
            Self::Source => "Copy source directory",
        })
    }
    pub(super) fn open_label(self) -> &'static str {
        tr(match self {
            Self::Working => "Open working directory",
            Self::Source => "Open source directory",
        })
    }
}

impl WorkspaceManagerView {
    pub(super) fn activate_project(
        &self,
        target: ProjectTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.root.clone();
        window.defer(cx, move |window, cx| {
            if let Some(project) = target.resolve(window.window_handle().window_id(), cx) {
                let _ = root.update(cx, |root, cx| {
                    root.activate_or_open_repo_path(project.workdir, cx)
                });
            }
        });
    }

    pub(super) fn open_project_menu(
        &self,
        target: ProjectTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || target.resolve(self.window_id, cx).is_none() {
            return;
        }
        let mut items = vec![
            self.project_menu_action(target.clone(), ProjectMenuAction::Branch, window, cx),
            self.project_menu_action(target.clone(), ProjectMenuAction::Remotes, window, cx),
            self.project_menu_action(
                target.clone(),
                if target.project.uses_independent_copy() {
                    ProjectMenuAction::Source
                } else {
                    ProjectMenuAction::Copy
                },
                window,
                cx,
            ),
            HostedMenuItem::Separator,
        ];
        let weak = cx.weak_entity();
        let captured = target.clone();
        let handle = window.window_handle();
        items.push(
            HostedMenuItem::action(HostedAction::new(tr("Remove project…"), move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if this.busy {
                            return;
                        }
                        if captured.resolve(this.window_id, cx).is_some() {
                            this.remove_confirm = Some(captured.clone());
                            this.body_scroll
                                .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
                            window.focus(&this.remove_cancel_focus, cx);
                            cx.notify();
                        } else {
                            this.project_action_stale(cx);
                        }
                    });
                });
            }))
            .with_icon("icons/trash.svg"),
        );
        crate::view::gitcomet_view_requests::open_hosted_menu_deferred(
            self.root.clone(),
            items,
            format!("workspace_project_more_{}", target.index).into(),
            window.mouse_position(),
            window,
            cx,
        );
    }

    fn project_menu_action(
        &self,
        target: ProjectTarget,
        action: ProjectMenuAction,
        window: &Window,
        cx: &gpui::Context<Self>,
    ) -> HostedMenuItem {
        let label = match action {
            ProjectMenuAction::Branch => crate::i18n::format!("Switch branch…", "切换分支…"),
            ProjectMenuAction::Remotes => tr("Manage remotes…").to_owned(),
            ProjectMenuAction::Copy => tr("Create project copy").to_owned(),
            ProjectMenuAction::Source => tr("Use source directory…").to_owned(),
        };
        let weak = cx.weak_entity();
        let handle = window.window_handle();
        HostedMenuItem::action(HostedAction::new(label, move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.busy {
                        return;
                    }
                    let Some(project) = target.resolve(this.window_id, cx) else {
                        this.project_action_stale(cx);
                        return;
                    };
                    let anchor = gpui::Bounds::new(
                        window.mouse_position(),
                        gpui::size(gpui::px(0.0), gpui::px(0.0)),
                    );
                    match action {
                        ProjectMenuAction::Branch => {
                            crate::view::workspace_branches::defer_project_picker(
                                this.root.clone(),
                                project,
                                anchor,
                                window,
                                cx,
                            )
                        }
                        ProjectMenuAction::Remotes => {
                            crate::view::workspace_branches::defer_project_remotes(
                                this.root.clone(),
                                project,
                                anchor,
                                window,
                                cx,
                            )
                        }
                        ProjectMenuAction::Copy => this.repair_project(project, window, cx),
                        ProjectMenuAction::Source => {
                            this.plan_original_directory(project, window, cx)
                        }
                    }
                });
            });
        }))
    }

    fn project_action_stale(&mut self, cx: &mut Context<Self>) {
        self.messages
            .push(tr("The project changed. Open its menu again.").to_owned());
        cx.notify();
    }

    pub(super) fn project_path_action(
        &mut self,
        target: ProjectTarget,
        kind: PathKind,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = target.resolve(self.window_id, cx) else {
            self.project_action_stale(cx);
            return;
        };
        let path = kind.path(&project);
        if !open {
            crate::clipboard::write_text(
                cx,
                path.display().to_string(),
                crate::clipboard::CopySource::FilePathShortcut,
            );
            return;
        }
        let weak = cx.weak_entity();
        let result = crate::view::platform_open::launch_later(
            crate::view::platform_open::Launch::Directory(path),
            move |error, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if target.resolve(this.window_id, cx).is_some() {
                        this.messages.push(crate::i18n::format!(
                            "Could not open directory: {error}",
                            "无法打开目录：{error}"
                        ));
                        cx.notify();
                    }
                });
            },
            cx,
        );
        if let Err(error) = result {
            self.messages.push(crate::i18n::format!(
                "Could not open directory: {error}",
                "无法打开目录：{error}"
            ));
            cx.notify();
        }
    }

    pub(super) fn removal_confirmation(
        &self,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = self.remove_confirm.clone().expect("confirmation target");
        let current = target.resolve(self.window_id, cx);
        let valid = current.is_some();
        let project = current.as_ref().unwrap_or(&target.project);
        let index = target.index;
        let scale = crate::ui_scale::UiScale::current(cx);
        div()
            .id("workspace_project_removal_confirmation")
            .flex_none()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(gpui::px(theme.radii.panel))
            .bg(theme.colors.surface.canvas)
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(crate::i18n::format!(
                        "Remove project: {}",
                        "移除项目：{}",
                        project.name
                    )),
            )
            .child(
                div()
                    .id("workspace_remove_directory")
                    .truncate()
                    .text_color(theme.colors.foreground.secondary)
                    .child(project.workdir.display().to_string())
                    .gitcomet_tooltip(theme, project.workdir.display().to_string().into()),
            )
            .child(div().text_size(theme.design_text(16.0)).child(tr(if valid {
                "Removes it from this workspace. Project files and Git branches are kept."
            } else {
                "The project changed. Close this confirmation and try again."
            })))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        components::Button::new(
                            format!("workspace_remove_project_{index}"),
                            tr("Confirm removal"),
                        )
                        .style(components::ButtonStyle::Danger)
                        .disabled(self.busy || !valid)
                        .on_click(theme, cx, move |this, _, window, cx| {
                            if this.busy || target.resolve(this.window_id, cx).is_none() {
                                this.project_action_stale(cx);
                                return;
                            }
                            this.remove_confirm = None;
                            let root = this.root.clone();
                            let captured = target.clone();
                            window.defer(cx, move |window, cx| {
                                if let Some(project) =
                                    captured.resolve(window.window_handle().window_id(), cx)
                                {
                                    let _ = root.update(cx, |root, cx| {
                                        root.request_remove_workspace_project(
                                            captured.workspace,
                                            project.workdir,
                                            window,
                                            cx,
                                        )
                                    });
                                }
                            });
                            cx.notify();
                        })
                        .h(components::control_height(scale)),
                    )
                    .child(
                        components::Button::new(
                            format!("workspace_cancel_remove_{index}"),
                            tr("Cancel"),
                        )
                        .focus_handle(self.remove_cancel_focus.clone())
                        .on_click(theme, cx, |this, _, _, cx| {
                            this.remove_confirm = None;
                            cx.notify();
                        })
                        .h(components::control_height(scale)),
                    ),
            )
            .into_any_element()
    }
}
