//! Native workspace creation, project discovery and independent checkouts.
use super::{GitCometView, TerminalShutdownAction, UnsavedFileEditsAction, components};
use crate::i18n::tr;
use gitcomet_core::{
    services::CancellationToken,
    workspace_discovery::{DiscoveredProject, DiscoveryLimits},
};
use gitcomet_state::store::{AppStore, workspace_projects::WorkspaceProjectRequest};
use gpui::{
    Entity, UniformListScrollHandle, WeakEntity, Window, WindowId, div, prelude::*, px,
    uniform_list,
};
use std::{path::PathBuf, sync::Arc};

mod batch;
mod contexts;
mod copy_location;
mod entry;
mod import_names;
mod layout;
mod persistence;
mod prepared_open;
mod presentation;
mod project_actions;
mod projects;
mod recovery;
mod repair;
mod retry;
mod rows;
mod sidebar;
mod task_panel;
mod tasks;
pub(in crate::view) use persistence::workspace_save_feedback;
pub(in crate::view) use prepared_open::PreparedProjectOpenTarget;

#[derive(Default)]
pub(super) struct WorkspaceManagementState {
    pub(super) open: bool,
    drawer_open: bool,
    drawer_subscription: Option<gpui::Subscription>,
    pub(super) view: Option<Entity<WorkspaceManagerView>>,
    save_banner: Option<Entity<persistence::WorkspacePersistenceBanner>>,
    pub(super) preparing:
        std::collections::HashSet<(gitcomet_state::session::WorkspaceId, PathBuf)>,
    pub(super) waiting_for_git:
        std::collections::HashSet<(gitcomet_state::session::WorkspaceId, PathBuf)>,
    pub(super) initial_sources: entry::InitialSources,
    pub(super) source_names:
        std::collections::HashMap<(gitcomet_state::session::WorkspaceId, PathBuf), String>,
}

struct Candidate {
    project: DiscoveredProject,
    selected: bool,
    branch: Entity<components::TextInput>,
    independent: bool,
    required: bool,
    create_branch: bool,
    replaces: Option<gitcomet_state::session::WorkspaceProject>,
    name_import: Option<import_names::NameImport>,
    retry: Option<retry::Review>,
}

fn preparation_failure(
    error: gitcomet_state::store::workspace_projects::WorkspacePreparationFailure,
) -> String {
    use gitcomet_state::store::workspace_projects::WorkspacePreparationFailure;
    match error {
        WorkspacePreparationFailure::Save(error) => format!(
            "{}\n{error}",
            tr(
                "Workspace configuration must be saved before preparing project files. Check configuration folder write access, then retry."
            )
        ),
        WorkspacePreparationFailure::Git(error) => {
            copy_location::preparation_error(&error.to_string()).unwrap_or_else(|| {
                match error.kind() {
                    gitcomet_core::error::ErrorKind::Backend(message)
                        if error.context().is_none() =>
                    {
                        copy_location::preparation_error(message).unwrap_or_else(|| {
                            crate::i18n::shared(message.clone().into()).to_string()
                        })
                    }
                    _ => error.to_string(),
                }
            })
        }
    }
}

