//! Native confirmation keeps navigation selection separate from commit checks.
use super::{FileKey, Submission, WorkspaceChangesView, components, write_scope::WorkspaceWrite};
use gitcomet_core::{
    error::{Error, ErrorKind},
    services::{CancellationToken, Result, SelectedCommit},
    workspace_revert::WorkspaceRevertMode,
};
use gitcomet_state::store::{AppStore, WorkspaceRevertPreview};
use gpui::{AppContext as _, WeakEntity};
use std::sync::Arc;

mod execution;
mod layout;
#[cfg(test)]
mod tests;

pub(super) struct RevertReview {
    owner: WeakEntity<WorkspaceChangesView>,
    store: Arc<AppStore>,
    requests: Vec<Arc<WorkspaceWrite>>,
    previews: Vec<Option<Result<Arc<WorkspaceRevertPreview>>>>,
    results: Vec<Option<String>>,
    mode: WorkspaceRevertMode,
    trash_files: bool,
    scanning: bool,
    running: bool,
    finished: bool,
    notice: Option<String>,
    cancellation: CancellationToken,
}

impl Drop for RevertReview {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

impl WorkspaceChangesView {
    pub(super) fn revert_plans(
        &self,
        scope: &[FileKey],
        cx: &gpui::App,
    ) -> Result<Vec<Submission>> {
        let mut plans = Vec::new();
        let mut found = 0;
        for repo in &self.repositories {
            let keys: Vec<_> = scope
                .iter()
                .filter(|key| key.0 == repo.repo_id && key.1 == repo.lifetime)
                .collect();
            if keys.is_empty() {
                continue;
            }
            let changes = repo
                .changes
                .as_ref()
                .map_err(|message| Error::new(ErrorKind::Backend(message.clone())))?;
            let mut paths = Vec::new();
            for key in keys {
                let file = changes
                    .files
                    .iter()
                    .find(|file| file.path == key.2)
                    .ok_or_else(stale)?;
                found += 1;
                paths.push(file.path.clone());
                paths.extend(file.old_path.clone());
            }
            paths.sort();
            paths.dedup();
            let fingerprint = changes.staged_fingerprint.clone().ok_or_else(stale)?;
            plans.push(Submission {
                repo_id: repo.repo_id,
                lifetime: repo.lifetime,
                workdir: repo.workdir.clone(),
                selection: SelectedCommit {
                    paths,
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                staged_fingerprint: Some(fingerprint),
                project: None,
            });
        }
        if found != scope.len() || plans.is_empty() {
            return Err(stale());
        }
        self.bind_submission_projects(&mut plans, cx);
        if !plans.iter().all(|plan| self.plan_is_writable(plan, cx)) {
            return Err(stale());
        }
        Ok(plans)
    }

    pub(super) fn open_revert(&mut self, plans: Vec<Submission>, cx: &mut gpui::Context<Self>) {
        if self.committing
            || self.scanning
            || !self.active
            || !self.owns_workspace(cx)
            || plans.is_empty()
        {
            return;
        }
        if !plans.iter().all(|plan| self.plan_is_writable(plan, cx)) {
            self.revert_notice(error_text(&stale()), cx);
            return;
        }
        if self
            .revert_review
            .as_ref()
            .and_then(|review| review.upgrade())
            .is_some_and(|review| !review.read(cx).cancellation.is_cancelled())
        {
            return;
        }
        let root = self.root.clone();
        let owner = cx.weak_entity();
        let requests = self.capture_writes(plans, cx);
        let store = self.store.clone();
        let cancellation = CancellationToken::new();
        let content_cancellation = cancellation.clone();
        let id = super::super::extension_host::next_dialog_id();
        cx.defer(move |cx| {
            let Ok(handle) = root.read_with(cx, |root, _| root.window_handle) else {
                cancellation.cancel();
                return;
            };
            let _ = handle.update(cx, |_, window, cx| {
                let _ = root.update(cx, |root, cx| {
                    root.open_extension_dialog(
                        id,
                        crate::i18n::tr("Revert selected changes").into(),
                        Box::new(move |_, cx| {
                            let review = cx.new(|cx| {
                                let count = requests.len();
                                let mut review = RevertReview {
                                    owner: owner.clone(),
                                    store,
                                    requests,
                                    previews: vec![None; count],
                                    results: vec![None; count],
                                    mode: WorkspaceRevertMode::KeepStaging,
                                    trash_files: false,
                                    scanning: false,
                                    running: false,
                                    finished: false,
                                    notice: None,
                                    cancellation: content_cancellation,
                                };
                                review.prepare(cx);
                                review
                            });
                            let _ = owner.update(cx, |owner, _| {
                                owner.revert_review = Some(review.downgrade())
                            });
                            review.into()
                        }),
                        window,
                        cx,
                    );
                    root.popover_host.update(cx, |host, _| {
                        host.cancel_when_dialog_closes(id, cancellation)
                    });
                });
            });
        });
    }

    pub(super) fn revert_notice(&self, message: String, cx: &mut gpui::Context<Self>) {
        let root = self.root.clone();
        cx.defer(move |cx| {
            let _ = root.update(cx, |root, cx| {
                root.push_toast(components::ToastKind::Warning, message, cx)
            });
        });
    }
}

impl RevertReview {
    fn prepare(&mut self, cx: &mut gpui::Context<Self>) {
        if self.scanning || self.running || self.finished || self.cancellation.is_cancelled() {
            return;
        }
        self.previews.fill(None);
        self.scanning = true;
        let mode = self.mode;
        let token = self.cancellation.clone();
        let requests = self.requests.clone();
        let store = self.store.clone();
        cx.spawn(async move |review, cx| {
            for (index, request) in requests.into_iter().enumerate() {
                if token.is_cancelled() {
                    break;
                }
                let store = store.clone();
                let token = token.clone();
                let result = cx
                    .background_spawn(async move { request.prepare_revert(&store, mode, &token) })
                    .await;
                let _ = review.update(cx, |review, cx| {
                    review.previews[index] = Some(result);
                    cx.notify();
                });
            }
            let _ = review.update(cx, |review, cx| {
                review.scanning = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn current(&self, cx: &gpui::App) -> bool {
        !self.cancellation.is_cancelled()
            && self.requests.iter().all(|request| request.is_live())
            && self
                .owner
                .read_with(cx, |owner, cx| {
                    owner.active
                        && owner.owns_workspace(cx)
                        && self
                            .requests
                            .iter()
                            .all(|request| owner.plan_is_owned(&request.plan, cx))
                })
                .unwrap_or(false)
    }

    fn ready(&self, cx: &gpui::App) -> bool {
        !self.scanning
            && !self.running
            && !self.finished
            && self.current(cx)
            && self
                .previews
                .iter()
                .all(|preview| matches!(preview, Some(Ok(_))))
            && (self.trash_files
                || !self
                    .previews
                    .iter()
                    .filter_map(|preview| preview.as_ref()?.as_ref().ok())
                    .flat_map(|preview| preview.paths())
                    .any(|path| {
                        path.action == gitcomet_state::store::WorkspaceRevertAction::TrashRequired
                    }))
    }
}

fn stale() -> Error {
    Error::new(ErrorKind::Backend(
        "The selected files or project changed. Refresh and select them again.".into(),
    ))
}

pub(super) fn error_text(error: &Error) -> String {
    match error.kind() {
        ErrorKind::Cancelled => crate::i18n::tr("Revert cancelled.").to_owned(),
        ErrorKind::Backend(message) if error.context().is_none() => {
            crate::i18n::shared(message.clone().into()).to_string()
        }
        _ => error.to_string(),
    }
}
