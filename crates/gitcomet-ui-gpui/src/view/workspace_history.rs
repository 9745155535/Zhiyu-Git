//! Restore each catalog project's view once per repository lifetime, then
//! record only that project's subsequent choices.
use super::GitCometView;
use gitcomet_state::{
    history_filter::HistoryFilterMsg, model::Loadable, session::WorkspaceHistoryView,
};

impl GitCometView {
    pub(super) fn observe_history_and_state(
        model: &gpui::Entity<super::AppUiModel>,
        cx: &mut gpui::Context<Self>,
    ) -> [gpui::Subscription; 2] {
        let state = cx.observe(model, |this, model, cx| {
            let next = model.read(cx).state.clone();
            let should_quit = crate::startup_probe::observe_app_state(next.as_ref());
            let should_notify = this.apply_state_snapshot(next, cx);
            this.process_filesystem_results(cx);
            if should_notify {
                cx.notify();
            }
            if should_quit {
                crate::app::mark_clean_shutdown_from_view(cx);
                cx.quit();
            }
        });
        let catalog = cx.observe_global::<crate::workspaces::WorkspaceManager>(|this, cx| {
            this.sync_workspace_history(cx);
        });
        [state, catalog]
    }

    pub(super) fn sync_workspace_history(&self, cx: &mut gpui::Context<Self>) {
        let Some(workspace) = self
            .workspace_id
            .and_then(|id| crate::workspaces::workspace(cx, id))
        else {
            return;
        };
        let Some(projects) = workspace.projects else {
            return;
        };
        for repo in &self.state.repos {
            if !matches!(repo.open, Loadable::Ready(())) {
                continue;
            }
            let Some(project) = projects
                .iter()
                .find(|project| project.workdir == repo.spec.workdir)
            else {
                continue;
            };
            let owner = (workspace.id.as_uuid().as_u128(), project.id.as_u128());
            let current = WorkspaceHistoryView::new(
                repo.history_state.history_scope,
                repo.history_state.history_focus.clone(),
                repo.history_state.history_author_filter.clone(),
            );
            if repo.history_state.workspace_history_owner != Some(owner) {
                // Old catalogs have no per-project view. Preserve their last
                // explicit repository choice; newly added projects have defaults.
                self.store.dispatch(HistoryFilterMsg::RestoreWorkspaceView {
                    repo_id: repo.id,
                    lifetime: repo.lifetime(),
                    owner,
                    view: project.history.clone().unwrap_or(current),
                });
            } else {
                crate::workspaces::record_workspace_project_history(
                    cx,
                    workspace.id,
                    project.id.as_u128(),
                    &repo.spec.workdir,
                    current,
                );
            }
        }
    }
}
