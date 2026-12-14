//! Built-in prompts and search fields; user data is never translated.
pub(super) fn lookup(english: &str) -> Option<&'static str> {
    Some(match english {
        "Search commands…" => "搜索命令…",
        "Native folder picker unavailable. Enter a repository path manually." => {
            "系统文件夹选择器不可用，请手动输入项目路径。"
        }
        "Paste a commit SHA, or type a branch, tag, or revision…" => {
            "粘贴提交 SHA，或输入分支、标签或版本…"
        }
        "Search recent files or type a path…" => "搜索最近文件或输入路径…",
        "Get Pro!" => "升级专业版",
        "FREE" => "免费",
        "Switch worktree" => "切换工作目录",
        "Detached HEAD" => "分离 HEAD",
        "No remotes configured" => "尚未配置远程仓库",
        "Branch is used in another directory" => "分支正在其他目录使用",
        "Choose another branch or explicitly open that directory. This project stays in its current directory." => {
            "请选择其他分支，或明确打开提示中的目录。当前项目仍使用原来的目录。"
        }
        "Enter commit message" => "输入提交说明",
        "Filter files" => "筛选文件",
        "Filter commits" => "筛选提交",
        "Filter reflog entries" => "筛选引用日志记录",
        "Search files" => "搜索文件",
        "Search branches" => "搜索分支",
        "Find commits" => "查找提交",
        "Resolve file contents…" => "编辑冲突解决内容…",
        "Search diff" => "搜索差异",
        "This file contains binary or non-UTF8 data and cannot be merged as text." => {
            "此文件包含二进制或非 UTF-8 数据，无法按文本合并。"
        }
        "This file was deleted on both the local and remote branches. Accept the deletion to resolve the conflict." => {
            "本地和远程分支均已删除此文件，接受删除即可解决冲突。"
        }
        "The keep side is unavailable in conflict stages; only deletion can be applied." => {
            "冲突记录中没有可保留的文件版本，目前只能接受删除。"
        }
        "Search actions or keys…" => "搜索操作或快捷键…",
        "Clear the message and save to keep the original commit message." => {
            "清空说明后保存，可保留原提交说明。"
        }
        "Force reuses an existing local submodule git dir or bypasses Git's normal collision refusal." => {
            "强制操作会重用已有的本地子模块 Git 目录，或跳过 Git 的常规重名检查。"
        }
        "Annotation message (optional)" => "附注说明（可选）",
        "Stash message" => "储藏说明",
        "Defaults to the folder name" => "默认使用文件夹名称",
        "Commit subject" => "提交标题",
        _ => return None,
    })
}
