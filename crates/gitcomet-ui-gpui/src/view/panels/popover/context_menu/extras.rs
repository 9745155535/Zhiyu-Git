//! Built-in utility captions are localized after routing and styling are resolved.
use super::{ContextMenuAction, PopoverKind};
use super::{ContextMenuSegment, components};
use crate::i18n::utility_menus::lookup;
use gpui::SharedString;

mod captions;
#[cfg(test)]
mod tests;
mod text;

pub(super) use text::{description, header, label, segment_tooltip, segmented_caption, shortcut};

pub(super) fn segmented_control(
    index: usize,
    kind: &PopoverKind,
    segments: Vec<ContextMenuSegment>,
) -> (components::SegmentedControl, Vec<ContextMenuAction>) {
    let mut control = components::SegmentedControl::new(SharedString::from(format!(
        "context_menu_segmented_{index}"
    )));
    let mut actions = Vec::with_capacity(segments.len());
    for segment in segments {
        let ContextMenuSegment {
            id,
            label,
            tooltip,
            selected,
            action,
        } = segment;
        let label = super::menu_labels::display(kind, label, &action);
        let tooltip = tooltip.map(|tip| segment_tooltip(kind, tip, &action));
        actions.push(action);
        let mut part = components::Segment::new(id, label).selected(selected);
        if let Some(tooltip) = tooltip {
            part = part.tooltip(tooltip, Vec::new());
        }
        control = control.segment(part);
    }
    (control, actions)
}

pub(super) fn display(
    kind: &PopoverKind,
    label: &str,
    action: &ContextMenuAction,
) -> Option<SharedString> {
    caption_for_language(kind, label, action, crate::i18n::is_chinese()).map(Into::into)
}

fn caption_for_language(
    kind: &PopoverKind,
    label: &str,
    action: &ContextMenuAction,
    chinese: bool,
) -> Option<String> {
    if !chinese || !scope(kind) {
        return None;
    }
    if let Some(text) = captions::dynamic(kind, label, action) {
        return Some(text);
    }
    captions::eligible(action, label)
        .then(|| lookup(label))
        .flatten()
        .map(str::to_owned)
}

fn scope(kind: &PopoverKind) -> bool {
    matches!(
        kind,
        PopoverKind::TerminalMenu { .. }
            | PopoverKind::DiffActionMenu
            | PopoverKind::MergetoolSettingsMenu
            | PopoverKind::DiffContentModeSettings
            | PopoverKind::ChangeTrackingSettings
            | PopoverKind::TextFormatMenu { .. }
            | PopoverKind::CommitFileSortMenu { .. }
            | PopoverKind::FileListLayoutMenu { .. }
            | PopoverKind::ExplorerSettingsMenu { .. }
            | PopoverKind::HistoryBranchFilter { .. }
            | PopoverKind::BrowseHistoryMenu { .. }
            | PopoverKind::SidebarAncestorMenu { .. }
            | PopoverKind::UiScalePicker
            | PopoverKind::PullPicker
            | PopoverKind::PushPicker
            | PopoverKind::WebLinkMenu { .. }
            | PopoverKind::LocalFileLinkMenu { .. }
            | PopoverKind::InteractiveRebaseActionMenu { .. }
            | PopoverKind::InteractiveRebaseAutosquashMenu
            | PopoverKind::ConflictResolverInputRowMenu { .. }
            | PopoverKind::ConflictResolverChunkMenu { .. }
            | PopoverKind::ConflictResolverOutputMenu { .. }
    )
}

/// The repository picker's floating menu has a separate renderer and no menu kind.
pub(in super::super) fn picker_caption(
    label: SharedString,
    action: &ContextMenuAction,
) -> SharedString {
    if !crate::i18n::is_chinese() {
        return label;
    }
    picker_for_language(label.as_ref(), action)
        .map(Into::into)
        .unwrap_or(label)
}

fn picker_for_language(label: &str, action: &ContextMenuAction) -> Option<&'static str> {
    if matches!(action, ContextMenuAction::ActivateWorkspace { .. }) && label == "Activate" {
        return lookup("Activate workspace");
    }
    let expected = match action {
        ContextMenuAction::OpenWorkspaceSettings { .. } => "Workspace Settings",
        ContextMenuAction::DeleteWorkspace { .. } => "Delete workspace",
        ContextMenuAction::PinRepository { .. } => "Pin repository",
        ContextMenuAction::UnpinRepository { .. } => "Unpin repository",
        ContextMenuAction::ActivateRepo { .. } => "Activate",
        ContextMenuAction::OpenRepo { .. } => "Open repository",
        ContextMenuAction::OpenRepositoryLocation { .. } => "Open repository location",
        ContextMenuAction::OpenInCodeEditor { .. } => "Open in code editor",
        ContextMenuAction::CopyText { .. } => "Copy absolute path",
        ContextMenuAction::CloseRepo { .. } => "Close repository",
        ContextMenuAction::ForgetRecentRepository { .. } => "Remove from recently closed",
        _ => return None,
    };
    (label == expected).then(|| lookup(label)).flatten()
}
