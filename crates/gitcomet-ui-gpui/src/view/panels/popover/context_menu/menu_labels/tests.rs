use super::super::*;
use super::{ref_display, text};
use gitcomet_core::domain::HistoryFocus;
use gitcomet_state::history_filter::HistoryFilterMsg;
use gitcomet_state::session::Workspace;

fn branch() -> PopoverKind {
    PopoverKind::BranchMenu {
        repo_id: RepoId(7),
        target: crate::view::BranchMenuTarget::local("Checkout"),
    }
}

fn commit() -> PopoverKind {
    PopoverKind::CommitMenu {
        repo_id: RepoId(7),
        commit_id: CommitId("abcdef123456".into()),
        refs: CommitMenuRefs::All,
    }
}

fn translated(kind: &PopoverKind, label: &str, action: &ContextMenuAction) -> String {
    ref_display(kind, label, action, true)
        .expect("built-in caption")
        .to_string()
}

#[test]
fn built_in_captions_keep_canonical_selectors_actions_and_english() {
    let kind = branch();
    let action = ContextMenuAction::CheckoutBranch {
        repo_id: RepoId(7),
        name: "Checkout".into(),
    };
    let before = action.clone();
    let selector = super::super::context_menu_entry_debug_selector("Checkout");
    assert_eq!(translated(&kind, "Checkout", &action), "检出");
    assert!(ref_display(&kind, "Checkout", &action, false).is_none());
    assert!(action == before);
    assert_eq!(
        super::super::context_menu_entry_debug_selector("Checkout"),
        selector
    );
}

#[test]
fn providers_unknown_scopes_and_wrong_actions_do_not_translate_data_matching_a_caption() {
    let kind = branch();
    let providers = [
        ContextMenuAction::RunExtensionCommand {
            id: "provider".into(),
            repo_id: RepoId(7),
        },
        ContextMenuAction::RunRefMenuItem {
            id: "provider".into(),
            repo_id: RepoId(7),
            target: gitcomet_extension_api::RefMenuTarget::LocalBranch {
                name: "Checkout".into(),
            },
        },
        ContextMenuAction::Hosted(gitcomet_extension_api::HostedAction::new(
            "Checkout",
            |_| {},
        )),
        ContextMenuAction::CopyText {
            text: "Checkout".into(),
        },
    ];
    let data_action = ContextMenuAction::ToggleHistoryRefGroup {
        target: HistoryMenuRef::Tag("Checkout".into()),
    };
    assert!(ref_display(&kind, "Checkout", &data_action, true).is_none());
    for action in providers {
        assert!(ref_display(&kind, "Checkout", &action, true).is_none());
    }
    let action = ContextMenuAction::CheckoutBranch {
        repo_id: RepoId(7),
        name: "Checkout".into(),
    };
    assert!(ref_display(&PopoverKind::AppMenu, "Checkout", &action, true).is_none());
    assert!(
        ref_display(
            &PopoverKind::BranchPicker {
                purpose: BranchPickerPurpose::Checkout
            },
            "Checkout",
            &action,
            true
        )
        .is_none()
    );
    assert!(ref_display(&kind, "Checkout/中文", &action, true).is_none());
}

#[test]
fn reference_and_workspace_templates_keep_names_that_match_commands() {
    let kind = commit();
    let mark = ContextMenuAction::MarkForComparison {
        repo_id: RepoId(7),
        commit_id: CommitId("abcdef123456".into()),
        label: "Checkout/审批🙂".into(),
    };
    assert_eq!(
        translated(&kind, "Mark Checkout/审批🙂 for comparison", &mark),
        "标记 Checkout/审批🙂 用于比较"
    );
    assert!(ref_display(&kind, "Mark another for comparison", &mark, true).is_none());
    let compare = ContextMenuAction::CompareWithMarked {
        repo_id: RepoId(7),
        commit_id: CommitId("abcdef123456".into()),
        label: "feature/审批".into(),
    };
    assert_eq!(
        translated(&kind, "Compare with working tree", &compare),
        "与 working tree 比较"
    );
    let moved = ContextMenuAction::MoveRepoToWorkspace {
        repo_id: RepoId(7),
        path: "D:/中文 目录/Checkout".into(),
        target_workspace: Some(Workspace::native("new window").id),
    };
    assert_eq!(
        translated(
            &PopoverKind::RepoTabMenu { repo_id: RepoId(7) },
            "Move to new window",
            &moved
        ),
        "移至工作空间 new window"
    );
    let copy = ContextMenuAction::CopyText {
        text: "Copy message".into(),
    };
    assert_eq!(
        translated(&kind, "Copy branch name Copy message", &copy),
        "复制分支名 Copy message"
    );
}

