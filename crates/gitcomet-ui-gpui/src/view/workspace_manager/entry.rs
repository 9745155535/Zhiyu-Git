//! Validate and register original directories for native workspace additions.
use super::{GitCometView, WorkspaceProjectRequest, components, tr};
use gitcomet_core::services::CancellationToken;
use gpui::AppContext as _;
use std::{path::PathBuf, sync::Arc};
mod initial;
pub(in crate::view) use initial::InitialSources;

#[cfg(test)]
mod tests;

impl GitCometView {
    /// True means this source is being validated or an existing project is selected.
    pub(in crate::view) fn prepare_workspace_source(
        &mut self,
        source: PathBuf,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if self.view_mode != crate::view::GitCometViewMode::Normal
            || !crate::workspaces::native_workspaces_enabled(cx)
        {
            return false;
        }
        let id = match self.workspace_id {
            Some(id) => id,
            None => {
                let name = source
                    .file_name()
                    .unwrap_or(source.as_os_str())
                    .to_string_lossy();
                self.repositories.manager.initial_sources.destination(&name)
            }
        };
        self.prepare_workspace_source_for(id, source, cx)
    }

    fn prepare_workspace_source_for(
        &mut self,
        id: gitcomet_state::session::WorkspaceId,
        source: PathBuf,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let workspace = crate::workspaces::workspace(cx, id);
        if workspace.is_none() && !self.repositories.manager.initial_sources.contains(id) {
            return false;
        }
        if workspace
            .as_ref()
            .is_some_and(|workspace| workspace.repositories.contains(&source))
        {
            return false;
        }
        // Reopening a source already added to this workspace selects its copy.
        if let Some(project) = workspace
            .as_ref()
            .and_then(|workspace| workspace.projects.as_ref())
            .and_then(|projects| {
                projects
                    .iter()
                    .find(|project| project.source == source && project.uses_independent_copy())
            })
        {
            if self.workspace_id == Some(id) {
                self.activate_or_open_repo_path(project.workdir.clone(), cx);
            }
            return true;
        }
        let key = (id, source.clone());
        if self.repositories.manager.preparing.contains(&key) {
            return true;
        }
        if !self.store.snapshot().git_runtime.is_available() {
            self.repositories.manager.waiting_for_git.insert(key);
            self.sync_workspace_and_registry(cx);
            cx.notify();
            return true;
        }
        self.repositories.manager.preparing.insert(key.clone());
        self.sync_workspace_and_registry(cx);
        self.start_source_registration(id, source, cx);
        true
    }

