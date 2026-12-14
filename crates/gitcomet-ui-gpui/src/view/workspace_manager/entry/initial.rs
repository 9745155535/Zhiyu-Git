//! Group initial source requests without saving an empty workspace prematurely.
use gitcomet_state::session::{Workspace, WorkspaceId};
use gpui::App;
use std::collections::HashMap;

pub(in crate::view) struct Group {
    workspace: Workspace,
    registered: bool,
}

#[derive(Default)]
pub(in crate::view) struct InitialSources {
    pending: Option<WorkspaceId>,
    groups: HashMap<WorkspaceId, Group>,
    directories: HashMap<WorkspaceId, std::path::PathBuf>,
}

impl InitialSources {
    pub(super) fn destination(&mut self, name: &str) -> WorkspaceId {
        if let Some(id) = self.pending {
            return id;
        }
        let workspace = Workspace::native(name);
        let id = workspace.id;
        self.groups.insert(
            id,
            Group {
                workspace,
                registered: false,
            },
        );
        self.pending = Some(id);
        id
    }

    pub(super) fn contains(&self, id: WorkspaceId) -> bool {
        self.groups.contains_key(&id)
    }

    pub(in crate::view) fn remember_directory(&mut self, directory: std::path::PathBuf) {
        if let Some(id) = self.pending {
            self.remember_directory_for(id, directory);
        }
    }

    pub(in crate::view) fn remember_directory_for(
        &mut self,
        id: WorkspaceId,
        directory: std::path::PathBuf,
    ) {
        self.directories.entry(id).or_insert(directory);
    }

    pub(super) fn directory(&self, id: WorkspaceId) -> Option<std::path::PathBuf> {
        self.directories.get(&id).cloned()
    }

    pub(super) fn ensure_registered(&mut self, id: WorkspaceId, cx: &mut App) -> bool {
        let Some(group) = self.groups.get_mut(&id) else {
            return false;
        };
        if group.registered {
            return crate::workspaces::workspace(cx, id).is_some();
        }
        if !crate::workspaces::register_native_workspace(cx, group.workspace.clone()) {
            return false;
        }
        group.registered = true;
        true
    }

    pub(super) fn should_bind(&self, id: WorkspaceId) -> bool {
        self.pending == Some(id)
    }

    pub(in crate::view) fn detach(&mut self) {
        self.pending = None;
    }

    pub(super) fn active(&self) -> Option<WorkspaceId> {
        self.pending
    }

    pub(super) fn finish(&mut self, id: WorkspaceId) {
        self.groups.remove(&id);
        self.directories.remove(&id);
        if self.pending == Some(id) {
            self.pending = None;
        }
    }
}
