//! A workspace-wide changes tree, with a shared message and per-repo outcomes.

use super::{GitCometTooltipExt, GitCometView, ResizeDividerDrag, components};
use crate::kit::click::PointerClickExt as _;
use crate::kit::interaction::ControlInteractionExt as _;
use crate::theme::AppTheme;
use gitcomet_core::domain::{DiffArea, DiffTarget, FileStatusKind};
use gitcomet_core::services::{CancellationToken, SelectedCommit};
use gitcomet_state::store::{WorkspaceFile, WorkspaceRepositoryStatus};
use gitcomet_state::{
    model::{AppState, Loadable, RepoId},
    msg::Msg,
    session::WorkspaceChangesUiState,
    store::AppStore,
};
use gpui::{
    AnyElement, CursorStyle, Entity, MouseButton, MouseDownEvent, Pixels, Render,
    UniformListScrollHandle, WeakEntity, Window, WindowId, div, prelude::*, px, uniform_list,
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::{ops::Range, path::PathBuf, sync::Arc, time::Duration};

mod areas;
mod commit;
mod commit_feedback;
mod context_menu;
mod diff_actions;
mod dock;
mod hierarchy;
mod navigation;
mod navigation_bar;
mod presentation;
mod read_snapshot;
mod revert;
mod row_actions;
mod selection;
mod staging;
mod toolbar;
mod write_scope;

#[derive(Default)]
pub(super) struct WorkspaceChangesState {
    pub(super) sync: Option<Entity<super::workspace_sync::WorkspaceSyncView>>,
    pub(super) view: Option<Entity<WorkspaceChangesView>>,
    pub(super) presentation_subscription: Option<gpui::Subscription>,
    pub(super) open: bool,
    pending_diff: Option<(RepoId, u64, DiffTarget, bool)>,
    pub(super) preview: Option<WorkspacePreview>,
    resize: Option<(Pixels, u32)>,
}

#[derive(Clone, Copy)]
struct WorkspaceDivider;

pub(super) struct WorkspacePreview {
    pub(super) repo_id: RepoId,
    pub(super) lifetime: u64,
    pub(super) label: String,
    pub(super) path: Option<PathBuf>,
    pub(super) area: Option<DiffArea>,
    pub(super) project: Option<(
        gitcomet_state::session::WorkspaceId,
        gitcomet_state::session::WorkspaceProject,
    )>,
    pub(super) pane: Option<gitcomet_extension_api::DiffPane>,
    cancellation: CancellationToken,
}

impl Drop for WorkspacePreview {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

type FileKey = (RepoId, u64, PathBuf);

#[derive(Clone)]
enum TreeRow {
    Repository(usize),
    UnavailableProject(usize),
    Area(usize, DiffArea),
    Folder(usize, hierarchy::FolderRow),
    File(usize, usize, usize, DiffArea),
    Notice(usize, String),
}

#[derive(Clone)]
struct Submission {
    repo_id: RepoId,
    lifetime: u64,
    workdir: PathBuf,
    selection: SelectedCommit,
    staged_fingerprint: Option<String>,
    project: Option<gitcomet_state::session::WorkspaceProject>,
}

pub(super) struct WorkspaceChangesView {
    root: WeakEntity<GitCometView>,
    store: Arc<AppStore>,
    repositories: Vec<WorkspaceRepositoryStatus>,
    unavailable_projects: Vec<gitcomet_state::session::WorkspaceProject>,
    rows: Vec<TreeRow>,
    area_state: areas::AreaTreeState,
    navigation: navigation::TreeNavigation,
    selected: FxHashSet<FileKey>,
    ui_state: WorkspaceChangesUiState,
    window_id: WindowId,
    workspace_id: Option<gitcomet_state::session::WorkspaceId>,
    _persist_task: Option<gpui::Task<()>>,
    outcomes: FxHashMap<RepoId, String>,
    failed: FxHashMap<RepoId, Submission>,
    message: Entity<components::TextInput>,
    commit_help_open: bool,
    message_scroll: gpui::ScrollHandle,
    message_viewport_height: f32,
    scroll: UniformListScrollHandle,
    scanning: bool,
    refresh_state: presentation::RefreshState,
    read_snapshots: read_snapshot::ReadSnapshots,
    committing: bool,
    in_flight: FxHashSet<PathBuf>,
    active: bool,
    cancellation: CancellationToken,
    _message_subscription: gpui::Subscription,
    revert_review: Option<WeakEntity<revert::RevertReview>>,
    _catalog_subscription: gpui::Subscription,
    _runtime_subscription: gpui::Subscription,
    _poller: gpui::Task<()>,
}

impl WorkspaceChangesView {
    #[cfg(test)]
    pub(in crate::view) fn file_row_for_test(
        &self,
        workdir: &std::path::Path,
        path: &std::path::Path,
        area: DiffArea,
    ) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, TreeRow::File(repo, file, _, scope)
            if *scope == area && self.repositories[*repo].workdir == workdir
            && self.displayed_changes(&self.repositories[*repo]).is_some_and(|changes| changes.files[*file].path == path)))
    }

    fn new(
        root: WeakEntity<GitCometView>,
        store: Arc<AppStore>,
        ui_model: Entity<super::AppUiModel>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        let window_id = window.window_handle().window_id();
        let workspace_id = crate::workspaces::workspace_for_window(cx, window_id).map(|w| w.id);
        let ui_state = crate::workspaces::with_workspace_for_window(cx, window_id, |workspace| {
            workspace.changes_ui.clone()
        })
        .unwrap_or_default();
        let message_scroll = gpui::ScrollHandle::new();
        let message = cx.new(|cx| {
            let mut input = components::TextInput::new(
                components::TextInputOptions {
                    placeholder: crate::i18n::tr("Shared commit message").into(),
                    multiline: true,
                    soft_wrap: true,
                    min_lines: 1,
                    chromeless: true,
                    text_size: Some(18.0),
                    ..Default::default()
                },
                window,
                cx,
            );
            input.set_text(ui_state.draft.clone(), cx);
            input.set_scrollable(message_scroll.clone(), 86.0, cx);
            input
        });
        let message_subscription = cx.observe(&message, |this, _input, cx| {
            this.save_ui_state(cx);
            cx.notify();
        });
        let catalog_subscription =
            cx.observe_global::<crate::workspaces::WorkspaceManager>(|this, cx| {
                this.reconcile_membership(cx)
            });
        let runtime_subscription = cx.observe(&ui_model, |this, model, cx| {
            let state = model.read(cx).state.clone();
            this.reconcile_read_context(&state, cx);
        });
        let poller = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(10))
                    .await;
                if view
                    .update(cx, |this, cx| {
                        if this.active {
                            this.refresh(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut this = Self {
            root,
            store,
            repositories: Vec::new(),
            unavailable_projects: Vec::new(),
            rows: Vec::new(),
            area_state: areas::AreaTreeState::default(),
            navigation: navigation::TreeNavigation::new(cx),
            selected: FxHashSet::default(),
            ui_state,
            window_id,
            workspace_id,
            _persist_task: None,
            outcomes: FxHashMap::default(),
            failed: FxHashMap::default(),
            message,
            commit_help_open: false,
            message_scroll,
            message_viewport_height: 86.0,
            scroll: UniformListScrollHandle::new(),
            scanning: false,
            refresh_state: presentation::RefreshState::default(),
            read_snapshots: read_snapshot::ReadSnapshots::default(),
            committing: false,
            in_flight: FxHashSet::default(),
            active: true,
            cancellation: CancellationToken::default(),
            _message_subscription: message_subscription,
            revert_review: None,
            _catalog_subscription: catalog_subscription,
            _runtime_subscription: runtime_subscription,
            _poller: poller,
        };
        this.update_unavailable_projects(cx);
        this.rebuild_rows();
        this
    }

    pub(super) fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    fn owns_workspace(&self, cx: &gpui::App) -> bool {
        crate::workspaces::workspace_for_window(cx, self.window_id).map(|w| w.id)
            == self.workspace_id
    }

    fn plan_is_owned(&self, plan: &Submission, cx: &gpui::App) -> bool {
        self.owns_workspace(cx)
            && crate::workspaces::workspace_for_window(cx, self.window_id).is_none_or(|workspace| {
                workspace.projects.as_ref().is_none_or(|projects| {
                    workspace.repositories.contains(&plan.workdir)
                        && crate::workspaces::checkout_available_for(
                            cx,
                            workspace.id,
                            &plan.workdir,
                        )
                        && projects.iter().any(|project| {
                            project.workdir == plan.workdir
                                && plan.project.as_ref().is_some_and(|captured| {
                                    captured.id == project.id
                                        && captured.source == project.source
                                        && captured.usage() == project.usage()
                                })
                        })
                })
            })
    }

    pub(super) fn reconcile_membership(&mut self, cx: &mut gpui::Context<Self>) {
        let state = self.store.snapshot();
        self.reconcile_read_context(&state, cx);
        if let Some(workspace) = crate::workspaces::workspace_for_window(cx, self.window_id)
            && workspace.projects.is_some()
        {
            self.ui_state
                .collapsed_repositories
                .clone_from(&workspace.changes_ui.collapsed_repositories);
            self.ui_state
                .collapsed_folders
                .clone_from(&workspace.changes_ui.collapsed_folders);
            self.repositories
                .retain(|repo| workspace.repositories.contains(&repo.workdir));
            let open: FxHashSet<_> = self
                .repositories
                .iter()
                .map(|repo| (repo.repo_id, repo.lifetime))
                .collect();
            self.selected.retain(|key| open.contains(&(key.0, key.1)));
            self.failed
                .retain(|_, plan| workspace.repositories.contains(&plan.workdir));
            self.outcomes
                .retain(|id, _| open.iter().any(|key| key.0 == *id));
            self.update_unavailable_projects(cx);
            self.rebuild_rows();
            cx.notify();
        }
    }

    fn update_unavailable_projects(&mut self, cx: &gpui::App) {
        self.unavailable_projects = crate::workspaces::workspace_for_window(cx, self.window_id)
            .filter(|workspace| Some(workspace.id) == self.workspace_id)
            .and_then(|workspace| workspace.projects)
            .unwrap_or_default()
            .into_iter()
            .filter(|project| {
                !self
                    .repositories
                    .iter()
                    .any(|repo| repo.workdir == project.workdir)
            })
            .collect();
    }

    fn abandon(&mut self) {
        self.active = false;
        self.cancellation.cancel();
        self.read_snapshots = read_snapshot::ReadSnapshots::default();
        self._persist_task = None;
    }

    fn save_ui_state(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.owns_workspace(cx) {
            return;
        }
        self.ui_state.draft = self.message.read(cx).text().to_owned();
        if !crate::workspaces::record_window_changes_ui(cx, self.window_id, self.ui_state.clone()) {
            return;
        }
        self._persist_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = view.update(cx, |_, cx| {
                crate::workspaces::persist_unsaved_environment(cx)
            });
        }));
    }

    pub(super) fn panel_width(&self) -> u32 {
        self.ui_state.panel_width
    }

    fn set_panel_width(&mut self, width: u32, cx: &mut gpui::Context<Self>) {
        if self.ui_state.panel_width != width {
            self.ui_state.panel_width = width;
            self.save_ui_state(cx);
        }
    }

    fn toggle_repository(&mut self, repo_ix: usize, cx: &mut gpui::Context<Self>) {
        let path = &self.repositories[repo_ix].workdir;
        if let Some(index) = self
            .ui_state
            .collapsed_repositories
            .iter()
            .position(|p| p == path)
        {
            self.ui_state.collapsed_repositories.remove(index);
        } else {
            self.ui_state.collapsed_repositories.push(path.clone());
        }
        self.rebuild_rows();
        self.save_ui_state(cx);
        cx.notify();
    }

    fn toggle_folder(
        &mut self,
        repo_ix: usize,
        folder: PathBuf,
        area: DiffArea,
        cx: &mut gpui::Context<Self>,
    ) {
        self.toggle_area_folder(repo_ix, folder, area, cx);
    }

    fn refresh(&mut self, cx: &mut gpui::Context<Self>) {
        if self.scanning || self.committing || !self.owns_workspace(cx) {
            return;
        }
        self.scanning = true;
        let request = gitcomet_core::filesystem::OperationId::allocate();
        self.refresh_state.request = Some(request);
        let store = Arc::clone(&self.store);
        let cancellation = self.cancellation.clone();
        let completion = cancellation.clone();
        let scan = cx.background_spawn(async move { store.workspace_status(&cancellation) });
        cx.spawn(async move |view, cx| {
            let repositories = scan.await;
            let _ = view.update(cx, |this, cx| {
                if this.refresh_state.request != Some(request) {
                    return;
                }
                if completion.is_cancelled() {
                    this.finish_refresh();
                    cx.notify();
                    return;
                }
                this.receive_status(repositories, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn refresh_from_user(&mut self, cx: &mut gpui::Context<Self>) {
        if self.committing || !self.owns_workspace(cx) {
            return;
        }
        self.refresh_state.manual = true;
        self.refresh(cx);
        cx.notify();
    }

    fn finish_refresh(&mut self) {
        self.scanning = false;
        self.refresh_state.manual = false;
        self.refresh_state.request = None;
    }

    fn receive_status(
        &mut self,
        mut repositories: Vec<WorkspaceRepositoryStatus>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.finish_refresh();
        if !self.owns_workspace(cx) {
            return;
        }
        self.refresh_state.has_snapshot = true;
        let state = self.store.snapshot();
        repositories.retain(|repo| self.status_instance_matches(repo, &state));
        self.invalidate_staged_retries(&repositories);
        if let Some(roots) = crate::workspaces::with_workspace_for_window(cx, self.window_id, |w| {
            w.projects.as_ref().map(|_| w.repositories.clone())
        })
        .flatten()
        {
            repositories.retain(|repo| roots.contains(&repo.workdir));
            repositories.sort_by_key(|repo| roots.iter().position(|path| path == &repo.workdir));
        }
        let mut changed_context: FxHashSet<_> = repositories
            .iter()
            .filter_map(|repo| {
                let previous = self
                    .repositories
                    .iter()
                    .find(|old| old.repo_id == repo.repo_id);
                let changed = previous.is_some_and(|previous| previous.lifetime != repo.lifetime
                    || previous.workdir != repo.workdir
                    || matches!((&previous.changes, &repo.changes), (Ok(old), Ok(new))
                    if old.head != new.head || old.branch != new.branch))
                    || self.failed.get(&repo.repo_id).is_some_and(|plan| {
                        repo.lifetime != plan.lifetime || matches!(&repo.changes, Ok(new)
                            if new.head != plan.selection.expected_head || new.branch != plan.selection.expected_branch)
                    });
                changed.then_some(repo.repo_id)
            })
            .collect();
        changed_context.extend(self.cache_scan_results(&repositories, cx));
        let mut existing = FxHashSet::default();
        for repo in &repositories {
            if let Some(changes) = self.displayed_changes(repo) {
                existing.extend(
                    changes
                        .files
                        .iter()
                        .filter(|file| file.kind != FileStatusKind::Conflicted)
                        .map(|file| Self::key(repo, file)),
                );
            }
        }
        let invalidated: Vec<_> = changed_context
            .iter()
            .copied()
            .filter(|id| {
                self.selected.iter().any(|key| key.0 == *id) || self.failed.contains_key(id)
            })
            .collect();
        self.selected
            .retain(|key| existing.contains(key) && !changed_context.contains(&key.0));
        self.navigation
            .files
            .retain(|key| existing.contains(&key.file) && !changed_context.contains(&key.file.0));
        let open: FxHashSet<_> = repositories.iter().map(|repo| repo.repo_id).collect();
        self.failed
            .retain(|id, _| open.contains(id) && !changed_context.contains(id));
        self.outcomes.retain(|id, _| open.contains(id));
        for id in invalidated {
            self.outcomes.insert(
                id,
                crate::i18n::tr("Branch or HEAD changed. Select files again before committing.")
                    .to_owned(),
            );
        }
        self.repositories = repositories;
        self.update_unavailable_projects(cx);
        self.rebuild_rows();
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let mut rows = Vec::new();
        for (repo_ix, repo) in self.repositories.iter().enumerate() {
            rows.push(TreeRow::Repository(repo_ix));
            if let Some(outcome) = self.outcomes.get(&repo.repo_id) {
                rows.push(TreeRow::Notice(repo_ix, outcome.clone()));
            }
            if self.ui_state.collapsed_repositories.contains(&repo.workdir) {
                continue;
            }
            if let Some(error) = self.scan_failure_message(repo) {
                rows.push(TreeRow::Notice(repo_ix, error));
            }
            let Some(changes) = self.displayed_changes(repo) else {
                continue;
            };
            if changes.files.is_empty() && repo.changes.is_ok() {
                rows.push(TreeRow::Notice(
                    repo_ix,
                    crate::i18n::tr("No changes").to_owned(),
                ));
            }
            if !changes.files.is_empty() {
                for area in [DiffArea::Staged, DiffArea::Unstaged] {
                    if !changes.files.iter().any(|file| areas::includes(file, area)) {
                        continue;
                    }
                    rows.push(TreeRow::Area(repo_ix, area));
                    if self
                        .area_state
                        .collapsed
                        .contains(&(repo.workdir.clone(), area))
                    {
                        continue;
                    }
                    let ui = self.area_state.ui_for(&repo.workdir, area, &self.ui_state);
                    rows.extend(hierarchy::rows_in_area(
                        repo_ix,
                        &repo.workdir,
                        &changes.files,
                        &ui,
                        area,
                    ));
                }
            }
        }
        rows.extend((0..self.unavailable_projects.len()).map(TreeRow::UnavailableProject));
        self.rows = rows;
        self.reconcile_tree_cursor();
    }

    fn key(repo: &WorkspaceRepositoryStatus, file: &WorkspaceFile) -> FileKey {
        (repo.repo_id, repo.lifetime, file.path.clone())
    }

    fn toggle_repo_selection(&mut self, repo_ix: usize, cx: &mut gpui::Context<Self>) {
        if self.committing || self.ui_state.commit_staged {
            return;
        }
        let repo = &self.repositories[repo_ix];
        if let Some(changes) = self.displayed_changes(repo) {
            let keys: Vec<_> = changes
                .files
                .iter()
                .filter(|file| file.kind != FileStatusKind::Conflicted)
                .map(|file| Self::key(repo, file))
                .collect();
            let all = repo.changes.is_err() || keys.iter().all(|key| self.selected.contains(key));
            for key in keys {
                if all {
                    self.selected.remove(&key);
                } else {
                    self.selected.insert(key);
                }
            }
        }
        cx.notify();
    }

    fn toggle_file(&mut self, key: FileKey, cx: &mut gpui::Context<Self>) {
        if self.committing || self.ui_state.commit_staged {
            return;
        }
        if !self.selected.remove(&key) && self.scope_is_fresh(std::slice::from_ref(&key)) {
            self.selected.insert(key);
        }
        cx.notify();
    }

    fn open_file_area(
        &mut self,
        repo_ix: usize,
        file_ix: usize,
        area: DiffArea,
        cx: &mut gpui::Context<Self>,
    ) {
        if !self.owns_workspace(cx) {
            return;
        }
        let repo = &self.repositories[repo_ix];
        let Ok(changes) = &repo.changes else {
            return;
        };
        let Some(file) = changes
            .files
            .get(file_ix)
            .filter(|file| areas::includes(file, area))
        else {
            return;
        };
        let shown = areas::project_file(file, area);
        let target = DiffTarget::working_tree(shown.path, area).with_old_path(shown.old_path);
        let repo_id = repo.repo_id;
        let lifetime = repo.lifetime;
        let conflicted = file.kind == FileStatusKind::Conflicted;
        let label = format!(
            "{} / {} · {}",
            repo.workdir.display(),
            file.path.display(),
            crate::i18n::tr(if area == DiffArea::Staged {
                "Staged"
            } else {
                "Unstaged"
            })
        );
        let actions = (!conflicted)
            .then(|| self.diff_action_scope(repo_ix, file_ix, cx))
            .flatten();
        let cancellation = actions
            .as_ref()
            .map(|scope| scope.cancellation.clone())
            .unwrap_or_default();
        let handler = actions.map(|scope| self.index_change_handler(scope, cx));
        let _ = self.root.update(cx, |root, cx| {
            root.open_workspace_preview(
                (repo_id, lifetime),
                target,
                conflicted,
                label,
                (handler, cancellation),
                cx,
            );
            cx.notify();
        });
    }

    fn render_file_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        file_index: (usize, usize, usize, usize),
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let (repo_ix, file_ix, ix, depth) = file_index;
        let repo = &self.repositories[repo_ix];
        let Some(changes) = self.displayed_changes(repo) else {
            return base.into_any_element();
        };
        let Some(file) = changes.files.get(file_ix) else {
            return base.into_any_element();
        };
        let key = Self::key(repo, file);
        let checked = self.selected.contains(&key);
        let scale = crate::ui_scale::UiScale::current(cx);
        let conflict = file.kind == FileStatusKind::Conflicted;
        let area = match self.rows[ix] {
            TreeRow::File(_, _, _, area) => area,
            _ => return base.into_any_element(),
        };
        let shown = areas::project_file(file, area);
        let (icon, icon_color) = super::rows::file_row_icon(&file.path, shown.kind, &theme);
        let name = file
            .path
            .file_name()
            .unwrap_or(file.path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let state = staging::state_label(&shown);
        let cursor = navigation::CursorKey::File(navigation::FileRowKey { file: key, area });
        let check_cursor = cursor.clone();
        base.pl(scale.px(14.0 * (depth + 1) as f32))
            .child(
                components::Button::new(format!("workspace_check_file_{ix}"), "")
                    .no_focus()
                    .start_slot(components::ButtonSlot::custom(move |disabled| {
                        components::selection_mark(
                            theme,
                            scale,
                            if checked {
                                components::SelectionMark::Checked
                            } else {
                                components::SelectionMark::Unchecked
                            },
                            disabled,
                        )
                    }))
                    .style(components::ButtonStyle::Subtle)
                    .disabled(
                        self.committing
                            || conflict
                            || self.ui_state.commit_staged
                            || (repo.changes.is_err() && !checked),
                    )
                    .on_click(theme, cx, move |this, _, window, cx| {
                        this.activate_stable_tree_row(
                            &check_cursor,
                            true,
                            gpui::Modifiers::default(),
                            window,
                            cx,
                        )
                    })
                    .h(components::in_row_control_height(scale))
                    .gitcomet_tooltip(theme, self.commit_checkbox_hint(conflict).into()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .id(("workspace_file_open", ix))
                    .child(super::icons::svg_icon(icon, icon_color, scale.px(22.0)))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(scale.design_text(18.0))
                            .text_color(staging::filename_color(shown.kind, &theme))
                            .child(name),
                    )
                    .on_activate(
                        false,
                        components::ControlActivation::Composite,
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            this.activate_stable_tree_row(
                                &cursor,
                                false,
                                event.modifiers(),
                                window,
                                cx,
                            )
                        }),
                    ),
            )
            .child(
                div()
                    .id(("workspace_file_status", ix))
                    .child(row_actions::status_badge(shown.kind, theme, scale))
                    .gitcomet_tooltip(theme, state.into()),
            )
            .child(self.inline_index_button(ix, theme, cx))
            .into_any_element()
    }

    fn render_unavailable_project(
        &self,
        base: gpui::Stateful<gpui::Div>,
        project_ix: usize,
        row_ix: usize,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let project = &self.unavailable_projects[project_ix];
        let message = "Project is not open. Open it from workspace management to retry.";
        let tooltip = format!(
            "{}\n{}",
            crate::i18n::tr(message),
            project.workdir.display(),
        );
        base.when(!self.row_is_current(row_ix), |base| {
            base.bg(theme.colors.surface.panel)
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .child(project.name.clone()),
        )
        .child(crate::i18n::tr("Not open"))
        .child(super::workspace_branches::branch_button(
            format!("workspace_unloaded_branch_{project_ix}"),
            project.clone(),
            project.branch.clone(),
            super::workspace_branches::BranchButtonOptions {
                max_width: Some(140.0),
                disabled: self.committing,
                composite: true,
            },
            self.root.clone(),
            cx,
        ))
        .on_activate(
            false,
            components::ControlActivation::Composite,
            cx.listener(move |this, _, window, cx| this.focus_tree_row(row_ix, window, cx)),
        )
        .gitcomet_tooltip(theme, tooltip.into())
        .into_any_element()
    }

    fn render_repository_row(
        &self,
        base: gpui::Stateful<gpui::Div>,
        indices: (usize, usize),
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let (repo_ix, ix) = indices;
        let scale = crate::ui_scale::UiScale::current(cx);
        let repo = &self.repositories[repo_ix];
        let name = crate::workspaces::with_workspace_for_window(cx, self.window_id, |workspace| {
            workspace.project_name(&repo.workdir).map(str::to_owned)
        })
        .flatten()
        .unwrap_or_else(|| {
            repo.workdir
                .file_name()
                .unwrap_or(repo.workdir.as_os_str())
                .to_string_lossy()
                .into_owned()
        });
        let files = self
            .displayed_changes(repo)
            .map_or(&[][..], |changes| changes.files.as_slice());
        let eligible: Vec<_> = files
            .iter()
            .filter(|file| file.kind != FileStatusKind::Conflicted)
            .collect();
        let selected = eligible
            .iter()
            .filter(|file| self.selected.contains(&Self::key(repo, file)))
            .count();
        let mark = if selected == 0 {
            components::SelectionMark::Unchecked
        } else if selected == eligible.len() {
            components::SelectionMark::Checked
        } else {
            components::SelectionMark::Mixed
        };
        let collapsed = self.ui_state.collapsed_repositories.contains(&repo.workdir);
        let cursor = navigation::CursorKey::Repository(repo.repo_id, repo.lifetime);
        let check_cursor = cursor.clone();
        base.when(!self.row_is_current(ix), |base| {
            base.bg(theme.colors.surface.panel)
        })
        .child(
            components::Button::new(format!("workspace_check_repo_{ix}"), "")
                .no_focus()
                .start_slot(components::ButtonSlot::custom(move |disabled| {
                    components::selection_mark(theme, scale, mark, disabled)
                }))
                .style(components::ButtonStyle::Subtle)
                .disabled(
                    self.committing
                        || eligible.is_empty()
                        || self.ui_state.commit_staged
                        || (repo.changes.is_err() && selected == 0),
                )
                .on_click(theme, cx, move |this, _, window, cx| {
                    this.activate_stable_tree_row(
                        &check_cursor,
                        true,
                        gpui::Modifiers::default(),
                        window,
                        cx,
                    )
                })
                .h(components::in_row_control_height(scale))
                .gitcomet_tooltip(theme, crate::i18n::tr("Select project files").into()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap_1()
                .id(("workspace_repo_toggle", ix))
                .child(super::icons::svg_icon(
                    if collapsed {
                        "icons/chevron_right.svg"
                    } else {
                        "icons/chevron_down.svg"
                    },
                    theme.colors.foreground.secondary,
                    scale.px(12.0),
                ))
                .child(super::icons::svg_icon(
                    "icons/folder.svg",
                    theme.colors.foreground.secondary,
                    scale.px(22.0),
                ))
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(scale.design_text(20.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(name),
                )
                .child(
                    div()
                        .text_color(theme.colors.foreground.secondary)
                        .child(format!("({})", files.len())),
                )
                .on_activate(
                    false,
                    components::ControlActivation::Composite,
                    cx.listener(move |this, _, window, cx| {
                        this.activate_stable_tree_row(
                            &cursor,
                            false,
                            gpui::Modifiers::default(),
                            window,
                            cx,
                        )
                    }),
                ),
        )
        .into_any_element()
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = AppTheme::current(cx);
        let scale = crate::ui_scale::UiScale::current(cx);
        range
            .map(|ix| {
                let row = self.rows[ix].clone();
                let key = self.row_key(ix);
                let click_key = key.clone();
                let anchors = self.navigation.anchors.clone();
                let base = div()
                    .on_children_prepainted(move |bounds, _, _| {
                        if let Some(key) = &key
                            && let Some(bounds) = bounds.first()
                        {
                            anchors
                                .borrow_mut()
                                .insert(ix, (key.clone(), bounds.bottom_left()));
                        }
                    })
                    .id(("workspace_row", ix))
                    .debug_selector(move || format!("workspace_row_{ix}"))
                    .h(scale.px(scale.appearance.ramp(30.0, 44.0)).max(components::in_row_control_height(scale) + scale.px(6.0)))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .text_size(theme.design_text(16.0))
                    .when(self.row_is_current(ix) || self.row_key(ix).is_some_and(|key| matches!(key, navigation::CursorKey::File(key) if self.navigation.files.contains(&key))), |base| {
                        base.bg(theme.colors.accent.subtle_background)
                    })
                    .on_pointer_click(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            if let Some(key) = &click_key
                                && let Some(index) = (0..this.rows.len())
                                    .find(|index| this.row_key(*index).as_ref() == Some(key))
                            {
                                this.select_navigation_files(index, event.modifiers, true);
                                this.focus_tree_row(index, window, cx);
                                this.open_tree_menu(index, event.position, window, cx);
                            }
                            cx.stop_propagation();
                        }),
                    );
                match row {
                    TreeRow::UnavailableProject(project_ix) => {
                        self.render_unavailable_project(base, project_ix, ix, theme, cx)
                    }
                    TreeRow::Repository(repo_ix) => {
                        self.render_repository_row(base, (repo_ix, ix), theme, cx)
                    }
                    TreeRow::Area(repo_ix, area) => self.render_area_row(base, repo_ix, area, ix, theme, cx),
                    TreeRow::Folder(repo_ix, folder) => {
                        self.render_folder_row(base, repo_ix, folder, ix, theme, cx)
                    }
                    TreeRow::File(repo_ix, file_ix, depth, _) => {
                        self.render_file_row(base, (repo_ix, file_ix, ix, depth), theme, cx)
                    }
                    TreeRow::Notice(repo_ix, message) => self.render_notice(base, (repo_ix, ix), message, theme, cx),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;

impl Render for WorkspaceChangesView {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let can_submit = self.commit_gate_reason(cx).is_none();
        div()
            .debug_selector(|| "workspace_changes_panel".to_owned())
            .flex()
            .flex_col()
            .size_full()
            .min_h(px(0.0))
            .bg(theme.colors.surface.canvas)
            .on_action(
                cx.listener(|this, _: &super::TextInputCommitSubmit, window, cx| {
                    if this.message.read(cx).focus_handle().is_focused(window) {
                        this.submit(false, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .track_focus(&self.navigation.focus)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            window.focus(&this.navigation.focus, cx);
                        }),
                    )
                    .key_context("WorkspaceChangesTree")
                    .on_key_down(cx.listener(Self::tree_key_down))
                    .child(
                        uniform_list(
                            "workspace_changes_tree",
                            self.rows.len(),
                            cx.processor(Self::render_rows),
                        )
                        .flex_1()
                        .min_h(px(0.0))
                        .track_scroll(&self.scroll),
                    ),
            )
            .child(self.submission_controls(theme, can_submit, cx))
    }
}

impl GitCometView {
    pub(super) fn forget_workspace_project_preview(
        &mut self,
        repo_id: Option<RepoId>,
        cx: &mut gpui::Context<Self>,
    ) {
        if self
            .repositories
            .changes
            .preview
            .as_ref()
            .is_some_and(|p| Some(p.repo_id) == repo_id)
        {
            self.repositories.changes.preview = None;
            self.repositories.changes.pending_diff = None;
        }
        if let Some(view) = &self.repositories.changes.view {
            view.update(cx, |view, cx| view.reconcile_membership(cx));
        }
    }

    pub(super) fn workspace_commit_in_progress(
        &self,
        path: Option<&std::path::Path>,
        cx: &gpui::App,
    ) -> bool {
        if self
            .repositories
            .changes
            .sync
            .as_ref()
            .is_some_and(|view| view.read(cx).in_progress(path))
        {
            return true;
        }
        self.repositories.changes.view.as_ref().is_some_and(|view| {
            let view = view.read(cx);
            view.committing
                && path.map_or(!view.in_flight.is_empty(), |path| {
                    view.in_flight.contains(path)
                })
        })
    }

    pub(super) fn reset_workspace_surfaces(&mut self, cx: &mut gpui::Context<Self>) {
        self.details_pane
            .update(cx, |details, cx| details.invalidate_commit_file_preview(cx));
        self.repositories.pending_branch_picker = None;
        if let Some(sync) = &self.repositories.changes.sync {
            sync.update(cx, |view, _| view.abandon());
        }
        if let Some(changes) = &self.repositories.changes.view {
            changes.update(cx, |view, _| view.abandon());
        }
        if let Some(manager) = &self.repositories.manager.view {
            manager.update(cx, |view, _| view.cancel_pending());
        }
        let preparing = std::mem::take(&mut self.repositories.manager.preparing);
        let waiting_for_git = std::mem::take(&mut self.repositories.manager.waiting_for_git);
        let mut initial_sources = std::mem::take(&mut self.repositories.manager.initial_sources);
        let source_names = std::mem::take(&mut self.repositories.manager.source_names);
        initial_sources.detach();
        self.repositories.changes = WorkspaceChangesState::default();
        self.repositories.manager = super::workspace_manager::WorkspaceManagementState::default();
        self.repositories.manager.preparing = preparing;
        self.repositories.manager.waiting_for_git = waiting_for_git;
        self.repositories.manager.initial_sources = initial_sources;
        self.repositories.manager.source_names = source_names;
    }

    pub(super) fn workspace_changes_panel_width(&self, cx: &gpui::App) -> Pixels {
        let scaled = crate::ui_scale::scaler(self.ui_scale_percent);
        let width = self
            .repositories
            .changes
            .view
            .as_ref()
            .map_or(436, |view| view.read(cx).panel_width());
        scaled(width as f32).clamp(
            scaled(280.0),
            (self.last_window_size.width - scaled(367.0)).max(scaled(280.0)),
        )
    }

    pub(super) fn workspace_changes_divider(&self, cx: &gpui::Context<Self>) -> AnyElement {
        let theme = self.theme;
        let scale = self.ui_scale_percent;
        div()
            .id("workspace_changes_divider")
            .group("workspace_changes_divider")
            .debug_selector(|| "workspace_changes_divider".to_owned())
            .w(crate::ui_scale::design_px_from_percent(7.0, scale))
            .h_full()
            .flex_none()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(components::resize_grip(
                theme,
                scale,
                "workspace_changes_divider",
                components::ResizeGripAxis::Vertical,
                self.repositories.changes.resize.is_some(),
                Some(theme.colors.stroke.subtle),
            ))
            .on_resize_drag(WorkspaceDivider)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    crate::press_gesture::claim_press(cx);
                    crate::text_selection_owner::preserve(cx);
                    let width = this
                        .ui_scale()
                        .design_units_from_pixels(this.workspace_changes_panel_width(cx))
                        .round() as u32;
                    this.repositories.changes.resize = Some((e.position.x, width));
                    cx.notify();
                }),
            )
            .on_drag_move(
                cx.listener(|this, e: &gpui::DragMoveEvent<WorkspaceDivider>, _, cx| {
                    let Some((start_x, start_width)) = this.repositories.changes.resize else {
                        return;
                    };
                    let dx = this
                        .ui_scale()
                        .design_units_from_pixels(e.event.position.x - start_x);
                    let maximum = (this
                        .ui_scale()
                        .design_units_from_pixels(this.last_window_size.width)
                        - 367.0)
                        .clamp(280.0, 1200.0);
                    let width = (start_width as f32 + dx).clamp(280.0, maximum).round() as u32;
                    if let Some(view) = &this.repositories.changes.view {
                        view.update(cx, |view, cx| view.set_panel_width(width, cx));
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_workspace_resize(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_workspace_resize(cx)),
            )
            .into_any_element()
    }

    fn finish_workspace_resize(&mut self, cx: &mut gpui::Context<Self>) {
        if self.repositories.changes.resize.take().is_some() {
            cx.notify();
        }
    }

    fn open_workspace_preview(
        &mut self,
        repository_key: (RepoId, u64),
        target: DiffTarget,
        conflicted: bool,
        label: String,
        actions: (
            Option<gitcomet_extension_api::DiffPaneIndexChangeHandler>,
            CancellationToken,
        ),
        cx: &mut gpui::Context<Self>,
    ) {
        let (repo_id, lifetime) = repository_key;
        let project = self
            .state
            .repos
            .iter()
            .find(|repo| repo.id == repo_id && repo.lifetime() == lifetime)
            .and_then(|repo| {
                crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
                    .and_then(|space| {
                        space
                            .projects
                            .and_then(|projects| {
                                projects
                                    .into_iter()
                                    .find(|p| p.workdir == repo.spec.workdir)
                            })
                            .map(|project| (space.id, project))
                    })
            });
        let mut preview = WorkspacePreview {
            repo_id,
            lifetime,
            label,
            path: target.file_path().map(std::path::Path::to_path_buf),
            area: match &target {
                DiffTarget::WorkingTree { area, .. } => Some(*area),
                _ => None,
            },
            project,
            pane: None,
            cancellation: actions.1,
        };
        let Some(repo) = self
            .state
            .repos
            .iter()
            .find(|repo| repo.id == repo_id && repo.lifetime() == lifetime)
        else {
            return;
        };
        let Some(extension) = &self.extension_window else {
            return;
        };
        let host = extension.host();
        let repository = super::extension_host::repository_handle(host.id(), repo);
        let pane = if conflicted {
            self.store.dispatch(Msg::SetActiveRepo { repo_id });
            self.repositories.changes.pending_diff = Some((repo_id, lifetime, target, true));
            self.open_pending_workspace_diff();
            None
        } else {
            self.repositories.changes.pending_diff = None;
            match host.create_diff_pane(
                &repository,
                target,
                gitcomet_extension_api::DiffPaneOptions {
                    policy: workspace_partial_policy(actions.0.is_some()),
                    on_index_change: actions.0,
                    ..Default::default()
                },
                cx,
            ) {
                Ok(pane) => Some(pane),
                Err(error) => {
                    self.push_toast(components::ToastKind::Error, error.to_string(), cx);
                    return;
                }
            }
        };
        preview.pane = pane;
        self.repositories.changes.preview = Some(preview);
    }

    pub(super) fn set_workspace_snapshot(&mut self, state: Arc<AppState>) {
        self.state = state;
        if self
            .repositories
            .changes
            .preview
            .as_ref()
            .is_some_and(|preview| {
                !self
                    .state
                    .repos
                    .iter()
                    .any(|repo| repo.id == preview.repo_id && repo.lifetime() == preview.lifetime)
            })
        {
            self.repositories.changes.preview = None;
        }
        self.open_pending_workspace_diff();
    }

    fn open_pending_workspace_diff(&mut self) {
        let changes = &mut self.repositories.changes;
        let Some((repo_id, lifetime, _, _)) = changes.pending_diff.as_ref() else {
            return;
        };
        let Some(repo) = self
            .state
            .repos
            .iter()
            .find(|repo| repo.id == *repo_id && repo.lifetime() == *lifetime)
        else {
            changes.pending_diff = None;
            return;
        };
        if !changes.open || repo.is_backend_parked() || !matches!(repo.open, Loadable::Ready(())) {
            return;
        }
        let (repo_id, _, target, conflicted) = changes.pending_diff.take().unwrap();
        if conflicted && let DiffTarget::WorkingTree { path, .. } = target {
            self.store
                .dispatch(Msg::SelectConflictDiff { repo_id, path });
        } else {
            self.store.dispatch(Msg::SelectDiff { repo_id, target });
        }
    }

    fn workspace_files_saved(
        &mut self,
        plans: &[Submission],
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if !self.shell_action_allowed(super::shell_policy::ShellAction::RepositoryEntry) {
            return false;
        }
        let documents = self.ui_model.read(cx).documents.clone();
        let pending = self.file_operations.has_pending()
            || !self.state.filesystem.pending.is_empty()
            || super::native_transfers::active(cx)
            || plans.iter().any(|plan| {
                let Some(repo) = self
                    .state
                    .repos
                    .iter()
                    .find(|repo| repo.id == plan.repo_id && repo.lifetime() == plan.lifetime)
                else {
                    return true;
                };
                documents
                    .dirty_paths(plan.repo_id)
                    .into_iter()
                    .chain(documents.pending_paths(plan.repo_id))
                    .any(|path| {
                        plan.selection
                            .paths
                            .iter()
                            .any(|selected| path.starts_with(repo.spec.workdir.join(selected)))
                    })
            });
        if pending {
            self.push_toast(components::ToastKind::Warning,
                crate::i18n::tr("Save the selected files and wait for file operations to finish before continuing.").to_owned(), cx);
        }
        !pending
    }

    pub(super) fn workspace_mode_bar(&mut self, cx: &mut gpui::Context<Self>) -> AnyElement {
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .child(self.workspace_navigation_bar(cx))
            .child(self.workspace_persistence_banner(cx))
            .when(
                !self.repositories.manager.preparing.is_empty()
                    || !self.repositories.manager.waiting_for_git.is_empty(),
                |bar| {
                    bar.child(
                        div()
                            .px_3()
                            .py_1()
                            .text_size(self.theme.ui_text(11.0))
                            .text_color(self.theme.colors.foreground.secondary)
                            .child(crate::i18n::tr("Preparing independent project files…")),
                    )
                },
            )
            .into_any_element()
    }

    pub(super) fn open_workspace_commit(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.show_workspace_changes(window, cx);
        if let Some(changes) = &self.repositories.changes.view {
            let input = changes.read(cx).message.clone();
            window.focus(&input.read(cx).focus_handle(), cx);
        }
    }

    pub(super) fn show_workspace_log(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.hide_workspace_sync(cx);
        self.repositories.manager.open = false;
        self.repositories.changes.open = false;
        self.repositories.changes.pending_diff = None;
        self.repositories.changes.preview = None;
        if let Some(changes) = &self.repositories.changes.view {
            changes.update(cx, |view, _| view.set_active(false));
        }
        self.show_history_view(window, cx);
        if let Some(repo_id) = self.active_repo_id() {
            self.store.dispatch(Msg::ClearDiffSelection { repo_id });
        }
        cx.notify();
    }

    fn show_workspace_changes(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.hide_workspace_sync(cx);
        self.repositories.manager.open = false;
        self.ensure_workspace_project_tabs(cx);
        if self.repositories.changes.view.is_none() {
            let root = cx.weak_entity();
            let store = Arc::clone(&self.store);
            let ui_model = self.ui_model.clone();
            self.repositories.changes.view =
                Some(cx.new(|cx| WorkspaceChangesView::new(root, store, ui_model, window, cx)));
        }
        self.repositories.changes.open = true;
        if let Some(changes) = &self.repositories.changes.view {
            changes.update(cx, |view, cx| {
                view.set_active(true);
                view.refresh(cx);
                window.focus(&view.navigation.focus, cx);
            });
        }
        cx.notify();
    }
}

fn workspace_partial_policy(enabled: bool) -> gitcomet_extension_api::DiffPanePolicy {
    let mut policy = gitcomet_extension_api::DiffPanePolicy::read_only();
    policy.allow_stage = enabled;
    policy.line_action = enabled;
    policy.select_lines = true;
    policy.search = true;
    policy
}
