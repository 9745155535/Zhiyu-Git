//! Errors shown as toasts that stay until the user closes them, and what the
//! details dialog shows and offers for each.

use super::*;
use gitcomet_core::text_format::TextFormat;
use std::path::PathBuf;
use std::time::SystemTime;

/// An error to show the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ErrorReport {
    pub(crate) repo_id: Option<RepoId>,
    pub(crate) message: String,
    pub(crate) actions: Vec<ErrorAction>,
}

impl ErrorReport {
    pub(crate) fn message(repo_id: Option<RepoId>, message: impl Into<String>) -> Self {
        Self {
            repo_id,
            message: message.into(),
            actions: Vec::new(),
        }
    }

    pub(crate) fn with_action(mut self, action: ErrorAction) -> Self {
        self.actions.push(action);
        self
    }

    pub(crate) fn command_failure(
        repo_id: RepoId,
        entry: &gitcomet_state::model::CommandLogEntry,
    ) -> Self {
        Self::command_failure_for_language(repo_id, entry, crate::i18n::is_chinese())
    }

    fn command_failure_for_language(
        repo_id: RepoId,
        entry: &gitcomet_state::model::CommandLogEntry,
        chinese: bool,
    ) -> Self {
        if entry.failure_id == Some(gitcomet_core::error::GitFailureId::BranchCheckedOutElsewhere) {
            let title = crate::i18n::translate(chinese, "Branch is used in another directory");
            let advice = crate::i18n::translate(
                chinese,
                "Choose another branch or explicitly open that directory. This project stays in its current directory.",
            );
            return Self::message(
                Some(repo_id),
                format!("{title}\n\n{advice}\n\n{}", entry.summary),
            );
        }
        if entry.failure_id != Some(gitcomet_core::error::GitFailureId::WorktreeWouldBeOverwritten)
            || entry.kind != gitcomet_state::model::CommandLogKind::Pull
        {
            return Self::message(Some(repo_id), entry.summary.clone());
        }

        let title = crate::i18n::translate(chinese, "Pull blocked by local changes");
        let advice =
            crate::i18n::translate(chinese, "Commit or stash your changes, then pull again.");
        let mut message = format!("{title}:\n\n    {}\n\n{advice}", entry.command);
        for output in [&entry.stdout, &entry.stderr] {
            if !output.trim().is_empty() {
                message.push_str("\n\n");
                for (index, line) in output.lines().enumerate() {
                    if index != 0 {
                        message.push('\n');
                    }
                    message.push_str("    ");
                    message.push_str(line);
                }
            }
        }
        Self::message(Some(repo_id), message)
            .with_action(ErrorAction::ReviewLocalChanges { repo_id })
    }
}

/// Something the details dialog can do about an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ErrorAction {
    Hosted(gitcomet_extension_api::HostedAction),
    /// Open this repository's working changes without changing any files.
    ReviewLocalChanges {
        repo_id: RepoId,
    },
    /// Write the editor's buffer of `path` in `format`.
    SaveEditorAs {
        repo_id: RepoId,
        path: PathBuf,
        format: TextFormat,
    },
    /// Put the editor's caret on `ch`, at a 1-based line and column.
    RevealInEditor {
        repo_id: RepoId,
        path: PathBuf,
        line: u32,
        column: u32,
        ch: char,
    },
    OpenUrl {
        url: String,
        label: String,
    },
}

impl ErrorAction {
    pub(crate) fn label(&self) -> String {
        self.label_for_language(crate::i18n::is_chinese())
    }

    fn label_for_language(&self, chinese: bool) -> String {
        match self {
            Self::Hosted(action) => action.label().to_string(),
            Self::ReviewLocalChanges { .. } => {
                crate::i18n::translate(chinese, "Review local changes").to_owned()
            }
            Self::SaveEditorAs { format, .. } => {
                let bom = if format.bom && !format.encoding.is_utf16() {
                    if chinese {
                        "（带 BOM）"
                    } else {
                        " with BOM"
                    }
                } else {
                    ""
                };
                if chinese {
                    format!("以 {}{bom} 保存", format.encoding.name())
                } else {
                    format!("Save as {}{bom}", format.encoding.name())
                }
            }
            Self::RevealInEditor { ch, .. } => {
                if chinese {
                    format!("定位到字符“{ch}”")
                } else {
                    format!("Go to ‘{ch}’")
                }
            }
            Self::OpenUrl { label, .. } => label.clone(),
        }
    }
}

