//! Branch range selection is a read-only history operation, independent of checkout.
use super::{GitCometView, components};
use crate::i18n::tr;
use gitcomet_core::domain::{HistoryFocusSet, HistoryMode};
use gitcomet_state::{
    history_filter::HistoryFilterMsg,
    model::{AppState, Loadable, RepoId, RepoState},
    session::{WorkspaceHistoryView, WorkspaceId, WorkspaceProject, WorkspaceProjectUsage},
};
use gpui::{App, AppContext as _, Entity, WeakEntity, Window, WindowId};
use std::sync::Arc;

mod layout;
mod model;
mod presentation;
#[cfg(test)]
mod tests;
use model::{BranchRow, Range};
pub(super) use presentation::{FocusChip, range_label, remove_chip, selected_chips};

pub(super) fn label(repo: &RepoState) -> String {
    model::label(repo)
}

#[derive(Clone)]
struct Target {
    repo: RepoId,
    lifetime: u64,
    workdir: std::path::PathBuf,
    window: WindowId,
    workspace: Option<WorkspaceId>,
    project: Option<ProjectTarget>,
}

#[derive(Clone)]
struct ProjectTarget {
    id: u128,
    source: std::path::PathBuf,
    workdir: std::path::PathBuf,
    usage: WorkspaceProjectUsage,
}

impl From<&WorkspaceProject> for ProjectTarget {
    fn from(project: &WorkspaceProject) -> Self {
        Self {
            id: project.id.as_u128(),
            source: project.source.clone(),
            workdir: project.workdir.clone(),
            usage: project.usage(),
        }
    }
}

impl Target {
    fn owner(&self) -> Option<(u128, u128)> {
        self.workspace
            .zip(self.project.as_ref())
            .map(|(space, project)| (space.as_uuid().as_u128(), project.id))
    }

    fn capture(repo: &RepoState, window: WindowId, app: &App) -> Self {
        let (workspace, project) =
            crate::workspaces::with_workspace_for_window(app, window, |space| {
                (
                    Some(space.id),
                    space.projects.as_ref().and_then(|projects| {
                        projects
                            .iter()
                            .find(|project| project.workdir == repo.spec.workdir)
                            .map(ProjectTarget::from)
                    }),
                )
            })
            .unwrap_or_default();
        Self {
            repo: repo.id,
            lifetime: repo.lifetime(),
            workdir: repo.spec.workdir.clone(),
            window,
            workspace,
            project,
        }
    }

    fn repository<'a>(&self, state: &'a AppState, app: &App) -> Option<&'a RepoState> {
        let current = crate::workspaces::with_workspace_for_window(app, self.window, |space| {
            Some(space.id) == self.workspace
                && self.project.as_ref().is_none_or(|expected| {
                    space.projects.as_ref().is_some_and(|projects| {
                        projects.iter().any(|project| {
                            project.id.as_u128() == expected.id
                                && project.workdir == expected.workdir
                                && project.source == expected.source
                                && project.usage() == expected.usage
                        })
                    })
                })
        })
        .unwrap_or(self.workspace.is_none() && self.project.is_none());
        if !current {
            return None;
        }
        let expected_owner = self.owner();
        state.repos.iter().find(|repo| {
            repo.id == self.repo
                && repo.lifetime() == self.lifetime
                && repo.history_state.workspace_history_owner == expected_owner
                && repo.spec.workdir == self.workdir
                && matches!(repo.open, Loadable::Ready(()))
        })
    }
}

struct BranchFilter {
    root: WeakEntity<GitCometView>,
    store: Arc<gitcomet_state::store::AppStore>,
    state: Arc<AppState>,
    target: Target,
    dialog: u64,
    cancellation: gitcomet_core::services::CancellationToken,
    search: Entity<components::TextInput>,
    range: Range,
    selected: HistoryFocusSet,
    rows: Vec<BranchRow>,
    key: Option<(u64, u64, Option<String>, String)>,
    scroll: gpui::UniformListScrollHandle,
    _subscriptions: Vec<gpui::Subscription>,
}

struct Inputs {
    root: WeakEntity<GitCometView>,
    store: Arc<gitcomet_state::store::AppStore>,
    state: Arc<AppState>,
    target: Target,
    dialog: u64,
    cancellation: gitcomet_core::services::CancellationToken,
}

