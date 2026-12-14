/// Keep raw paths and diagnostics intact in the tooltip, with a readable
/// explanation for the most common admission failures in the row itself.
pub(super) fn blocked_summary(reason: &str) -> String {
    let summary = if reason.starts_with("Independent working directory is already used") {
        crate::i18n::format!(
            "The independent directory is used by another workspace",
            "独立副本目录已由其他工作空间使用"
        )
    } else if reason.contains("linked worktrees share local refs") {
        crate::i18n::format!(
            "Linked directories share local branches and cannot be imported as independent copies",
            "关联工作目录会共用本地分支，不能作为独立副本导入"
        )
    } else if reason.contains("same workspace identity")
        || reason.contains("workspace identity has conflicting")
    {
        crate::i18n::format!(
            "Conflicting configurations use the same workspace identity",
            "存在身份相同但配置不同的工作空间，请先处理冲突"
        )
    } else if reason.starts_with("A workspace contains a duplicate project") {
        crate::i18n::format!(
            "A project identity or working directory is repeated",
            "项目标识或工作目录重复"
        )
    } else if reason.contains("Git metadata could not be inspected") {
        crate::i18n::format!(
            "Project Git metadata could not be checked",
            "无法检查项目的 Git 配置，请核对目录权限"
        )
    } else {
        crate::i18n::format!(
            "Check the workspace manifest and project directories",
            "请检查工作空间清单与项目目录，详细原因见提示"
        )
    };
    crate::i18n::format!("Unavailable: {summary}", "不兼容：{summary}")
}
