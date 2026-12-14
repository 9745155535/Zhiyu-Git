//! Background preparation records a project; navigation requires a reviewed intent.
use super::{GitCometView, WorkspaceManagerView};
use gitcomet_state::{
    model::{RepoId, RepoState},
    session::{WorkspaceId, WorkspaceProject},
};

#[cfg(test)]
mod tests;

fn same_project(left: &WorkspaceProject, right: &WorkspaceProject) -> bool {
    left.id == right.id
        && left.source == right.source
        && left.workdir == right.workdir
        && left.usage() == right.usage()
}

fn registered(id: WorkspaceId, project: &WorkspaceProject, cx: &gpui::App) -> bool {
    crate::workspaces::workspace(cx, id)
        .and_then(|space| space.projects)
        .is_some_and(|projects| {
            projects
                .iter()
                .any(|current| same_project(current, project))
        })
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RepositoryIdentity {
    id: RepoId,
    lifetime: u64,
}
impl RepositoryIdentity {
    fn capture(repo: &RepoState) -> Self {
        Self {
            id: repo.id,
            lifetime: repo.lifetime(),
        }
    }
    fn matches(&self, repo: &RepoState) -> bool {
        self.id == repo.id && self.lifetime == repo.lifetime()
    }
}

/// Captured before a copy starts, never reconstructed from its completion state.
#[derive(Clone, Debug)]
pub(super) struct PreparedProjectNavigation {
    workspace: WorkspaceId,
    original: WorkspaceProject,
    repository: Option<RepositoryIdentity>,
    was_active: bool,
    head_branch_rev: u64,
    head: Option<gitcomet_core::domain::CommitId>,
}

impl PreparedProjectNavigation {
    pub(super) fn capture(
        root: &GitCometView,
        id: WorkspaceId,
        original: &WorkspaceProject,
        cx: &gpui::App,
    ) -> Option<Self> {
        if root.workspace_id != Some(id) || !registered(id, original, cx) {
            return None;
        }
        let snapshot = root.store.snapshot();
        let repo = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == original.workdir);
        Some(Self {
            workspace: id,
            original: original.clone(),
            repository: repo.map(RepositoryIdentity::capture),
            was_active: repo.is_some_and(|repo| snapshot.active_repo == Some(repo.id)),
            head_branch_rev: repo.map_or(0, |repo| repo.head_branch_rev),
            head: repo.and_then(RepoState::head_commit_id),
        })
    }

    fn repository<'a>(
        &self,
        root: &GitCometView,
        snapshot: &'a gitcomet_state::model::AppState,
    ) -> Option<&'a RepoState> {
        if root.workspace_id != Some(self.workspace) {
            return None;
        }
        snapshot.repos.iter().find(|repo| {
            repo.spec.workdir == self.original.workdir
                && self
                    .repository
                    .as_ref()
                    .is_some_and(|identity| identity.matches(repo))
        })
    }

    fn can_retarget(
        &self,
        root: &GitCometView,
        snapshot: &gitcomet_state::model::AppState,
    ) -> bool {
        self.was_active
            && self.head.is_some()
            && self.repository(root, snapshot).is_some_and(|repo| {
                snapshot.active_repo == Some(repo.id)
                    && repo.head_branch_rev == self.head_branch_rev
                    && repo.head_commit_id() == self.head
            })
            && root
                .pending_repo_open_active
                .as_ref()
                .is_none_or(|path| *path == self.original.workdir)
    }
}

/// A rendered result action cannot acquire a replacement member or repository lifetime.
#[derive(Clone, Debug)]
pub(in crate::view) struct PreparedProjectOpenTarget {
    workspace: WorkspaceId,
    project: WorkspaceProject,
    repository: Option<RepositoryIdentity>,
}

impl PreparedProjectOpenTarget {
    pub(in crate::view) fn capture(
        root: &GitCometView,
        id: WorkspaceId,
        project: &WorkspaceProject,
        cx: &gpui::App,
    ) -> Option<Self> {
        if root.workspace_id != Some(id) || !registered(id, project, cx) {
            return None;
        }
        let snapshot = root.store.snapshot();
        let repository = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == project.workdir)
            .map(RepositoryIdentity::capture);
        Some(Self {
            workspace: id,
            project: project.clone(),
            repository,
        })
    }

    pub(in crate::view) fn open(
        &self,
        root: &mut GitCometView,
        cx: &mut gpui::Context<GitCometView>,
    ) -> bool {
        if root.workspace_id != Some(self.workspace)
            || !registered(self.workspace, &self.project, cx)
        {
            return false;
        }
        let snapshot = root.store.snapshot();
        let current = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == self.project.workdir)
            .map(RepositoryIdentity::capture);
        if current != self.repository {
            return false;
        }
        root.activate_or_open_repo_path(self.project.workdir.clone(), cx);
        true
    }
}

impl WorkspaceManagerView {
    pub(super) fn finish_prepared_project(
        &mut self,
        id: WorkspaceId,
        project: WorkspaceProject,
        replaces: Option<&WorkspaceProject>,
        navigation: Option<PreparedProjectNavigation>,
        cx: &mut gpui::Context<Self>,
    ) {
        let root = self.root.clone();
        let replaces = replaces.cloned();
        cx.defer(move |cx| {
            let _ = root.update(cx, |root, cx| {
                if root.workspace_id != Some(id) || !registered(id, &project, cx) {
                    return;
                }
                let Some(original) = replaces else {
                    return;
                };
                let navigation = navigation.filter(|intent| {
                    intent.workspace == id && same_project(&intent.original, &original)
                });
                let snapshot = root.store.snapshot();
                let retarget = navigation
                    .as_ref()
                    .is_some_and(|intent| intent.can_retarget(root, &snapshot));
                // Retirement is restricted to the exact repository known when the job started.
                if let Some(repo) = navigation
                    .as_ref()
                    .and_then(|intent| intent.repository(root, &snapshot))
                    && (snapshot.active_repo != Some(repo.id) || retarget)
                {
                    root.pending_repo_open_reservations
                        .remove(&original.workdir);
                    root.repositories.discarded_repo_ids.insert(repo.id);
                    root.forget_workspace_project_preview(Some(repo.id), cx);
                    root.request_close_repos(vec![repo.id], None, cx);
                }
                for path in &mut root.persisted_workspace_repo_paths {
                    if *path == original.workdir {
                        path.clone_from(&project.workdir);
                    }
                }
                if root.persisted_workspace_active_repository.as_ref() == Some(&original.workdir) {
                    root.persisted_workspace_active_repository = if retarget {
                        Some(project.workdir.clone())
                    } else {
                        snapshot
                            .active_repo
                            .and_then(|id| snapshot.repos.iter().find(|repo| repo.id == id))
                            .map(|repo| repo.spec.workdir.clone())
                    };
                }
                if retarget {
                    root.activate_or_open_repo_path(project.workdir, cx);
                }
            });
        });
    }
}