fn discover_requested_projects(
    paths: Vec<PathBuf>,
    mode: u8,
    cancellation: &CancellationToken,
) -> Result<(Vec<DiscoveredProject>, Vec<String>), String> {
    let mut projects = Vec::new();
    let mut notes = Vec::new();
    for path in paths {
        cancellation
            .check_cancelled()
            .map_err(|error| error.to_string())?;
        if mode == 1 {
            let found = gitcomet_core::workspace_discovery::discover(
                &path,
                DiscoveryLimits::default(),
                cancellation,
            )
            .map_err(|error| error.to_string())?;
            projects.extend(found.projects);
            if found.incomplete {
                notes.push(
                    tr("Scan limit reached. Choose a more specific folder to find more projects.")
                        .to_owned(),
                );
            }
            if found.unreadable_directories > 0 {
                notes.push(format!(
                    "{}: {}",
                    tr("Unreadable folders"),
                    found.unreadable_directories
                ));
            }
        } else if mode == 2 {
            let imported = gitcomet_core::idea_workspace::import(&path)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| tr("No IDEA VCS configuration was found.").to_owned())?;
            notes.extend(imported.warnings);
            for directory in imported.repositories {
                let name = imported
                    .project_names
                    .get(&directory)
                    .cloned()
                    .unwrap_or_else(|| {
                        directory
                            .file_name()
                            .unwrap_or(directory.as_os_str())
                            .to_string_lossy()
                            .into_owned()
                    });
                projects.push(DiscoveredProject { name, directory });
            }
        } else {
            projects.push(
                gitcomet_core::workspace_discovery::project_at(&path)
                    .ok_or_else(|| format!("{}: {}", tr("Not a Git project"), path.display()))?,
            );
        }
    }
    let mut seen = std::collections::HashSet::new();
    projects.retain(|project| seen.insert(project.directory.clone()));
    Ok((projects, notes))
}

pub(super) struct WorkspaceManagerView {
    root: WeakEntity<GitCometView>,
    store: Arc<AppStore>,
    managed_root: Option<PathBuf>,
    window_id: WindowId,
    name: Entity<components::TextInput>,
    rename_name: Entity<components::TextInput>,
    renaming: bool,
    presentation: presentation::State,
    _rename_subscription: gpui::Subscription,
    candidates: Vec<Candidate>,
    candidate_scroll: UniformListScrollHandle,
    project_scroll: UniformListScrollHandle,
    body_scroll: gpui::ScrollHandle,
    busy: bool,
    tasks: tasks::State,
    running_batch: Option<tasks::BatchId>,
    copy_location: copy_location::CopyLocationState,
    contexts: contexts::State,
    cancellation: CancellationToken,
    messages: Vec<String>,
    messages_expanded: bool,
    recovery: recovery::WorkspaceRecoveryState,
    remove_confirm: Option<project_actions::ProjectTarget>,
    remove_cancel_focus: gpui::FocusHandle,
    subscriptions: Vec<gpui::Subscription>,
}

impl Drop for WorkspaceManagerView {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.recovery.cancellation.cancel();
    }
}

impl WorkspaceManagerView {
    #[cfg(test)]
    pub(in crate::view) fn set_managed_root_for_test(&mut self, root: PathBuf) {
        self.managed_root = Some(root);
    }

    pub(super) fn cancel_pending(&mut self) {
        self.cancellation.cancel();
    }

