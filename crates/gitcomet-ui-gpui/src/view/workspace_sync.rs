//! Workspace operations share the shell's native list and command lifecycle.
use super::{GitCometView, components};
use crate::i18n::tr;
use gitcomet_core::services::{CancellationToken, PullMode};
use gitcomet_state::{
    model::CheckedNetworkCommand,
    session::{WorkspaceId, WorkspaceProject},
    store::{AppStore, WorkspaceSyncPreview},
};
use gpui::{AnyElement, FocusHandle, WeakEntity, Window, WindowId, div, prelude::*, px};
use std::{path::Path, sync::Arc};

mod destination;
mod layout;
mod queue;
mod review;
mod routing;
mod scope_summary;
pub(in crate::view) use routing::{ProjectSyncRequest, project_pull_unavailable_reason};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SyncMode {
    Update,
    Push,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Outcome {
    Ready,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

struct SyncRow {
    project: WorkspaceProject,
    preview: Option<WorkspaceSyncPreview>,
    selected: bool,
    destination: Option<gitcomet_core::domain::Upstream>,
    explicit_destination: bool,
    save_tracking: bool,
    outcome: Outcome,
}

pub(super) struct WorkspaceSyncView {
    root: WeakEntity<GitCometView>,
    store: Arc<AppStore>,
    workspace_id: Option<WorkspaceId>,
    window_id: WindowId,
    rows: Vec<SyncRow>,
    mode: SyncMode,
    pull_mode: PullMode,
    pub(super) open: bool,
    scanning: bool,
    running: bool,
    stopped: bool,
    current: Option<(usize, Arc<CheckedNetworkCommand>)>,
    review_cancellation: CancellationToken,
    focus: FocusHandle,
    scroll: gpui::UniformListScrollHandle,
    destination_editor: Option<destination::DestinationEditor>,
    destination_branch: gpui::Entity<components::TextInput>,
    _destination_subscription: gpui::Subscription,
    _poller: Option<gpui::Task<()>>,
}

impl WorkspaceSyncView {
    fn new(
        root: WeakEntity<GitCometView>,
        store: Arc<AppStore>,
        workspace_id: Option<WorkspaceId>,
        projects: Vec<WorkspaceProject>,
        mode: SyncMode,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        let destination_branch = cx.new(|cx| {
            components::TextInput::new(
                components::TextInputOptions {
                    placeholder: tr("Remote branch name").into(),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        let destination_subscription = cx.observe(&destination_branch, |_, _, cx| cx.notify());
        Self {
            root,
            store,
            workspace_id,
            window_id: window.window_handle().window_id(),
            rows: projects
                .into_iter()
                .map(|project| SyncRow {
                    project,
                    preview: None,
                    selected: true,
                    destination: None,
                    explicit_destination: false,
                    save_tracking: false,
                    outcome: Outcome::Ready,
                })
                .collect(),
            mode,
            pull_mode: PullMode::FastForwardOnly,
            open: true,
            scanning: false,
            running: false,
            stopped: false,
            current: None,
            review_cancellation: CancellationToken::new(),
            focus: cx.focus_handle(),
            scroll: gpui::UniformListScrollHandle::new(),
            destination_editor: None,
            destination_branch,
            _destination_subscription: destination_subscription,
            _poller: None,
        }
    }

    fn owns_workspace(&self, cx: &gpui::App) -> bool {
        crate::workspaces::workspace_for_window(cx, self.window_id).map(|workspace| workspace.id)
            == self.workspace_id
    }

    pub(super) fn in_progress(&self, path: Option<&Path>) -> bool {
        self.running
            && self.rows.iter().any(|row| {
                path.is_none_or(|path| path == row.project.workdir)
                    && (row.outcome == Outcome::Running
                        || row.selected && row.outcome == Outcome::Ready)
            })
    }

    pub(super) fn abandon(&mut self) {
        self.review_cancellation.cancel();
        self.stop();
        self.open = false;
    }
}

impl Drop for WorkspaceSyncView {
    fn drop(&mut self) {
        self.abandon();
    }
}

impl GitCometView {
    pub(super) fn execute_workspace_command(
        &mut self,
        command: super::commands::Command,
        window: Option<&mut Window>,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(window) = window else {
            return;
        };
        use super::commands::Command;
        match command {
            Command::WorkspaceCommit => self.open_workspace_commit(window, cx),
            Command::WorkspaceLog => self.show_workspace_log(window, cx),
            Command::WorkspaceUpdate => self.open_workspace_sync(SyncMode::Update, window, cx),
            Command::WorkspacePush => self.open_workspace_sync(SyncMode::Push, window, cx),
            _ => unreachable!("workspace dispatcher only receives workspace commands"),
        }
    }

    pub(super) fn workspace_surface_content(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        self.workspace_sync_content(cx)
            .or_else(|| self.workspace_manager_content(cx))
    }
    pub(super) fn workspace_sync_button(&self, cx: &mut gpui::Context<Self>) -> AnyElement {
        components::Button::new(
            "workspace_mode_sync",
            crate::i18n::format!("Workspace sync…", "工作空间同步…"),
        )
        .style(components::ButtonStyle::Subtle)
        .borderless()
        .start_slot(super::icons::svg_icon(
            "icons/refresh.svg",
            self.theme.colors.foreground.secondary,
            self.scaled_px(14.0),
        ))
        .selected(self.workspace_sync_open(cx))
        .on_click(self.theme, cx, |this, _, window, cx| {
            this.show_workspace_sync(window, cx)
        })
        .into_any_element()
    }
    pub(super) fn workspace_sync_open(&self, cx: &gpui::App) -> bool {
        self.repositories
            .changes
            .sync
            .as_ref()
            .is_some_and(|view| view.read(cx).open)
    }

    pub(super) fn hide_workspace_sync(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(view) = &self.repositories.changes.sync {
            view.update(cx, |view, _| view.open = false);
        }
    }

    fn show_workspace_sync(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self
            .repositories
            .changes
            .sync
            .as_ref()
            .is_some_and(|view| view.read(cx).owns_workspace(cx))
        {
            self.activate_workspace_sync(window, cx);
        } else {
            self.open_workspace_sync(SyncMode::Update, window, cx);
        }
    }

    pub(super) fn open_workspace_sync(
        &mut self,
        mode: SyncMode,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.ensure_workspace_project_tabs(cx);
        let existing = self.repositories.changes.sync.clone();
        if let Some(view) = existing.filter(|view| view.read(cx).running) {
            view.update(cx, |view, _| view.open = true);
        } else {
            let workspace =
                crate::workspaces::workspace_for_window(cx, self.window_handle.window_id());
            let projects = workspace
                .as_ref()
                .and_then(|workspace| workspace.projects.clone())
                .unwrap_or_else(|| {
                    self.state
                        .repos
                        .iter()
                        .map(|repo| WorkspaceProject::existing(repo.spec.workdir.clone()))
                        .collect()
                });
            let root = cx.weak_entity();
            let store = Arc::clone(&self.store);
            let id = workspace.map(|workspace| workspace.id);
            let view =
                cx.new(|cx| WorkspaceSyncView::new(root, store, id, projects, mode, window, cx));
            // Review runs after the root's mutable borrow is released.
            let review = view.clone();
            cx.defer(move |cx| review.update(cx, |view, cx| view.refresh(false, cx)));
            self.repositories.changes.sync = Some(view);
        }
        self.activate_workspace_sync(window, cx);
    }

    fn activate_workspace_sync(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.repositories.manager.open = false;
        self.repositories.changes.open = false;
        if let Some(changes) = &self.repositories.changes.view {
            changes.update(cx, |view, _| view.set_active(false));
        }
        if let Some(view) = &self.repositories.changes.sync {
            view.update(cx, |view, _| view.open = true);
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    pub(super) fn workspace_sync_content(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<AnyElement> {
        let view = self
            .repositories
            .changes
            .sync
            .clone()
            .filter(|view| view.read(cx).open)?;
        Some(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .child(self.workspace_mode_bar(cx))
                .child(div().flex_1().min_h(px(0.0)).child(view))
                .into_any_element(),
        )
    }
}
