use super::*;
use gitcomet_core::domain::{CommitId, DiffArea};
use gitcomet_state::model::RepoId;

fn file_menu() -> PopoverKind {
    PopoverKind::StatusFileMenu {
        repo_id: RepoId(1),
        area: DiffArea::Unstaged,
        path: "Open file".into(),
    }
}

#[test]
fn file_labels_localize_without_changing_action_labels_or_selectors() {
    let kind = file_menu();
    let action = ContextMenuAction::StageSelectionOrPath {
        repo_id: RepoId(1),
        area: DiffArea::Unstaged,
        path: "中文 目录/Stage".into(),
    };
    for (canonical, chinese) in [("Stage", "暂存"), ("Stage (2)", "暂存 (2)")] {
        let label: SharedString = canonical.into();
        let selector = super::super::context_menu_entry_debug_selector(canonical);
        assert_eq!(
            display_for_language(&kind, label.clone(), &action, true).as_ref(),
            chinese
        );
        assert_eq!(
            display_for_language(&kind, label.clone(), &action, false),
            label
        );
        assert_eq!(label.as_ref(), canonical);
        assert_eq!(
            super::super::context_menu_entry_debug_selector(label.as_ref()),
            selector
        );
    }
    let add = ContextMenuAction::AddToGitignoreSelectionOrPath {
        repo_id: RepoId(1),
        area: DiffArea::Unstaged,
        path: "中文[文件].txt".into(),
    };
    assert_eq!(
        display_for_language(&kind, "Add 12 files to .gitignore…".into(), &add, true).as_ref(),
        "将 12 个文件加入 .gitignore…"
    );
}

#[test]
fn file_label_translation_keeps_branch_names_extension_labels_and_unknown_text() {
    let kind = file_menu();
    let action = ContextMenuAction::OpenFile {
        repo_id: RepoId(1),
        path: "Open file".into(),
    };
    assert_eq!(
        display_for_language(&kind, "Open file".into(), &action, true).as_ref(),
        "打开文件"
    );
    for raw in ["中文 目录/Stage", "Open file (12)", "Stage (feature/审批)"] {
        assert_eq!(
            display_for_language(&kind, raw.into(), &action, true).as_ref(),
            raw
        );
    }
    let branch = PopoverKind::BranchMenu {
        repo_id: RepoId(1),
        target: crate::view::BranchMenuTarget::local("Open file"),
    };
    assert_eq!(
        display_for_language(&branch, "Open file".into(), &action, true).as_ref(),
        "Open file"
    );
    let extension = ContextMenuAction::RunExtensionCommand {
        id: "test".into(),
        repo_id: RepoId(1),
    };
    assert_eq!(
        display_for_language(&kind, "Open file".into(), &extension, true).as_ref(),
        "Open file"
    );
}

#[test]
fn comparison_file_actions_use_the_same_translation_scope() {
    let kind = PopoverKind::CommitRangeFileMenu {
        repo_id: RepoId(1),
        from_commit_id: CommitId("abc123".into()),
        to_commit_id: None,
        path: "Open file".into(),
    };
    let action = ContextMenuAction::OpenFile {
        repo_id: RepoId(1),
        path: "Open file".into(),
    };
    assert_eq!(
        display_for_language(&kind, "Open file".into(), &action, true).as_ref(),
        "打开文件"
    );
    assert_eq!(
        display_for_language(&kind, "Open file".into(), &action, false).as_ref(),
        "Open file"
    );
}
