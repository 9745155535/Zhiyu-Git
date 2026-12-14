use super::{ContextMenuAction, PopoverKind, numeric_count, short_id};
use crate::view::BranchSection;
use gitcomet_core::domain::HistoryFocus;
use gitcomet_core::services::MergeFastForward;
use gitcomet_state::history_filter::HistoryFilterMsg;

pub(super) fn display(
    kind: &PopoverKind,
    label: &str,
    action: &ContextMenuAction,
) -> Option<String> {
    reference_name(label, action)
        .or_else(|| tag_name(label, action))
        .or_else(|| group_or_workspace(label, action))
        .or_else(|| commit_operation(kind, label, action))
}

fn exact(label: &str, canonical: String, translated: impl FnOnce() -> String) -> Option<String> {
    (label == canonical).then(translated)
}

fn reference_name(label: &str, action: &ContextMenuAction) -> Option<String> {
    match action {
        ContextMenuAction::MarkForComparison { label: name, .. } => {
            exact(label, format!("Mark {name} for comparison"), || {
                format!("标记 {name} 用于比较")
            })
        }
        ContextMenuAction::CopyText { text } if label.starts_with("Copy branch name ") => {
            exact(label, format!("Copy branch name {text}"), || {
                format!("复制分支名 {text}")
            })
        }
        ContextMenuAction::CompareWithMarked { .. } => label
            .strip_prefix("Compare with ")
            .filter(|name| !name.is_empty())
            .map(|name| format!("与 {name} 比较")),
        ContextMenuAction::MoveRepoToWorkspace {
            target_workspace: Some(_),
            ..
        } => label
            .strip_prefix("Move to ")
            .filter(|name| !name.is_empty())
            .map(|name| format!("移至工作空间 {name}")),
        ContextMenuAction::FetchTags { remote, .. } => {
            exact(label, format!("Fetch tags from {remote}"), || {
                format!("从 {remote} 获取标签")
            })
        }
        _ => None,
    }
}

fn tag_name(label: &str, action: &ContextMenuAction) -> Option<String> {
    match action {
        ContextMenuAction::DeleteTag { name, .. } => {
            exact(label, format!("Delete tag {name}"), || {
                format!("删除标签 {name}")
            })
        }
        ContextMenuAction::PushTag { name, remote, .. } => {
            exact(label, format!("Push tag {name} to {remote}"), || {
                format!("将标签 {name} 推送到 {remote}")
            })
        }
        ContextMenuAction::DeleteRemoteTag { name, remote, .. } => {
            exact(label, format!("Delete tag {name} from {remote}"), || {
                format!("从 {remote} 删除标签 {name}")
            })
        }
        ContextMenuAction::HistoryFilter(HistoryFilterMsg::ToggleFocus {
            target: HistoryFocus::Tag { name },
            ..
        }) => match label {
            value if value == format!("Focus tag {name}") => Some(format!("聚焦标签 {name}")),
            value if value == format!("Stop focusing tag {name}") => {
                Some(format!("停止聚焦标签 {name}"))
            }
            _ => None,
        },
        _ => None,
    }
}

fn branch_count(label: &str) -> Option<&str> {
    label
        .strip_suffix(" branches")
        .or_else(|| label.strip_suffix(" branch"))
        .filter(|count| numeric_count(count))
}

