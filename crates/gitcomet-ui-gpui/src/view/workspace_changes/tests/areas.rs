use super::super::{TreeRow, areas as projection, navigation::CursorKey};
use super::*;
use gitcomet_core::domain::DiffArea;
use gitcomet_state::store::WorkspaceIndexOperation;

fn partial_status() -> WorkspaceRepositoryStatus {
    let mut repo = status(1, "dev", "base");
    repo.changes.as_mut().unwrap().files = vec![
        WorkspaceFile {
            path: "src/共享.rs".into(),
            old_path: None,
            staged: true,
            unstaged: true,
            staged_kind: Some(FileStatusKind::Added),
            unstaged_kind: Some(FileStatusKind::Modified),
            kind: FileStatusKind::Modified,
        },
        WorkspaceFile {
            path: "src/仅暂存.rs".into(),
            old_path: None,
            staged: true,
            unstaged: false,
            staged_kind: Some(FileStatusKind::Added),
            unstaged_kind: None,
            kind: FileStatusKind::Added,
        },
        WorkspaceFile {
            path: "src/仅工作区.rs".into(),
            old_path: None,
            staged: false,
            unstaged: true,
            staged_kind: None,
            unstaged_kind: Some(FileStatusKind::Modified),
            kind: FileStatusKind::Modified,
        },
    ];
    repo
}

fn file_row(view: &WorkspaceChangesView, repo: usize, path: &str, area: DiffArea) -> usize {
    view.rows.iter().position(|row| matches!(row, TreeRow::File(owner, file, _, scope)
        if *owner == repo && *scope == area && view.repositories[*owner].changes.as_ref().unwrap().files[*file].path == std::path::Path::new(path))).unwrap()
}

#[gpui::test]
fn workspace_area_rows_keep_partial_files_distinct_but_commit_and_write_paths_unique(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = super::keyboard::setup(cx);
    cx.update(|window, app| tree.update(app, |view, cx| {
        let first = partial_status();
        let mut second = status(2, "dev", "other");
        second.changes.as_mut().unwrap().files[0].path = "src/共享.rs".into();
        view.receive_status(vec![first.clone(), second.clone()], cx);
        let staged = file_row(view, 0, "src/共享.rs", DiffArea::Staged);
        let unstaged = file_row(view, 0, "src/共享.rs", DiffArea::Unstaged);
        assert_ne!(view.row_key(staged), view.row_key(unstaged));
        assert_eq!(view.rows.iter().filter(|row| matches!(row, TreeRow::Area(..))).count(), 3);
        view.select_navigation_files(staged, gpui::Modifiers::default(), false);
        view.select_navigation_files(unstaged, gpui::Modifiers { control: true, ..Default::default() }, false);
        view.focus_tree_row(staged, window, cx);
        assert_eq!(view.navigation.files.len(), 2);
        assert_eq!(view.row_file_scope(staged).len(), 1, "two rows authorize one physical file");
        assert_eq!(view.row_index_scope(staged, WorkspaceIndexOperation::Stage).len(), 1);
        assert_eq!(view.row_index_scope(staged, WorkspaceIndexOperation::Unstage).len(), 1);
        let key = view.row_file_scope(staged).remove(0);
        view.toggle_file(key.clone(), cx);
        assert_eq!(view.selected.len(), 1);
        view.toggle_file(key, cx);
        assert!(view.selected.is_empty(), "the two commit checkboxes share one FileKey");
        let other = file_row(view, 1, "src/共享.rs", DiffArea::Unstaged);
        view.select_navigation_files(other, gpui::Modifiers { control: true, ..Default::default() }, false);
        assert_eq!(view.row_file_scope(other).len(), 2, "same name in another project remains distinct");
        assert_eq!(view.row_index_scope(other, WorkspaceIndexOperation::Stage).len(), 2);
        assert_eq!(view.row_index_scope(other, WorkspaceIndexOperation::Unstage).len(), 1);
        let before = view.row_key(staged);
        let mut reordered = first.clone();
        reordered.changes.as_mut().unwrap().files.reverse();
        view.receive_status(vec![reordered, second.clone()], cx);
        assert_eq!(view.row_key(view.cursor_row().unwrap()), before, "cursor follows path and area, not array index");
        let mut moved = first;
        let file = &mut moved.changes.as_mut().unwrap().files[0];
        file.staged = false;
        file.staged_kind = None;
        view.receive_status(vec![moved, second], cx);
        assert_eq!(view.navigation.files.len(), 2, "area transition preserves physical selection without duplicate aliases");
        assert!(matches!(view.row_key(view.cursor_row().unwrap()), Some(CursorKey::File(key)) if key.area == DiffArea::Unstaged && key.file.0 == RepoId(1)));
    }));
}

