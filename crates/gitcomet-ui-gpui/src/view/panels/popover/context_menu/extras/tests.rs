use super::super::{ContextMenuItem, ContextMenuModel, ContextMenuSegment};
use super::*;
use crate::view::{BranchPickerPurpose, TerminalMenuContext, components::ContextMenuText};
use gitcomet_state::{model::RepoId, session::Workspace};

fn terminal() -> PopoverKind {
    PopoverKind::TerminalMenu {
        repo_id: RepoId(1),
        session_seq: 4,
        context: TerminalMenuContext {
            has_session: true,
            has_buffer: true,
            has_selection: true,
            connected: true,
        },
    }
}

fn caption(kind: &PopoverKind, label: &str, action: &ContextMenuAction) -> String {
    caption_for_language(kind, label, action, true).expect("built-in Chinese caption")
}

#[test]
fn terminal_captions_bind_to_the_command_and_keep_english_and_payloads() {
    use gitcomet_ui_terminal::TerminalCommand;
    for (command, english, chinese) in [
        (TerminalCommand::Copy, "Copy", "复制"),
        (TerminalCommand::Paste, "Paste", "粘贴"),
        (TerminalCommand::SelectAll, "Select All", "全选"),
        (
            TerminalCommand::ClearScreenAndScrollback,
            "Clear Screen and Scrollback",
            "清空屏幕和滚动历史",
        ),
    ] {
        let action = ContextMenuAction::TerminalCommand {
            repo_id: RepoId(1),
            session_seq: 4,
            command,
        };
        let before = action.clone();
        assert_eq!(caption(&terminal(), english, &action), chinese);
        assert!(caption_for_language(&terminal(), english, &action, false).is_none());
        assert!(action == before);
        assert!(caption_for_language(&terminal(), "Word wrap", &action, true).is_none());
    }
}

#[test]
fn settings_options_are_checked_against_their_payload_and_all_enum_labels_are_covered() {
    for layout in crate::view::FileListLayout::ALL {
        let action = ContextMenuAction::SetFileListLayout {
            repo_id: RepoId(1),
            list: crate::view::rows::FileListId::CommitFiles,
            layout,
        };
        assert!(lookup(layout.label()).is_some());
        assert!(
            caption_for_language(
                &PopoverKind::FileListLayoutMenu {
                    repo_id: RepoId(1),
                    list: crate::view::rows::FileListId::CommitFiles
                },
                layout.label(),
                &action,
                true
            )
            .is_some()
        );
        assert!(
            caption_for_language(&PopoverKind::DiffActionMenu, "Word wrap", &action, true)
                .is_none()
        );
    }
    for sort in crate::view::rows::CommitFileSort::ALL {
        assert!(lookup(sort.label()).is_some(), "{}", sort.label());
    }
    for mode in crate::view::image_preview::ImageSamplingMode::ALL {
        assert!(lookup(mode.label()).is_some(), "{}", mode.label());
    }
    for spec in crate::view::history_mode::history_mode_ui_specs() {
        assert!(lookup(spec.label).is_some(), "{}", spec.label);
    }
    let action = ContextMenuAction::SetDiffWordWrap { enabled: true };
    assert_eq!(
        caption(&PopoverKind::DiffActionMenu, "Word wrap", &action),
        "自动换行"
    );
}

#[test]
fn picker_and_provider_text_that_looks_like_a_command_stays_data() {
    let copy = ContextMenuAction::CopyText {
        text: "Copy".into(),
    };
    for kind in [
        PopoverKind::Hosted { id: 8, menu: true },
        PopoverKind::PreviousCommitMessagesMenu { repo_id: RepoId(1) },
        PopoverKind::BranchPicker {
            purpose: BranchPickerPurpose::Checkout,
        },
    ] {
        assert!(caption_for_language(&kind, "Copy", &copy, true).is_none());
    }
    let provider = ContextMenuAction::Hosted(gitcomet_extension_api::HostedAction::new(
        "Word wrap",
        |_| {},
    ));
    assert!(
        caption_for_language(&PopoverKind::DiffActionMenu, "Word wrap", &provider, true).is_none()
    );
    let message = ContextMenuAction::UseCommitMessage {
        message: "Word wrap".into(),
    };
    assert!(
        caption_for_language(&PopoverKind::DiffActionMenu, "Word wrap", &message, true).is_none()
    );
}

#[test]
fn zoom_engine_and_ancestor_templates_reject_data_and_preserve_names() {
    let scale = ContextMenuAction::SetUiScale { percent: None };
    assert_eq!(
        caption(&PopoverKind::UiScalePicker, "Use default (125%)", &scale),
        "使用默认缩放（125%）"
    );
    assert!(
        caption_for_language(
            &PopoverKind::UiScalePicker,
            "Use default (中文%)",
            &scale,
            true
        )
        .is_none()
    );
    let engine = ContextMenuAction::SetDiffEngineOverride { engine: None };
    assert_eq!(
        caption(
            &PopoverKind::DiffActionMenu,
            "Use default (Line by line)",
            &engine
        ),
        "使用默认引擎（逐行比较）"
    );
    assert!(
        caption_for_language(
            &PopoverKind::DiffActionMenu,
            "Use default (项目名)",
            &engine,
            true
        )
        .is_none()
    );
    let action = ContextMenuAction::SetSidebarCollapseKey {
        collapse_key: "key".into(),
        collapsed: true,
    };
    let kind = PopoverKind::SidebarAncestorMenu {
        repo_id: RepoId(1),
        section: crate::view::BranchSection::Local,
    };
    assert_eq!(
        caption(&kind, "Collapse Word wrap/审批🙂", &action),
        "折叠 Word wrap/审批🙂"
    );
}