fn group_or_workspace(label: &str, action: &ContextMenuAction) -> Option<String> {
    match action {
        ContextMenuAction::OpenPopover {
            kind: PopoverKind::CreateBranchFromRefPrompt { name_prefix, .. },
        } if !name_prefix.is_empty() => {
            exact(label, format!("Create branch in {name_prefix}…"), || {
                format!("在 {name_prefix} 下新建分支…")
            })
        }
        ContextMenuAction::ConfirmDeleteBranchGroup { group_label, .. } => {
            let count = label
                .strip_prefix("Delete ")?
                .strip_suffix(&format!(" in {group_label}…"))?;
            let count = branch_count(count)?;
            Some(format!("删除 {group_label} 中的 {count} 个分支…"))
        }
        ContextMenuAction::UnpinAllBranches { section, .. } => {
            let (english, chinese) = match section {
                BranchSection::Local => ("local", "本地分支"),
                BranchSection::Remote => ("remote", "远程分支"),
            };
            let count = label
                .strip_prefix(&format!("Unpin all {english} ("))?
                .strip_suffix(')')?;
            numeric_count(count).then(|| format!("取消固定所有{chinese}（{count}）"))
        }
        ContextMenuAction::SquashSelectedCommits { .. } => {
            let count = label.strip_prefix("Squash ")?.strip_suffix(" commits")?;
            numeric_count(count).then(|| format!("压缩 {count} 个提交"))
        }
        ContextMenuAction::OpenInteractiveCherryPickSetup { entries, .. } => exact(
            label,
            format!("Cherry-pick {} commits…", entries.len()),
            || format!("拣选 {} 个提交…", entries.len()),
        ),
        _ => None,
    }
}

/// Reference pairs use the built-in template's ASCII separators. Reject a
/// whitespace-bearing value rather than guessing where user text ends.
fn reference_pair<'a>(label: &'a str, prefix: &str) -> Option<(&'a str, &'a str)> {
    let (from, onto) = label.strip_prefix(prefix)?.split_once(" onto ")?;
    let simple =
        |value: &str| !value.is_empty() && !value.bytes().any(|byte| byte.is_ascii_whitespace());
    (simple(from) && simple(onto)).then_some((from, onto))
}

fn rebase_operation(kind: &PopoverKind, label: &str, action: &ContextMenuAction) -> Option<String> {
    match action {
        ContextMenuAction::OpenPopover {
            kind: PopoverKind::RebaseOntoConfirm { onto, .. },
        } => {
            let target = match kind {
                PopoverKind::BranchMenu { target, .. } => target.display_name(),
                PopoverKind::CommitMenu { commit_id, .. } if onto == commit_id.as_ref() => {
                    short_id(commit_id).to_owned()
                }
                PopoverKind::CommitMenu { .. } => onto.clone(),
                _ => return None,
            };
            let from = label
                .strip_prefix("Rebase ")?
                .strip_suffix(&format!(" onto {target}"))?;
            (!from.is_empty()).then(|| format!("将 {from} 变基到 {target}"))
        }
        ContextMenuAction::LoadInteractiveRebaseSetup { base, .. } => {
            let PopoverKind::CommitMenu { commit_id, .. } = kind else {
                return None;
            };
            if base != commit_id.as_ref() {
                return None;
            }
            let short = short_id(commit_id);
            if let Some(count) = label
                .strip_prefix("Interactive rebase ")
                .and_then(|value| value.strip_suffix(&format!(" of {short}")))
                .and_then(|value| {
                    value
                        .strip_suffix(" children")
                        .or_else(|| value.strip_suffix(" child"))
                })
                .filter(|count| numeric_count(count))
            {
                return Some(format!("交互式变基 {short} 之后的 {count} 个提交"));
            }
            let (from, onto) = reference_pair(label, "Interactive rebase ")?;
            Some(format!("交互式变基：将 {from} 变基到 {onto}"))
        }
        _ => None,
    }
}

fn commit_operation(kind: &PopoverKind, label: &str, action: &ContextMenuAction) -> Option<String> {
    match action {
        ContextMenuAction::RevertCommit { commit_id, .. } => {
            let short = short_id(commit_id);
            exact(label, format!("Revert {short}…"), || {
                format!("还原提交 {short}…")
            })
        }
        ContextMenuAction::OpenPopover {
            kind:
                PopoverKind::MergeCommitConfirm {
                    commit_id,
                    fast_forward,
                    ..
                },
        } => {
            let short = short_id(commit_id);
            let destination = label.strip_prefix(&format!("Merge {short} into "))?;
            if matches!(fast_forward, MergeFastForward::Never) {
                let destination = destination.strip_suffix(" (no fast-forward)")?;
                Some(format!("将 {short} 合并到 {destination}（禁用快进）"))
            } else {
                Some(format!("将 {short} 合并到 {destination}"))
            }
        }
        _ => rebase_operation(kind, label, action),
    }
}
