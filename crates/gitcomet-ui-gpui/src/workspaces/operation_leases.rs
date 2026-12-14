//! Revoke queued project writes before catalog observers run.
use super::{Workspace, WorkspaceId, WorkspaceManager};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::session::WorkspaceProject;
use gpui::{App, WindowId};
use rustc_hash::FxHashMap;

struct ProjectLease {
    window: WindowId,
    workspace: WorkspaceId,
    project: WorkspaceProject,
    cancellation: CancellationToken,
}

#[derive(Default)]
pub(super) struct LeaseBook(Vec<ProjectLease>);

impl LeaseBook {
    pub(super) fn refresh(
        &mut self,
        windows: &FxHashMap<WindowId, WorkspaceId>,
        workspaces: &[Workspace],
    ) {
        self.0.retain(|lease| {
            let valid = !lease.cancellation.is_cancelled()
                && windows.get(&lease.window) == Some(&lease.workspace)
                && workspaces
                    .iter()
                    .find(|space| space.id == lease.workspace)
                    .is_some_and(|space| {
                        space.projects.as_ref().is_some_and(|projects| {
                            projects
                                .iter()
                                .any(|project| same_project(&lease.project, project))
                        })
                    });
            if !valid {
                lease.cancellation.cancel();
            }
            valid
        });
    }
}

impl Drop for LeaseBook {
    fn drop(&mut self) {
        for lease in &self.0 {
            lease.cancellation.cancel();
        }
    }
}

pub(super) fn same_project(first: &WorkspaceProject, second: &WorkspaceProject) -> bool {
    first.id == second.id
        && first.source == second.source
        && first.workdir == second.workdir
        && first.usage() == second.usage()
}

pub(crate) fn lease_project_changes(
    cx: &App,
    window: WindowId,
    workspace: WorkspaceId,
    project: &WorkspaceProject,
) -> Option<CancellationToken> {
    let manager = cx.try_global::<WorkspaceManager>()?;
    let mut state = manager.state.borrow_mut();
    if state.window_workspaces.get(&window) != Some(&workspace)
        || !state
            .workspaces
            .iter()
            .find(|space| space.id == workspace)?
            .projects
            .as_ref()?
            .iter()
            .any(|current| same_project(project, current))
    {
        return None;
    }
    state
        .leases
        .0
        .retain(|lease| !lease.cancellation.is_cancelled());
    let cancellation = CancellationToken::new();
    state.leases.0.push(ProjectLease {
        window,
        workspace,
        project: project.clone(),
        cancellation: cancellation.clone(),
    });
    Some(cancellation)
}

#[cfg(test)]
mod tests;
