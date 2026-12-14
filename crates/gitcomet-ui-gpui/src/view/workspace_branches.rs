//! Project branch menus retain the selected workspace, checkout and repository lifetime.
use super::GitCometTooltipExt as _;
use super::{BranchPickerPurpose, GitCometView, PopoverKind, components};
use crate::i18n::tr;
use gitcomet_state::{
    model::{AppState, Loadable, RepoId, RepoState},
    session::{WorkspaceId, WorkspaceProject},
};
use gpui::{App, Bounds, Pixels, Window, WindowId};

mod sidebar_checkout;
pub(in crate::view) use sidebar_checkout::SidebarCheckoutTarget;

pub(super) struct BranchButtonOptions {
    pub(super) max_width: Option<f32>,
    pub(super) disabled: bool,
    pub(super) composite: bool,
}

pub(super) fn branch_button<Owner: 'static>(
    id: String,
    project: WorkspaceProject,
    branch: Option<String>,
    options: BranchButtonOptions,
    root: gpui::WeakEntity<GitCometView>,
    cx: &mut gpui::Context<Owner>,
) -> gpui::AnyElement {
    use gpui::prelude::*;
    let theme = crate::theme::AppTheme::current(cx);
    let scale = crate::ui_scale::UiScale::current(cx);
    let label = branch.unwrap_or_else(|| {
        tr(if project.head.is_some() {
            "Detached HEAD"
        } else {
            "Branch not loaded"
        })
        .to_owned()
    });
    let tooltip = format!(
        "{}\n{} · {label}\n{}",
        tr("Switch project branch"),
        project.name,
        project.workdir.display()
    );
    let selector = id.clone();
    let button = components::Button::new(id, label)
        .style(components::ButtonStyle::Subtle)
        .truncate_label()
        .disabled(options.disabled);
    let button = if options.composite {
        button.no_focus()
    } else {
        button
    };
    button
        .start_slot(super::icons::svg_icon(
            "icons/git_branch.svg",
            theme.colors.foreground.secondary,
            scale.px(12.0),
        ))
        .end_slot(super::icons::svg_icon(
            "icons/chevron_down.svg",
            theme.colors.foreground.secondary,
            scale.px(10.0),
        ))
        .on_click_with_bounds(theme, cx, move |_, _, bounds, window, cx| {
            defer_project_picker(root.clone(), project.clone(), bounds, window, cx);
        })
        .min_w(gpui::px(0.0))
        .when_some(options.max_width, |button, width| {
            button.max_w(scale.px(width))
        })
        .when(options.max_width.is_none(), |button| button.w_full())
        .h(components::in_row_control_height(scale))
        .debug_selector(move || selector.clone())
        .gitcomet_tooltip(theme, tooltip.into())
        .into_any_element()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WorkspaceBranchScope {
    pub(super) window: WindowId,
    pub(super) workspace: WorkspaceId,
    pub(super) project: u128,
    pub(super) repo_id: RepoId,
    lifetime: u64,
    independent: bool,
}

impl WorkspaceBranchScope {
    pub(in crate::view) fn repository(self, state: &AppState) -> Option<&RepoState> {
        state
            .repos
            .iter()
            .find(|repo| repo.id == self.repo_id && repo.lifetime() == self.lifetime)
    }

    pub(in crate::view) fn is_current(self, cx: &App, state: &AppState) -> bool {
        let Some(repo) = self.repository(state) else {
            return false;
        };
        state.active_repo == Some(self.repo_id)
            && matches!(repo.open, Loadable::Ready(()))
            && crate::workspaces::workspace_for_window(cx, self.window).is_some_and(|space| {
                space.id == self.workspace
                    && space.projects.as_ref().is_some_and(|projects| {
                        projects.iter().any(|project| {
                            project.id.as_u128() == self.project
                                && project.workdir == repo.spec.workdir
                                && project.uses_independent_copy() == self.independent
                        })
                    })
            })
    }
}

#[derive(Clone)]
struct ProjectTarget {
    window: WindowId,
    workspace: WorkspaceId,
    project: WorkspaceProject,
}

impl ProjectTarget {
    fn is_current(&self, cx: &App) -> bool {
        crate::workspaces::workspace_for_window(cx, self.window).is_some_and(|space| {
            space.id == self.workspace
                && space.projects.as_ref().is_some_and(|projects| {
                    projects.iter().any(|project| {
                        project.id == self.project.id
                            && project.workdir == self.project.workdir
                            && project.source == self.project.source
                            && project.usage() == self.project.usage()
                    })
                })
        })
    }
}

pub(super) struct PendingProjectBranchPicker {
    target: ProjectTarget,
    purpose: ProjectMenuPurpose,
    anchor: Bounds<Pixels>,
    open_failure: Option<(gitcomet_core::filesystem::OperationId, String)>,
    _state_subscription: gpui::Subscription,
    _catalog_subscription: gpui::Subscription,
    _timeout: gpui::Task<()>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ProjectMenuPurpose {
    Branches,
    Remotes,
}

impl ProjectMenuPurpose {
    fn load_failure(self) -> &'static str {
        match self {
            Self::Branches => "Could not load project branches",
            Self::Remotes => "Could not load project remotes",
        }
    }
}

/// Parent navigation runs after the project row's entity update has finished.
pub(super) fn defer_project_picker<Owner: 'static>(
    root: gpui::WeakEntity<GitCometView>,
    project: WorkspaceProject,
    anchor: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui::Context<Owner>,
) {
    defer_project_menu(
        root,
        project,
        anchor,
        ProjectMenuPurpose::Branches,
        window,
        cx,
    );
}

