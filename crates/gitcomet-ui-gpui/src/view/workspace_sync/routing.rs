//! Ordinary native-project toolbar actions enter the same reviewed sync flow.
use super::{GitCometView, SyncMode, components, tr};
use crate::view::{Msg, PopoverKind, PushRequest, push_request};
use gitcomet_state::{
    model::{LargeFileSettings, Loadable, RepoId, RepoState},
    session::{WorkspaceId, WorkspaceProject},
};
use gpui::{Context, Pixels, Point, Window, WindowId};
use std::path::PathBuf;

pub(in crate::view) struct ProjectSyncRequest {
    repo_id: RepoId,
    lifetime: u64,
    workdir: PathBuf,
    workspace: Option<WorkspaceId>,
    project: Option<WorkspaceProject>,
    window: WindowId,
    mode: SyncMode,
    anchor: Option<Point<Pixels>>,
}

impl ProjectSyncRequest {
    pub(in crate::view) fn new(
        repo: &RepoState,
        mode: SyncMode,
        anchor: Option<Point<Pixels>>,
        window: &Window,
        cx: &gpui::App,
    ) -> Self {
        let space = crate::workspaces::workspace_for_window(cx, window.window_handle().window_id());
        let project = space
            .as_ref()
            .and_then(|space| space.projects.as_ref())
            .and_then(|projects| {
                projects
                    .iter()
                    .find(|project| project.workdir == repo.spec.workdir)
            })
            .cloned();
        Self {
            repo_id: repo.id,
            lifetime: repo.lifetime(),
            workdir: repo.spec.workdir.clone(),
            workspace: space.map(|space| space.id),
            project,
            window: window.window_handle().window_id(),
            mode,
            anchor,
        }
    }

    fn is_current(&self, root: &GitCometView, cx: &gpui::App) -> bool {
        let state = root.store.snapshot();
        let space = crate::workspaces::workspace_for_window(cx, self.window);
        let project = space
            .as_ref()
            .and_then(|space| space.projects.as_ref())
            .and_then(|projects| {
                projects
                    .iter()
                    .find(|project| project.workdir == self.workdir)
            });
        root.window_handle.window_id() == self.window
            && root.active_repo_id() == Some(self.repo_id)
            && root.active_repo().is_some_and(|repo| {
                repo.lifetime() == self.lifetime && repo.spec.workdir == self.workdir
            })
            && state.active_repo == Some(self.repo_id)
            && state.repos.iter().any(|repo| {
                repo.id == self.repo_id
                    && repo.lifetime() == self.lifetime
                    && repo.spec.workdir == self.workdir
            })
            && space.as_ref().map(|space| space.id) == self.workspace
            && match (&self.project, project) {
                (Some(a), Some(b)) => {
                    a.id == b.id
                        && a.workdir == b.workdir
                        && a.source == b.source
                        && a.usage() == b.usage()
                }
                (None, None) => true,
                _ => false,
            }
    }
}

pub(in crate::view) fn project_pull_unavailable_reason(
    repo: &RepoState,
    settings: &LargeFileSettings,
    window: WindowId,
    cx: &gpui::App,
) -> Option<&'static str> {
    let native = crate::workspaces::workspace_for_window(cx, window)
        .and_then(|space| space.projects)
        .is_some_and(|projects| {
            projects
                .iter()
                .any(|project| project.workdir == repo.spec.workdir)
        });
    if native
        && !repo.is_bare()
        && !crate::view::head_is_detached(repo)
        && matches!(repo.open, Loadable::Ready(()))
        && repo.head_branch.ready().is_some()
    {
        None
    } else {
        crate::view::pull_unavailable_reason(repo, settings)
    }
}

impl GitCometView {
    pub(in crate::view) fn apply_project_sync_request(
        &mut self,
        request: ProjectSyncRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shell_action_allowed(crate::view::shell_policy::ShellAction::Repository) {
            return;
        }
        if !request.is_current(self, cx) {
            self.push_toast(
                components::ToastKind::Warning,
                tr("Project membership or destination changed. Cancel and refresh the review.")
                    .to_owned(),
                cx,
            );
            return;
        }
        match request.mode {
            SyncMode::Update => self.execute_project_pull(Some(window), cx),
            SyncMode::Push => self.execute_project_push(Some(window), request.anchor, cx),
        }
    }
    pub(in crate::view) fn native_project_sync_path(
        &self,
        repo_id: RepoId,
        cx: &gpui::App,
    ) -> Option<PathBuf> {
        let repo = self.state.repos.iter().find(|repo| repo.id == repo_id)?;
        crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())?
            .projects?
            .iter()
            .any(|project| project.workdir == repo.spec.workdir)
            .then(|| repo.spec.workdir.clone())
    }

    fn review_native_project(
        &mut self,
        repo_id: RepoId,
        mode: SyncMode,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(path) = self.native_project_sync_path(repo_id, cx) else {
            if crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
                .is_some_and(|space| space.projects.is_some())
            {
                self.push_toast(
                    components::ToastKind::Warning,
                    tr("Project membership changed. Refresh the review.").to_owned(),
                    cx,
                );
                return true;
            }
            return false;
        };
        if self
            .state
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .is_some_and(|repo| repo.annex_takes_over_pull_push(&self.state.large_file_settings))
        {
            return false;
        }
        if let Some(window) = window {
            self.open_workspace_sync(mode, window, cx);
            if let Some(view) = self.repositories.changes.sync.clone() {
                view.update(cx, |view, cx| {
                    if !view.running {
                        for row in &mut view.rows {
                            row.selected = row.project.workdir == path;
                        }
                        cx.notify();
                    }
                });
            }
        } else {
            self.push_toast(
                components::ToastKind::Warning,
                tr("Open a project sync review before pulling or pushing.").to_owned(),
                cx,
            );
        }
        true
    }

    pub(in crate::view) fn execute_project_pull(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_repo_id() else {
            return;
        };
        if !self.review_native_project(id, SyncMode::Update, window, cx) {
            self.store.dispatch(Msg::pull(
                id,
                gitcomet_core::services::PullMode::Default,
                None,
            ));
        }
    }

    pub(in crate::view) fn execute_project_push(
        &mut self,
        mut window: Option<&mut Window>,
        anchor: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_repo_id() else {
            return;
        };
        if self.review_native_project(id, SyncMode::Push, window.as_deref_mut(), cx) {
            return;
        }
        let Some(repo) = self.active_repo() else {
            return;
        };
        match push_request(repo, &self.state.large_file_settings) {
            PushRequest::Push => self.store.dispatch(Msg::push(id, None)),
            PushRequest::SetUpstream { remote } => {
                if let Some(window) = window {
                    let kind = PopoverKind::PushSetUpstreamPrompt {
                        repo_id: id,
                        remote,
                        configure_only_for: None,
                    };
                    if let Some(anchor) = anchor {
                        self.open_popover_at(kind, anchor, window, cx);
                    } else {
                        self.open_popover_centered(kind, window, cx);
                    }
                }
            }
            PushRequest::NoRemotes | PushRequest::NotReady => {}
        }
    }
}