    fn new(
        root: WeakEntity<GitCometView>,
        store: Arc<AppStore>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            components::TextInput::new(
                components::TextInputOptions {
                    placeholder: tr("Workspace name").into(),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        let name_subscription = cx.observe(&name, |_, _, cx| cx.notify());
        let rename_name = cx.new(|cx| {
            components::TextInput::new(
                components::TextInputOptions {
                    placeholder: tr("Workspace name").into(),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        let rename_subscription = cx.observe(&rename_name, |_, _, cx| cx.notify());
        let catalog_subscription =
            cx.observe_global::<crate::workspaces::WorkspaceManager>(|this, cx| {
                this.reconcile_recovery(cx);
                this.reconcile_contexts(cx);
                cx.notify();
            });
        Self {
            root,
            store,
            managed_root: gitcomet_state::session::managed_workspaces_root(),
            window_id: window.window_handle().window_id(),
            name,
            rename_name,
            renaming: false,
            presentation: presentation::State::default(),
            _rename_subscription: rename_subscription,
            candidates: vec![],
            candidate_scroll: UniformListScrollHandle::new(),
            project_scroll: UniformListScrollHandle::new(),
            body_scroll: gpui::ScrollHandle::new(),
            busy: false,
            tasks: tasks::State::default(),
            running_batch: None,
            copy_location: copy_location::CopyLocationState::default(),
            contexts: contexts::State::new(window, cx),
            cancellation: CancellationToken::new(),
            messages: vec![],
            messages_expanded: false,
            recovery: recovery::WorkspaceRecoveryState::default(),
            remove_confirm: None,
            remove_cancel_focus: cx.focus_handle(),
            subscriptions: vec![name_subscription, catalog_subscription],
        }
    }

    fn current(&self, cx: &gpui::App) -> Option<gitcomet_state::session::Workspace> {
        crate::workspaces::workspace_for_window(cx, self.window_id)
    }

    fn create(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.read(cx).text().trim().to_owned();
        if let Some(workspace) = crate::workspaces::create_native_workspace(cx, &name) {
            let window_id = self.window_id;
            cx.defer(move |cx| crate::app::open_workspace_in_window(cx, window_id, workspace.id));
            self.name
                .update(cx, |input, cx| input.set_text(String::new(), cx));
            self.candidates.clear();
            self.messages.clear();
            cx.notify();
        }
    }

    fn begin_rename(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(workspace) = self.current(cx) {
            self.rename_name
                .update(cx, |input, cx| input.set_text(workspace.display_name(), cx));
            self.renaming = true;
            window.focus(&self.rename_name.read(cx).focus_handle(), cx);
            cx.notify();
        }
    }

    fn save_rename(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.rename_name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        if let Some(workspace) = self.current(cx) {
            let changed = crate::workspaces::set_workspace_name(cx, workspace.id, &name);
            self.renaming = false;
            if changed {
                crate::app::notify_workspace_changed_from_view(cx, workspace.id);
            }
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(super) fn rename_editor_for_test(&self) -> Entity<components::TextInput> {
        self.rename_name.clone()
    }

    fn choose(&mut self, mode: u8, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: mode == 0,
            prompt: Some(
                tr(if mode == 1 {
                    "Scan parent folder"
                } else if mode == 2 {
                    "Import IDEA workspace"
                } else {
                    "Add existing projects"
                })
                .into(),
            ),
            directory: None,
        });
        let view = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = rx.await {
                    let _ = view.update(cx, |this, cx| this.discover(paths, mode, cx));
                }
            })
            .detach();
    }

    fn discover(&mut self, paths: Vec<PathBuf>, mode: u8, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.messages.clear();
        self.cancellation.cancel();
        self.cancellation = CancellationToken::new();
        let cancellation = self.cancellation.clone();
        let completion = self.cancellation.clone();
        let workspace = self.current(cx).map(|workspace| workspace.id);
        let discovery = cx.background_spawn(async move {
            let directory = copy_location::discovery_directory(&paths, mode);
            (
                discover_requested_projects(paths, mode, &cancellation),
                directory,
            )
        });
        cx.spawn(async move |view, cx| {
            let (result, directory) = discovery.await;
            let _ = view.update(cx, |this, cx| {
                if completion.is_cancelled() {
                    this.busy = false;
                    cx.notify();
                    return;
                }
                if this.current(cx).map(|workspace| workspace.id) != workspace {
                    this.busy = false;
                    this.candidates.clear();
                    this.subscriptions.truncate(2);
                    cx.notify();
                    return;
                }
                this.busy = false;
                match result {
                    Err(error) => this.messages = vec![error],
                    Ok((projects, notes)) => {
                        if !projects.is_empty() && let (Some(space), Some(directory)) = (this.current(cx), directory) {
                            this.remember_discovery_directory(&space, directory);
                        }
                        this.messages = notes;
                        this.candidates.clear();
                        this.subscriptions.truncate(2);
                        let current = this.current(cx);
                        for project in projects {
                            let name_import = match import_names::existing_name_import(current.as_ref(), &project, mode == 2) {
                                Ok(import) => import,
                                Err(()) => {
                                    this.messages.push(format!("{}: {}", project.name, tr("Multiple projects use this source. The import does not identify a unique project, so their names were kept.")));
                                    continue;
                                }
                            };
                            let required = name_import.is_none();
                            // Creating inert inputs avoids needing a Window after the worker.
                            let branch = cx.new(|cx| {
                                components::TextInput::new_inert(
                                    components::TextInputOptions {
                                        placeholder: tr("Current branch (committed content only)").into(),
                                        ..Default::default()
                                    },
                                    cx,
                                )
                            });
                            this.subscriptions
                                .push(cx.observe(&branch, |_, _, cx| cx.notify()));
                            let selected = name_import.as_ref().map_or_else(
                                || !current.as_ref().is_some_and(|workspace| workspace.repositories.contains(&project.directory)),
                                |import| import.expected.name != project.name,
                            );
                            this.candidates.push(Candidate {
                                project,
                                selected,
                                branch,
                                independent: false,
                                required,
                                create_branch: false,
                                replaces: None,
                                name_import,
                                retry: None,
                            });
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        let Some(workspace) = self.current(cx) else {
            self.messages = vec![tr("Create or open a workspace first.").into()];
            cx.notify();
            return;
        };
        if self.pending_retry_reviews(cx) {
            self.messages = vec![crate::i18n::format!(
                "Review each failed task: choose its branch mode and confirm the local committed starting point before retrying.",
                "请逐项选择失败任务的分支方式，并确认本次使用的本地已提交起点，再重试。"
            )];
            cx.notify();
            return;
        }
        let mut requests = Vec::new();
        let mut names = Vec::new();
        for row in self.candidates.iter().filter(|row| row.selected) {
            if let Some(import) = &row.name_import {
                names.push((import.clone(), row.project.clone()));
                continue;
            }
            if let Some(original) = &row.replaces
                && !self
                    .root
                    .update(cx, |root, cx| {
                        root.workspace_migration_ready(&original.workdir, cx)
                    })
                    .unwrap_or(false)
            {
                self.messages = vec![tr("Save project files and finish running tasks before migration. The original directory is kept.").into()];
                cx.notify();
                return;
            }
            let branch = if row.independent {
                row.branch.read(cx).text().trim().to_owned()
            } else {
                String::new()
            };
            if row.independent && row.create_branch && branch.is_empty() {
                self.messages = vec![tr("Choose a branch for each independent project.").into()];
                cx.notify();
                return;
            }
            let navigation = row.replaces.as_ref().and_then(|original| {
                self.root
                    .read_with(cx, |root, app| {
                        prepared_open::PreparedProjectNavigation::capture(
                            root,
                            workspace.id,
                            original,
                            app,
                        )
                    })
                    .ok()
                    .flatten()
            });
            requests.push(batch::Request {
                request: WorkspaceProjectRequest {
                    source: row.project.directory.clone(),
                    name: row.project.name.clone(),
                    branch: (!branch.is_empty()).then_some(branch),
                    create_branch: row.independent && row.create_branch,
                },
                replaces: row.replaces.clone(),
                independent: row.independent,
                candidate: row.branch.entity_id(),
                retry_receipt: row
                    .retry
                    .as_ref()
                    .map(|review| review.receipt_workdir.clone()),
                navigation,
            });
        }
        if requests.is_empty() && names.is_empty() {
            return;
        }
        self.apply_imported_names(workspace.id, names, cx);
        if requests.is_empty() {
            cx.notify();
            return;
        }
        self.run_project_batch(workspace, requests, cx);
    }

    fn project_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        projects::rows(self, range, cx)
    }
}

impl GitCometView {
    pub(super) fn workspace_persistence_banner(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        if self.repositories.manager.save_banner.is_none() {
            self.repositories.manager.save_banner =
                Some(cx.new(persistence::WorkspacePersistenceBanner::new));
        }
        self.repositories
            .manager
            .save_banner
            .clone()
            .unwrap()
            .into_any_element()
    }

    pub(super) fn remember_imported_project_names(
        &mut self,
        names: std::collections::BTreeMap<PathBuf, String>,
        cx: &mut gpui::Context<Self>,
    ) {
        for key in self
            .repositories
            .manager
            .preparing
            .iter()
            .chain(self.repositories.manager.waiting_for_git.iter())
        {
            if let Some(name) = names.get(&key.1) {
                self.repositories
                    .manager
                    .source_names
                    .insert(key.clone(), name.clone());
            }
        }
        let paths = self.project_registration_paths(
            self.state
                .repos
                .iter()
                .map(|repo| repo.spec.workdir.clone())
                .collect(),
            cx,
        );
        self.repositories
            .imported_project_names
            .extend(names.into_iter().filter(|(path, _)| {
                paths.contains(path)
                    || self.pending_repo_open_reservations.contains_key(path)
                    || self
                        .repositories
                        .manager
                        .preparing
                        .iter()
                        .any(|(_, source)| source == path)
            }));
        self.sync_workspace_project_catalog(self.workspace_id, cx);
        self.workspace_changed(cx);
    }

    pub(super) fn validated_workspace_project_path(
        &self,
        path: &std::path::Path,
        cx: &gpui::App,
    ) -> bool {
        if self.pending_repo_open_reservations.contains_key(path)
            || self.repositories.rejected_project_paths.contains(path)
        {
            return false;
        }
        if self.workspace_id.is_none()
            && (crate::app::checkout_reserved_by_other_window_id(
                cx,
                self.window_handle.window_id(),
                path,
            ) || crate::workspaces::workspaces(cx)
                .iter()
                .any(|workspace| workspace.repositories.iter().any(|root| root == path)))
        {
            return false;
        }
        self.persisted_workspace_repo_paths
            .iter()
            .any(|saved| saved == path)
            || crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
                .is_some_and(|workspace| workspace.repositories.iter().any(|saved| saved == path))
            || (!crate::workspaces::native_workspaces_enabled(cx)
                && self.state.repos.iter().any(|repo| {
                    repo.spec.workdir == path
                        && matches!(repo.open, gitcomet_state::model::Loadable::Ready(()))
                        && !repo.is_provisional_external_drop_open()
                }))
    }

    pub(super) fn reconcile_pending_project_opens(&mut self, cx: &mut gpui::Context<Self>) {
        self.repositories.rejected_project_paths.retain(|path| {
            self.state
                .repos
                .iter()
                .any(|repo| &repo.spec.workdir == path)
        });
        let confirmed: Vec<_> = self
            .pending_repo_open_reservations
            .keys()
            .filter_map(|path| {
                self.state
                    .repos
                    .iter()
                    .find(|repo| {
                        &repo.spec.workdir == path
                            && matches!(repo.open, gitcomet_state::model::Loadable::Ready(()))
                            && !repo.is_provisional_external_drop_open()
                    })
                    .map(|repo| (path.clone(), repo.id))
            })
            .collect();
        for (path, repo_id) in confirmed {
            self.pending_repo_open_reservations.remove(&path);
            self.repositories.rejected_project_paths.remove(&path);
            if self.workspace_id.is_none()
                && (crate::app::checkout_reserved_by_other_window_id(
                    cx,
                    self.window_handle.window_id(),
                    &path,
                ) || crate::workspaces::workspaces(cx)
                    .iter()
                    .any(|workspace| workspace.repositories.contains(&path)))
            {
                self.repositories.rejected_project_paths.insert(path);
                self.store
                    .dispatch(gitcomet_state::msg::Msg::CloseRepo { repo_id });
                self.show_repository_entry_denial(tr("This project copy belongs to another workspace. Add its source directory or create a new copy.").into(),cx);
                continue;
            }
            if let Some(id) = self.workspace_id {
                let prepared = crate::workspaces::workspace(cx, id)
                    .and_then(|workspace| workspace.projects)
                    .is_some_and(|projects| projects.iter().any(|project| project.workdir == path));
                if prepared && crate::workspaces::checkout_available_for(cx, id, &path) {
                    crate::workspaces::register_workspace_projects(
                        cx,
                        id,
                        vec![gitcomet_state::session::WorkspaceProject::existing(path)],
                    );
                } else {
                    self.repositories.rejected_project_paths.insert(path);
                    self.store
                        .dispatch(gitcomet_state::msg::Msg::CloseRepo { repo_id });
                    self.show_repository_entry_denial(tr("This project copy belongs to another workspace. Add its source directory or create a new copy.").into(),cx);
                }
            }
        }
        self.pending_repo_open_reservations.retain(|path, pending| {
            self.state
                .repo_open_failures
                .get(path)
                .copied()
                .unwrap_or_default()
                <= pending.failure_revision
        });
        if !self.state.repo_open_failures.is_empty() {
            self.store
                .dispatch(gitcomet_state::msg::Msg::AcknowledgeRepoOpenFailures {
                    through_revision: self.state.repo_open_failure_revision,
                });
        }
        if self
            .pending_repo_open_active
            .as_ref()
            .is_some_and(|path| !self.pending_repo_open_reservations.contains_key(path))
        {
            self.pending_repo_open_active = self
                .pending_repo_open_reservations
                .iter()
                .find(|(_, pending)| pending.persist_in_workspace)
                .map(|(path, _)| path.clone());
        }
    }

    pub(crate) fn request_remove_workspace_project(
        &mut self,
        workspace_id: gitcomet_state::session::WorkspaceId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.workspace_id != Some(workspace_id) {
            return;
        }
        if self.workspace_commit_in_progress(Some(&path), cx) {
            self.push_toast(
                components::ToastKind::Warning,
                tr("Wait for this project's tasks to finish before moving or removing it.")
                    .to_owned(),
                cx,
            );
            return;
        }
        let repo_id = self
            .state
            .repos
            .iter()
            .chain(self.store.snapshot().repos.iter())
            .find(|repo| repo.spec.workdir == path)
            .map(|repo| repo.id);
        let Some(repo_id) = repo_id else {
            self.finish_remove_workspace_project(workspace_id, &path, None, cx);
            return;
        };
        if self.request_unsaved_file_edits_prompt(
            UnsavedFileEditsAction::RemoveWorkspaceProject {
                window_id: self.window_handle.window_id(),
                workspace_id,
                path: path.clone(),
                repo_id,
            },
            cx,
        ) {
            return;
        }
        let action = TerminalShutdownAction::RemoveWorkspaceProject {
            workspace_id,
            path,
            repo_id,
        };
        if !self.request_terminal_shutdown_action(action.clone(), cx)
            && !self.request_late_close_guards(&action, cx)
        {
            self.perform_close_action(action, window, cx);
        }
    }

    pub(super) fn finish_remove_workspace_project(
        &mut self,
        workspace_id: gitcomet_state::session::WorkspaceId,
        path: &std::path::Path,
        repo_id: Option<gitcomet_state::model::RepoId>,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.workspace_id != Some(workspace_id)
            || self.workspace_commit_in_progress(Some(path), cx)
        {
            return;
        }
        if !crate::workspaces::remove_workspace_project(cx, workspace_id, path) {
            return;
        }
        self.pending_repo_open_reservations.remove(path);
        if self.pending_repo_open_active.as_deref() == Some(path) {
            self.pending_repo_open_active = None;
        }
        self.forget_workspace_project_preview(repo_id, cx);
        if let Some(repo_id) = repo_id {
            self.store
                .dispatch(gitcomet_state::msg::Msg::CloseRepo { repo_id });
        }
        self.sync_workspace_and_registry(cx);
        self.workspace_changed(cx);
    }

    pub(super) fn sync_workspace_after_snapshot(
        &mut self,
        membership_changed: bool,
        previous: &rustc_hash::FxHashMap<
            gitcomet_state::model::RepoId,
            &gitcomet_state::model::RepoState,
        >,
        open_ids: &rustc_hash::FxHashSet<gitcomet_state::model::RepoId>,
        cx: &mut gpui::Context<Self>,
    ) {
        let confirmed_open = self.pending_repo_open_reservations.keys().any(|path| {
            self.state.repos.iter().any(|repo| {
                &repo.spec.workdir == path
                    && matches!(repo.open, gitcomet_state::model::Loadable::Ready(()))
                    && !repo.is_provisional_external_drop_open()
            })
        });
        let newly_ready = self.state.repos.iter().any(|repo| {
            matches!(repo.open, gitcomet_state::model::Loadable::Ready(()))
                && previous.get(&repo.id).is_none_or(|old| {
                    !matches!(old.open, gitcomet_state::model::Loadable::Ready(()))
                })
        });
        if membership_changed || confirmed_open || newly_ready {
            self.startup_work
                .syntax_warmups
                .retain(|id, _| open_ids.contains(id));
            self.sync_workspace_and_registry(cx);
        } else if self.state.repos.iter().any(|repo| {
            previous
                .get(&repo.id)
                .is_none_or(|old| old.head_branch != repo.head_branch)
        }) {
            self.sync_workspace_project_catalog(self.workspace_id, cx);
        }
        self.sync_workspace_history(cx);
    }

    pub(super) fn sync_workspace_project_catalog(
        &mut self,
        id: Option<gitcomet_state::session::WorkspaceId>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.sidebar_pane.update(cx, |pane, cx| {
            pane.set_workspace_project_mode(id.is_some(), cx)
        });
        if id.is_some()
            && self.sidebar_collapsed_popover == Some(super::CollapsedSidebarSection::Worktrees)
        {
            self.close_sidebar_collapsed_popover(cx);
        }
        let Some(id) = id else {
            return;
        };
        crate::workspaces::enable_workspace_catalog(cx, id);
        if let Some(workspace) = crate::workspaces::workspace(cx, id) {
            for path in workspace.repositories {
                if let Some(name) = self.repositories.imported_project_names.remove(&path) {
                    crate::workspaces::set_workspace_project_name(cx, id, &path, &name);
                }
            }
        }
        for repo in &self.state.repos {
            if let gitcomet_state::model::Loadable::Ready(branch) = &repo.head_branch {
                crate::workspaces::record_workspace_project_branch(
                    cx,
                    id,
                    &repo.spec.workdir,
                    (branch != "HEAD" && !branch.is_empty()).then(|| branch.clone()),
                );
            }
        }
    }

    pub(super) fn project_registration_paths(
        &self,
        mut paths: Vec<PathBuf>,
        cx: &gpui::App,
    ) -> Vec<PathBuf> {
        if let Some(workspace) =
            crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
        {
            let mut seen: std::collections::HashSet<_> = paths.iter().cloned().collect();
            for path in workspace.repositories {
                if seen.insert(path.clone()) {
                    paths.push(path);
                }
            }
        }
        paths
    }
    pub(super) fn workspace_home_screen_active(&self) -> bool {
        !self.repositories.manager.open && self.is_home_screen_active()
    }
    pub(super) fn initialize_workspace_surface(
        &mut self,
        window: &mut Window,
        sources: Vec<PathBuf>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.sync_workspace_and_registry(cx);
        if crate::workspaces::workspace_for_window(cx, self.window_handle.window_id()).is_some_and(
            |workspace| {
                workspace.projects.is_some()
                    && (workspace.repositories.is_empty()
                        || crate::workspaces::workspace_needs_checkout_repair(cx, &workspace))
            },
        ) {
            self.open_workspace_manager(window, cx);
        } else if self.is_home_screen_active() {
            let focus = self.home.read(cx).search_focus_handle(cx);
            window.focus(&focus, cx);
        }
        for source in sources {
            self.prepare_workspace_source(source, cx);
        }
    }

    pub(super) fn workspace_manager_content(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.repositories.manager.open {
            return None;
        }
        let manager = self.repositories.manager.view.clone()?;
        if self.repositories.manager.drawer_subscription.is_none() {
            let host = self.popover_host.clone();
            self.repositories.manager.drawer_open = host.read(cx).workspace_drawer_is_open();
            self.repositories.manager.drawer_subscription =
                Some(cx.observe(&host, |this, host, cx| {
                    let open = host.read(cx).workspace_drawer_is_open();
                    if this.repositories.manager.drawer_open != open {
                        this.repositories.manager.drawer_open = open;
                        cx.notify();
                    }
                }));
        }
        let reserved = if self.repositories.manager.drawer_open
            && self.last_window_size.width >= self.scaled_px(1426.0)
        {
            self.scaled_px(516.0)
        } else {
            px(0.0)
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(self.workspace_mode_bar(cx))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .pr(reserved)
                        .child(manager),
                )
                .child(super::stable_cached_fixed_height_view(
                    self.bottom_status_bar.clone(),
                    super::bottom_status_bar_height(cx),
                ))
                .into_any_element(),
        )
    }

    pub(super) fn workspace_sidebar_surface(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme;
        div()
            .id("sidebar_pane")
            .debug_selector(|| "sidebar_pane".to_owned())
            .relative()
            .w(self.sidebar_render_width)
            .min_h(px(0.0))
            .bg(theme.colors.surface.chrome)
            .flex_none()
            .overflow_hidden()
            .when(!self.sidebar_collapsed, |d| {
                let projects = self.workspace_project_sidebar(cx);
                d.child(
                    div()
                        .w(self.sidebar_width)
                        .h_full()
                        .flex()
                        .flex_col()
                        .min_h(px(0.0))
                        .child(projects)
                        .child(
                            div()
                                .flex_1()
                                .min_h(px(0.0))
                                .child(super::stable_cached_fill_view(self.sidebar_pane.clone())),
                        ),
                )
            })
            .when(self.sidebar_collapsed, |d| {
                d.child(self.collapsed_sidebar_rail(theme, cx))
            })
            .into_any_element()
    }
    pub(super) fn ensure_workspace_project_tabs(&self, cx: &gpui::App) {
        let Some(workspace) =
            crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
        else {
            return;
        };
        let paths = crate::workspaces::workspace_restore_paths(
            cx,
            Some(workspace.id),
            workspace.repositories,
        );
        if paths.iter().any(|path| {
            !self
                .state
                .repos
                .iter()
                .any(|repo| &repo.spec.workdir == path)
        }) {
            self.store
                .dispatch(gitcomet_state::msg::Msg::RestoreSession {
                    active_repo: workspace
                        .active_repository
                        .filter(|active| paths.contains(active)),
                    open_repos: paths,
                });
        }
    }

    fn workspace_project_sidebar_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        sidebar::rows(self, range, cx)
    }

    pub(super) fn workspace_project_sidebar(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        if !crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
            .is_some_and(|workspace| workspace.projects.is_some())
        {
            return div().into_any_element();
        }
        let count = crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
            .and_then(|workspace| workspace.projects)
            .map_or(0, |projects| projects.len());
        div()
            .flex_none()
            .flex()
            .flex_col()
            .w_full()
            .border_b_1()
            .border_color(self.theme.colors.stroke.subtle)
            .pb(self.scaled_px(28.0))
            .child(
                div()
                    .px(self.scaled_px(20.0))
                    .h(self.scaled_px(66.0))
                    .flex()
                    .items_center()
                    .text_size(self.theme.design_text(22.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{}  {count}", tr("Workspace projects"))),
            )
            .child(
                uniform_list(
                    "workspace_sidebar_projects",
                    count,
                    cx.processor(Self::workspace_project_sidebar_rows),
                )
                .h(sidebar::row_height(self.ui_scale()) * count.min(4) as f32)
                .w_full(),
            )
            .into_any_element()
    }

    pub(crate) fn open_workspace_manager(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.hide_workspace_sync(cx);
        if self.repositories.manager.view.is_none() {
            let root = cx.weak_entity();
            let store = Arc::clone(&self.store);
            self.repositories.manager.view =
                Some(cx.new(|cx| WorkspaceManagerView::new(root, store, window, cx)));
        }
        self.repositories.manager.open = true;
        if let Some(manager) = &self.repositories.manager.view {
            manager.update(cx, |manager, cx| manager.refresh_recovery(cx));
            let focus = manager.read(cx).name.read(cx).focus_handle();
            window.focus(&focus, cx);
        }
        if let Some(changes) = &self.repositories.changes.view {
            changes.update(cx, |view, _| view.set_active(false));
        }
        cx.notify();
    }
}
