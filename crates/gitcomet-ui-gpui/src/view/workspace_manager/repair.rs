//! Migrate an old workspace without changing its branch or losing local edits.
use super::{Candidate, DiscoveredProject, WorkspaceManagerView, components, tr};
use gitcomet_state::session::WorkspaceProject;
use gpui::{AppContext as _, Window};

impl super::GitCometView {
    pub(in crate::view) fn workspace_migration_ready(
        &self,
        path: &std::path::Path,
        cx: &gpui::App,
    ) -> bool {
        if self.workspace_commit_in_progress(Some(path), cx)
            || self.file_operations.has_pending()
            || !self.state.filesystem.pending.is_empty()
            || crate::view::native_transfers::active(cx)
        {
            return false;
        }
        let documents = &self.ui_model.read(cx).documents;
        self.state
            .repos
            .iter()
            .filter(|repo| repo.spec.workdir == path)
            .all(|repo| {
                let action = crate::view::TerminalShutdownAction::CloseRepo { repo_id: repo.id };
                documents.dirty_paths(repo.id).is_empty()
                    && documents.pending_paths(repo.id).is_empty()
                    && self
                        .terminal_shutdown_summary_for_action(&action)
                        .running_command_count
                        == 0
                    && self.late_close_guard_reasons(&action, cx).is_empty()
            })
    }
}

#[cfg(test)]
mod tests;

impl WorkspaceManagerView {
    pub(super) fn repair_project(
        &mut self,
        project: WorkspaceProject,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.busy
            || !self.current(cx).is_some_and(|workspace| {
                workspace
                    .projects
                    .as_ref()
                    .is_some_and(|projects| projects.contains(&project))
                    && !project.uses_independent_copy()
            })
        {
            return;
        }
        self.plan_project_copies(
            vec![(
                DiscoveredProject {
                    name: project.name.clone(),
                    directory: project.workdir.clone(),
                },
                Some(project),
            )],
            window,
            cx,
        );
    }

    pub(super) fn copy_original_projects(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let projects = self
            .current(cx)
            .and_then(|workspace| workspace.projects)
            .unwrap_or_default();
        let plans: Vec<_> = projects
            .into_iter()
            .filter(|project| !project.uses_independent_copy())
            .map(|project| {
                (
                    DiscoveredProject {
                        name: project.name.clone(),
                        directory: project.workdir.clone(),
                    },
                    Some(project),
                )
            })
            .collect();
        if !plans.is_empty() {
            self.plan_project_copies(plans, window, cx);
        }
    }

    pub(super) fn plan_original_directory(
        &mut self,
        project: WorkspaceProject,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.plan_project_copies(
            vec![(
                DiscoveredProject {
                    name: project.name.clone(),
                    directory: project.source.clone(),
                },
                Some(project),
            )],
            window,
            cx,
        );
        self.candidates[0].independent = false;
        self.messages = vec![tr("Switch this project to its source directory. The independent copy and its local changes are kept on disk. Review the directory before applying.").to_owned()];
    }

    pub(super) fn plan_project_copies(
        &mut self,
        plans: Vec<(DiscoveredProject, Option<WorkspaceProject>)>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if plans.is_empty() {
            return;
        }
        self.candidates.clear();
        self.body_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.subscriptions.truncate(2);
        for (discovered, replaces) in plans {
            let branch = cx.new(|cx| {
                components::TextInput::new(
                    components::TextInputOptions {
                        placeholder: tr("Current branch (committed content only)").into(),
                        ..Default::default()
                    },
                    window,
                    cx,
                )
            });
            self.subscriptions
                .push(cx.observe(&branch, |_, _, cx| cx.notify()));
            self.candidates.push(Candidate {
                project: discovered,
                selected: true,
                branch,
                independent: true,
                required: true,
                create_branch: false,
                replaces,
                name_import: None,
                retry: None,
            });
        }
        self.messages = vec![tr("Create a clean checkout of the local branch. Staged, unstaged and untracked files and stash stay in the source directory. No network access is needed.").to_owned()];
        cx.notify();
    }
}
