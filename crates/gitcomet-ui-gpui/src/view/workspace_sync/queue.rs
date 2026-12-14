use super::{Outcome, SyncMode, SyncRow, WorkspaceSyncView, tr};
use gitcomet_state::{
    model::{AuthRetryOperation, GitHookOperationStatus},
    msg::{Msg, RepoCommandKind},
};
use std::sync::Arc;

impl WorkspaceSyncView {
    pub(super) fn open_project(
        &self,
        index: usize,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(row) = self
            .rows
            .get(index)
            .filter(|row| self.valid_member(row, cx))
        else {
            return;
        };
        let path = row.project.workdir.clone();
        let root = self.root.clone();
        let weak = cx.weak_entity();
        let handle = window.window_handle();
        cx.defer(move |cx| {
            let allowed = weak
                .read_with(cx, |view, cx| {
                    view.rows.get(index).is_some_and(|row| {
                        row.project.workdir == path && view.valid_member(row, cx)
                    })
                })
                .unwrap_or(false);
            if allowed {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = root.update(cx, |root, cx| {
                        root.activate_or_open_repo_path(path, cx);
                        root.show_workspace_log(window, cx);
                    });
                });
            }
        });
    }
    pub(super) fn start(&mut self, cx: &mut gpui::Context<Self>) {
        if self.running
            || self.scanning
            || self.destination_editor.is_some()
            || !self.owns_workspace(cx)
        {
            return;
        }
        self.stopped = false;
        self.running = true;
        self.advance(cx);
        self.poll_while_running(cx);
    }

    fn poll_while_running(&mut self, cx: &mut gpui::Context<Self>) {
        self._poller = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if view
                    .update(cx, |this, cx| {
                        if this.running {
                            this.poll(cx);
                        }
                        this.running
                    })
                    .is_ok_and(|running| running)
                {
                    continue;
                }
                break;
            }
        }));
    }

    pub(super) fn stop(&mut self) {
        self.stopped = true;
        if let Some((_, current)) = &self.current {
            current.cancel();
            let snapshot = self.store.snapshot();
            if snapshot.auth_prompt.as_ref().is_some_and(|prompt| matches!(&prompt.operation,
                AuthRetryOperation::RepoCommand { command, .. } if command.checked_network().is_some_and(|request| request.id() == current.id()))) {
                self.store.dispatch(Msg::CancelAuthPrompt);
            }
        }
        for row in &mut self.rows {
            if row.selected && row.outcome == Outcome::Ready {
                row.outcome = Outcome::Cancelled;
            }
        }
        if self.current.is_none() {
            self.running = false;
        }
    }

    pub(super) fn valid_member(&self, row: &SyncRow, cx: &gpui::App) -> bool {
        self.owns_workspace(cx)
            && self.root.upgrade().is_some_and(|root| {
                let root = root.read(cx);
                root.validated_workspace_project_path(&row.project.workdir, cx)
                    && crate::workspaces::workspace_for_window(cx, self.window_id).is_none_or(
                        |space| {
                            space.projects.as_ref().is_none_or(|projects| {
                                space.repositories.contains(&row.project.workdir)
                                    && crate::workspaces::checkout_available_for(
                                        cx,
                                        space.id,
                                        &row.project.workdir,
                                    )
                                    && projects.iter().any(|project| {
                                        project.id == row.project.id
                                            && project.source == row.project.source
                                            && project.workdir == row.project.workdir
                                    })
                            })
                        },
                    )
            })
    }

    pub(super) fn advance(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.owns_workspace(cx) {
            self.stop();
        }
        if self.stopped {
            self.running = self.current.is_some();
            cx.notify();
            return;
        }
        while let Some(index) = self
            .rows
            .iter()
            .position(|row| row.selected && row.outcome == Outcome::Ready)
        {
            let row = &self.rows[index];
            let request = if self.valid_member(row, cx) {
                Self::request_for(row, self.mode, self.pull_mode)
            } else {
                Err(tr("Project membership changed. Refresh the review.").to_owned())
            };
            match request {
                Ok(request) => {
                    let repo_id = row.preview.as_ref().unwrap().repo_id;
                    self.rows[index].outcome = Outcome::Running;
                    self.current = Some((index, Arc::clone(&request)));
                    self.store.dispatch(match self.mode {
                        SyncMode::Update => Msg::pull(repo_id, self.pull_mode, Some(request)),
                        SyncMode::Push => Msg::push(repo_id, Some(request)),
                    });
                    cx.notify();
                    return;
                }
                Err(error) => self.rows[index].outcome = Outcome::Failed(error),
            }
        }
        self.running = false;
        cx.notify();
    }

    pub(super) fn poll(&mut self, cx: &mut gpui::Context<Self>) {
        let Some((index, request)) = self.current.clone() else {
            self.advance(cx);
            return;
        };
        if !self.valid_member(&self.rows[index], cx) {
            self.stop();
        }
        let snapshot = self.store.snapshot();
        let preview = self.rows[index].preview.as_ref().unwrap();
        let repo = snapshot
            .repos
            .iter()
            .find(|repo| repo.id == preview.repo_id && repo.lifetime() == preview.lifetime);
        let Some(repo) = repo else {
            request.cancel();
            self.rows[index].outcome =
                Outcome::Failed(tr("Project membership changed. Refresh the review.").to_owned());
            self.current = None;
            self.advance(cx);
            return;
        };
        let Some(operation) = repo
            .feedback
            .hook_activity
            .iter()
            .find(|operation| Some(operation.id) == request.operation_id())
        else {
            return;
        };
        if operation.status.is_active() || repo.pull_in_flight > 0 || repo.push_in_flight > 0 {
            return;
        }
        let awaiting_auth = snapshot.auth_prompt.as_ref().is_some_and(|prompt| matches!(&prompt.operation,
            AuthRetryOperation::RepoCommand { command: RepoCommandKind::Pull { checked: Some(checked), .. } | RepoCommandKind::Push { checked: Some(checked) }, .. } if checked.id() == request.id()));
        if awaiting_auth {
            return;
        }
        self.rows[index].outcome = match operation.status {
            GitHookOperationStatus::Succeeded
            | GitHookOperationStatus::SucceededWithHookFailure => Outcome::Succeeded,
            GitHookOperationStatus::Cancelled => Outcome::Cancelled,
            _ => Outcome::Failed(if operation.handled_by_prompt {
                tr("Authentication was cancelled. Review and retry this project.").to_owned()
            } else {
                repo.feedback
                    .last_error
                    .clone()
                    .map(super::destination::operation_error)
                    .unwrap_or_else(|| {
                        tr("Operation failed. Open the project for details.").to_owned()
                    })
            }),
        };
        self.current = None;
        self.advance(cx);
    }
}
