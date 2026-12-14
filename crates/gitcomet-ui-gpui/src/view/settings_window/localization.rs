use gpui::SharedString;

pub(super) fn environment_section_title(title: &str) -> SharedString {
    if !crate::i18n::is_chinese() {
        return title.to_owned().into();
    }
    if matches!(title, "System" | "Graphics") {
        return crate::i18n::shared(title.to_owned().into());
    }
    if let Some((index, windows)) = title
        .strip_prefix("Graphics ")
        .and_then(|value| value.strip_suffix(')'))
        .and_then(|value| value.split_once(" ("))
        && let Some(windows) = windows
            .strip_suffix(" windows")
            .or_else(|| windows.strip_suffix(" window"))
        && index.parse::<usize>().is_ok()
        && windows.parse::<usize>().is_ok()
    {
        return crate::i18n::format!(
            "Graphics {index} ({windows} windows)",
            "图形 {index}（{windows} 个窗口）"
        )
        .into();
    }
    title.to_owned().into()
}

pub(super) fn probe_detail(detail: &str, program: &str) -> SharedString {
    probe_detail_for_language(detail, program, crate::i18n::is_chinese())
}

fn probe_detail_for_language(detail: &str, program: &str, chinese: bool) -> SharedString {
    if detail == format!("`{program}` was not found on Git's PATH.") {
        return crate::i18n::format_for!(
            chinese,
            "`{program}` was not found on Git's PATH.",
            "Git 的 PATH 中未找到 `{program}`。"
        )
        .into();
    }
    if let Some(error) = detail.strip_prefix(&format!("{program} could not be run: ")) {
        return crate::i18n::format_for!(
            chinese,
            "{program} could not be run: {error}",
            "无法运行 {program}：{error}"
        )
        .into();
    }
    let subcommand = match program {
        "git-lfs" => "lfs",
        "git-annex" => "annex",
        _ => return detail.to_owned().into(),
    };
    if detail == format!("Git cannot run `git {subcommand}`.") {
        return crate::i18n::format_for!(
            chinese,
            "Git cannot run `git {subcommand}`.",
            "Git 无法运行 `git {subcommand}`。"
        )
        .into();
    }
    detail.to_owned().into()
}

/// Font family names are data; only the built-in system-font token has prose.
pub(super) fn font_label(family: &str) -> SharedString {
    if family == crate::font_preferences::UI_SYSTEM_FONT_FAMILY {
        return crate::i18n::tr("System Default").into();
    }
    crate::font_preferences::display_label(family).into()
}

pub(super) fn editor_summary(
    setting: Option<&gitcomet_state::session::ExternalCodeEditorSetting>,
) -> SharedString {
    use gitcomet_state::session::ExternalCodeEditorSetting;
    match setting {
        None => crate::i18n::tr("None").into(),
        Some(ExternalCodeEditorSetting::Custom { executable, .. })
            if executable.as_os_str().is_empty() =>
        {
            crate::i18n::tr("Custom").into()
        }
        Some(ExternalCodeEditorSetting::Custom { executable, .. }) => {
            crate::i18n::format!("Custom: {}", "自定义：{}", executable.display()).into()
        }
        Some(_) => editor_name(crate::external_editor::label_for_setting(setting)),
    }
}

fn editor_name(label: String) -> SharedString {
    if let Some(name) = label.strip_suffix(" (missing)") {
        return crate::i18n::format!("{name} (missing)", "{name}（未找到）").into();
    }
    label.into()
}

