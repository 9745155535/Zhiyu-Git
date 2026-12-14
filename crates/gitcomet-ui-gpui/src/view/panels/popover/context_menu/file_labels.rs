use super::{ContextMenuAction, PopoverKind, SharedString};
use crate::i18n::file_actions::lookup;

/// Labels stay canonical in the model: keyboard routing, debug selectors and
/// destructive-action styling use them. Only the native row's text is localized.
pub(super) fn display(
    kind: &PopoverKind,
    label: SharedString,
    action: &ContextMenuAction,
) -> SharedString {
    display_for_language(kind, label, action, crate::i18n::is_chinese())
}

fn display_for_language(
    kind: &PopoverKind,
    label: SharedString,
    action: &ContextMenuAction,
    chinese: bool,
) -> SharedString {
    if !chinese
        || !matches!(
            kind,
            PopoverKind::StatusFileMenu { .. }
                | PopoverKind::StatusConflictMenu { .. }
                | PopoverKind::DiffEditorMenu { .. }
                | PopoverKind::DiffHunkMenu { .. }
                | PopoverKind::FileListFolderMenu { .. }
                | PopoverKind::CommitFileMenu { .. }
                | PopoverKind::CommitRangeFileMenu { .. }
                | PopoverKind::FileBrowserFileMenu { .. }
                | PopoverKind::FileBrowserFolderMenu { .. }
        )
        || !matches!(
            action,
            ContextMenuAction::SelectDiff { .. }
                | ContextMenuAction::SelectConflictDiff { .. }
                | ContextMenuAction::OpenFile { .. }
                | ContextMenuAction::EditFile { .. }
                | ContextMenuAction::DiscardFileEdits { .. }
                | ContextMenuAction::OpenFileLocation { .. }
                | ContextMenuAction::OpenInCodeEditor { .. }
                | ContextMenuAction::OpenFileHistory { .. }
                | ContextMenuAction::StageSelectionOrPath { .. }
                | ContextMenuAction::UnstageSelectionOrPath { .. }
                | ContextMenuAction::DiscardWorktreeChangesSelectionOrPath { .. }
                | ContextMenuAction::AddToGitignoreSelectionOrPath { .. }
                | ContextMenuAction::CheckoutConflictSideSelectionOrPath { .. }
                | ContextMenuAction::LaunchMergetool { .. }
                | ContextMenuAction::CopyText { .. }
                | ContextMenuAction::CopyDiffSelection { .. }
                | ContextMenuAction::CopyDiffText { .. }
                | ContextMenuAction::ApplyIndexPatch { .. }
                | ContextMenuAction::ApplyWorktreePatch { .. }
                | ContextMenuAction::SetFileListFolderCollapsed { .. }
                | ContextMenuAction::StageStatusFolder { .. }
                | ContextMenuAction::OpenPopover { .. }
                | ContextMenuAction::LoadSubmodule { .. }
                | ContextMenuAction::OpenSubmoduleDiffInTab { .. }
                | ContextMenuAction::OpenFileAtCommit { .. }
                | ContextMenuAction::OpenFileAtCommitParent { .. }
                | ContextMenuAction::OpenFileContent { .. }
                | ContextMenuAction::ApplyFileChange { .. }
                | ContextMenuAction::Explorer { .. }
                | ContextMenuAction::AddExplorerToGitignore { .. }
                | ContextMenuAction::SetFileBrowserDirExpandedRecursive { .. }
                | ContextMenuAction::ToggleFileBrowserDir { .. }
        )
    {
        return label;
    }
    if let Some(translated) = lookup(label.as_ref()) {
        return translated.into();
    }
    if countable(action)
        && let Some((prefix, count)) = label
            .strip_suffix(')')
            .and_then(|value| value.rsplit_once(" ("))
        && numeric_count(count)
        && let Some(translated) = lookup(prefix)
    {
        return format!("{translated} ({count})").into();
    }
    if matches!(
        action,
        ContextMenuAction::AddToGitignoreSelectionOrPath { .. }
    ) && let Some(count) = label
        .strip_prefix("Add ")
        .and_then(|value| value.strip_suffix(" files to .gitignore…"))
        && numeric_count(count)
        && let Some(template) = lookup("Add files to .gitignore…")
    {
        return template.replace("{count}", count).into();
    }
    label
}

fn numeric_count(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn countable(action: &ContextMenuAction) -> bool {
    matches!(
        action,
        ContextMenuAction::StageSelectionOrPath { .. }
            | ContextMenuAction::UnstageSelectionOrPath { .. }
            | ContextMenuAction::DiscardWorktreeChangesSelectionOrPath { .. }
            | ContextMenuAction::CheckoutConflictSideSelectionOrPath { .. }
            | ContextMenuAction::ApplyIndexPatch { .. }
            | ContextMenuAction::ApplyWorktreePatch { .. }
            | ContextMenuAction::StageStatusFolder { .. }
            | ContextMenuAction::ApplyFileChange { .. }
    )
}

#[cfg(test)]
mod tests;
