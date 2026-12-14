//! A private, read-only diff session beside the selected commit. It never
//! writes the central diff target or changes the repository-view route.
use super::{DetailsPaneView, review::ReviewRow};
use crate::view::{
    GitCometView,
    gitcomet_view_requests::{RootRequest, RootRequests as _},
    rows::FileListId,
};
use gitcomet_core::domain::{CommitId, DiffTarget};
use gitcomet_extension_api::{DiffLayout, DiffPane, DiffPaneOptions, DiffPanePolicy};
use gitcomet_state::{
    model::{AppState, Loadable, RepoId},
    msg::Msg,
    session::{WorkspaceId, WorkspaceProject},
};
use gpui::{App, SharedString, Window, WindowId};
use std::path::PathBuf;

mod layout;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub(in crate::view) struct CommitPreviewRequest {
    window: WindowId,
    workspace: Option<WorkspaceId>,
    project: Option<WorkspaceProject>,
    repo_id: RepoId,
    lifetime: u64,
    workdir: PathBuf,
    commit_id: CommitId,
    target: DiffTarget,
    seq: u64,
}

struct Preview {
    request: CommitPreviewRequest,
    pane: Option<DiffPane>,
    error: Option<SharedString>,
}

pub(super) struct CommitPreviewState {
    window: WindowId,
    seq: u64,
    current: Option<Preview>,
}

impl CommitPreviewState {
    pub(super) fn new(window: WindowId) -> Self {
        Self {
            window,
            seq: 0,
            current: None,
        }
    }
}

fn same_project(first: Option<&WorkspaceProject>, second: Option<&WorkspaceProject>) -> bool {
    match (first, second) {
        (Some(a), Some(b)) => {
            a.id == b.id && a.source == b.source && a.workdir == b.workdir && a.usage() == b.usage()
        }
        (None, None) => true,
        _ => false,
    }
}

impl CommitPreviewRequest {
    fn same_target(&self, other: &Self) -> bool {
        self.window == other.window
            && self.workspace == other.workspace
            && same_project(self.project.as_ref(), other.project.as_ref())
            && self.repo_id == other.repo_id
            && self.lifetime == other.lifetime
            && self.workdir == other.workdir
            && self.commit_id == other.commit_id
            && self.target == other.target
    }

    fn matches_state(&self, state: &AppState, cx: &App) -> bool {
        let space = crate::workspaces::workspace_for_window(cx, self.window);
        if space.as_ref().map(|space| space.id) != self.workspace {
            return false;
        }
        let project = space
            .as_ref()
            .and_then(|space| space.projects.as_ref())
            .and_then(|projects| {
                projects
                    .iter()
                    .find(|project| project.workdir == self.workdir)
            });
        if (space.as_ref().is_some_and(|space| space.projects.is_some()) && project.is_none())
            || !same_project(self.project.as_ref(), project)
            || space
                .as_ref()
                .is_some_and(|space| !space.repositories.contains(&self.workdir))
        {
            return false;
        }
        let Some(repo) = state.repos.iter().find(|repo| {
            Some(repo.id) == state.active_repo
                && repo.id == self.repo_id
                && repo.lifetime() == self.lifetime
                && repo.spec.workdir == self.workdir
        }) else {
            return false;
        };
        if repo.history_state.selected_commit.as_ref() != Some(&self.commit_id)
            || repo.history_state.range_selection.is_some()
            || repo.history_state.multi_selection.row_count() > 1
            || repo.history_state.worktree_selection.is_some()
        {
            return false;
        }
        let Loadable::Ready(details) = &repo.history_state.commit_details else {
            return false;
        };
        details.id == self.commit_id
            && details.files.iter().any(|file| {
                self.target.file_path() == Some(file.path.as_path())
                    && self.target.old_file_path() == file.old_path.as_deref()
            })
    }
}

impl DetailsPaneView {
    fn commit_preview_request(
        &self,
        repo_id: RepoId,
        target: DiffTarget,
        cx: &App,
    ) -> Option<CommitPreviewRequest> {
        let DiffTarget::Commit { commit_id, .. } = &target else {
            return None;
        };
        let repo = self.active_repo().filter(|repo| repo.id == repo_id)?;
        let space = crate::workspaces::workspace_for_window(cx, self.commit_preview.window);
        let project = space
            .as_ref()
            .and_then(|space| space.projects.as_ref())
            .and_then(|projects| {
                projects
                    .iter()
                    .find(|project| project.workdir == repo.spec.workdir)
            })
            .cloned();
        let request = CommitPreviewRequest {
            window: self.commit_preview.window,
            workspace: space.as_ref().map(|space| space.id),
            project,
            repo_id,
            lifetime: repo.lifetime(),
            workdir: repo.spec.workdir.clone(),
            commit_id: commit_id.clone(),
            target,
            seq: self.commit_preview.seq,
        };
        request.matches_state(&self.state, cx).then_some(request)
    }

    pub(in crate::view) fn preview_commit_file(
        &mut self,
        repo_id: RepoId,
        target: DiffTarget,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(mut request) = self.commit_preview_request(repo_id, target, cx) else {
            return;
        };
        if self
            .commit_preview
            .current
            .as_ref()
            .is_some_and(|current| current.request.same_target(&request) && current.error.is_none())
        {
            return;
        }
        self.commit_preview.seq = self.commit_preview.seq.wrapping_add(1);
        request.seq = self.commit_preview.seq;
        self.commit_preview.current = Some(Preview {
            request: request.clone(),
            pane: None,
            error: None,
        });
        let root = self.root_view.clone();
        cx.defer(move |cx| {
            root.request(RootRequest::PreviewCommitFile(request), None, cx);
        });
        cx.notify();
    }