/// Uses the same project identity and asynchronous loading guards as the branch menu.
pub(super) fn defer_project_remotes<Owner: 'static>(
    root: gpui::WeakEntity<GitCometView>,
    project: WorkspaceProject,
    anchor: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut gpui::Context<Owner>,
) {
    defer_project_menu(
        root,
        project,
        anchor,
        ProjectMenuPurpose::Remotes,
        window,
        cx,
    );
}

fn defer_project_menu<Owner: 'static>(
    root: gpui::WeakEntity<GitCometView>,
    project: WorkspaceProject,
    anchor: Bounds<Pixels>,
    purpose: ProjectMenuPurpose,
    window: &mut Window,
    cx: &mut gpui::Context<Owner>,
) {
    let handle = window.window_handle();
    let target = crate::workspaces::workspace_for_window(cx, handle.window_id()).map(|space| {
        ProjectTarget {
            window: handle.window_id(),
            workspace: space.id,
            project,
        }
    });
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            let _ = root.update(cx, |root, cx| {
                root.request_project_branch_picker(target, anchor, purpose, window, cx)
            });
        });
    });
}

impl GitCometView {
    pub(in crate::view) fn project_branch_edits_ready(&self, repo_id: RepoId, cx: &App) -> bool {
        let documents = &self.ui_model.read(cx).documents;
        documents.dirty_paths(repo_id).is_empty() && documents.pending_paths(repo_id).is_empty()
    }

