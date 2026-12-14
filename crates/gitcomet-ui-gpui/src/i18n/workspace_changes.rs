//! Application-owned staging prose, never raw Git output or paths.
fn partial_lookup(english: &str) -> Option<&'static str> {
    Some(match english {
        "The comparison changed. Try again on the current diff." => {
            "比较内容已变化，请在当前比较中重试。"
        }
        "This selection has no applicable changed lines." => "所选范围没有可操作的更改行。",
        "This operation is not available for the selected comparison." => "当前比较不支持此操作。",
        "The patch is not valid UTF-8." => "补丁不是有效的 UTF-8 内容。",
        "The Git path is not valid UTF-8." => "Git 文件路径不是有效的 UTF-8 编码。",
        "This comparison only supports staging or unstaging reviewed lines." => {
            "此比较仅支持暂存或撤销暂存已检查的行。"
        }
        "Wait for the current workspace operation, then try the diff again." => {
            "请等待工作空间当前操作完成后，再操作此比较。"
        }
        "Updating staged lines…" => "正在更新暂存内容…",
        "Updated staged lines; working files kept." => "已更新暂存内容，工作文件保留。",
        "Another write is in progress. Try the current diff again when it finishes." => {
            "正在执行其他写入操作，请完成后在当前比较中重试。"
        }
        "A filesystem operation is in progress. Try the current diff again when it finishes." => {
            "正在处理文件，请完成后在当前比较中重试。"
        }
        "Partial staging requires this project's working directory." => {
            "部分暂存必须作用于当前项目的工作目录。"
        }
        "Branch or HEAD changed. Open the file's current diff again." => {
            "分支或当前提交已变化，请重新打开此文件的比较。"
        }
        "The patch does not belong to this comparison's file." => {
            "补丁与当前比较文件不一致，已取消操作。"
        }
        _ => return None,
    })
}