#[gpui::test]
fn workspace_area_folders_and_group_scopes_do_not_expand_into_the_other_area(
    cx: &mut gpui::TestAppContext,
) {
    let (_, tree, cx) = super::keyboard::setup(cx);
    cx.update(|_, app| tree.update(app, |view, cx| {
        view.receive_status(vec![partial_status()], cx);
        let staged_folder = view.rows.iter().position(|row| matches!(row, TreeRow::Folder(0, folder) if folder.area == DiffArea::Staged)).unwrap();
        let unstaged_folder = view.rows.iter().position(|row| matches!(row, TreeRow::Folder(0, folder) if folder.area == DiffArea::Unstaged)).unwrap();
        let staged_paths = view.row_file_scope(staged_folder);
        let unstaged_paths = view.row_file_scope(unstaged_folder);
        assert!(staged_paths.iter().any(|key| key.2 == std::path::Path::new("src/仅暂存.rs")));
        assert!(!staged_paths.iter().any(|key| key.2 == std::path::Path::new("src/仅工作区.rs")));
        assert!(unstaged_paths.iter().any(|key| key.2 == std::path::Path::new("src/仅工作区.rs")));
        assert!(view.row_index_scope(staged_folder, WorkspaceIndexOperation::Stage).is_empty());
        assert!(view.row_index_scope(unstaged_folder, WorkspaceIndexOperation::Unstage).is_empty());
        view.toggle_folder_selection(0, std::path::Path::new("src"), DiffArea::Staged, cx);
        assert_eq!(view.selected.len(), 2);
        assert!(!view.selected.iter().any(|key| key.2 == std::path::Path::new("src/仅工作区.rs")));
        view.toggle_folder(0, "src".into(), DiffArea::Staged, cx);
        assert!(view.rows.iter().any(|row| matches!(row, TreeRow::Folder(0, folder) if folder.area == DiffArea::Staged && folder.collapsed)));
        assert!(view.rows.iter().any(|row| matches!(row, TreeRow::Folder(0, folder) if folder.area == DiffArea::Unstaged && !folder.collapsed)));
        assert!(view.rows.iter().any(|row| matches!(row, TreeRow::File(0, _, _, DiffArea::Unstaged))));
    }));
}

#[test]
fn workspace_area_projection_uses_each_status_without_masking_conflicts() {
    let data = partial_status();
    let file = &data.changes.as_ref().unwrap().files[0];
    assert_eq!(
        projection::project_file(file, DiffArea::Staged).kind,
        FileStatusKind::Added
    );
    assert_eq!(
        projection::project_file(file, DiffArea::Unstaged).kind,
        FileStatusKind::Modified
    );
    let mut conflict = file.clone();
    conflict.kind = FileStatusKind::Conflicted;
    assert_eq!(
        projection::project_file(&conflict, DiffArea::Staged).kind,
        FileStatusKind::Conflicted
    );
    let mut renamed = file.clone();
    renamed.old_path = Some("原名称.rs".into());
    renamed.staged_kind = Some(FileStatusKind::Renamed);
    assert_eq!(
        projection::project_file(&renamed, DiffArea::Staged).old_path,
        renamed.old_path
    );
    assert!(
        projection::project_file(&renamed, DiffArea::Unstaged)
            .old_path
            .is_none()
    );
}
