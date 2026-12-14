pub(super) fn lookup(english: &str) -> Option<&'static str> {
    Some(match english {
        "Branch filter" => "分支筛选",
        "Current branch" => "当前分支",
        "Current" => "当前",
        "Remote branches" => "远程分支",
        "Search branch names" => "搜索分支名称",
        "Selected branches" => "选定分支",
        "Actual current branch" => "实际当前分支",
        "Filtering changes only the displayed history; it does not switch project branches." => {
            "筛选只改变日志显示，不会切换项目的实际分支。"
        }
        "Other selected refs" => "其他已选引用",
        "Some branches could not be read. Refresh the project and reopen this filter." => {
            "部分分支读取失败，请刷新项目后重新打开筛选。"
        }
        "Branch lists are loading; available entries appear below." => {
            "正在读取分支，下方先显示已有结果。"
        }
        "No matching branches" => "没有匹配的分支",
        "Apply filter" => "应用筛选",
        "Reset to current branch" => "恢复当前分支",
        _ => return None,
    })
}