    fn request_project_branch_picker(
        &mut self,
        target: Option<ProjectTarget>,
        anchor: Bounds<Pixels>,
        purpose: ProjectMenuPurpose,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(target) = target.filter(|target| target.is_current(cx)) else {
            self.branch_picker_notice("The project changed. Open its menu again.", cx);
            return;
        };
        if !self.store.snapshot().git_runtime.is_available() {
            self.branch_picker_notice(
                "Git is not available. Check Git settings and try again.",
                cx,
            );
            return;
        }
        let open_failure = self
            .store
            .snapshot()
            .repository_open_failures
            .get(&target.project.workdir)
            .cloned();
        if purpose == ProjectMenuPurpose::Branches
            && self
                .state
                .repos
                .iter()
                .find(|repo| repo.spec.workdir == target.project.workdir)
                .is_some_and(|repo| !self.project_branch_edits_ready(repo.id, cx))
        {
            self.branch_picker_notice("Save project editor changes before changing branches.", cx);
            return;
        }
        self.popover_host
            .update(cx, |host, cx| host.close_popover(cx));
        self.activate_or_open_repo_path(target.project.workdir.clone(), cx);
        let state_subscription =
            cx.observe_in(&self.ui_model.clone(), window, |_, _, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    this.advance_project_branch_picker(window, cx)
                });
            });
        let catalog_subscription =
            cx.observe_global_in::<crate::workspaces::WorkspaceManager>(window, |_, window, cx| {
                cx.defer_in(window, |this, window, cx| {
                    this.advance_project_branch_picker(window, cx)
                });
            });
        let timeout = cx.spawn_in(window, async |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(30))
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                if this.repositories.pending_branch_picker.take().is_some() {
                    this.branch_picker_notice(
                        "The project is still loading. Open its menu again after loading finishes.",
                        cx,
                    );
                }
            });
        });
        self.repositories.pending_branch_picker = Some(PendingProjectBranchPicker {
            target,
            purpose,
            anchor,
            open_failure,
            _state_subscription: state_subscription,
            _catalog_subscription: catalog_subscription,
            _timeout: timeout,
        });
        self.advance_project_branch_picker(window, cx);
    }

    fn branch_picker_notice(&mut self, message: &'static str, cx: &mut gpui::Context<Self>) {
        self.push_toast(components::ToastKind::Warning, tr(message).to_owned(), cx);
    }

    fn advance_project_branch_picker(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let Some(pending) = &self.repositories.pending_branch_picker else {
            return;
        };
        if !pending.target.is_current(cx) {
            self.repositories.pending_branch_picker = None;
            self.branch_picker_notice("The project changed. Open its menu again.", cx);
            return;
        }
        let snapshot = self.ui_model.read(cx).state.clone();
        if let Some((_, message)) = snapshot
            .repository_open_failures
            .get(&pending.target.project.workdir)
            .filter(|failure| Some(*failure) != pending.open_failure.as_ref())
        {
            let message = format!(
                "{}: {}\n{message}",
                tr(pending.purpose.load_failure()),
                pending.target.project.name
            );
            self.repositories.pending_branch_picker = None;
            self.push_toast(components::ToastKind::Error, message, cx);
            return;
        }
        let Some(repo) = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == pending.target.project.workdir)
        else {
            return;
        };
        if let Loadable::Error(error) = &repo.open {
            let message = format!(
                "{}: {}\n{error}",
                tr(pending.purpose.load_failure()),
                pending.target.project.name
            );
            self.repositories.pending_branch_picker = None;
            self.push_toast(components::ToastKind::Error, message, cx);
            return;
        }
        if !matches!(repo.open, Loadable::Ready(())) || snapshot.active_repo != Some(repo.id) {
            return;
        }
        let pending = self.repositories.pending_branch_picker.take().unwrap();
        if pending.purpose == ProjectMenuPurpose::Branches && repo.is_bare() {
            self.branch_picker_notice(
                "A bare repository has no working directory for switching branches.",
                cx,
            );
            return;
        }
        let scope = WorkspaceBranchScope {
            window: pending.target.window,
            workspace: pending.target.workspace,
            project: pending.target.project.id.as_u128(),
            repo_id: repo.id,
            lifetime: repo.lifetime(),
            independent: pending.target.project.uses_independent_copy(),
        };
        let kind = match pending.purpose {
            ProjectMenuPurpose::Branches => PopoverKind::BranchPicker {
                purpose: BranchPickerPurpose::WorkspaceCheckout(scope),
            },
            ProjectMenuPurpose::Remotes => {
                PopoverKind::remote(scope.repo_id, super::RemotePopoverKind::Manage { scope })
            }
        };
        self.open_popover_for_bounds(kind, pending.anchor, window, cx);
    }
}

#[cfg(test)]
mod tests;