#[test]
fn tag_templates_bind_each_name_and_remote_to_the_original_action() {
    let kind = PopoverKind::TagMenu {
        repo_id: RepoId(7),
        commit_id: CommitId("abcdef123456".into()),
        name: Some("Checkout".into()),
    };
    let actions = [
        (
            ContextMenuAction::DeleteTag {
                repo_id: RepoId(7),
                name: "Checkout".into(),
            },
            "Delete tag Checkout",
            "删除标签 Checkout",
        ),
        (
            ContextMenuAction::PushTag {
                repo_id: RepoId(7),
                name: "Checkout".into(),
                remote: "中文远程".into(),
            },
            "Push tag Checkout to 中文远程",
            "将标签 Checkout 推送到 中文远程",
        ),
        (
            ContextMenuAction::DeleteRemoteTag {
                repo_id: RepoId(7),
                name: "Checkout".into(),
                remote: "中文远程".into(),
            },
            "Delete tag Checkout from 中文远程",
            "从 中文远程 删除标签 Checkout",
        ),
    ];
    for (action, canonical, expected) in actions {
        let before = action.clone();
        assert_eq!(translated(&kind, canonical, &action), expected);
        assert!(ref_display(&kind, "Delete tag different", &action, true).is_none());
        assert!(action == before);
    }
    let focus = ContextMenuAction::HistoryFilter(HistoryFilterMsg::ToggleFocus {
        repo_id: RepoId(7),
        target: HistoryFocus::tag("Stop focus"),
    });
    assert_eq!(
        translated(&kind, "Focus tag Stop focus", &focus),
        "聚焦标签 Stop focus"
    );
}

#[test]
fn group_counts_accept_only_built_in_numeric_templates() {
    let kind = PopoverKind::BranchGroupMenu {
        repo_id: RepoId(7),
        section: BranchSection::Local,
        remote: None,
        path: "Checkout".into(),
    };
    let delete = ContextMenuAction::ConfirmDeleteBranchGroup {
        repo_id: RepoId(7),
        section: BranchSection::Local,
        remote: None,
        path: "Checkout".into(),
        group_label: "Checkout/".into(),
    };
    assert_eq!(
        translated(&kind, "Delete 2 branches in Checkout/…", &delete),
        "删除 Checkout/ 中的 2 个分支…"
    );
    assert!(ref_display(&kind, "Delete Checkout in Checkout/…", &delete, true).is_none());
    assert!(ref_display(&kind, "Delete 2 branches in other/…", &delete, true).is_none());
    let unpin = ContextMenuAction::UnpinAllBranches {
        repo_id: RepoId(7),
        section: BranchSection::Local,
    };
    assert_eq!(
        translated(&kind, "Unpin all local (12)", &unpin),
        "取消固定所有本地分支（12）"
    );
    assert!(ref_display(&kind, "Unpin all local (feature/审批)", &unpin, true).is_none());
}