    pub(super) fn reconcile_commit_preview(&mut self, cx: &mut gpui::Context<Self>) {
        if self
            .commit_preview
            .current
            .as_ref()
            .is_some_and(|current| !current.request.matches_state(&self.state, cx))
        {
            self.invalidate_commit_file_preview(cx);
        }
    }

    pub(in crate::view) fn invalidate_commit_file_preview(&mut self, cx: &mut gpui::Context<Self>) {
        self.commit_preview.seq = self.commit_preview.seq.wrapping_add(1);
        if let Some(previous) = self.commit_preview.current.take() {
            self.file_list_selection
                .remove(&(previous.request.repo_id, FileListId::CommitFiles));
        }
        if self
            .review_cursor
            .as_ref()
            .is_some_and(|(_, list, _, _)| *list == FileListId::CommitFiles)
        {
            self.review_cursor = None;
        }
        cx.notify();
    }

    fn preview_request_is_current(&self, request: &CommitPreviewRequest, cx: &App) -> bool {
        self.commit_preview.current.as_ref().is_some_and(|current| {
            current.request.seq == request.seq && current.request.same_target(request)
        }) && request.matches_state(&self.state, cx)
    }

    pub(in crate::view) fn commit_preview_selects(
        &self,
        repo_id: RepoId,
        commit_id: &CommitId,
        path: &std::path::Path,
    ) -> bool {
        self.commit_preview.current.as_ref().is_some_and(|current| {
            current.request.repo_id == repo_id
                && &current.request.commit_id == commit_id
                && current.request.target.file_path() == Some(path)
        })
    }

    pub(in crate::view) fn commit_file_preview_target(&self) -> Option<&DiffTarget> {
        self.commit_preview
            .current
            .as_ref()
            .map(|preview| &preview.request.target)
    }

    pub(in crate::view) fn activate_commit_file_preview(
        &mut self,
        repo_id: RepoId,
        target: DiffTarget,
        row: usize,
        full: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self
            .commit_preview_request(repo_id, target.clone(), cx)
            .is_none()
        {
            return;
        }
        self.review_cursor = Some((
            repo_id,
            FileListId::CommitFiles,
            ReviewRow::File(target.clone()),
            row,
        ));
        window.focus(self.review_file_focus(FileListId::CommitFiles), cx);
        if full {
            self.open_commit_file_full_diff(repo_id, target, window, cx);
        } else {
            self.preview_commit_file(repo_id, target, cx);
        }
        cx.notify();
    }

    pub(super) fn open_commit_file_full_diff(
        &mut self,
        repo_id: RepoId,
        target: DiffTarget,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(request) = self.commit_preview_request(repo_id, target, cx) else {
            return;
        };
        let root = self.root_view.clone();
        let window = window.window_handle();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                root.request(RootRequest::OpenCommitFileDiff(request), Some(window), cx);
            });
        });
    }
}

impl GitCometView {
    pub(in crate::view) fn open_commit_file_diff_request(
        &mut self,
        request: CommitPreviewRequest,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let details = self.details_pane.read(cx);
        if self.window_handle.window_id() != request.window
            || window.window_handle().window_id() != request.window
            || self.workspace_id != request.workspace
            || details.commit_preview.seq != request.seq
            || !request.matches_state(&details.state, cx)
            || !request.matches_state(&self.store.snapshot(), cx)
        {
            return;
        }
        let focus = self.diff_renderer.read(cx).diff_panel_focus_handle.clone();
        window.focus(&focus, cx);
        self.store.dispatch(Msg::SelectDiff {
            repo_id: request.repo_id,
            target: request.target,
        });
    }

    pub(in crate::view) fn create_commit_file_preview(
        &mut self,
        request: CommitPreviewRequest,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.window_handle.window_id() != request.window
            || self.workspace_id != request.workspace
            || !request.matches_state(&self.store.snapshot(), cx)
            || !self
                .details_pane
                .read(cx)
                .preview_request_is_current(&request, cx)
        {
            return;
        }
        let result = self
            .extension_window
            .as_ref()
            .ok_or_else(|| {
                crate::i18n::format!(
                    "The diff service is not available in this window.",
                    "当前窗口的差异预览服务不可用。"
                )
            })
            .and_then(|extension| {
                let host = extension.host();
                let state = self.store.snapshot();
                let repo = state
                    .repos
                    .iter()
                    .find(|repo| repo.id == request.repo_id && repo.lifetime() == request.lifetime)
                    .ok_or_else(|| {
                        crate::i18n::format!(
                            "The project changed. Select the file again.",
                            "项目已变化，请重新选择文件。"
                        )
                    })?;
                let repository = crate::view::extension_host::repository_handle(host.id(), repo);
                let mut policy = DiffPanePolicy::read_only();
                policy.select_lines = true;
                policy.search = true;
                host.create_diff_pane(
                    &repository,
                    request.target.clone(),
                    DiffPaneOptions {
                        policy,
                        layout: DiffLayout::Inline,
                        ..Default::default()
                    },
                    cx,
                )
                .map_err(|error| error.to_string())
            });
        self.details_pane.update(cx, |details, cx| {
            if !details.preview_request_is_current(&request, cx) {
                return;
            }
            if let Some(current) = &mut details.commit_preview.current {
                match result {
                    Ok(pane) => {
                        current.pane = Some(pane);
                        current.error = None;
                    }
                    Err(error) => current.error = Some(error.into()),
                }
            }
            cx.notify();
        });
    }
}