pub(super) fn open(
    root: WeakEntity<GitCometView>,
    repo_id: RepoId,
    window: &mut Window,
    app: &mut App,
) {
    let handle = window.window_handle();
    app.defer(move |app| {
        let _ = handle.update(app, |_, window, app| {
            let _ =
                root.update(app, |view, cx| {
                    let Some(repo) = view.state.repos.iter().find(|repo| {
                        repo.id == repo_id && matches!(repo.open, Loadable::Ready(()))
                    }) else {
                        return;
                    };
                    let target = Target::capture(repo, handle.window_id(), cx);
                    if repo.history_state.workspace_history_owner != target.owner() {
                        return;
                    }
                    let state = view.state.clone();
                    let store = view.store.clone();
                    let root = cx.weak_entity();
                    let dialog = super::extension_host::next_dialog_id();
                    let cancellation = gitcomet_core::services::CancellationToken::new();
                    let content_cancellation = cancellation.clone();
                    view.open_extension_dialog(
                        dialog,
                        tr("Branch filter").into(),
                        Box::new(move |window, app| {
                            let filter = app.new(|cx| {
                                BranchFilter::new(
                                    Inputs {
                                        root,
                                        store,
                                        state,
                                        target,
                                        dialog,
                                        cancellation: content_cancellation,
                                    },
                                    window,
                                    cx,
                                )
                            });
                            let focus = filter.read(app).search.read(app).focus_handle();
                            window.focus(&focus, app);
                            filter.into()
                        }),
                        window,
                        cx,
                    );
                    view.popover_host.update(cx, |host, cx| {
                        host.set_dialog_presentation(
                            dialog,
                            super::panels::popover::ExtensionDialogPresentation::FillModal,
                        );
                        host.cancel_when_dialog_closes(dialog, cancellation);
                        cx.notify();
                    });
                });
        });
    });
}

impl BranchFilter {
    fn new(inputs: Inputs, window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
        let Inputs {
            root,
            store,
            state,
            target,
            dialog,
            cancellation,
        } = inputs;
        let repo = state
            .repos
            .iter()
            .find(|repo| repo.id == target.repo)
            .unwrap();
        let range = model::range(repo);
        let selected = if range == Range::Selected {
            repo.history_state.history_focus.clone()
        } else {
            HistoryFocusSet::default()
        };
        let search = cx.new(|cx| {
            components::TextInput::new(
                components::TextInputOptions {
                    placeholder: tr("Search branch names").into(),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        let mut subscriptions = vec![cx.observe(&search, |this, _, cx| {
            this.refresh(cx);
            cx.notify();
        })];
        subscriptions
            .push(cx.observe_global::<crate::workspaces::WorkspaceManager>(|_, cx| cx.notify()));
        if let Some(root_entity) = root.upgrade() {
            subscriptions.push(cx.observe(&root_entity, |this, _, cx| {
                this.refresh(cx);
                cx.notify();
            }));
        }
        let mut filter = Self {
            root,
            store,
            state,
            target,
            dialog,
            cancellation,
            search,
            range,
            selected,
            rows: vec![],
            key: None,
            scroll: gpui::UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        filter.refresh(cx);
        filter
    }

    fn refresh(&mut self, cx: &mut gpui::Context<Self>) {
        if self.cancellation.is_cancelled() {
            return;
        }
        self.state = self.store.snapshot();
        let Some(repo) = self.target.repository(&self.state, cx) else {
            return;
        };
        let key = (
            repo.branches_rev,
            repo.remote_branches_rev,
            repo.head_branch.ready().cloned(),
            self.search.read(cx).text().to_lowercase(),
        );
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.rows = model::rows(repo, &key.3, &self.selected);
        self.key = Some(key);
    }

    fn toggle(&mut self, focus: gitcomet_core::domain::HistoryFocus, cx: &mut gpui::Context<Self>) {
        let Some(repo) = self.target.repository(&self.state, cx) else {
            return;
        };
        self.range = Range::Selected;
        self.selected = self.selected.with_refs_focused(
            std::slice::from_ref(&focus),
            !self.selected.covers(&focus),
            |remote| {
                repo.remote_branches
                    .ready()
                    .into_iter()
                    .flat_map(|branches| branches.iter())
                    .filter(|branch| branch.remote == remote)
                    .map(|branch| branch.name.clone())
                    .collect()
            },
        );
        cx.notify();
    }

    fn apply(&mut self, cx: &mut gpui::Context<Self>) {
        if self.cancellation.is_cancelled() {
            return;
        }
        let state = self.store.snapshot();
        let Some(repo) = self.target.repository(&state, cx) else {
            return;
        };
        if self.range == Range::Selected && self.selected.is_empty() {
            return;
        }
        let focus = match self.range {
            Range::Current => HistoryFocusSet::default(),
            Range::All => HistoryFocusSet::all_branches(),
            Range::Selected => self.selected.clone(),
        };
        let mode = if repo.history_state.history_scope == HistoryMode::AllBranches {
            HistoryMode::FullReachable
        } else {
            repo.history_state.history_scope
        };
        self.store.dispatch(HistoryFilterMsg::SetView {
            repo_id: repo.id,
            lifetime: repo.lifetime(),
            owner: repo.history_state.workspace_history_owner,
            view: WorkspaceHistoryView::new(
                mode,
                focus,
                repo.history_state.history_author_filter.clone(),
            ),
        });
        let root = self.root.clone();
        let dialog = self.dialog;
        cx.defer(move |app| {
            let Ok(handle) = root.read_with(app, |root, _| root.window_handle) else {
                return;
            };
            let _ = handle.update(app, |_, window, app| {
                let _ = root.update(app, |root, cx| {
                    root.close_extension_dialog(dialog, window, cx)
                });
            });
        });
    }
}
