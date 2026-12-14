//! The hosted diff owns presentation; this view owns scoped index writes.
use super::{Submission, WorkspaceChangesView};
use gitcomet_core::services::{CancellationToken, SelectedCommit};
use gitcomet_state::{
    session::{WorkspaceId, WorkspaceProject},
    store::WorkspaceDiffChange,
};
use gpui::{AppContext as _, Context};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct DiffActionScope {
    workspace: WorkspaceId,
    project: WorkspaceProject,
    plan: Submission,
    pub(super) cancellation: CancellationToken,
}

impl WorkspaceChangesView {
    pub(super) fn diff_action_scope(
        &self,
        repo_index: usize,
        file_index: usize,
        cx: &Context<Self>,
    ) -> Option<DiffActionScope> {
        let space = crate::workspaces::workspace_for_window(cx, self.window_id)?;
        if Some(space.id) != self.workspace_id {
            return None;
        }
        let repo = self.repositories.get(repo_index)?;
        let changes = repo.changes.as_ref().ok()?;
        let file = changes.files.get(file_index)?;
        let project = space
            .projects?
            .into_iter()
            .find(|project| project.workdir == repo.workdir)?;
        let plan = Submission {
            repo_id: repo.repo_id,
            lifetime: repo.lifetime,
            workdir: repo.workdir.clone(),
            selection: SelectedCommit {
                paths: vec![file.path.clone()],
                expected_head: changes.head.clone(),
                expected_branch: changes.branch.clone(),
            },
            staged_fingerprint: None,
            project: Some(project.clone()),
        };
        let cancellation = self.plan_write_lease(&plan, cx)?;
        Some(DiffActionScope {
            workspace: space.id,
            project,
            cancellation,
            plan,
        })
    }

    pub(super) fn index_change_handler(
        &self,
        scope: DiffActionScope,
        cx: &Context<Self>,
    ) -> gitcomet_extension_api::DiffPaneIndexChangeHandler {
        let weak = cx.weak_entity();
        std::rc::Rc::new(move |change, cx| {
            let _ = weak.update(cx, |view, cx| {
                view.apply_diff_change(scope.clone(), change, cx)
            });
        })
    }

    fn diff_scope_current(&self, scope: &DiffActionScope, cx: &gpui::App) -> bool {
        self.active
            && !scope.cancellation.is_cancelled()
            && self.workspace_id == Some(scope.workspace)
            && self.plan_is_writable(&scope.plan, cx)
    }

    fn apply_diff_change(
        &mut self,
        scope: DiffActionScope,
        change: WorkspaceDiffChange,
        cx: &mut Context<Self>,
    ) {
        if !self.diff_scope_current(&scope, cx) {
            return;
        }
        if self.scanning || self.committing {
            self.outcomes.insert(
                scope.plan.repo_id,
                crate::i18n::tr(
                    "Wait for the current workspace operation, then try the diff again.",
                )
                .to_owned(),
            );
            self.rebuild_rows();
            cx.notify();
            return;
        }
        if change.repo_id != scope.plan.repo_id
            || change.lifetime != scope.plan.lifetime
            || change
                .target
                .file_path()
                .is_none_or(|path| scope.plan.selection.paths != [path.to_path_buf()])
        {
            return;
        }
        let mut guard = scope.plan.clone();
        if let Some(path) = change.target.old_file_path() {
            guard.selection.paths.push(path.to_path_buf());
        }
        if !self
            .root
            .update(cx, |root, cx| root.workspace_files_saved(&[guard], cx))
            .unwrap_or(false)
        {
            return;
        }
        self.committing = true;
        self.in_flight.insert(scope.project.workdir.clone());
        self.outcomes.insert(
            change.repo_id,
            crate::i18n::tr("Updating staged lines…").to_owned(),
        );
        self.rebuild_rows();
        cx.notify();
        let store = Arc::clone(&self.store);
        cx.spawn(async move |view, cx| {
            let operation = scope.clone();
            let repo_id = change.repo_id;
            let result = cx
                .background_spawn(async move {
                    store.apply_workspace_diff_change(
                        &change,
                        &operation.plan.selection,
                        &operation.cancellation,
                    )
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.committing = false;
                this.in_flight.remove(&scope.project.workdir);
                if this.diff_scope_current(&scope, cx) {
                    let message = match result {
                        Ok(()) => {
                            crate::i18n::tr("Updated staged lines; working files kept.").to_owned()
                        }
                        Err(error) => {
                            let details = match error.kind() {
                                gitcomet_core::error::ErrorKind::Backend(message)
                                    if error.context().is_none() =>
                                {
                                    crate::i18n::shared(message.clone().into()).to_string()
                                }
                                _ => error.to_string(),
                            };
                            format!("{}: {details}", crate::i18n::tr("Failed"))
                        }
                    };
                    this.outcomes.insert(repo_id, message);
                    this.refresh(cx);
                }
                this.rebuild_rows();
                cx.notify();
            });
        })
        .detach();
    }
}
