use super::{PopoverKind, RemotePopoverKind, RepoPopoverKind, lookup, numeric_count, short_id};
use crate::view::{BranchSection, components::ContextMenuText};

pub(in super::super) fn header(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    header_for_language(kind, text, crate::i18n::is_chinese())
}

pub(in super::super) fn description(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    if !crate::i18n::is_chinese() {
        return text;
    }
    text.map_text(|raw| {
        stash_description(kind, raw.as_ref())
            .map(Into::into)
            .unwrap_or(raw)
    })
}

pub(in super::super) fn label(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    if !crate::i18n::is_chinese() || !matches!(kind, PopoverKind::BranchGroupMenu { .. }) {
        return text;
    }
    text.map_text(|raw| group_count(raw.as_ref()).map(Into::into).unwrap_or(raw))
}

pub(super) fn header_for_language(
    kind: &PopoverKind,
    text: ContextMenuText,
    chinese: bool,
) -> ContextMenuText {
    if !chinese {
        return text;
    }
    text.map_text(|raw| {
        header_text(kind, raw.as_ref())
            .map(Into::into)
            .unwrap_or(raw)
    })
}

fn known(raw: &str, english: &str, key: &str) -> Option<String> {
    (raw == english)
        .then(|| lookup(key).map(str::to_owned))
        .flatten()
}

fn header_text(kind: &PopoverKind, raw: &str) -> Option<String> {
    match kind {
        PopoverKind::BranchMenu { target, .. } => match target.section() {
            BranchSection::Local => known(raw, "Local branch", "Local branch"),
            BranchSection::Remote => known(raw, "Remote branch", "Remote branch"),
        },
        PopoverKind::BranchSectionMenu { section, .. } => match section {
            BranchSection::Local => known(raw, "Local", "Local branch"),
            BranchSection::Remote => known(raw, "Remote", "Remote branch"),
        },
        PopoverKind::StashMenu { .. } => known(raw, "Stash", "Stash"),
        PopoverKind::StashSectionMenu { .. } => known(raw, "Stashes", "Stashes"),
        PopoverKind::TagSectionMenu { .. } => known(raw, "Tags", "Tags"),
        PopoverKind::Repo {
            kind: RepoPopoverKind::Remote(RemotePopoverKind::Menu { .. }),
            ..
        } => known(raw, "Remote", "Remote"),
        PopoverKind::CommitMenu { commit_id, .. }
        | PopoverKind::FileHistoryCommitMenu { commit_id, .. } => {
            let short = short_id(commit_id);
            (raw == format!("Commit {short}")).then(|| format!("提交 {short}"))
        }
        PopoverKind::CommitShaLinkMenu { .. } => known(raw, "Commit", "Commit"),
        PopoverKind::TagMenu {
            commit_id, name, ..
        } => {
            let short = short_id(commit_id);
            match name {
                Some(name) => (raw == format!("Tag {name} on {short}"))
                    .then(|| format!("标签 {name}（提交 {short}）")),
                None => (raw == format!("Tags on {short}")).then(|| format!("提交 {short} 的标签")),
            }
        }
        // Group names, repository paths and reflog selectors are data even
        // when they happen to equal a built-in heading such as "Tags".
        _ => None,
    }
}

pub(super) fn stash_description(kind: &PopoverKind, raw: &str) -> Option<String> {
    let PopoverKind::StashMenu { index, message, .. } = kind else {
        return None;
    };
    let parsed = gitcomet_core::domain::StashMessage::parse(message);
    let (canonical, translated) = match parsed.branch {
        Some(branch) => (
            format!("stash@{{{index}}} · on {branch}"),
            format!("stash@{{{index}}} · 分支 {branch}"),
        ),
        None => (
            format!("stash@{{{index}}} · detached"),
            format!("stash@{{{index}}} · 分离的 HEAD"),
        ),
    };
    let suffix = raw.strip_prefix(&canonical)?;
    (suffix.is_empty() || suffix.starts_with(" · ")).then(|| format!("{translated}{suffix}"))
}

pub(super) fn group_count(raw: &str) -> Option<String> {
    let (value, filtered) = raw
        .strip_suffix(" matching the filter")
        .map_or((raw, false), |value| (value, true));
    let count = value
        .strip_suffix(" branches")
        .or_else(|| value.strip_suffix(" branch"))?;
    numeric_count(count).then(|| {
        if filtered {
            format!("{count} 个分支（符合筛选条件）")
        } else {
            format!("{count} 个分支")
        }
    })
}