/// An error on screen: its text, its actions, and how often it has happened.
#[derive(Clone, Debug)]
pub(crate) struct ErrorNotice {
    pub(crate) repo_id: Option<RepoId>,
    /// As reported; identical messages share one notice.
    pub(crate) message: String,
    pub(crate) text: ErrorText,
    pub(crate) actions: Vec<ErrorAction>,
    /// When it last happened.
    pub(crate) time: SystemTime,
    pub(crate) count: u32,
}

impl ErrorNotice {
    pub(crate) fn new(report: ErrorReport) -> Self {
        Self {
            text: ErrorText::parse(&report.message),
            repo_id: report.repo_id,
            message: report.message,
            actions: report.actions,
            time: SystemTime::now(),
            count: 1,
        }
    }

    /// The same error again.
    pub(crate) fn repeat(&mut self, report: ErrorReport) {
        self.count = self.count.saturating_add(1);
        self.time = SystemTime::now();
        self.repo_id = self.repo_id.or(report.repo_id);
        if !report.actions.is_empty() {
            self.actions = report.actions;
        }
    }

    /// Everything the dialog shows, for the clipboard.
    pub(crate) fn details_for_copy(&self) -> String {
        let mut out = self.text.summary.clone();
        if let Some(command) = &self.text.command {
            out.push_str("\n\n");
            out.push_str(command);
        }
        if let Some(details) = &self.text.details {
            out.push_str("\n\n");
            out.push_str(details);
        }
        out
    }
}

/// An error message split the way `format_failure_summary` writes one: a
/// first paragraph, then 4-space-indented blocks with the `git` command and
/// its output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ErrorText {
    /// The first paragraph, e.g. "Push failed".
    pub(crate) summary: String,
    /// The first indented block that is a `git` command, unindented.
    pub(crate) command: Option<String>,
    /// The rest, unindented, with runs of blank lines collapsed.
    pub(crate) details: Option<String>,
}

