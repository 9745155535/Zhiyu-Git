use super::*;

fn display_target(target: &str) -> SharedString {
    let is_full_object_id =
        matches!(target.len(), 40 | 64) && target.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_full_object_id {
        format!("{}…", gitcomet_core::domain::short_commit_id(target)).into()
    } else {
        target.to_owned().into()
    }
}

fn occupied_branch_note(name: &str, path: &std::path::Path, chinese: bool) -> String {
    let path = path.display();
    crate::i18n::format_for!(
        chinese,
        "Branch '{name}' is in use at {path}. Occupancy is checked again before the operation; it will not open or overwrite another directory. Create an independent project copy to use this branch separately.",
        "分支“{name}”正在目录 {path} 使用。操作前会重新检查占用；不会自动打开或覆盖其他目录。需要独立使用同名分支时，请创建项目副本。"
    )
}

/// This cached hint never grants permission to act in the other directory.
fn worktree_note(this: &PopoverHost, repo_id: RepoId, name: &str) -> Option<String> {
    let repo = this.state.repos.iter().find(|repo| repo.id == repo_id)?;
    let path = crate::view::rows::listed_worktree_paths_by_branch(repo).remove(name)?;
    Some(occupied_branch_note(name, &path, crate::i18n::is_chinese()))
}

pub(super) fn panel(
    this: &mut PopoverHost,
    repo_id: RepoId,
    name: String,
    target: String,
    operation: BranchExistsPromptOperation,
    cx: &mut gpui::Context<PopoverHost>,
) -> gpui::Div {
    let theme = AppTheme::current(cx);

    let (source_label, show_full_text_tooltip, overwrite_label, overwrite_note): (
        SharedString,
        bool,
        &'static str,
        String,
    ) = match &operation {
        BranchExistsPromptOperation::CreateBranch => {
            let display = display_target(&target);
            let abbreviated = display.as_ref() != target.as_str();
            (
                crate::i18n::format!("Target: {display}", "目标：{display}").into(),
                !abbreviated,
                "Overwrite and checkout",
                crate::i18n::format!(
                    "Overwriting moves the branch to the target commit, clears its upstream tracking, and checks it out.",
                    "覆盖会将分支移到目标提交，清除其上游跟踪配置，并切换到该分支。"
                ),
            )
        }
        BranchExistsPromptOperation::CheckoutRemoteBranch { .. } => {
            let display = display_target(&target);
            let abbreviated = display.as_ref() != target.as_str();
            (
                crate::i18n::format!("Target: {display}", "目标：{display}").into(),
                !abbreviated,
                "Overwrite and checkout",
                crate::i18n::format!(
                    "Overwriting moves the local branch to the remote commit, configures it to track that remote branch, and checks it out.",
                    "覆盖会将本地分支移到远程提交，设置对应的远程跟踪关系，并切换到该分支。"
                ),
            )
        }
        BranchExistsPromptOperation::RenameBranch { old_name } => (
            crate::i18n::format!(
                "Renaming: {old_name} → {name}",
                "重命名：{old_name} → {name}"
            )
            .into(),
            true,
            "Overwrite",
            crate::i18n::format!(
                "Overwriting deletes the existing '{name}' and renames '{old_name}' to '{name}'.",
                "覆盖会删除已有的“{name}”，再将“{old_name}”重命名为“{name}”。"
            ),
        ),
    };
    let worktree_note = worktree_note(this, repo_id, &name);

    let mut source_text = components::TruncatedText::new(source_label, theme.ui_text(14.0))
        .id("branch_exists_target_text")
        .text_color(theme.colors.foreground.secondary);
    if show_full_text_tooltip {
        source_text = source_text.full_text_tooltip(this.tooltip_host.clone());
    }

    let mut dialog = ConfirmDialog::new(crate::i18n::tr("Branch already exists"), DIALOG_540_WIDTH)
        .text(
            theme,
            crate::i18n::format!(
                "A local branch named '{name}' already exists.",
                "本地分支“{name}”已存在。"
            ),
        )
        .section(
            div()
                .debug_selector(|| "branch_exists_target".to_string())
                .px_2()
                .py_1()
                .min_w(px(0.0))
                .font_family(crate::font_preferences::EDITOR_MONOSPACE_FONT_FAMILY)
                .child(source_text.render(cx)),
        )
        .note(theme, overwrite_note);
    if let Some(note) = worktree_note {
        dialog = dialog.section(
            div()
                .debug_selector(|| "branch_exists_worktree_note".to_string())
                .px_2()
                .pb_1()
                .text_size(theme.ui_text(12.0))
                .text_color(theme.colors.foreground.secondary)
                .child(SharedString::from(note)),
        );
    }

    dialog.render(
        theme,
        cancel_button("branch_exists_cancel", "branch_exists_cancel_hint", theme).on_click(
            theme,
            cx,
            |this, _e, _w, cx| {
                this.resolve_open_branch_exists_prompt(BranchExistsChoice::Cancel);
                this.close_popover(cx);
            },
        ),
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                components::Button::new(
                    "branch_exists_checkout_existing",
                    crate::i18n::tr("Checkout existing"),
                )
                .style(components::ButtonStyle::Outlined)
                .on_click(theme, cx, |this, _e, _w, cx| {
                    this.resolve_project_branch_choice(BranchExistsChoice::CheckoutExisting, cx);
                })
                .debug_selector(|| "branch_exists_checkout_existing".to_string()),
            )
            .child(
                components::Button::new(
                    "branch_exists_overwrite",
                    crate::i18n::tr(overwrite_label),
                )
                .style(components::ButtonStyle::Danger)
                .on_click(theme, cx, |this, _e, _w, cx| {
                    this.resolve_project_branch_choice(
                        BranchExistsChoice::OverwriteAndCheckout,
                        cx,
                    );
                })
                .debug_selector(|| "branch_exists_overwrite".to_string()),
            ),
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::{display_target, occupied_branch_note};

    #[test]
    fn branch_occupancy_note_keeps_names_and_never_promises_a_redirect_or_detach() {
        for (chinese, expectation) in [
            (true, "不会自动打开或覆盖"),
            (false, "will not open or overwrite"),
        ] {
            let note = occupied_branch_note(
                "功能/审批",
                std::path::Path::new("D:/中文 项目/Other"),
                chinese,
            );
            assert!(note.contains(expectation));
            assert!(note.contains("功能/审批"));
            assert!(note.contains("D:/中文 项目/Other"));
            assert!(!note.contains("detached HEAD"));
            assert!(!note.contains("overwriting applies there"));
        }
    }

    #[test]
    fn abbreviates_only_full_object_ids() {
        assert_eq!(
            display_target("0123456789abcdef0123456789abcdef01234567").as_ref(),
            "0123456…"
        );
        assert_eq!(
            display_target("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
                .as_ref(),
            "0123456…"
        );
    }

    #[test]
    fn preserves_revision_names_and_short_hex_values() {
        assert_eq!(
            display_target("origin/feature-one").as_ref(),
            "origin/feature-one"
        );
        assert_eq!(
            display_target("origin/feature-two").as_ref(),
            "origin/feature-two"
        );
        assert_eq!(display_target("deadbeef").as_ref(), "deadbeef");
    }
}