#[test]
fn commit_templates_preserve_reference_values_and_reject_ambiguous_text() {
    let kind = commit();
    let rebase = ContextMenuAction::OpenPopover {
        kind: PopoverKind::RebaseOntoConfirm {
            repo_id: RepoId(7),
            onto: "Checkout".into(),
        },
    };
    assert_eq!(
        translated(&kind, "Rebase feature/审批 onto Checkout", &rebase),
        "将 feature/审批 变基到 Checkout"
    );
    assert!(ref_display(&kind, "Rebase feature/审批 onto other", &rebase, true).is_none());
    let interactive = ContextMenuAction::LoadInteractiveRebaseSetup {
        repo_id: RepoId(7),
        base: "abcdef123456".into(),
    };
    assert_eq!(
        translated(
            &kind,
            "Interactive rebase 2 children of abcdef12",
            &interactive
        ),
        "交互式变基 abcdef12 之后的 2 个提交"
    );
    assert_eq!(
        translated(
            &kind,
            "Interactive rebase feature/审批 onto Checkout",
            &interactive
        ),
        "交互式变基：将 feature/审批 变基到 Checkout"
    );
    assert!(
        ref_display(
            &kind,
            "Interactive rebase feature/with spaces onto Checkout",
            &interactive,
            true
        )
        .is_none()
    );
    let merge = ContextMenuAction::OpenPopover {
        kind: PopoverKind::MergeCommitConfirm {
            repo_id: RepoId(7),
            commit_id: CommitId("abcdef123456".into()),
            fast_forward: MergeFastForward::Never,
        },
    };
    assert_eq!(
        translated(
            &kind,
            "Merge abcdef12 into Checkout (no fast-forward)",
            &merge
        ),
        "将 abcdef12 合并到 Checkout（禁用快进）"
    );
    assert!(
        ref_display(
            &kind,
            "Merge badid into Checkout (no fast-forward)",
            &merge,
            true
        )
        .is_none()
    );
}

#[test]
fn heading_translation_retains_truncation_and_leaves_data_headings_verbatim() {
    let raw = components::ContextMenuText::path_single_line("Local branch").max_lines(3);
    let expected = components::ContextMenuText::path_single_line("本地分支").max_lines(3);
    assert_eq!(
        text::header_for_language(&branch(), raw.clone(), true),
        expected
    );
    assert_eq!(
        text::header_for_language(&branch(), raw.clone(), false),
        raw
    );
    for kind in [
        PopoverKind::RepoTabMenu { repo_id: RepoId(7) },
        PopoverKind::BranchGroupMenu {
            repo_id: RepoId(7),
            section: BranchSection::Local,
            remote: None,
            path: "Tags".into(),
        },
        PopoverKind::ReflogEntryMenu {
            repo_id: RepoId(7),
            target: CommitId("abcdef123456".into()),
            selector: "Commit".into(),
        },
    ] {
        let data = components::ContextMenuText::path_single_line("Tags").max_lines(3);
        assert_eq!(text::header_for_language(&kind, data.clone(), true), data);
    }
}

#[test]
fn stash_facts_and_group_count_prose_retain_user_data_and_dates() {
    let kind = PopoverKind::StashMenu {
        repo_id: RepoId(7),
        index: 2,
        message: "On Checkout: 中文说明🙂".into(),
    };
    assert_eq!(
        text::stash_description(&kind, "stash@{2} · on Checkout · 2小时前"),
        Some("stash@{2} · 分支 Checkout · 2小时前".into())
    );
    assert!(text::stash_description(&kind, "stash@{2} · on Checkout-other · 2小时前").is_none());
    assert_eq!(
        text::group_count("3 branches matching the filter"),
        Some("3 个分支（符合筛选条件）".into())
    );
    assert!(text::group_count("3 branches/中文路径").is_none());
}

#[test]
fn localized_paint_does_not_change_the_model_shortcut_or_action() {
    let kind = branch();
    let name = "Checkout".to_owned();
    let model = ContextMenuModel::new(vec![
        ContextMenuItem::Header("Local branch".into()),
        ContextMenuItem::Label(name.clone().into()),
        ContextMenuItem::Entry {
            label: "Checkout".into(),
            icon: Some("icons/git_branch.svg".into()),
            shortcut: Some("C".into()),
            disabled: false,
            action: Box::new(ContextMenuAction::CheckoutBranch {
                repo_id: RepoId(7),
                name: name.clone(),
            }),
        },
    ]);
    let before = model.clone();
    let ContextMenuItem::Entry { label, action, .. } = &model.items[2] else {
        panic!("entry")
    };
    assert_eq!(translated(&kind, label.as_ref(), action), "检出");
    assert!(model == before);
    assert_eq!(model.entry_labels(), vec!["Checkout"]);
    assert_eq!(
        super::super::context_menu_shortcut_entry_ix(&model, "c"),
        Some(2)
    );
    assert!(
        matches!(action.as_ref(), ContextMenuAction::CheckoutBranch { name: target, .. } if target == &name)
    );
}