pub(super) fn lookup(english: &str) -> Option<&'static str> {
    if let Some(translation) = partial_lookup(english) {
        return Some(translation);
    }
    Some(match english {
        "Staged content" => "已暂存内容",
        "Some projects are unavailable" => "部分项目暂存内容尚未读取",
        "Commit all staged content" => "提交全部已暂存内容",
        "Commits all staged content in the listed projects. Unstaged edits stay in the working directory; checkboxes do not apply." => {
            "提交列表中各项目的全部已暂存内容；未暂存修改保留，文件勾选不参与此模式。"
        }
        "Commit checkboxes apply only in selected-files mode." => {
            "文件勾选仅用于“已勾选文件”模式。"
        }
        "Stage files and enter a commit message first" => "请先暂存文件并填写提交说明。",
        "Finish the current Git operation before a workspace staged commit" => {
            "请先完成正在进行的合并、变基等 Git 操作，再从工作空间提交暂存内容。"
        }
        "Branch or HEAD changed. Refresh and review staged content again" => {
            "当前分支或提交已变化，请刷新并重新检查暂存内容。"
        }
        "Staged content changed. Refresh and review it before committing" => {
            "暂存内容已变化，请刷新并重新检查后再提交。"
        }
        "Migration required" => "需要迁移",
        "A workspace remote URL is invalid" => "远程仓库地址无效，已停止准备副本。",
        "A workspace remote URL must fit on one line" => {
            "远程仓库地址不能包含换行，已停止准备副本。"
        }
        "A workspace remote path is not valid UTF-8"
        | "A workspace remote URL is not valid UTF-8" => {
            "远程仓库地址的字符编码不受支持，已停止准备副本。"
        }
        "The workspace remote destination changed while preparing its configuration" => {
            "副本中的远程仓库目标与来源不一致，已停止登记，请检查远程地址重写配置。"
        }
        "A workspace project must have a working directory" => "工作空间项目需要可用的工作目录。",
        "Check folder access and the requested branch name." => {
            "请检查目录访问权限和指定的分支名称。"
        }
        "Enter a valid local branch name" => "请输入有效的本地分支名",
        "Migration must preserve the current branch and local changes. Switch branches after migration" => {
            "迁移必须保留当前分支和本地改动，请在迁移成功后再切换分支。"
        }
        "Finish the current Git operation before copying this project. The original files have been kept" => {
            "请先完成正在进行的 Git 操作，再复制此项目。原文件已保留。"
        }
        "Expand the sparse checkout before copying this project. The original files have been kept" => {
            "请先展开稀疏检出，再复制此项目。原文件已保留。"
        }
        "This project contains submodules. Copying their local state is not supported yet; the original files have been kept" => {
            "此项目包含子模块，暂不支持复制其本地状态。原文件已保留。"
        }
        "Resolve index conflicts before copying this project. The original files have been kept" => {
            "请先解决暂存区冲突，再复制此项目。原文件已保留。"
        }
        "Copying linked files or nested repositories is not supported yet. The original files have been kept" => {
            "暂不支持复制链接文件或嵌套仓库。原文件已保留。"
        }
        "The source changed while copying. Its original files are intact; refresh and try again" => {
            "复制期间来源目录发生变化，原文件完整保留。请刷新后重试。"
        }
        "Independent workspace directories must be outside the source repository" => {
            "工作空间的独立目录必须位于来源仓库之外。"
        }
        "Workspace destination resolves outside its managed directory" => {
            "工作目录实际指向了管理目录之外，已停止准备。"
        }
        "Workspace destination already exists" => "目标工作目录已经存在，请重新准备副本。",
        "Workspace destination must be a new absolute directory" => {
            "目标工作目录必须是尚不存在的绝对路径。"
        }
        "Workspace destination must be outside the source repository and its Git metadata" => {
            "目标工作目录必须位于来源仓库及其 Git 数据目录之外。"
        }
        "The prepared project still shares Git storage with another repository" => {
            "准备的副本仍与其他仓库共享 Git 数据，已停止登记。"
        }
        "A project file path escapes its working directory" => {
            "项目文件路径超出了工作目录，已停止复制。"
        }
        "A project path contains a linked or non-directory parent" => {
            "项目路径的上级包含链接或非目录项目，已停止复制。"
        }
        "Git metadata is not a regular local file" => "Git 数据文件不是普通本地文件，已停止复制。",
        "Current branch keeps local changes; another branch starts from committed content. The source is kept." => {
            "当前分支会保留本地改动；其他分支从已提交内容创建。来源目录始终保留。"
        }
        "Save project files and finish running tasks before migration. The original directory is kept." => {
            "请先保存项目文件并结束正在运行的任务，再迁移。原目录会完整保留。"
        }
        "Project tasks or unsaved files changed during migration. The prepared copy is kept for review; the original project is still selected." => {
            "迁移期间出现未保存文件或新任务。已保留副本供检查，当前项目仍使用原目录。"
        }
        "Migrate this project in workspace management before opening it. The original directory is kept." => {
            "请先在工作空间管理中迁移此项目，原目录会完整保留。"
        }
        "Workspace storage is unavailable. The source directory was not opened." => {
            "工作空间存储目录不可用，未打开来源目录。"
        }
        "Preparing independent project files…" => "正在准备项目的独立副本…",
        "Could not prepare independent project files. The source directory is unchanged." => {
            "无法准备项目的独立副本，来源目录未被改动。"
        }
        "Working directory" => "工作目录",
        "Source directory" => "来源目录",
        "Current branch (keep local changes)" => "留空使用当前分支并保留本地改动",
        "Migration copies the current branch, staged and unstaged changes, untracked files and stash. Ignored files remain in the original directory. The original directory is kept." => {
            "迁移会复制当前分支、已暂存及未暂存改动、未跟踪文件和贮藏记录。被忽略的文件留在原目录，原目录完整保留。"
        }
        "Staged + unstaged" => "已暂存 + 未暂存",
        "Show staged diff" => "查看已暂存差异",
        "Show unstaged diff" => "查看未暂存差异",
        "Stage selected files" => "暂存所选文件",
        "Unstage selected files" => "撤销所选文件暂存",
        "Staged selected files" => "已暂存所选文件",
        "Unstaged selected files; working files kept" => "已撤销所选文件暂存，工作文件已保留",
        "Project left this workspace; staging operation skipped." => {
            "项目已离开此工作空间，已跳过暂存操作。"
        }
        "Select files before changing the staging area" => "请先选择需要暂存或撤销暂存的文件",
        "Repository was closed before the staging operation started" => "暂存操作开始前项目已关闭",
        "Branch or HEAD changed. Refresh before changing the staging area" => {
            "分支或 HEAD 已变化，请刷新后再暂存或撤销暂存"
        }
        "Resolve conflicts before changing this file's staging state" => {
            "请先解决冲突，再更改此文件的暂存状态"
        }
        "Expand folders to individual files before changing the staging area" => {
            "请先展开目录并选择文件，再暂存或撤销暂存"
        }
        _ => return None,
    })
}
