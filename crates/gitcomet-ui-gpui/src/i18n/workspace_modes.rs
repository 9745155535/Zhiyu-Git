//! Project usage modes and copy preparation feedback.
pub(super) fn lookup(english: &str) -> Option<&'static str> {
    Some(match english {
        "Add a remote in workspace management before synchronizing this project." => {
            "请先在工作空间管理中为此项目添加远程仓库。"
        }
        "Open a project sync review before pulling or pushing." => {
            "请先打开项目同步检查，再执行拉取或推送。"
        }
        "Remote branch name" => "远程分支名，如 dev（不含远程名）",
        "Choose a remote and branch for this operation." => "请为本次操作选择远程仓库和分支。",
        "Git's default push target needs review. Choose a remote and branch explicitly." => {
            "当前 Git 默认推送配置需要确认，请明确选择远程仓库和分支。"
        }
        "Project membership or destination changed. Cancel and refresh the review." => {
            "项目归属或目标已变更，请取消后刷新检查。"
        }
        "No tracking branch" => "未配置跟踪分支",
        "Current tracking branch" => "当前跟踪分支",
        "Update source" => "拉取来源",
        "Push destination" => "推送目标",
        "Save this destination as the branch's tracking target after success" => {
            "操作成功后，将此目标保存为当前分支的跟踪目标"
        }
        "Applying this target does not run Git. Unchecked tracking keeps the current branch configuration." => {
            "应用目标后还需执行操作；未勾选跟踪时，保留当前分支的跟踪配置。"
        }
        "Apply target" => "应用目标",
        "Set target…" => "设置目标…",
        "Save tracking" => "保存跟踪配置",
        "Update completed, but tracking was not saved." => "更新已完成，但跟踪配置未能保存。",
        "Push completed, but tracking was not saved." => "推送已完成，但跟踪配置未能保存。",
        "Manage remotes…" => "远程仓库…",
        "Manage remotes" => "远程仓库管理",
        "No remotes configured." => "尚未配置远程仓库。",
        "Could not read remote configuration." => "无法读取远程仓库配置。",
        "Remote changes apply only to this project's independent copy." => {
            "配置修改仅对当前项目的独立副本生效。"
        }
        "Remote changes apply to this original directory and every workspace using it." => {
            "配置修改会影响此原目录，以及使用它的所有工作空间。"
        }
        "Uses fetch addresses" => "沿用拉取地址",
        "No address configured" => "未配置地址",
        "Only the first address is edited. Other configured addresses are kept." => {
            "只修改第一个地址，其余已配置地址会保留。"
        }
        "Git pushes to every push address configured for this remote." => {
            "此远程配置了多个推送地址，Git 会向这些地址推送。"
        }
        "Could not load project remotes" => "无法加载项目的远程仓库",
        "The project is still loading. Open its menu again after loading finishes." => {
            "项目仍在加载，请加载完成后重新打开项目菜单。"
        }
        "Fetch addresses" => "拉取地址",
        "Push addresses" => "推送地址",
        "Edit fetch URL" => "修改拉取地址",
        "Edit push URL" => "修改推送地址",
        "Switch project branch" => "切换项目分支",
        "Save project editor changes before changing branches." => {
            "请先保存项目编辑器中的修改，再执行分支操作。"
        }
        "The project changed. Open its menu again." => {
            "项目或工作空间已变更，请重新打开该项目的菜单。"
        }
        "Git is not available. Check Git settings and try again." => {
            "Git 当前不可用，请检查 Git 设置后重试。"
        }
        "The project is still loading. Try its branch menu again after loading finishes." => {
            "项目仍在加载，请稍后重新打开该项目的分支菜单。"
        }
        "Could not load project branches" => "无法加载项目分支",
        "A bare repository has no working directory for switching branches." => {
            "裸仓库没有工作目录，无法切换检出分支。"
        }
        "Current branch (committed content only)" => "留空使用当前分支的已提交版本",
        "Create a clean checkout of the local branch. Staged, unstaged and untracked files and stash stay in the source directory. No network access is needed." => {
            "从本地分支的已提交版本创建干净副本，无需联网。已暂存、未暂存、未跟踪文件和贮藏记录均保留在来源目录，不带入副本。"
        }
        "Use committed content of the local branch; leave local changes in the source directory." => {
            "仅使用本地分支的已提交版本，本地改动留在来源目录。"
        }
        "Independent copies start from local committed content. Source changes are kept in the source directory; no network access is needed." => {
            "独立副本使用本地已提交版本，无需联网；未提交改动留在来源目录。"
        }
        "The new project checkout is not clean. Its directory has been kept for inspection" => {
            "新副本的工作区未达到干净状态，已保留目录，请检查后重试。"
        }
        "This project copy belongs to another workspace. Add its source directory or create a new copy." => {
            "此独立副本属于另一个工作空间。请添加它的来源目录，或创建新的项目副本。"
        }
        "Some project directories could not be opened. Review their usage mode in workspace management." => {
            "部分项目目录未能打开，请到工作空间管理检查使用模式。"
        }

        "Use the selected original directories directly. Shared directories share branch and file changes." => {
            "直接使用所选原目录；共用目录会共享分支与文件改动。"
        }
        "Click to switch between the original directory and an independent copy." => {
            "点击可切换：直接使用原目录，或创建独立副本。"
        }
        "New working directory" => "新工作目录",
        "automatic project folder" => "自动生成的项目目录",

        "Use source directory…" => "改用来源目录…",
        "Switch this project to its source directory. The independent copy and its local changes are kept on disk. Review the directory before applying." => {
            "将此项目改为操作来源目录。现有独立副本及其中的本地改动会保留在磁盘，请核对目录后应用。"
        }

        "Use original directory" => "使用原目录",
        "Independent copy" => "独立副本",
        "Create project copy" => "创建项目副本",
        "Create project copies" | "Create project copies…" => "批量创建项目副本…",
        "Create copies for selected projects" => "为所选项目创建副本",
        "Project copy created" => "副本已创建",
        "Added original directory" => "已添加原目录",
        "Could not add the original directory. Check folder access and Git settings." => {
            "无法添加原目录，请检查访问权限和 Git 设置。"
        }
        "Copy current branch and local changes; keep the original directory." => {
            "沿用当前分支并复制本地改动，保留原目录。"
        }
        "Edits and branch changes affect this original directory and every workspace sharing it." => {
            "直接修改原目录；共用此目录的工作空间会共享分支与文件改动。"
        }
        "Shared original directory: branch and file changes affect every workspace using it." => {
            "共用原目录：分支和文件改动会影响所有使用此目录的工作空间。"
        }
        "Project-copy storage is unavailable." => "项目副本存储目录不可用。",
        "Copy preparation failed. The partial directory is kept for inspection." => {
            "副本准备失败，已保留生成的目录，请检查后再试。"
        }
        "Copy was not created. The original project can still be used." => {
            "尚未生成副本，仍可直接使用原项目。"
        }
        "The earlier attempt did not record its cause. Retry with this version to get a detailed result." => {
            "旧版本未记录具体原因，可使用此版本重试并查看详细结果。"
        }
        "Verify project copy" => "验证项目副本",
        "Save project copy" => "保存副本记录",
        "Retry failed copies…" => "重试失败的副本…",
        "Finish the current Git operation before switching branches" => {
            "请先完成当前合并、变基等 Git 操作，再切换分支。"
        }

        _ => return None,
    })
}
