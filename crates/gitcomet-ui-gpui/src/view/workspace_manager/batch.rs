//! Execute the captured selection; task progress never depends on visible rows.
use super::{WorkspaceManagerView, WorkspaceProjectRequest, prepared_open, tasks, tr};
use gitcomet_core::{error::ErrorKind, services::CancellationToken};
use gitcomet_state::{
    session::{Workspace, WorkspaceId, WorkspaceProject},
    store::{AppStore, workspace_projects::WorkspacePreparationFailure},
};
use gpui::AppContext as _;
use std::{path::PathBuf, sync::Arc};

pub(super) struct Request {
    pub(super) request: WorkspaceProjectRequest,
    pub(super) replaces: Option<WorkspaceProject>,
    pub(super) independent: bool,
    pub(super) candidate: gpui::EntityId,
    pub(super) retry_receipt: Option<PathBuf>,
    pub(super) navigation: Option<prepared_open::PreparedProjectNavigation>,
}

enum Failure {
    Cancelled,
    Failed(String),
}
struct Preparation {
    workspace: WorkspaceId,
    root: Option<PathBuf>,
    location: Option<gitcomet_state::session::WorkspaceCopyLocation>,
    cancellation: CancellationToken,
}
impl Failure {
    fn preparation(error: WorkspacePreparationFailure) -> Self {
        if matches!(&error, WorkspacePreparationFailure::Git(error) if matches!(error.kind(), ErrorKind::Cancelled))
        {
            Self::Cancelled
        } else {
            Self::Failed(super::preparation_failure(error))
        }
    }
}

impl Request {
    fn operation(&self) -> WorkspaceProjectRequest {
        WorkspaceProjectRequest {
            source: self.request.source.clone(),
            name: self.request.name.clone(),
            branch: self.request.branch.clone(),
            create_branch: self.request.create_branch,
        }
    }
}

impl WorkspaceManagerView {
    pub(super) fn run_project_batch(
        &mut self,
        workspace: Workspace,
        requests: Vec<Request>,
        cx: &mut gpui::Context<Self>,
    ) {
        let id = workspace.id;
        let location = self.project_copy_location(&workspace);
        let directory = self.default_directory(&workspace);
        if location.is_none() && requests.iter().any(|row| row.independent) {
            self.messages = vec![crate::i18n::format!(
                "Choose the folder opened for this workspace before creating copies.",
                "请先选择此工作空间打开的文件夹，再创建副本。"
            )];
            self.presentation.settings_open = true;
            cx.notify();
            return;
        }
        let Some(batch) = self.tasks.begin(
            id,
            requests
                .iter()
                .map(|row| (row.candidate, row.request.name.clone()))
                .collect(),
        ) else {
            self.messages = vec![crate::i18n::format!(
                "Wait for the previous batch to finish.",
                "请等待上一批任务结束。"
            )];
            cx.notify();
            return;
        };
        crate::workspaces::retry_workspace_save(cx);
        let saved = crate::workspaces::workspace_save_barrier(cx);
        let managed_root = self.managed_root.clone();
        self.busy = true;
        self.running_batch = Some(batch);
        self.cancellation.cancel();
        self.cancellation = CancellationToken::new();
        let cancellation = self.cancellation.clone();
        let store = Arc::clone(&self.store);
        cx.spawn(async move |view, cx| {
            saved.await;
            for row in requests {
                if cancellation.is_cancelled() || !cx.update(|app| crate::workspaces::workspace(app, id).is_some()) { break; }
                let started = view.update(cx, |this, cx| {
                    let started = this.tasks.start(batch, id, row.candidate);
                    cx.notify();
                    started
                }).unwrap_or(false);
                if !started { break; }
                let operation = row.operation();
                let replacement = row.replaces.clone();
                let operation_store = Arc::clone(&store);
                let root = managed_root.clone();
                let location = location.clone();
                let context = Preparation { workspace: id, root, location, cancellation: cancellation.clone() };
                let independent = row.independent;
                let result = cx.background_spawn(async move {
                    prepare(&operation_store, operation, replacement.as_ref(), independent, context)
                }).await;
                let ready = result.is_err() || row.replaces.as_ref().is_none_or(|original| view.update(cx, |this, cx| {
                    this.root.update(cx, |root, cx| root.workspace_migration_ready(&original.workdir, cx)).unwrap_or(false)
                }).unwrap_or(false));
                let result = if !ready {
                    Err(Failure::Failed(tr("Project tasks or unsaved files changed during migration. The prepared copy is kept for review; the original project is still selected.").to_owned()))
                } else { result.and_then(|project| cx.update(|app| {
                    if crate::workspaces::register_prepared_workspace_project(app, id, project.clone(), row.replaces.as_ref()) {
                        if let Some(directory) = directory.clone() {
                            crate::workspaces::remember_workspace_directory(app, id, directory);
                        }
                        Ok(project)
                    } else { Err(Failure::Failed(tr("Could not register project. Its workspace may have closed or its directory is already in use.").to_owned())) }
                })) };
                let _ = view.update(cx, |this, cx| this.receive_project_result(batch, id, row, result, cx));
            }
            let _ = view.update(cx, |this, cx| {
                if this.tasks.batch().is_some_and(|current| current.id == batch && current.workspace == id) {
                    this.tasks.cancel_remaining(batch, id);
                    this.running_batch = None;
                    this.busy = false;
                    this.refresh_recovery(cx);
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    fn receive_project_result(
        &mut self,
        batch: tasks::BatchId,
        workspace: WorkspaceId,
        row: Request,
        result: Result<WorkspaceProject, Failure>,
        cx: &mut gpui::Context<Self>,
    ) {
        match result {
            Ok(project) => {
                if self
                    .tasks
                    .finish(batch, workspace, row.candidate, Ok(project.clone()))
                {
                    self.finish_prepared_candidate(row.candidate, row.retry_receipt.as_deref(), cx);
                    self.finish_prepared_project(
                        workspace,
                        project,
                        row.replaces.as_ref(),
                        row.navigation,
                        cx,
                    );
                }
            }
            Err(Failure::Cancelled) => {
                self.tasks
                    .confirm_cancelled(batch, workspace, row.candidate);
            }
            Err(Failure::Failed(error)) => {
                self.tasks
                    .finish(batch, workspace, row.candidate, Err(error));
            }
        }
        cx.notify();
    }
}

fn prepare(
    store: &AppStore,
    request: WorkspaceProjectRequest,
    replacement: Option<&WorkspaceProject>,
    independent: bool,
    context: Preparation,
) -> Result<WorkspaceProject, Failure> {
    if independent {
        let root = context.root.ok_or_else(|| {
            Failure::Failed(tr("Project-copy storage is unavailable.").to_owned())
        })?;
        store
            .prepare_saved_workspace_project_at(
                context.workspace,
                &request,
                &root,
                context.location.as_ref(),
                &context.cancellation,
                replacement,
            )
            .map_err(Failure::preparation)
    } else {
        store
            .prepare_original_workspace_project(&request, &context.cancellation)
            .map_err(|error| {
                if matches!(error.kind(), ErrorKind::Cancelled) {
                    Failure::Cancelled
                } else {
                    Failure::Failed(error.to_string())
                }
            })
    }
}
