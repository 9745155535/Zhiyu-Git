//! Application-owned revert instructions; never translate file or branch names.
pub(super) fn lookup(english: &str) -> Option<&'static str> {
    Some(match english {
        "Revert selected changes" => "回退所选更改",
        "Finished" => "已完成",
        "Keep staging" => "保留暂存内容",
        "Revert was not applied." => "未执行回退。",
        "Save the selected files and wait for file operations to finish before continuing." => {
            "请先保存所选文件，并等待文件操作完成后再继续。"
        }
        "The project repository directory changed. Review the revert again." => {
            "项目的 Git 目录已变化，请重新检查回退范围。"
        }
        "Include selected staging" => "包含所选暂存更改",
        "Reverts only the listed files' uncommitted changes. Commit history is preserved." => {
            "仅回退下列文件的未提交更改，保留提交历史。"
        }
        "Keep staging; restore working files from the staging area" => {
            "保留暂存内容，工作文件恢复到暂存区版本"
        }
        "Include selected staged changes; restore files from HEAD" => {
            "包含所选暂存更改，恢复到当前提交版本"
        }
        "Move listed new files to Trash (otherwise keep them)" => {
            "将列表中的新文件移入回收站（不选则保留）"
        }
        "Files can be recovered through Undo. Including staging changes the selected index entries; file Undo does not restore staging. Closing this dialog cancels unfinished work." => {
            "文件可通过“撤销文件操作”恢复。包含暂存更改会改变所选路径的暂存区，文件撤销不恢复暂存状态。关闭此窗口会取消未完成的操作。"
        }
        "Revert listed changes" => "确认回退列表中的更改",
        "Reverting…" => "正在回退…",
        "Checking selected files…" => "正在检查所选文件…",
        "Restore working file" => "恢复工作文件",
        "New staged file: requires Trash confirmation" => "已暂存的新文件：需要确认移入回收站",
        "New file: move to Trash" => "新文件：移入回收站",
        "New file: keep" => "新文件：保留",
        "Restore selected staging; working file already matches" => {
            "恢复此路径的暂存状态；工作文件已一致"
        }
        "Already matches; no file changes" => "版本已一致，不改动工作文件",
        "Save or close unsaved edits in the selected files before reverting." => {
            "请先保存或关闭所选文件中尚未保存的编辑，再回退更改。"
        }
        "Reverted selected changes." => "已回退所选更改。",
        "Revert stopped; this operation's files were restored." => {
            "回退已停止，本次操作的文件已恢复。"
        }
        "Revert failed; inspect the selected files." => "回退失败，请检查所选文件。",
        "Revert cancelled." => "回退已取消。",
        "The selected files or project changed. Refresh and select them again." => {
            "所选文件或项目已变化，请刷新后重新选择。"
        }
        "Selected paths refer to the same file. Revert them separately." => {
            "所选路径指向同一个文件，请分别回退。"
        }
        "Project directory is unavailable." => "项目目录不可用。",
        "A selected path enters another project. Use that project's own file list." => {
            "所选路径进入了另一个项目，请在那个项目的文件列表中操作。"
        }
        "Revert accepts individual files, not directories or nested projects." => {
            "请选择具体文件回退，目录和嵌套项目需先展开。"
        }
        "The branch or staging area changed. Review the revert again." => {
            "分支或暂存内容已变化，请重新检查回退范围。"
        }
        "The project directory changed. Review the revert again." => {
            "项目目录已变化，请重新检查回退范围。"
        }
        "A selected file changed after review. Refresh before reverting." => {
            "所选文件在确认后又有变化，请刷新后再回退。"
        }
        "Prepared file is unavailable." => "准备恢复的文件不可用，请重新检查。",
        "File is outside the project." => "文件不在此项目目录内。",
        "A file's parent directory changed." => "文件的上级目录已变化。",
        "A selected file changed after review." => "所选文件在确认后又有变化。",
        "A selected file was not reverted." => "部分所选文件未能回退。",
        "Restoring these selected staged additions requires explicit confirmation to move their files to Trash." => {
            "恢复所选的已暂存新文件，需要先明确确认将文件移入回收站。"
        }
        "Project was closed or replaced. Review the revert again." => {
            "项目已关闭或被替换，请重新检查回退范围。"
        }
        "Another file operation is in progress. Try again when it finishes." => {
            "正在执行其他文件操作，请完成后重试。"
        }
        "Branch or HEAD changed. Review the revert again." => {
            "分支或当前提交已变化，请重新检查回退范围。"
        }
        "Staged content changed. Review the revert again." => {
            "暂存内容已变化，请重新检查回退范围。"
        }
        "Resolve this file's conflicts before reverting it." => {
            "请先解决此文件的冲突，再回退更改。"
        }
        "Open the nested project to revert its files." => "请打开嵌套项目，回退其自己的文件。",
        "Expand the sparse index before reverting workspace files." => {
            "请先展开稀疏暂存区，再回退工作空间文件。"
        }
        "Revert preparation changed unselected staged content." => {
            "准备过程影响了未选中的暂存内容，已停止回退。"
        }
        "The Git index must be a regular file before reverting." => {
            "暂存区文件异常，请检查仓库后再回退。"
        }
        "This revert was already published." => "本次回退已经执行。",
        "Prepared revert content changed. Review the files again." => {
            "准备恢复的内容已变化，请重新检查文件。"
        }
        _ => return None,
    })
}
