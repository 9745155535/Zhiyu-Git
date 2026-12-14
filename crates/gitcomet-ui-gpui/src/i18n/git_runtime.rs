//! Translate the runtime probe's own wrapper, preserving paths and tool output.
use gitcomet_core::process::{GitExecutablePreference, GitRuntimeState};

pub(crate) fn unavailable_detail(runtime: &GitRuntimeState) -> Option<String> {
    for_language(runtime, super::is_chinese())
}

fn for_language(runtime: &GitRuntimeState, chinese: bool) -> Option<String> {
    let detail = runtime.unavailable_detail()?;
    if !chinese {
        return Some(detail.to_owned());
    }
    let label = runtime.preference.display_label();
    if matches!(&runtime.preference, GitExecutablePreference::Custom(path) if path.as_os_str().is_empty())
        && detail
            == "Custom Git executable is not configured. Choose an executable or switch back to System PATH."
    {
        return Some("未配置自定义 Git 程序。请选择可执行文件，或改用系统 PATH。".into());
    }
    if detail == format!("Git executable at {label} returned no version text.") {
        return Some(format!("{label} 中的 Git 程序未返回版本信息。"));
    }
    if let Some(output) = detail.strip_prefix(&format!("Git executable at {label} failed: ")) {
        return Some(format!("{label} 中的 Git 程序执行失败：{output}"));
    }
    if let Some(status) = detail
        .strip_prefix(&format!("Git executable at {label} exited with "))
        .and_then(|value| value.strip_suffix('.'))
    {
        return Some(format!("{label} 中的 Git 程序已退出，状态为 {status}。"));
    }
    match &runtime.preference {
        GitExecutablePreference::SystemPath => {
            if let Some(error) =
                detail.strip_prefix("Git executable was not found in System PATH: ")
            {
                return Some(format!("系统 PATH 中未找到可用的 Git 程序：{error}"));
            }
        }
        GitExecutablePreference::Custom(_) => {
            if let Some(error) = detail.strip_prefix(&format!(
                "Configured Git executable at {label} is unavailable: "
            )) {
                return Some(format!("配置的 Git 程序 {label} 不可用：{error}"));
            }
        }
    }
    Some(detail.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitcomet_core::process::GitExecutableAvailability;

    #[test]
    fn probe_wrappers_preserve_paths_output_english_and_unknown_scope() {
        let preference = GitExecutablePreference::Custom("D:/中文 目录/Custom/git.exe".into());
        let label = preference.display_label();
        let raw = "fatal: raw Git output · 未知错误";
        let detail = format!("Git executable at {label} failed: {raw}");
        let mut runtime = GitRuntimeState {
            preference,
            availability: GitExecutableAvailability::Unavailable {
                detail: detail.clone(),
            },
        };
        let translated = for_language(&runtime, true).unwrap();
        assert!(translated.contains(&label) && translated.ends_with(raw));
        assert!(translated.contains("执行失败"));
        assert_eq!(for_language(&runtime, false), Some(detail));
        for unknown in [
            raw.to_owned(),
            "Git executable at a different path failed: raw output".into(),
        ] {
            runtime.availability = GitExecutableAvailability::Unavailable {
                detail: unknown.clone(),
            };
            assert_eq!(for_language(&runtime, true), Some(unknown));
        }
    }
}