impl ErrorText {
    pub(crate) fn parse(message: &str) -> Self {
        let lines = message.trim_matches('\n').lines().collect::<Vec<_>>();
        let is_code = |line: &str| line.starts_with("    ");
        let summary_end = lines
            .iter()
            .position(|line| line.trim().is_empty() || is_code(line))
            .unwrap_or(lines.len());
        let summary = lines[..summary_end]
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let summary = summary.trim_end_matches(':').trim_end().to_string();

        let mut command = None;
        let mut rest = Vec::new();
        let mut ix = summary_end;
        while ix < lines.len() {
            let line = lines[ix];
            let starts_command = command.is_none()
                && is_code(line)
                && line.trim_start().starts_with("git ")
                && (ix == 0 || !is_code(lines[ix - 1]));
            if starts_command {
                let start = ix;
                while ix < lines.len() && is_code(lines[ix]) {
                    ix += 1;
                }
                command = Some(
                    lines[start..ix]
                        .iter()
                        .map(|line| &line[4..])
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                continue;
            }
            rest.push(line.strip_prefix("    ").unwrap_or(line));
            ix += 1;
        }

        let mut details = String::new();
        let mut blank_run = false;
        for line in rest {
            let blank = line.trim().is_empty();
            if blank && (blank_run || details.is_empty()) {
                blank_run = true;
                continue;
            }
            if !details.is_empty() {
                details.push('\n');
            }
            details.push_str(line);
            blank_run = blank;
        }
        let details = details.trim_end().to_string();

        if summary.is_empty() {
            // A message that starts with output: lead with its first line.
            let mut body = details.lines();
            let first = body.next().unwrap_or_default().trim().to_string();
            let remainder = body.collect::<Vec<_>>().join("\n").trim().to_string();
            return Self {
                summary: first,
                command,
                details: (!remainder.is_empty()).then_some(remainder),
            };
        }
        Self {
            summary,
            command,
            details: (!details.is_empty()).then_some(details),
        }
    }

    /// One line under the summary in the toast: where the output starts,
    /// past any fetch transcript a failed pull leads with.
    pub(crate) fn preview(&self) -> Option<&str> {
        let lines: Vec<&str> = self
            .details
            .as_deref()?
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        // The "From <remote>" header is translated, so it is recognized by
        // the ref-update line that follows it.
        let transcript = |ix: usize| {
            is_ref_update(lines[ix]) || lines.get(ix + 1).is_some_and(|next| is_ref_update(next))
        };
        let first = *lines.first()?;
        Some(
            (0..lines.len())
                .find(|&ix| !transcript(ix))
                .map_or(first, |ix| lines[ix]),
        )
    }
}

/// A `git fetch` ref-update line such as `* branch dev -> FETCH_HEAD`.
/// Rejections (`! [rejected] …`) are the failure itself and are kept.
fn is_ref_update(line: &str) -> bool {
    if !line.contains(" -> ") {
        return false;
    }
    let flag = line.split_whitespace().next().unwrap_or_default();
    matches!(flag, "*" | "+" | "-" | "=" | "t") || flag.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupied_branch_notice_localizes_recovery_and_keeps_branch_and_directory_verbatim() {
        use gitcomet_core::error::{GitFailure, GitFailureId};
        use gitcomet_state::model::{CommandLogEntry, CommandLogKind, CommandSource};
        let failure = GitFailure::branch_checked_out_elsewhere(
            "git checkout",
            "功能/审批",
            std::path::Path::new("D:/原项目/Working tree"),
        );
        let entry = CommandLogEntry {
            source: CommandSource::User,
            time: SystemTime::UNIX_EPOCH,
            ok: false,
            kind: CommandLogKind::Other,
            command: "git checkout 功能/审批".into(),
            summary: format!("Checkout failed:\n\n    {failure}"),
            stdout: "".into(),
            stderr: "".into(),
            announce_success: false,
            handled_by_prompt: false,
            failure_id: Some(GitFailureId::BranchCheckedOutElsewhere),
            hook_operation_id: None,
            reviewed_network: false,
        };
        for (chinese, title) in [
            (true, "分支正在其他目录使用"),
            (false, "Branch is used in another directory"),
        ] {
            let report = ErrorReport::command_failure_for_language(RepoId(7), &entry, chinese);
            assert!(report.message.starts_with(title));
            assert!(report.message.contains("功能/审批"));
            assert!(report.message.contains("D:/原项目/Working tree"));
            assert!(report.message.contains(&entry.summary));
            assert!(
                report.actions.is_empty(),
                "opening another directory must remain an explicit choice"
            );
        }
    }

    #[test]
    fn local_change_recovery_localizes_prose_and_preserves_raw_git_data_and_actions() {
        use gitcomet_core::error::GitFailureId;
        use gitcomet_state::model::{CommandLogEntry, CommandLogKind, CommandSource};

        let entry = CommandLogEntry {
            source: CommandSource::User,
            time: SystemTime::UNIX_EPOCH,
            ok: false,
            kind: CommandLogKind::Pull,
            command: "git -C \"D:/中文 项目/Working tree\" pull -- origin feature/Unavailable".into(),
            summary: "Working tree — 自定义服务器错误".into(),
            stdout: "远端输出：Unavailable / Working tree\n".into(),
            stderr: "error: 审批/Review local changes.txt would be overwritten\nhint: use git stash --include-untracked\n".into(),
            announce_success: false,
            handled_by_prompt: false,
            failure_id: Some(GitFailureId::WorktreeWouldBeOverwritten),
            hook_operation_id: None,
            reviewed_network: true,
        };
        for (chinese, title, advice, action_label) in [
            (
                true,
                "本地修改阻止了拉取",
                "请先提交或储藏修改，再重新拉取。",
                "查看本地修改",
            ),
            (
                false,
                "Pull blocked by local changes",
                "Commit or stash your changes, then pull again.",
                "Review local changes",
            ),
        ] {
            let report = ErrorReport::command_failure_for_language(RepoId(7), &entry, chinese);
            assert_eq!(report.repo_id, Some(RepoId(7)));
            assert_eq!(
                report.actions,
                vec![ErrorAction::ReviewLocalChanges { repo_id: RepoId(7) }]
            );
            assert_eq!(report.actions[0].label_for_language(chinese), action_label);
            let notice = ErrorNotice::new(report);
            assert_eq!(notice.text.summary, title);
            assert_eq!(notice.text.command.as_deref(), Some(entry.command.as_str()));
            assert_eq!(notice.text.preview(), Some(advice));
            let copied = notice.details_for_copy();
            assert!(copied.contains(entry.stdout.trim_end()), "{copied}");
            assert!(copied.contains(entry.stderr.trim_end()), "{copied}");
            let mut other = entry.clone();
            other.failure_id = Some(GitFailureId::CommandFailed);
            let unchanged = ErrorReport::command_failure_for_language(RepoId(7), &other, chinese);
            assert_eq!(unchanged.message, entry.summary);
            assert!(unchanged.actions.is_empty());
        }
    }

    #[test]
    fn a_failed_git_command_splits_into_summary_command_and_output() {
        let text = ErrorText::parse(
            "Push failed:\n\n    git push origin main\n\n     ! [rejected] main -> main (fetch first)\n    error: failed to push some refs",
        );
        assert_eq!(text.summary, "Push failed");
        assert_eq!(text.command.as_deref(), Some("git push origin main"));
        assert_eq!(
            text.details.as_deref(),
            Some(" ! [rejected] main -> main (fetch first)\nerror: failed to push some refs")
        );
        assert_eq!(
            text.preview(),
            Some("! [rejected] main -> main (fetch first)")
        );
    }

    #[test]
    fn a_failed_pull_previews_past_the_fetch_transcript() {
        let text = ErrorText::parse(
            "Pull failed:\n\n    git pull --no-prune\n\n    From .\n     * branch            dev        -> FETCH_HEAD\n       1a2b3c4..5d6e7f8  main -> origin/main\n    error: Your local changes would be overwritten by merge",
        );
        assert_eq!(
            text.preview(),
            Some("error: Your local changes would be overwritten by merge")
        );

        // Nothing past the transcript: show where the output starts.
        let text = ErrorText::parse("Pull failed:\n\n    git pull\n\n    From .");
        assert_eq!(text.preview(), Some("From ."));
    }

    #[test]
    fn a_localized_fetch_header_is_skipped_too() {
        let text = ErrorText::parse(
            "Pull failed:\n\n    git pull\n\n    Von .\n     * branch            dev        -> FETCH_HEAD\n    Fehler: Ihre lokalen Änderungen würden überschrieben",
        );
        assert_eq!(
            text.preview(),
            Some("Fehler: Ihre lokalen Änderungen würden überschrieben")
        );
    }

    #[test]
    fn a_pull_stopped_at_conflicts_previews_what_to_do() {
        let text = ErrorText::parse(
            "Pull stopped at conflicts:\n\n    git pull --no-rebase --ff --no-prune . dev\n\n    Merge conflict in a.txt. Resolve it, then commit, or abort the merge.\n\n    CONFLICT (content): Merge conflict in a.txt\n    From .",
        );
        assert_eq!(text.summary, "Pull stopped at conflicts");
        assert_eq!(
            text.preview(),
            Some("Merge conflict in a.txt. Resolve it, then commit, or abort the merge.")
        );
    }

    #[test]
    fn a_one_line_message_is_all_summary() {
        let text = ErrorText::parse("Cannot push: no remotes configured");
        assert_eq!(
            text,
            ErrorText {
                summary: "Cannot push: no remotes configured".into(),
                command: None,
                details: None,
            }
        );
        assert_eq!(text.preview(), None);
    }

    #[test]
    fn prose_details_and_later_code_blocks_are_kept_in_order() {
        let text = ErrorText::parse(
            "Pull failed:\n\nNot possible to fast-forward.\n\n\n    hint: use --rebase\n    hint: or --no-ff",
        );
        assert_eq!(text.summary, "Pull failed");
        assert_eq!(text.command, None);
        assert_eq!(
            text.details.as_deref(),
            Some("Not possible to fast-forward.\n\nhint: use --rebase\nhint: or --no-ff")
        );
    }

    #[test]
    fn a_message_that_starts_with_output_leads_with_its_first_line() {
        let text = ErrorText::parse("    fatal: not a git repository\n    (or any parent)");
        assert_eq!(text.summary, "fatal: not a git repository");
        assert_eq!(text.details.as_deref(), Some("(or any parent)"));
    }

    #[test]
    fn repeats_count_and_keep_the_first_repo() {
        let mut notice = ErrorNotice::new(ErrorReport::message(None, "boom"));
        notice.repeat(ErrorReport::message(Some(RepoId(3)), "boom"));
        notice.repeat(ErrorReport::message(Some(RepoId(4)), "boom"));
        assert_eq!(notice.count, 3);
        assert_eq!(notice.repo_id, Some(RepoId(3)));
    }

    #[test]
    fn save_labels_name_the_encoding() {
        let save = |format| ErrorAction::SaveEditorAs {
            repo_id: RepoId(1),
            path: "a.txt".into(),
            format,
        };
        assert_eq!(
            save(TextFormat::UTF_8).label_for_language(false),
            "Save as UTF-8"
        );
        assert_eq!(
            save(TextFormat::UTF_8).label_for_language(true),
            "以 UTF-8 保存"
        );
        assert_eq!(
            save(TextFormat {
                encoding: gitcomet_core::text_format::TextEncoding::UTF_8,
                bom: true,
            })
            .label_for_language(false),
            "Save as UTF-8 with BOM"
        );
        assert_eq!(
            save(TextFormat {
                encoding: gitcomet_core::text_format::TextEncoding::UTF_8,
                bom: true,
            })
            .label_for_language(true),
            "以 UTF-8（带 BOM） 保存"
        );
    }
}
