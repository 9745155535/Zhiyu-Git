//! Keyboard navigation owns a cursor independently of commit checkboxes.
use super::{FileKey, TreeRow, WorkspaceChangesView};
use gitcomet_core::domain::DiffArea;
use gitcomet_state::model::RepoId;
use gpui::{FocusHandle, Window};
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct FileRowKey {
    pub(super) file: FileKey,
    pub(super) area: DiffArea,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum CursorKey {
    Repository(RepoId, u64),
    Area(RepoId, u64, DiffArea),
    Folder(RepoId, u64, PathBuf, DiffArea),
    File(FileRowKey),
    Unavailable(PathBuf),
}

type RowAnchors = std::rc::Rc<
    std::cell::RefCell<rustc_hash::FxHashMap<usize, (CursorKey, gpui::Point<gpui::Pixels>)>>,
>;

pub(super) struct TreeNavigation {
    pub(super) focus: FocusHandle,
    current: Option<CursorKey>,
    pub(super) anchors: RowAnchors,
    pub(super) files: rustc_hash::FxHashSet<FileRowKey>,
    pub(super) anchor: Option<FileRowKey>,
}

impl TreeNavigation {
    pub(super) fn new(cx: &mut gpui::Context<WorkspaceChangesView>) -> Self {
        Self {
            focus: crate::kit::focus_order::field(cx),
            current: None,
            anchors: Default::default(),
            files: Default::default(),
            anchor: None,
        }
    }
}

impl WorkspaceChangesView {
    pub(super) fn row_key(&self, index: usize) -> Option<CursorKey> {
        Some(match self.rows.get(index)? {
            TreeRow::Repository(repo) => {
                let repo = &self.repositories[*repo];
                CursorKey::Repository(repo.repo_id, repo.lifetime)
            }
            TreeRow::Area(repo, area) => {
                let repo = &self.repositories[*repo];
                CursorKey::Area(repo.repo_id, repo.lifetime, *area)
            }
            TreeRow::Folder(repo, folder) => {
                let repo = &self.repositories[*repo];
                CursorKey::Folder(
                    repo.repo_id,
                    repo.lifetime,
                    folder.path.clone(),
                    folder.area,
                )
            }
            TreeRow::File(repo, file, _, area) => {
                let repo = &self.repositories[*repo];
                CursorKey::File(FileRowKey {
                    file: Self::key(repo, self.displayed_changes(repo)?.files.get(*file)?),
                    area: *area,
                })
            }
            TreeRow::UnavailableProject(project) => {
                CursorKey::Unavailable(self.unavailable_projects[*project].workdir.clone())
            }
            TreeRow::Notice(..) => return None,
        })
    }

    pub(super) fn resolve_row_key(&self, key: &CursorKey) -> Option<usize> {
        (0..self.rows.len()).find(|index| self.row_key(*index).as_ref() == Some(key))
    }

    pub(super) fn activate_stable_tree_row(
        &mut self,
        key: &CursorKey,
        check: bool,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if !self.active || !self.owns_workspace(cx) {
            return;
        }
        let Some(index) = self.resolve_row_key(key) else {
            return;
        };
        let file = matches!(self.rows[index], TreeRow::File(..));
        if file && !check {
            self.select_navigation_files(index, modifiers, false);
        }
        self.focus_tree_row(index, window, cx);
        if file && !check && (modifiers.control || modifiers.shift) {
            return;
        }
        self.activate_tree_cursor(check, cx);
    }

    pub(super) fn cursor_row(&self) -> Option<usize> {
        let current = self.navigation.current.as_ref()?;
        self.rows
            .iter()
            .enumerate()
            .position(|(index, _)| self.row_key(index).as_ref() == Some(current))
    }

    pub(super) fn row_is_current(&self, index: usize) -> bool {
        self.navigation.current.is_some() && self.row_key(index) == self.navigation.current
    }

    pub(super) fn focus_tree_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if !self.active || !self.owns_workspace(cx) {
            return;
        }
        if let Some(key) = self.row_key(index) {
            self.navigation.current = Some(key);
            window.focus(&self.navigation.focus, cx);
            cx.notify();
        }
    }

    fn move_tree_cursor(&mut self, index: usize, cx: &mut gpui::Context<Self>) {
        if let Some(key) = self.row_key(index) {
            self.navigation.current = Some(key);
            self.scroll
                .scroll_to_item_strict(index, gpui::ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(super) fn reconcile_tree_cursor(&mut self) {
        let present: rustc_hash::FxHashSet<_> = self
            .repositories
            .iter()
            .flat_map(|repo| {
                self.displayed_changes(repo)
                    .into_iter()
                    .flat_map(move |changes| {
                        changes.files.iter().flat_map(move |file| {
                            [DiffArea::Staged, DiffArea::Unstaged]
                                .into_iter()
                                .filter(move |area| super::areas::includes(file, *area))
                                .map(move |area| FileRowKey {
                                    file: Self::key(repo, file),
                                    area,
                                })
                        })
                    })
            })
            .collect();
        let remap = |key: &FileRowKey| {
            present
                .get(key)
                .cloned()
                .or_else(|| present.iter().find(|other| other.file == key.file).cloned())
        };
        self.navigation.files = self.navigation.files.iter().filter_map(remap).collect();
        self.navigation.anchor = self.navigation.anchor.as_ref().and_then(remap);
        if let Some(CursorKey::File(key)) = self.navigation.current.as_ref()
            && let Some(mapped) = remap(key)
        {
            self.navigation.current = Some(CursorKey::File(mapped));
        }
        if self.navigation.current.is_none() || self.cursor_row().is_some() {
            return;
        }
        let owner = match self.navigation.current.as_ref() {
            Some(CursorKey::File(key)) => Some((
                key.file.0,
                key.file.1,
                Some(key.file.2.clone()),
                Some(key.area),
            )),
            Some(CursorKey::Folder(repo, life, path, area)) => {
                Some((*repo, *life, Some(path.clone()), Some(*area)))
            }
            Some(CursorKey::Area(repo, life, area)) => Some((*repo, *life, None, Some(*area))),
            Some(CursorKey::Repository(repo, life)) => Some((*repo, *life, None, None)),
            _ => None,
        };
        self.navigation.current = owner.and_then(|(repo, life, path, area)| {
            let folder = path.and_then(|path| {
                self.rows
                    .iter()
                    .enumerate()
                    .filter_map(|(index, row)| {
                        let TreeRow::Folder(repo_ix, folder) = row else {
                            return None;
                        };
                        let owner = &self.repositories[*repo_ix];
                        (owner.repo_id == repo
                            && owner.lifetime == life
                            && Some(folder.area) == area
                            && path.starts_with(&folder.path))
                        .then_some((folder.path.components().count(), index))
                    })
                    .max_by_key(|(depth, _)| *depth)
                    .and_then(|(_, index)| self.row_key(index))
            });
            folder
                .or_else(|| {
                    self.rows.iter().enumerate().find_map(|(index, row)| {
                        let matches = match row {
                            TreeRow::Area(repo_ix, scope) => {
                                Some(*scope) == area
                                    && self.repositories[*repo_ix].repo_id == repo
                                    && self.repositories[*repo_ix].lifetime == life
                            }
                            _ => false,
                        };
                        matches.then(|| self.row_key(index)).flatten()
                    })
                })
                .or_else(|| {
                    self.rows.iter().enumerate().find_map(|(index, row)| {
                        let TreeRow::Repository(repo_ix) = row else {
                            return None;
                        };
                        let owner = &self.repositories[*repo_ix];
                        (owner.repo_id == repo && owner.lifetime == life)
                            .then(|| self.row_key(index))
                            .flatten()
                    })
                })
        });
    }

    fn parent_tree_row(&self, index: usize) -> Option<usize> {
        let (repo_ix, path, area) = match &self.rows[index] {
            TreeRow::File(repo, file, _, area) => (
                *repo,
                Some(
                    self.displayed_changes(&self.repositories[*repo])?
                        .files
                        .get(*file)?
                        .path
                        .clone(),
                ),
                Some(*area),
            ),
            TreeRow::Folder(repo, folder) => (*repo, Some(folder.path.clone()), Some(folder.area)),
            TreeRow::Area(repo, _) => (*repo, None, None),
            _ => return None,
        };
        (0..index)
            .rev()
            .find(|candidate| match &self.rows[*candidate] {
                TreeRow::Folder(owner, folder) => {
                    *owner == repo_ix
                        && Some(folder.area) == area
                        && path
                            .as_ref()
                            .is_some_and(|path| path.starts_with(&folder.path))
                }
                TreeRow::Area(owner, scope) => *owner == repo_ix && Some(*scope) == area,
                TreeRow::Repository(owner) => *owner == repo_ix,
                _ => false,
            })
    }

    fn step_tree_cursor(&mut self, forward: bool, cx: &mut gpui::Context<Self>) {
        let current = self.cursor_row();
        let next = if forward {
            (current.map_or(0, |index| index + 1)..self.rows.len())
                .find(|index| self.row_key(*index).is_some())
        } else {
            (0..current.unwrap_or(self.rows.len()))
                .rev()
                .find(|index| self.row_key(*index).is_some())
        };
        if let Some(next) = next {
            self.move_tree_cursor(next, cx);
        }
    }

    fn expand_tree_cursor(&mut self, expand: bool, cx: &mut gpui::Context<Self>) {
        let Some(index) = self.cursor_row() else {
            self.step_tree_cursor(true, cx);
            return;
        };
        let collapsed = match &self.rows[index] {
            TreeRow::Repository(repo) => Some(
                self.ui_state
                    .collapsed_repositories
                    .contains(&self.repositories[*repo].workdir),
            ),
            TreeRow::Area(repo, area) => Some(
                self.area_state
                    .collapsed
                    .contains(&(self.repositories[*repo].workdir.clone(), *area)),
            ),
            TreeRow::Folder(_, folder) => Some(folder.collapsed),
            _ => None,
        };
        if let Some(collapsed) = collapsed
            && collapsed == expand
        {
            self.activate_tree_cursor(false, cx);
        } else if expand && collapsed == Some(false) {
            if let Some(next) =
                (index + 1..self.rows.len()).find(|next| self.row_key(*next).is_some())
                && self.parent_tree_row(next) == Some(index)
            {
                self.move_tree_cursor(next, cx);
            }
        } else if !expand && let Some(parent) = self.parent_tree_row(index) {
            self.move_tree_cursor(parent, cx);
        }
    }

    fn activate_tree_cursor(&mut self, check: bool, cx: &mut gpui::Context<Self>) {
        let Some(index) = self.cursor_row() else {
            self.step_tree_cursor(true, cx);
            return;
        };
        match self.rows[index].clone() {
            TreeRow::Repository(repo) if check => self.toggle_repo_selection(repo, cx),
            TreeRow::Repository(repo) => self.toggle_repository(repo, cx),
            TreeRow::Area(repo, area) if check => self.toggle_area_selection(repo, area, cx),
            TreeRow::Area(repo, area) => self.toggle_area(repo, area, cx),
            TreeRow::Folder(repo, folder) if check => {
                self.toggle_folder_selection(repo, &folder.path, folder.area, cx)
            }
            TreeRow::Folder(repo, folder) => self.toggle_folder(repo, folder.path, folder.area, cx),
            TreeRow::File(repo, file, _, _) if check => {
                if let Some(changes) = self.displayed_changes(&self.repositories[repo])
                    && changes.files[file].kind != gitcomet_core::domain::FileStatusKind::Conflicted
                {
                    self.toggle_file(
                        Self::key(&self.repositories[repo], &changes.files[file]),
                        cx,
                    );
                }
            }
            TreeRow::File(repo, file, _, area) => self.open_file_area(repo, file, area, cx),
            _ => {}
        }
    }

    pub(super) fn tree_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if !self.active || !self.owns_workspace(cx) || !self.navigation.focus.is_focused(window) {
            return;
        }
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if mods.shift && mods.number_of_modifiers() == 1 && key == "f10" {
            if let Some(index) = self.cursor_row() {
                let anchor = self.navigation.anchors.borrow().get(&index).cloned();
                if let Some((key, anchor)) = anchor
                    && self.row_key(index).as_ref() == Some(&key)
                {
                    self.open_tree_menu(index, anchor, window, cx);
                }
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.number_of_modifiers() == 1 && key == "d" {
            if let Some(index) = self.cursor_row()
                && let TreeRow::File(repo, file, _, area) = self.rows[index]
            {
                self.open_file_area(repo, file, area, cx);
            }
            cx.stop_propagation();
            return;
        }
        if mods.number_of_modifiers() != 0 {
            return;
        }
        match key {
            "up" => self.step_tree_cursor(false, cx),
            "down" => self.step_tree_cursor(true, cx),
            "left" => self.expand_tree_cursor(false, cx),
            "right" => self.expand_tree_cursor(true, cx),
            "home" => {
                if let Some(index) =
                    (0..self.rows.len()).find(|index| self.row_key(*index).is_some())
                {
                    self.move_tree_cursor(index, cx);
                }
            }
            "end" => {
                if let Some(index) = (0..self.rows.len())
                    .rev()
                    .find(|index| self.row_key(*index).is_some())
                {
                    self.move_tree_cursor(index, cx);
                }
            }
            "space" | " " => self.activate_tree_cursor(true, cx),
            "enter" => {
                if self
                    .cursor_row()
                    .is_some_and(|index| matches!(self.rows[index], TreeRow::UnavailableProject(_)))
                {
                    self.defer_workspace_manager(cx);
                } else {
                    self.activate_tree_cursor(false, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}