#[test]
fn utility_headings_localize_prose_and_preserve_upstream_names_and_dates() {
    let chunk = PopoverKind::ConflictResolverChunkMenu {
        conflict_ix: 2,
        has_base: true,
        is_three_way: true,
        selected_choices: Vec::new(),
        output_line_ix: None,
        split_selection_rows: Some(2),
        join_previous_region: None,
        join_next_region: None,
        alignment_marked_columns: 0,
        has_manual_alignments: false,
        output_is_protected: false,
    };
    assert_eq!(
        text::header_text(&chunk, "Resolve chunk 3"),
        Some("解决冲突块 3".into())
    );
    assert!(text::header_text(&chunk, "Resolve chunk 4").is_none());
    let shortcut = shortcut(
        &chunk,
        Some("2 rows".into()),
        &ContextMenuAction::ConflictResolverSplitSelection,
    );
    assert_eq!(
        shortcut.as_ref().map(AsRef::as_ref),
        Some(if crate::i18n::is_chinese() {
            "2 行"
        } else {
            "2 rows"
        })
    );
    assert_eq!(
        text::header_text(&PopoverKind::PushPicker, "Push Word wrap/审批🙂"),
        Some("推送 Word wrap/审批🙂".into())
    );
    assert_eq!(
        text::header_text(
            &PopoverKind::HistoryBranchFilter { repo_id: RepoId(1) },
            "Focus: 2 refs"
        ),
        Some("聚焦：2 个引用".into())
    );
    assert!(text::header_text(&PopoverKind::Hosted { id: 1, menu: true }, "Diff mode").is_none());
    assert_eq!(
        text::label_text(
            &PopoverKind::PullPicker,
            "Last successful fetch: 1970-01-01 00:00"
        ),
        Some("上次成功获取：1970-01-01 00:00".into())
    );
    assert!(text::label_text(&PopoverKind::DiffActionMenu, "No browsed commits yet.").is_none());
}

#[test]
fn path_metadata_and_raw_fetch_errors_are_not_localized() {
    let raw = ContextMenuText::path_single_line("Diff mode").max_lines(3);
    assert_eq!(
        header(&PopoverKind::Hosted { id: 1, menu: true }, raw.clone()),
        raw
    );
    let path = ContextMenuText::path_single_line("No browsed commits yet.").max_lines(3);
    assert_eq!(
        label(
            &PopoverKind::BranchPicker {
                purpose: BranchPickerPurpose::Checkout
            },
            path.clone()
        ),
        path
    );
    let git_error =
        ContextMenuText::new("Collapsed hides unchanged sections. Full shows the entire file.");
    assert_eq!(
        description(&PopoverKind::PullPicker, git_error.clone()),
        git_error
    );
}

#[test]
fn floating_picker_captions_distinguish_workspace_actions_and_keep_copied_paths() {
    let id = Workspace::native("Activate").id;
    let workspace = ContextMenuAction::ActivateWorkspace { workspace_id: id };
    assert_eq!(
        picker_for_language("Activate", &workspace),
        Some("切换到此工作空间")
    );
    let repo = ContextMenuAction::ActivateRepo { repo_id: RepoId(1) };
    assert_eq!(picker_for_language("Activate", &repo), Some("切换到此项目"));
    let copy = ContextMenuAction::CopyText {
        text: "D:/中文/Copy absolute path".into(),
    };
    let before = copy.clone();
    assert_eq!(
        picker_for_language("Copy absolute path", &copy),
        Some("复制完整路径")
    );
    assert!(copy == before);
    assert!(picker_for_language("Activate", &copy).is_none());
}

#[test]
fn translated_segments_and_rows_keep_canonical_actions_selectors_and_shortcuts() {
    let action = ContextMenuAction::SetMergetoolThreeWayView { enabled: true };
    let segments = vec![ContextMenuSegment {
        id: "mergetool_view_three_way".into(),
        label: "3-way".into(),
        tooltip: Some("Three-way merge view: Base, Local and Remote side by side".into()),
        selected: true,
        action: action.clone(),
    }];
    let model = ContextMenuModel::new(vec![
        ContextMenuItem::Segmented {
            label: "View".into(),
            segments: segments.clone(),
        },
        ContextMenuItem::Entry {
            label: "Word wrap".into(),
            icon: None,
            shortcut: Some("W".into()),
            disabled: false,
            action: Box::new(ContextMenuAction::SetDiffWordWrap { enabled: true }),
        },
    ]);
    let before = model.clone();
    let (_, actions) = segmented_control(0, &PopoverKind::MergetoolSettingsMenu, segments);
    assert!(actions == vec![action]);
    assert_eq!(
        caption(&PopoverKind::MergetoolSettingsMenu, "3-way", &actions[0]),
        "三方比较"
    );
    assert_eq!(
        super::super::context_menu_shortcut_entry_ix(&model, "w"),
        Some(1)
    );
    assert_eq!(model.entry_labels(), vec!["Word wrap"]);
    assert!(model == before);
}

#[test]
fn utility_catalog_has_no_duplicate_or_empty_keys() {
    let mut keys = std::collections::HashSet::new();
    for (key, value) in crate::i18n::utility_menus::LABELS {
        assert!(!key.is_empty() && !value.is_empty());
        assert!(keys.insert(key), "duplicate {key}");
    }
}
