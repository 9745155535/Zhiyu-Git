use gitcomet_core::identity::{HistoryRefPreset, ProductIdentity};

pub(super) fn text(preset: &HistoryRefPreset) -> (&'static str, &'static str) {
    text_for_language(preset, crate::i18n::is_chinese())
}

fn text_for_language(preset: &HistoryRefPreset, chinese: bool) -> (&'static str, &'static str) {
    let known = ProductIdentity::gitcomet()
        .history_ref_presets()
        .iter()
        .any(|entry| {
            entry.id == preset.id
                && entry.label == preset.label
                && entry.description == preset.description
                && entry.prefixes == preset.prefixes
        });
    if !chinese || !known {
        return (preset.label, preset.description);
    }
    match preset.id {
        "t3-code" => (
            "T3 Code 检查点",
            "T3 Code 在每轮助手操作后保存的工作文件快照。\n每个快照都是独立提交，新增快照会触发历史索引重建。",
        ),
        "claude-code" => (
            "Claude Code 检查点",
            "Claude Code 遇到速率限制时保存的工作进度提交。\n这些是助手的临时状态，新增记录会触发历史索引重建。",
        ),
        _ if preset.label.ends_with(" Pro review refs") => (
            "专业版审查引用",
            "专业版在打开仓库时获取的拉取请求与代码审查引用。\n它们用于专业版的审查视图，并非你自己的分支。",
        ),
        "jujutsu" => (
            "Jujutsu 保留提交",
            "Jujutsu 在共用仓库中添加这些引用，防止 Git 清理其提交。\n它们属于 jj 内部状态，包含重写后的更改，会显示为零散的提交端点。",
        ),
        "magit-wip" => (
            "Magit 工作进度快照",
            "Magit 的 wip 模式自动保存的暂存区和工作文件快照。\n每次保存生成一个提交，容易淹没实际开发历史。",
        ),
        "git-prefetch" => (
            "后台预获取（git maintenance）",
            "git maintenance 在后台获取的远程分支副本。\n这些引用与远程跟踪分支重复。",
        ),
        "filter-branch-backups" => (
            "filter-branch 备份",
            "git filter-branch 为每个重写分支保留的备份。\n它们会在重写后的历史旁再次显示旧历史。",
        ),
        "git-notes" => (
            "Git 注释",
            "附在提交上的注释，以独立提交历史保存。\n这些提交只是内部记录，并非代码更改。",
        ),
        "github-pull-requests" => (
            "GitHub 拉取请求",
            "获取到此本地仓库的 GitHub 拉取请求分支与测试合并。\n它们包含所有曾经打开的拉取请求，也包括已关闭的请求；活跃仓库中可能有数千个提交端点。",
        ),
        "gerrit-changes" => (
            "Gerrit 审查更改",
            "获取到此本地仓库的 Gerrit 补丁集，每个补丁集对应一个引用。\n同一待审更改会产生许多内容相近的提交端点。",
        ),
        _ => (preset.label, preset.description),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_preset_has_chinese_prose_and_keeps_its_english_description() {
        for preset in ProductIdentity::gitcomet().history_ref_presets() {
            let (label, description) = text_for_language(preset, true);
            assert_ne!(label, preset.label, "{}", preset.id);
            assert_ne!(description, preset.description, "{}", preset.id);
            assert!(description.contains('\n'));
            assert_eq!(
                text_for_language(preset, false),
                (preset.label, preset.description)
            );
        }
    }

    #[test]
    fn custom_presets_with_builtin_ids_or_labels_remain_data() {
        let mut custom = HistoryRefPreset::T3_CODE;
        custom.description = "自定义说明 Custom description";
        assert_eq!(
            text_for_language(&custom, true),
            (custom.label, custom.description)
        );
        custom = HistoryRefPreset::T3_CODE;
        custom.id = "custom-preset";
        assert_eq!(
            text_for_language(&custom, true),
            (custom.label, custom.description)
        );
    }
}
