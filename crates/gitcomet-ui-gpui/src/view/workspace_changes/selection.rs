//! Navigation multi-selection is independent of the commit checkboxes.
use super::{TreeRow, WorkspaceChangesView, navigation::CursorKey};
use gpui::Modifiers;

impl WorkspaceChangesView {
    pub(super) fn select_navigation_files(
        &mut self,
        index: usize,
        modifiers: Modifiers,
        context_menu: bool,
    ) {
        let Some(CursorKey::File(key)) = self.row_key(index) else {
            if !context_menu {
                self.navigation.files.clear();
            }
            return;
        };
        if context_menu && self.navigation.files.contains(&key) {
            return;
        }
        if modifiers.shift
            && let Some(anchor) = &self.navigation.anchor
        {
            let start = (0..self.rows.len())
                .find(|index| self.row_key(*index) == Some(CursorKey::File(anchor.clone())));
            if let Some(start) = start {
                if !modifiers.control {
                    self.navigation.files.clear();
                }
                for row in start.min(index)..=start.max(index) {
                    if let Some(CursorKey::File(key)) = self.row_key(row) {
                        self.navigation.files.insert(key);
                    }
                }
                return;
            }
        }
        if !modifiers.control || context_menu {
            self.navigation.files.clear();
        }
        if !context_menu && modifiers.control && self.navigation.files.contains(&key) {
            self.navigation.files.remove(&key);
        } else {
            self.navigation.files.insert(key.clone());
        }
        self.navigation.anchor = Some(key);
    }

    pub(super) fn row_file_scope(&self, index: usize) -> Vec<super::FileKey> {
        match &self.rows[index] {
            TreeRow::File(repo, file, _, area) => {
                let owner = &self.repositories[*repo];
                let Some(file) = self
                    .displayed_changes(owner)
                    .and_then(|changes| changes.files.get(*file))
                else {
                    return Vec::new();
                };
                let key = super::navigation::FileRowKey {
                    file: Self::key(owner, file),
                    area: *area,
                };
                if self.navigation.files.contains(&key) {
                    self.navigation
                        .files
                        .iter()
                        .map(|row| row.file.clone())
                        .collect::<rustc_hash::FxHashSet<_>>()
                        .into_iter()
                        .collect()
                } else {
                    vec![key.file]
                }
            }
            TreeRow::Area(repo, area) => self.area_scope(*repo, *area),
            TreeRow::Repository(repo) | TreeRow::Folder(repo, _) => {
                let owner = &self.repositories[*repo];
                self.displayed_changes(owner)
                    .into_iter()
                    .flat_map(|changes| changes.files.iter())
                    .filter(|file| match &self.rows[index] {
                        TreeRow::Folder(_, folder) => {
                            file.path.starts_with(&folder.path)
                                && super::areas::includes(file, folder.area)
                        }
                        _ => true,
                    })
                    .map(|file| Self::key(owner, file))
                    .collect()
            }
            _ => Vec::new(),
        }
    }
    pub(super) fn row_index_scope(
        &self,
        index: usize,
        operation: gitcomet_state::store::WorkspaceIndexOperation,
    ) -> Vec<super::FileKey> {
        let wanted = match operation {
            gitcomet_state::store::WorkspaceIndexOperation::Stage => {
                gitcomet_core::domain::DiffArea::Unstaged
            }
            gitcomet_state::store::WorkspaceIndexOperation::Unstage => {
                gitcomet_core::domain::DiffArea::Staged
            }
        };
        match &self.rows[index] {
            TreeRow::File(repo, file, _, area) => {
                let owner = &self.repositories[*repo];
                let Some(file) = self
                    .displayed_changes(owner)
                    .and_then(|changes| changes.files.get(*file))
                else {
                    return Vec::new();
                };
                let row = super::navigation::FileRowKey {
                    file: Self::key(owner, file),
                    area: *area,
                };
                if self.navigation.files.contains(&row) {
                    self.navigation
                        .files
                        .iter()
                        .filter(|row| row.area == wanted)
                        .map(|row| row.file.clone())
                        .collect::<rustc_hash::FxHashSet<_>>()
                        .into_iter()
                        .collect()
                } else if *area == wanted {
                    vec![row.file]
                } else {
                    Vec::new()
                }
            }
            TreeRow::Folder(_, folder) if folder.area != wanted => Vec::new(),
            TreeRow::Area(_, area) if *area != wanted => Vec::new(),
            _ => self.row_file_scope(index),
        }
    }
}