pub(super) fn editor_option(
    option: &crate::external_editor::ExternalEditorOption,
) -> (SharedString, Option<SharedString>) {
    use crate::external_editor::ExternalEditorOptionKind;
    if matches!(option.kind, ExternalEditorOptionKind::Detected(_)) {
        let detail = option.detail.as_ref().map(|raw| {
            if let Some(path) = raw.strip_prefix("Missing: ") {
                crate::i18n::format!("Missing: {path}", "未找到：{path}").into()
            } else if let Some(path) = raw.strip_prefix("Saved: ") {
                crate::i18n::format!("Saved: {path}", "已保存：{path}").into()
            } else {
                raw.clone().into()
            }
        });
        return (editor_name(option.label.clone()), detail);
    }
    (
        crate::i18n::shared(option.label.clone().into()),
        option
            .detail
            .clone()
            .map(Into::into)
            .map(crate::i18n::shared),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_probe_failures_translate_and_unknown_tool_output_stays_verbatim() {
        assert_eq!(
            probe_detail_for_language("Git cannot run `git annex`.", "git-annex", true).as_ref(),
            "Git 无法运行 `git annex`。"
        );
        assert_eq!(
            probe_detail_for_language("`gpg` was not found on Git's PATH.", "gpg", true).as_ref(),
            "Git 的 PATH 中未找到 `gpg`。"
        );
        for chinese in [true, false] {
            assert_eq!(
                probe_detail_for_language("fatal: 原始工具输出", "git-annex", chinese).as_ref(),
                "fatal: 原始工具输出"
            );
        }
        assert_eq!(
            probe_detail_for_language("Git cannot run `git annex`.", "git-annex", false).as_ref(),
            "Git cannot run `git annex`."
        );
        let program = "D:/Custom 工具/Automatic.exe";
        let error = "Access denied (os error 5)\n原始错误🙂";
        let detail = format!("{program} could not be run: {error}");
        assert_eq!(
            probe_detail_for_language(&detail, program, true).as_ref(),
            format!("无法运行 {program}：{error}")
        );
        assert_eq!(
            probe_detail_for_language(&detail, program, false).as_ref(),
            detail
        );
    }

    #[test]
    fn settings_search_accepts_chinese_and_keeps_english_queries() {
        use super::super::SettingsCategory as Category;
        for (category, chinese, english) in [
            (Category::Appearance, "回退字体", "fallback fonts"),
            (Category::SecurityPrivacy, "隐私", "privacy"),
            (Category::Remotes, "自动获取", "auto fetch"),
            (Category::ChangeTracking, "撤销暂存", "unstage"),
            (Category::Workspaces, "工作空间", "workspaces"),
            (Category::GitExecutable, "可执行文件", "executable"),
        ] {
            assert!(category.matches_query(chinese), "{chinese}");
            assert!(category.matches_query(english), "{english}");
        }
        assert!(!Category::Links.matches_query("撤销暂存"));
        assert!(!Category::Terminal.matches_query("回退字体"));
    }

    #[test]
    fn real_font_family_names_matching_ui_prose_remain_verbatim() {
        for name in ["Automatic", "Custom", "System Default", "中文字体🙂"] {
            assert_eq!(font_label(name).as_ref(), name);
        }
        assert_eq!(
            font_label(crate::font_preferences::UI_SYSTEM_FONT_FAMILY).as_ref(),
            crate::i18n::tr("System Default")
        );
    }

    #[test]
    fn editor_names_and_paths_are_data_while_builtin_choices_are_localized() {
        use crate::external_editor::{ExternalEditorOption, ExternalEditorOptionKind};
        let path = std::path::PathBuf::from("D:/中文 目录/Custom");
        let option = ExternalEditorOption {
            id: "test".into(),
            label: "Automatic".into(),
            detail: Some(path.display().to_string()),
            missing: false,
            kind: ExternalEditorOptionKind::Detected(
                gitcomet_state::session::ExternalCodeEditorSetting::Detected {
                    id: "code".into(),
                    path: path.clone(),
                },
            ),
        };
        let (name, detail) = editor_option(&option);
        assert_eq!(name.as_ref(), "Automatic");
        assert_eq!(detail.unwrap().as_ref(), path.to_string_lossy());
        let custom = ExternalEditorOption {
            kind: ExternalEditorOptionKind::Custom,
            label: "Custom...".into(),
            detail: Some("Use a custom command or executable path".into()),
            ..option
        };
        assert_eq!(
            editor_option(&custom).0.as_ref(),
            crate::i18n::tr("Custom...")
        );
    }
}
