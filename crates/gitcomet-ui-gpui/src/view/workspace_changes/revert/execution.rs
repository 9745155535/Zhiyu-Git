use super::{RevertReview, error_text};
use gitcomet_core::filesystem::OperationId;
use gpui::AppContext as _;
use std::{collections::BTreeMap, time::Duration};

impl RevertReview {
    pub(super) fn start(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let paths = self.working_paths();
        if crate::app::filesystem_has_unsaved_buffers(&paths, cx) {
            self.notice = Some(
                crate::i18n::tr(
                    "Save or close unsaved edits in the selected files before reverting.",
                )
                .to_owned(),
            );
            cx.notify();
            return;
        }
        if !self.begin_owner(cx) {
            return;
        }
        self.running = true;
        self.notice = None;
        let presenter = OperationId::allocate();
        crate::app::pause_filesystem_editors(presenter, cx);
        let jobs: Vec<_> = self
            .requests
            .iter()
            .cloned()
            .zip(
                self.previews
                    .iter()
                    .map(|preview| preview.as_ref().unwrap().as_ref().unwrap().clone()),
            )
            .collect();
        let token = self.cancellation.clone();
        let store = self.store.clone();
        let owner = self.owner.clone();
        let trash_files = self.trash_files;
        cx.spawn(async move |review, cx| {
            while !token.is_cancelled() && !cx.update(|cx| crate::app::filesystem_saves_drained(cx))
            {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
            let mut changes = Vec::new();
            let mut versions = BTreeMap::new();
            for (index, (request, preview)) in jobs.into_iter().enumerate() {
                let request_for_worker = request.clone();
                let store = store.clone();
                let token = token.clone();
                let result = cx
                    .background_spawn(async move {
                        request_for_worker.apply_revert(
                            &store,
                            &preview,
                            trash_files,
                            OperationId::allocate(),
                            &token,
                        )
                    })
                    .await;
                let succeeded = matches!(&result, Ok(outcome) if outcome.result.is_ok());
                let label = match result {
                    Ok(outcome) => {
                        let changed_files = !outcome.filesystem.changes.is_empty();
                        changes.extend(outcome.filesystem.changes);
                        versions.extend(outcome.filesystem.moved_versions);
                        match outcome.result {
                            Ok(()) => crate::i18n::tr("Reverted selected changes.").to_owned(),
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    gitcomet_core::error::ErrorKind::Cancelled
                                ) =>
                            {
                                error_text(&error)
                            }
                            Err(error) => format!(
                                "{} {}",
                                crate::i18n::tr(if outcome.rolled_back {
                                    "Revert stopped; this operation's files were restored."
                                } else if changed_files {
                                    "Revert failed; inspect the selected files."
                                } else {
                                    "Revert was not applied."
                                }),
                                error_text(&error)
                            ),
                        }
                    }
                    Err(error) => error_text(&error),
                };
                let _ = review.update(cx, |review, cx| {
                    review.results[index] = Some(label.clone());
                    cx.notify();
                });
                let _ = owner.update(cx, |owner, cx| {
                    owner.in_flight.remove(&request.plan.workdir);
                    if request.identity_is_live()
                        && owner.plan_is_owned(&request.plan, cx)
                        && owner.repository_instance_is_current(&request.plan)
                    {
                        if succeeded {
                            owner.outcomes.remove(&request.plan.repo_id);
                            present_success(owner, std::sync::Arc::clone(&request), label, cx);
                        } else {
                            owner.outcomes.insert(request.plan.repo_id, label);
                        }
                    }
                    owner.rebuild_rows();
                    cx.notify();
                });
            }
            let (undo, redo) = cx
                .background_spawn(async move {
                    store
                        .filesystem()
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .journal_status()
                })
                .await;
            // The review or originating view can disappear while a worker runs.
            // Release every editor owner through the application in all cases.
            cx.update(|cx| {
                crate::app::finish_filesystem_editors(
                    presenter, &changes, &versions, undo, redo, cx,
                )
            });
            let _ = owner.update(cx, |owner, cx| {
                owner.committing = false;
                owner.in_flight.clear();
                owner.refresh(cx);
            });
            let _ = review.update(cx, |review, cx| {
                review.running = false;
                review.finished = true;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn begin_owner(&self, cx: &mut gpui::Context<Self>) -> bool {
        let plans: Vec<_> = self
            .requests
            .iter()
            .map(|request| request.plan.clone())
            .collect();
        self.owner
            .update(cx, |owner, cx| {
                if owner.committing || owner.scanning || !owner.active || !owner.owns_workspace(cx)
                {
                    return false;
                }
                let allowed = owner
                    .root
                    .update(cx, |root, cx| root.workspace_files_saved(&plans, cx))
                    .unwrap_or(false);
                if allowed {
                    owner.committing = true;
                    owner.in_flight = plans.iter().map(|plan| plan.workdir.clone()).collect();
                    cx.notify();
                }
                allowed
            })
            .unwrap_or(false)
    }

    fn working_paths(&self) -> Vec<std::path::PathBuf> {
        self.requests
            .iter()
            .flat_map(|request| {
                request
                    .plan
                    .selection
                    .paths
                    .iter()
                    .map(|path| request.plan.workdir.join(path))
            })
            .collect()
    }
}

pub(super) fn present_success(
    owner: &super::super::WorkspaceChangesView,
    request: std::sync::Arc<super::super::write_scope::WorkspaceWrite>,
    label: String,
    cx: &mut gpui::Context<super::super::WorkspaceChangesView>,
) {
    let root = owner.root.clone();
    let weak = cx.weak_entity();
    let name = request
        .plan
        .project
        .as_ref()
        .map(|project| project.name.clone())
        .unwrap_or_else(|| {
            request
                .plan
                .workdir
                .file_name()
                .unwrap_or(request.plan.workdir.as_os_str())
                .to_string_lossy()
                .into_owned()
        });
    cx.defer(move |cx| {
        let current = weak
            .update(cx, |owner, cx| {
                request.identity_is_live()
                    && owner.plan_is_owned(&request.plan, cx)
                    && owner.repository_instance_is_current(&request.plan)
            })
            .unwrap_or(false);
        if current {
            let _ = root.update(cx, |root, cx| {
                root.toast_host.update(cx, |host, cx| {
                    host.push_short_success(format!("{name}: {label}"), cx);
                })
            });
        }
    });
}
