use super::{ContextMenuAction, PopoverKind, lookup, scope};
use crate::view::components::ContextMenuText;
use gpui::SharedString;

pub(in super::super) fn header(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    map(kind, text, header_text)
}

pub(in super::super) fn description(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    if !matches!(
        kind,
        PopoverKind::DiffContentModeSettings
            | PopoverKind::ChangeTrackingSettings
            | PopoverKind::TextFormatMenu { .. }
    ) {
        return text;
    }
    map(kind, text, |_, raw| lookup(raw).map(str::to_owned))
}

pub(in super::super) fn label(kind: &PopoverKind, text: ContextMenuText) -> ContextMenuText {
    if !matches!(
        kind,
        PopoverKind::BrowseHistoryMenu { .. } | PopoverKind::PullPicker
    ) {
        return text;
    }
    map(kind, text, label_text)
}

fn map(
    kind: &PopoverKind,
    text: ContextMenuText,
    translate: impl FnOnce(&PopoverKind, &str) -> Option<String>,
) -> ContextMenuText {
    if !crate::i18n::is_chinese() || !scope(kind) {
        return text;
    }
    text.map_text(|raw| translate(kind, raw.as_ref()).map(Into::into).unwrap_or(raw))
}

pub(super) fn header_text(kind: &PopoverKind, raw: &str) -> Option<String> {
    if !scope(kind) {
        return None;
    }
    if let PopoverKind::ConflictResolverChunkMenu { conflict_ix, .. } = kind {
        let number = conflict_ix.saturating_add(1);
        return (raw == format!("Resolve chunk {number}")).then(|| format!("解决冲突块 {number}"));
    }
    let network = match kind {
        PopoverKind::PullPicker => Some(("Pull", "拉取")),
        PopoverKind::PushPicker => Some(("Push", "推送")),
        _ => None,
    };
    if let Some((english, chinese)) = network {
        if raw == english {
            return Some(chinese.into());
        }
        return raw
            .strip_prefix(&format!("{english} "))
            .filter(|target| !target.is_empty())
            .map(|target| format!("{chinese} {target}"));
    }
    if matches!(kind, PopoverKind::HistoryBranchFilter { .. })
        && let Some(count) = raw
            .strip_prefix("Focus: ")
            .and_then(|v| v.strip_suffix(" refs").or_else(|| v.strip_suffix(" ref")))
    {
        return numeric(count).then(|| format!("聚焦：{count} 个引用"));
    }
    lookup(raw).map(str::to_owned)
}

fn numeric(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub(in super::super) fn shortcut(
    kind: &PopoverKind,
    shortcut: Option<SharedString>,
    action: &ContextMenuAction,
) -> Option<SharedString> {
    if crate::i18n::is_chinese()
        && matches!(action, ContextMenuAction::ConflictResolverSplitSelection)
        && let PopoverKind::ConflictResolverChunkMenu {
            split_selection_rows: Some(rows),
            ..
        } = kind
        && shortcut.as_ref().is_some_and(|text| {
            text.as_ref() == format!("{rows} {}", if *rows == 1 { "row" } else { "rows" })
        })
    {
        return Some(format!("{rows} 行").into());
    }
    shortcut
}

pub(super) fn label_text(kind: &PopoverKind, raw: &str) -> Option<String> {
    match kind {
        PopoverKind::BrowseHistoryMenu { .. } if raw == "No browsed commits yet." => {
            lookup(raw).map(str::to_owned)
        }
        PopoverKind::PullPicker => {
            if let Some(date) = raw.strip_prefix("Last successful fetch: ") {
                return Some(format!("上次成功获取：{date}"));
            }
            match raw {
                "Automatic fetch: Off" => Some("自动获取：已关闭".into()),
                "Automatic fetch: Waiting" => Some("自动获取：等待中".into()),
                "Fetching automatically…" => Some("正在自动获取…".into()),
                "Automatic fetch: Failed" => Some("自动获取：失败".into()),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(in super::super) fn segmented_caption(kind: &PopoverKind, label: SharedString) -> SharedString {
    if crate::i18n::is_chinese()
        && matches!(kind, PopoverKind::MergetoolSettingsMenu)
        && label.as_ref() == "View"
    {
        return lookup("View").expect("built-in view caption").into();
    }
    label
}

pub(in super::super) fn segment_tooltip(
    kind: &PopoverKind,
    tooltip: SharedString,
    action: &ContextMenuAction,
) -> SharedString {
    if !crate::i18n::is_chinese() || !matches!(kind, PopoverKind::MergetoolSettingsMenu) {
        return tooltip;
    }
    let expected = match action {
        ContextMenuAction::SetMergetoolThreeWayView { enabled: true } => {
            "Three-way merge view: Base, Local and Remote side by side"
        }
        ContextMenuAction::SetMergetoolThreeWayView { enabled: false } => {
            "Two-way diff view: Local against Remote"
        }
        _ => return tooltip,
    };
    if tooltip.as_ref() == expected
        && let Some(translated) = lookup(expected)
    {
        return translated.into();
    }
    tooltip
}
