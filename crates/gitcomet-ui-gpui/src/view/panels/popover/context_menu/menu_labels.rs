//! Localize paint text only. The canonical menu still owns routing and styling.
use super::{ContextMenuAction, PopoverKind, RemotePopoverKind, RepoPopoverKind};
use crate::i18n::git_menus::lookup;
use gitcomet_core::domain::CommitId;
use gpui::SharedString;

mod dynamic;
mod static_keys;
#[cfg(test)]
mod tests;
mod text;

pub(super) fn header(
    kind: &PopoverKind,
    value: super::components::ContextMenuText,
) -> super::components::ContextMenuText {
    super::extras::header(kind, text::header(kind, value))
}

pub(super) fn description(
    kind: &PopoverKind,
    value: super::components::ContextMenuText,
) -> super::components::ContextMenuText {
    super::extras::description(kind, text::description(kind, value))
}

pub(super) fn label(
    kind: &PopoverKind,
    value: super::components::ContextMenuText,
) -> super::components::ContextMenuText {
    super::extras::label(kind, text::label(kind, value))
}

pub(super) fn display(
    kind: &PopoverKind,
    label: SharedString,
    action: &ContextMenuAction,
) -> SharedString {
    ref_display(kind, label.as_ref(), action, crate::i18n::is_chinese())
        .or_else(|| super::extras::display(kind, label.as_ref(), action))
        .unwrap_or_else(|| super::file_labels::display(kind, label, action))
}

fn ref_display(
    kind: &PopoverKind,
    label: &str,
    action: &ContextMenuAction,
    chinese: bool,
) -> Option<SharedString> {
    if !chinese || !ref_scope(kind) {
        return None;
    }
    // Templates are checked before fixed captions: a workspace named "new
    // window" must stay a workspace name, not become the New Window command.
    if let Some(translated) = dynamic::display(kind, label, action) {
        return Some(translated.into());
    }
    static_keys::keys(action)
        .contains(&label)
        .then(|| lookup(label))
        .flatten()
        .map(Into::into)
}

fn ref_scope(kind: &PopoverKind) -> bool {
    matches!(
        kind,
        PopoverKind::BranchMenu { .. }
            | PopoverKind::CommitMenu { .. }
            | PopoverKind::TagMenu { .. }
            | PopoverKind::StashMenu { .. }
            | PopoverKind::BranchSectionMenu { .. }
            | PopoverKind::BranchGroupMenu { .. }
            | PopoverKind::StashSectionMenu { .. }
            | PopoverKind::TagSectionMenu { .. }
            | PopoverKind::RepoTabMenu { .. }
            | PopoverKind::ReflogEntryMenu { .. }
            | PopoverKind::FileHistoryCommitMenu { .. }
            | PopoverKind::CommitShaLinkMenu { .. }
            | PopoverKind::Repo {
                kind: RepoPopoverKind::Remote(RemotePopoverKind::Menu { .. }),
                ..
            }
    )
}

fn numeric_count(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn short_id(id: &CommitId) -> &str {
    id.as_ref().get(..8).unwrap_or(id.as_ref())
}