    fn start_source_registration(
        &mut self,
        id: gitcomet_state::session::WorkspaceId,
        source: PathBuf,
        cx: &mut gpui::Context<Self>,
    ) {
        let key = (id, source.clone());
        let store = Arc::clone(&self.store);
        let name = self
            .repositories
            .imported_project_names
            .get(&source)
            .cloned()
            .unwrap_or_else(|| {
                source
                    .file_name()
                    .unwrap_or(source.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            });
        let mut request = WorkspaceProjectRequest {
            source: source.clone(),
            name,
            branch: None,
            create_branch: false,
        };
        cx.notify();
        cx.spawn(async move |view, cx| {
            let validation_store = store.clone();
            let validation_source = source.clone();
            let validation = cx.background_spawn(async move {
                validation_store.validate_workspace_project_source(&validation_source, &CancellationToken::new())
                    .map_err(|error| super::preparation_failure(gitcomet_state::store::workspace_projects::WorkspacePreparationFailure::Git(Box::new(error))))
            }).await;
            if let Err(error) = validation {
                let _ = view.update(cx, |this, cx| this.finish_source_preparation(key, Err(error), cx));
                return;
            }
            let destination_ready = view.update(cx, |this, cx| this.ensure_source_destination(id, cx)).unwrap_or(false);
            if !destination_ready {
                let _ = view.update(cx, |this, cx| this.finish_source_preparation(key, Err(tr("Could not register project. Its workspace may have closed or its directory is already in use.").into()), cx));
                return;
            }
            if let Ok(Some(name)) = view.update(cx, |this, _| this.repositories.manager.source_names.get(&key).cloned()) {
                request.name = name;
            }
            cx.update(crate::workspaces::retry_workspace_save);
            if !cx.update(|app| crate::workspaces::workspace(app, id).is_some()) {
                let _ = view.update(cx, |this, cx| this.finish_source_preparation(key, Err(tr("Could not register project. Its workspace may have closed or its directory is already in use.").into()), cx));
                return;
            }
            let result = cx.background_spawn(async move {
                store.prepare_original_workspace_project(&request, &CancellationToken::new()).map_err(|error| super::preparation_failure(gitcomet_state::store::workspace_projects::WorkspacePreparationFailure::Git(Box::new(error))))
            }).await;
            let _ = view.update(cx, |this, cx| this.finish_source_preparation(key, result, cx));
        }).detach();
    }

    fn ensure_source_destination(
        &mut self,
        id: gitcomet_state::session::WorkspaceId,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if self.repositories.manager.initial_sources.contains(id) {
            if !self
                .repositories
                .manager
                .initial_sources
                .ensure_registered(id, cx)
            {
                return false;
            }
            if self.workspace_id.is_none()
                && self.repositories.manager.initial_sources.should_bind(id)
            {
                self.set_workspace_id(Some(id), cx);
                self.sync_workspace_and_registry(cx);
            }
        }
        crate::workspaces::workspace(cx, id).is_some()
    }

    fn finish_source_preparation(
        &mut self,
        key: (gitcomet_state::session::WorkspaceId, PathBuf),
        result: Result<gitcomet_state::session::WorkspaceProject, String>,
        cx: &mut gpui::Context<Self>,
    ) {
        let (id, source) = &key;
        let pending_directory = self.repositories.manager.initial_sources.directory(*id);
        let workspace_name = crate::workspaces::workspace(cx, *id)
            .map(|workspace| workspace.display_name())
            .unwrap_or_else(|| {
                source
                    .file_name()
                    .unwrap_or(source.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            });
        self.repositories.manager.preparing.remove(&key);
        if !self
            .repositories
            .manager
            .preparing
            .iter()
            .chain(self.repositories.manager.waiting_for_git.iter())
            .any(|(pending, _)| pending == id)
        {
            self.repositories.manager.initial_sources.finish(*id);
        }
        match result {
            Ok(mut project) => {
                let directory = crate::workspaces::workspace(cx, *id).and_then(|space| {
                    if space.repositories.is_empty() {
                        pending_directory.or_else(|| Some(project.source.clone()))
                    } else {
                        space.default_copy_root(&[]).and_then(|root| {
                            root.parent()?.parent().map(std::path::Path::to_path_buf)
                        })
                    }
                });
                let alias = self
                    .repositories
                    .manager
                    .source_names
                    .remove(&key)
                    .or_else(|| {
                        (self.workspace_id == Some(*id))
                            .then(|| self.repositories.imported_project_names.remove(source))
                            .flatten()
                    });
                if let Some(name) = alias {
                    project.name = name;
                }
                if crate::workspaces::register_prepared_workspace_project(
                    cx,
                    *id,
                    project.clone(),
                    None,
                ) {
                    if let Some(directory) = directory {
                        crate::workspaces::remember_workspace_directory(cx, *id, directory);
                    }
                    if self.workspace_id == Some(*id) {
                        self.open_repo_path_locally(project.workdir, cx);
                    }
                    self.push_toast(
                        components::ToastKind::Success,
                        format!("{workspace_name}: {}", tr("Added original directory")),
                        cx,
                    );
                } else {
                    self.show_repository_entry_denial(tr("Could not register project. Its workspace may have closed or its directory is already in use.").into(), cx);
                }
            }
            Err(error) => {
                self.repositories.manager.source_names.remove(&key);
                self.show_repository_entry_denial(format!("{workspace_name}: {}\n{}\n{error}", tr("Could not add the original directory. Check folder access and Git settings."), source.display()).into(), cx);
            }
        }
        self.sync_workspace_and_registry(cx);
        cx.notify();
    }

    pub(in crate::view) fn workspace_source_requests(&self) -> std::sync::Arc<[PathBuf]> {
        let active = self
            .workspace_id
            .or(self.repositories.manager.initial_sources.active());
        let mut sources: Vec<_> = self
            .repositories
            .manager
            .preparing
            .iter()
            .chain(self.repositories.manager.waiting_for_git.iter())
            .filter(|(id, _)| Some(*id) == active)
            .map(|(_, path)| path.clone())
            .collect();
        sources.sort();
        sources.dedup();
        sources.into()
    }

    pub(in crate::view) fn resume_workspace_sources(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.state.git_runtime.is_available() {
            return;
        }
        let waiting = std::mem::take(&mut self.repositories.manager.waiting_for_git);
        for (id, source) in waiting {
            self.prepare_workspace_source_for(id, source, cx);
        }
    }
}
