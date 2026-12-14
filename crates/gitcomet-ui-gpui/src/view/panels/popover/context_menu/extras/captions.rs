use super::{ContextMenuAction as Action, PopoverKind, lookup};
use gitcomet_state::history_filter::HistoryFilterMsg;

pub(super) fn eligible(action: &Action, label: &str) -> bool {
    match action {
        Action::SetCommitFileSort { sort, .. } => label == sort.label(),
        Action::SetFileListLayout { layout, .. } => label == layout.label(),
        Action::SetDiffContentMode { mode } => label == mode.label(),
        Action::SetChangeTrackingView { view } => label == view.menu_label(),
        Action::SetImageSampling { mode } => label == mode.label(),
        Action::SetDiffEngineOverride {
            engine: Some(engine),
        } => label == engine.label(),
        Action::ImageZoom { .. } => matches!(label, "Fit" | "Actual size (100%)"),
        Action::SetDiffWhitespaceMode { .. } => matches!(
            label,
            "Show whitespace changes" | "Whitespace comparison is syntax-based"
        ),
        Action::SetDiffRevealWhitespaceChars { .. } => label == "Reveal whitespace characters",
        Action::SetDiffWordWrap { .. } => label == "Word wrap",
        Action::SetDiffShowLineNumbers { .. } | Action::SetMergetoolShowLineNumbers { .. } => {
            label == "Show line numbers"
        }
        Action::SetExplorerVisibility { .. } => {
            matches!(label, "Show hidden files" | "Show ignored files")
        }
        Action::SetMergetoolAutoAdvance { .. } => {
            label == "Auto-advance to next unresolved after pick"
        }
        Action::ToggleMergetoolCollapseUnchanged => label == "Collapse unchanged context",
        Action::SetMergetoolOutputScrollSync { .. } => {
            label == "Sync resolved output scroll with source"
        }
        Action::SetMergetoolThreeWayView { enabled } => {
            label == if *enabled { "3-way" } else { "2-way" }
        }
        Action::HistoryFilter(HistoryFilterMsg::SetScope { scope, .. }) => {
            crate::view::history_mode::history_mode_ui_specs()
                .iter()
                .any(|spec| spec.mode == *scope && spec.label == label)
        }
        Action::HistoryFilter(HistoryFilterMsg::SetFocus { .. }) => label == "Stop focus",
        Action::ResetBrowseToLive { .. } => label == "Exit file browsing",
        Action::LoadRemoteMarkdownImage { .. } => label == "Load image",
        Action::OpenWebUrl { .. } => label == "Open in web browser",
        Action::CopyLinkAddress { .. } => label == "Copy link address",
        Action::CopyText { .. } => label == "Copy",
        Action::ConflictResolverOutputCut { .. } => label == "Cut",
        Action::ConflictResolverOutputPaste => label == "Paste",
        _ => terminal_or_network(action, label) || conflict_or_rebase(action, label),
    }
}

fn terminal_or_network(action: &Action, label: &str) -> bool {
    use gitcomet_ui_terminal::TerminalCommand;
    match action {
        Action::TerminalCommand { command, .. } => match command {
            TerminalCommand::Copy => label == "Copy",
            TerminalCommand::Paste => label == "Paste",
            TerminalCommand::SelectAll => label == "Select All",
            TerminalCommand::ClearScreenAndScrollback => label == "Clear Screen and Scrollback",
        },
        Action::TerminalOpenExternal { .. } => label == "Open in External Terminal",
        Action::Pull { .. } => matches!(
            label,
            "Pull (default)"
                | "Pull (fast-forward if possible)"
                | "Pull (fast-forward only)"
                | "Pull (rebase)"
        ),
        Action::Push { .. } => label == "Push",
        Action::FetchAll { .. } => label == "Fetch all",
        Action::PruneMergedBranches { .. } => label == "Prune merged branches",
        Action::PruneLocalTags { .. } => label == "Prune local tags",
        Action::OpenPopover {
            kind: PopoverKind::ForcePushConfirm { .. },
        } => matches!(
            label,
            "Force push (with lease)…" | "Force push published amend with lease…"
        ),
        _ => false,
    }
}

fn conflict_or_rebase(action: &Action, label: &str) -> bool {
    match action {
        Action::SetInteractiveRebaseAutosquashMode { mode } => label == mode.label(),
        Action::SetInteractiveRebaseAction { action, .. } => label == action.to_todo_str(),
        Action::ConflictResolverPick { .. } => matches!(
            label,
            "Pick A (Base)"
                | "Pick B (Local)"
                | "Pick C (Remote)"
                | "Pick A (Local)"
                | "Pick B (Remote)"
                | "Keep both (B + C)"
                | "Keep both (A + B)"
                | "Pick this line (A)"
                | "Pick this line (B)"
                | "Pick this line (C)"
                | "Pick this chunk (A)"
                | "Pick this chunk (B)"
                | "Pick this chunk (C)"
        ),
        Action::ConflictResolverUnresolve { .. } => label == "Unresolve",
        Action::ConflictResolverSplitSelection => label == "Split selection into own conflict",
        Action::ConflictResolverJoinRegions { .. } => {
            matches!(label, "Join with previous" | "Join with next")
        }
        Action::ConflictResolverAlignManually => label == "Align marked lines",
        Action::ConflictResolverClearManualAlignments => label == "Clear manual alignments",
        _ => false,
    }
}

pub(super) fn dynamic(kind: &PopoverKind, label: &str, action: &Action) -> Option<String> {
    match action {
        Action::SetUiScale { percent: None } if matches!(kind, PopoverKind::UiScalePicker) => {
            let percent = label.strip_prefix("Use default (")?.strip_suffix("%)")?;
            (!percent.is_empty() && percent.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| format!("使用默认缩放（{percent}%）"))
        }
        Action::SetDiffEngineOverride { engine: None } => {
            let engine = label.strip_prefix("Use default (")?.strip_suffix(')')?;
            gitcomet_core::diff_engine::DiffEngine::ALL
                .iter()
                .find(|value| value.label() == engine)
                .map(|_| format!("使用默认引擎（{}）", lookup(engine).unwrap_or(engine)))
        }
        Action::SetSidebarCollapseKey { .. }
            if matches!(kind, PopoverKind::SidebarAncestorMenu { .. }) =>
        {
            label
                .strip_prefix("Collapse ")
                .filter(|name| !name.is_empty())
                .map(|name| format!("折叠 {name}"))
        }
        Action::OpenFileContent { .. } | Action::OpenFileAtCommitParent { .. }
            if matches!(kind, PopoverKind::LocalFileLinkMenu { .. }) =>
        {
            let product = crate::view::product_name();
            (label == format!("Open in {product}")).then(|| format!("在 {product} 中打开"))
        }
        _ => None,
    }
}
