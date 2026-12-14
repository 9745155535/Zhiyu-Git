use super::{ContextMenuAction, PopoverKind, RemotePopoverKind, RepoPopoverKind};

/// A fixed caption is eligible only for its built-in action. A copied branch
/// named "Checkout" must not acquire the Checkout command's translation.
pub(super) fn keys(action: &ContextMenuAction) -> &'static [&'static str] {
    match action {
        ContextMenuAction::CheckoutBranch { .. } => &["Checkout"],
        ContextMenuAction::CheckoutCommit { .. } => &["Checkout (detached)"],
        ContextMenuAction::BrowseRepositoryAtCommit { .. } => &["Start file browsing"],
        ContextMenuAction::CompareWithWorkingTree { .. } => &["Compare with working tree"],
        ContextMenuAction::CompareWithMergeBase { .. } => &["Compare with merge base"],
        ContextMenuAction::ClearComparisonMark { .. } => &["Clear comparison mark"],
        ContextMenuAction::CopyText { .. } => &[
            "Copy branch name",
            "Copy message",
            "Copy commit permalink",
            "Copy to clipboard",
        ],
        ContextMenuAction::CopyCommitSha { .. } => &[
            "Copy commit SHA",
            "Copy stash SHA",
            "Copy SHA",
            "Copy to clipboard",
        ],
        ContextMenuAction::ToggleBranchPin { .. } => &["Pin branch", "Unpin branch"],
        ContextMenuAction::ToggleBranchGroupPin { .. } => &["Pin group", "Unpin group"],
        ContextMenuAction::ToggleSidebarCollapseKey { .. } => &["Expand", "Collapse"],
        ContextMenuAction::SetBranchGroupCollapsedRecursive { .. } => &[
            "Expand all",
            "Collapse all",
            "Expand all under here",
            "Collapse all under here",
        ],
        ContextMenuAction::SetBranchGroupFocus { .. } => &["Focus group", "Stop focusing group"],
        ContextMenuAction::HistoryFilter(
            gitcomet_state::history_filter::HistoryFilterMsg::ToggleFocus { .. },
        ) => &["Focus", "Stop focus"],
        ContextMenuAction::PullBranch { .. } => &["Pull into current"],
        ContextMenuAction::MergeRef { .. } => {
            &["Merge into current", "Merge into current (no fast-forward)"]
        }
        ContextMenuAction::SquashRef { .. } => &["Squash into current"],
        ContextMenuAction::DeleteBranch { .. } => &["Delete branch"],
        ContextMenuAction::SetUpstreamBranch { .. } => &["Set as tracking upstream"],
        ContextMenuAction::UnsetUpstreamBranch { .. } => &["Unlink upstream branch"],
        ContextMenuAction::FetchAll { .. } => &["Fetch all"],
        ContextMenuAction::FetchRemote { .. } => &["Fetch"],
        ContextMenuAction::FetchTags { .. } => &["Fetch tags"],
        ContextMenuAction::PruneMergedBranches { .. } => &["Prune merged branches"],
        ContextMenuAction::PruneLocalTags { .. } => &["Prune local tags"],
        ContextMenuAction::OpenRepo { .. } => &["Open worktree"],
        ContextMenuAction::OpenWorktreeAddPrompt { .. } => &["Open in new worktree"],
        ContextMenuAction::ApplyStash { .. } => &["Apply stash"],
        ContextMenuAction::PopStash { .. } => &["Pop stash"],
        ContextMenuAction::DropStashConfirm { .. } => &["Drop stash…"],
        ContextMenuAction::LoadStashes { .. } => &["Refresh stashes"],
        ContextMenuAction::OpenWebUrl { .. } => &["Open in web browser"],
        ContextMenuAction::SetRemoteHistoryVisibility { .. } => {
            &["Show in history", "Hide from history", "Hide in history"]
        }
        ContextMenuAction::ExportPatch { .. } => &["Export patch…"],
        ContextMenuAction::CherryPickCommit { .. } => &["Cherry-pick"],
        ContextMenuAction::EditCommitMessage { .. } => &["Edit commit message"],
        ContextMenuAction::OpenPopover { kind } => popover_keys(kind),
        _ => repository_keys(action),
    }
}

fn repository_keys(action: &ContextMenuAction) -> &'static [&'static str] {
    match action {
        ContextMenuAction::ActivateRepo { .. } => &["Activate"],
        ContextMenuAction::OpenRepositoryLocation { .. } => &["Open repository location"],
        ContextMenuAction::OpenInCodeEditor { .. } => &["Open in code editor"],
        ContextMenuAction::MoveRepoToWorkspace {
            target_workspace: None,
            ..
        } => &["Move to new window"],
        ContextMenuAction::CloseRepo { .. } => &["Close"],
        ContextMenuAction::CloseRepos { .. } => &[
            "Close repositories to the right",
            "Close other repositories",
        ],
        ContextMenuAction::RevealHistoryCommit { .. } => &["Reveal commit", "Reveal in history"],
        ContextMenuAction::OpenFileAtCommit { .. } => &["Open file at this commit"],
        ContextMenuAction::OpenFileAtCommitParent { .. } => &["Open file at parent"],
        ContextMenuAction::ShowFileChangesAtCommit { .. } => &["Show changes to this file"],
        _ => &[],
    }
}

fn popover_keys(kind: &PopoverKind) -> &'static [&'static str] {
    match kind {
        PopoverKind::CreateBranchFromRefPrompt { .. } => {
            &["Create branch", "Create branch from this commit"]
        }
        PopoverKind::RenameBranchPrompt { .. } => &["Rename branch"],
        PopoverKind::CreateTagPrompt { .. } => &["Add tag…", "Create tag on HEAD…"],
        PopoverKind::ResetPrompt { .. } => &[
            "Reset (--soft) to here",
            "Reset (--mixed) to here",
            "Reset (--hard) to here",
        ],
        PopoverKind::StashBranchPrompt { .. } => &["Create branch from stash…"],
        PopoverKind::StashPrompt => &["Stash changes…"],
        PopoverKind::StashPickerPrompt { .. } => &["Apply stash…", "Pop stash…", "Drop stash…"],
        PopoverKind::BranchPicker { .. } => &["Switch branch"],
        PopoverKind::Repo {
            kind: RepoPopoverKind::Remote(remote),
            ..
        } => match remote {
            RemotePopoverKind::AddPrompt => &["Add remote…"],
            RemotePopoverKind::EditUrlPrompt { .. } => &["Edit fetch URL…", "Edit push URL…"],
            RemotePopoverKind::RemoveConfirm { .. } => &["Remove remote…"],
            RemotePopoverKind::DeleteBranchConfirm { .. } => &["Delete remote branch…"],
            _ => &[],
        },
        _ => &[],
    }
}
