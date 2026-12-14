//! A branch-row activation keeps its render-time checkout identity through prompts.
use super::{ProjectTarget, WorkspaceBranchScope};
use gitcomet_state::{
    model::{AppState, Loadable, RepoId, RepoState},
    session::WorkspaceId,
};
use gpui::{App, WindowId};
use std::path::PathBuf;

#[derive(Clone)]
pub(in crate::view) struct SidebarCheckoutTarget {
    pub(in crate::view) repo_id: RepoId,
    lifetime: u64,
    workdir: PathBuf,
    window: WindowId,
    workspace: Option<WorkspaceId>,
    project: Option<ProjectTarget>,
}

impl SidebarCheckoutTarget {
    pub(in crate::view) fn capture(repo: &RepoState, window: WindowId, cx: &App) -> Self {
        let space = crate::workspaces::workspace_for_window(cx, window);
        let project = space.as_ref().and_then(|space| {
            space
                .projects
                .as_ref()?
                .iter()
                .find(|project| project.workdir == repo.spec.workdir)
                .map(|project| ProjectTarget {
                    window,
                    workspace: space.id,
                    project: project.clone(),
                })
        });
        Self {
            repo_id: repo.id,
            lifetime: repo.lifetime(),
            workdir: repo.spec.workdir.clone(),
            window,
            workspace: space.map(|space| space.id),
            project,
        }
    }

    pub(in crate::view) fn is_current(&self, cx: &App, state: &AppState) -> bool {
        if state.active_repo != Some(self.repo_id)
            || !state.repos.iter().any(|repo| {
                repo.id == self.repo_id
                    && repo.lifetime() == self.lifetime
                    && repo.spec.workdir == self.workdir
                    && matches!(repo.open, Loadable::Ready(()))
            })
        {
            return false;
        }
        let space = crate::workspaces::workspace_for_window(cx, self.window);
        if space.as_ref().map(|space| space.id) != self.workspace {
            return false;
        }
        match &self.project {
            Some(project) => project.is_current(cx),
            None => space.is_none_or(|space| {
                space.projects.is_none() && space.repositories.contains(&self.workdir)
            }),
        }
    }

    pub(in crate::view) fn native_scope(&self) -> Option<WorkspaceBranchScope> {
        let target = self.project.as_ref()?;
        Some(WorkspaceBranchScope {
            window: self.window,
            workspace: target.workspace,
            project: target.project.id.as_u128(),
            repo_id: self.repo_id,
            lifetime: self.lifetime,
            independent: target.project.uses_independent_copy(),
        })
    }
}
