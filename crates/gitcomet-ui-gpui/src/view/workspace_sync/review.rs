use super::{Outcome, SyncMode, SyncRow, WorkspaceSyncView, tr};
use gitcomet_core::services::{CancellationToken, PullMode};
use gitcomet_state::{
    model::CheckedNetworkCommand, session::WorkspaceProject, store::WorkspaceSyncPreview,
};
use std::{sync::Arc, time::Duration};

impl WorkspaceSyncView {
    pub(super) fn refresh(&mut self, failed_only: bool, cx: &mut gpui::Context<Self>) {
        if self.running
            || self.scanning
            || self.destination_editor.is_some()
            || !self.owns_workspace(cx)
        {
            return;
        }
        self.reconcile_projects(failed_only, cx);
        let _ = self
            .root
            .read_with(cx, |root, cx| root.ensure_workspace_project_tabs(cx));
        self.scanning = true;
        self.review_cancellation.cancel();
        self.review_cancellation = CancellationToken::new();
        let token = self.review_cancellation.clone();
        let store = Arc::clone(&self.store);
        let paths: Vec<_> = self
            .rows
            .iter()
            .map(|row| row.project.workdir.clone())
            .collect();
        cx.spawn(async move |view, cx| {
            let results = cx
                .background_executor()
                .spawn(async move {
                    // Project registration is actor-owned; never silently omit a
                    // catalog entry while its restore message is still queued.
                    for _ in 0..50 {
                        if token.is_cancelled() {
                            return None;
                        }
                        if paths.iter().all(|path| {
                            store
                                .snapshot()
                                .repos
                                .iter()
                                .any(|repo| repo.spec.workdir == *path)
                        }) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let rows = store.preview_workspace_sync(&token);
                    (!token.is_cancelled()).then_some(rows)
                })
                .await;
            let _ = view.update(cx, |this, cx| {
                this.scanning = false;
                if let Some(results) = results.filter(|_| this.owns_workspace(cx)) {
                    this.accept_review(results, failed_only);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn accept_review(&mut self, results: Vec<WorkspaceSyncPreview>, failed_only: bool) {
        for row in &mut self.rows {
            if failed_only && row.outcome == Outcome::Succeeded {
                continue;
            }
            let wanted = if failed_only {
                matches!(row.outcome, Outcome::Failed(_) | Outcome::Cancelled)
            } else {
                row.selected
            };
            let previous = row.preview.take();
            row.preview = results
                .iter()
                .find(|preview| preview.workdir == row.project.workdir)
                .cloned();
            Self::refresh_destination(row, previous.as_ref(), self.mode);
            row.outcome = Outcome::Ready;
            row.selected = wanted && Self::review_error(row, self.mode).is_none();
        }
    }

    fn reconcile_projects(&mut self, failed_only: bool, cx: &gpui::App) {
        let catalog = crate::workspaces::workspace_for_window(cx, self.window_id)
            .and_then(|workspace| workspace.projects);
        let managed = catalog.is_some();
        let projects = catalog.unwrap_or_else(|| {
            self.store
                .snapshot()
                .repos
                .iter()
                .map(|repo| WorkspaceProject::existing(repo.spec.workdir.clone()))
                .collect()
        });
        let mut previous: rustc_hash::FxHashMap<_, _> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|row| (row.project.workdir.clone(), row))
            .collect();
        self.rows = projects
            .into_iter()
            .map(|project| {
                if let Some(mut row) = previous.remove(&project.workdir).filter(|row| {
                    row.project.source == project.source
                        && (!managed || row.project.id == project.id)
                }) {
                    row.project = project;
                    row
                } else {
                    SyncRow {
                        project,
                        preview: None,
                        selected: !failed_only,
                        destination: None,
                        explicit_destination: false,
                        save_tracking: false,
                        outcome: Outcome::Ready,
                    }
                }
            })
            .collect();
    }

    pub(super) fn request_for(
        row: &SyncRow,
        mode: SyncMode,
        pull_mode: PullMode,
    ) -> Result<Arc<CheckedNetworkCommand>, String> {
        let preview = row
            .preview
            .as_ref()
            .ok_or_else(|| tr("Project unavailable. Refresh the review.").to_owned())?;
        let target = preview.target.clone()?;
        let destination = row
            .destination
            .clone()
            .ok_or_else(|| tr("Choose a remote and branch for this operation.").to_owned())?;
        match mode {
            SyncMode::Update => CheckedNetworkCommand::pull_from(
                preview.lifetime,
                target,
                destination,
                pull_mode,
                row.save_tracking,
            ),
            SyncMode::Push => CheckedNetworkCommand::push_to(
                preview.lifetime,
                target,
                destination,
                row.save_tracking,
            ),
        }
        .map_err(|error| error.to_string())
    }

    pub(super) fn review_error(row: &SyncRow, mode: SyncMode) -> Option<String> {
        let Some(preview) = &row.preview else {
            return Some(tr("Project unavailable. Refresh the review.").to_owned());
        };
        let target = match &preview.target {
            Ok(target) => target,
            Err(error) => return Some(error.clone()),
        };
        if target.remotes.is_empty() {
            return Some(
                tr("Add a remote in workspace management before synchronizing this project.")
                    .to_owned(),
            );
        }
        if row.destination.as_ref().is_none_or(|destination| {
            !target.remotes.contains(&destination.remote)
                || !gitcomet_core::branch_name::is_valid_branch_name(&destination.branch)
        }) {
            return Some(
                tr(if mode == SyncMode::Push && target.default_push.is_err() {
                    "Git's default push target needs review. Choose a remote and branch explicitly."
                } else {
                    "Choose a remote and branch for this operation."
                })
                .to_owned(),
            );
        }
        None
    }

    pub(super) fn switch_mode(&mut self, mode: SyncMode, cx: &mut gpui::Context<Self>) {
        if self.running || self.scanning || self.destination_editor.is_some() || mode == self.mode {
            return;
        }
        self.mode = mode;
        for row in &mut self.rows {
            row.outcome = Outcome::Ready;
            row.destination = None;
            row.explicit_destination = false;
            row.save_tracking = false;
        }
        self.refresh(false, cx);
    }
}
