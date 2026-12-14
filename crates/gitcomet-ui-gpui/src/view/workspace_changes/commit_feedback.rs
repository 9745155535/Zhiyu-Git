//! Explain commit eligibility without changing either commit mode's scope.
use super::WorkspaceChangesView;
use gitcomet_core::domain::FileStatusKind;

impl WorkspaceChangesView {
    pub(super) fn commit_gate_reason(&self, cx: &gpui::App) -> Option<String> {
        if !self.active || !self.owns_workspace(cx) {
            Some(crate::i18n::format!(
                "The workspace changed. Select the project again.",
                "工作空间已变化，请重新选择项目。"
            ))
        } else if self.committing {
            Some(crate::i18n::format!(
                "A commit is already running.",
                "正在提交，请稍候。"
            ))
        } else if self.scanning {
            Some(crate::i18n::format!(
                "Checking project status. Please wait.",
                "正在检查项目状态，请稍候。"
            ))
        } else if !self.commit_scan_failures().is_empty() {
            Some(crate::i18n::format!(
                "Refresh the unreadable selected projects before committing.",
                "请先刷新无法读取的待提交项目。"
            ))
        } else if self.message.read(cx).text().trim().is_empty() {
            Some(crate::i18n::format!(
                "Enter a commit message first.",
                "请先填写提交说明。"
            ))
        } else {
            None
        }
    }

    pub(super) fn commit_action_hint(&self, cx: &gpui::App) -> String {
        self.commit_gate_reason(cx).unwrap_or_else(|| {
            if self.has_commit_content() {
                self.commit_mode_help()
            } else if self.ui_state.commit_staged {
                crate::i18n::format!(
                    "Stage the changes you want to commit first.",
                    "请先暂存要提交的更改；勾选文件不会自动暂存。"
                )
            } else {
                crate::i18n::format!(
                    "Check the files you want to commit first.",
                    "请先勾选要提交的文件；高亮选择不会自动勾选。"
                )
            }
        })
    }

    pub(super) fn commit_checkbox_hint(&self, conflict: bool) -> String {
        if self.ui_state.commit_staged {
            crate::i18n::tr("Commit checkboxes apply only in selected-files mode.").to_owned()
        } else if conflict {
            crate::i18n::tr("Resolve conflicts before selecting this file.").to_owned()
        } else {
            crate::i18n::format!(
                "Select this file's entire local changes for commit, including unstaged changes.",
                "勾选此文件的全部本地更改用于提交，包含未暂存部分。"
            )
        }
    }

    pub(super) fn commit_scope_summary(&self) -> String {
        let summary = self.commit_summary();
        if self.ui_state.commit_staged {
            return summary;
        }
        let partial = self
            .repositories
            .iter()
            .filter_map(|repo| {
                repo.changes.as_ref().ok().map(|changes| {
                    changes
                        .files
                        .iter()
                        .filter(|file| {
                            file.kind != FileStatusKind::Conflicted
                                && file.staged
                                && file.unstaged
                                && self.selected.contains(&Self::key(repo, file))
                        })
                        .count()
                })
            })
            .sum::<usize>();
        if partial == 0 {
            summary
        } else {
            crate::i18n::format!(
                "{summary} · {partial} files include unstaged changes",
                "{summary} · {partial} 项包含未暂存更改"
            )
        }
    }

    pub(super) fn explain_commit_block(&self, message: String, cx: &mut gpui::Context<Self>) {
        if !self.active || !self.owns_workspace(cx) {
            return;
        }
        let _ = self.root.update(cx, |root, cx| {
            root.push_toast(super::components::ToastKind::Warning, message, cx);
        });
    }
}
