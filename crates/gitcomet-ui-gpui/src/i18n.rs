//! Presentation text only. Repository paths, Git output and user text never
//! pass through this catalog. English is the fallback for missing entries.

use std::{
    collections::HashMap,
    sync::{LazyLock, OnceLock},
};

pub(crate) mod file_actions;
pub(crate) mod git_menus;
pub(crate) mod git_runtime;
mod history_filter;
mod prompts;
pub(crate) mod settings;
pub(crate) mod utility_menus;
mod workspace_changes;
mod workspace_modes;
mod workspace_revert;

static CHINESE: OnceLock<bool> = OnceLock::new();

pub fn language_setting(language: Option<&str>) -> String {
    if language == Some("en") {
        "en"
    } else {
        "zh-CN"
    }
    .to_owned()
}

/// Language changes apply on the next process launch, consistently in all windows.
pub fn initialize(language: Option<&str>) {
    CHINESE.get_or_init(|| language != Some("en"));
}

pub fn is_chinese() -> bool {
    CHINESE.get().copied().unwrap_or(true)
}

pub fn tr(english: &'static str) -> &'static str {
    translate(is_chinese(), english)
}

pub fn translate(chinese: bool, english: &'static str) -> &'static str {
    if chinese {
        lookup(english).unwrap_or(english)
    } else {
        english
    }
}

/// Only call for application-owned prose; names, paths and provider text stay raw.
pub(crate) fn shared(english: gpui::SharedString) -> gpui::SharedString {
    if is_chinese()
        && let Some(translated) = lookup(english.as_ref())
    {
        return translated.into();
    }
    english
}

fn lookup(english: &str) -> Option<&'static str> {
    CATALOG
        .get(english)
        .copied()
        .or_else(|| settings::lookup(english))
        .or_else(|| workspace_changes::lookup(english))
        .or_else(|| workspace_modes::lookup(english))
        .or_else(|| workspace_revert::lookup(english))
        .or_else(|| history_filter::lookup(english))
        .or_else(|| prompts::lookup(english))
        .or_else(|| file_actions::lookup(english))
        .or_else(|| utility_menus::lookup(english))
}

macro_rules! localized_format_for {
    ($chinese:expr, $english:literal, $translation:literal $(, $($args:tt)*)?) => {{
        if $chinese { std::format!($translation $(, $($args)*)?) }
        else { std::format!($english $(, $($args)*)?) }
    }};
}
pub(crate) use localized_format_for as format_for;

macro_rules! localized_format {
    ($english:literal, $translation:literal $(, $($args:tt)*)?) => {
        $crate::i18n::format_for!($crate::i18n::is_chinese(), $english, $translation $(, $($args)*)?)
    };
}
pub(crate) use localized_format as format;

static CATALOG: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    CHINESE_LABELS
        .iter()
        .flat_map(|(aliases, value)| aliases.iter().map(move |alias| (*alias, *value)))
        .collect()
});

const CHINESE_LABELS: &[(&[&str], &str)] = &[
    (&["Keymap"], "快捷键方案"),
    (&["Could not save preferences"], "无法保存设置"),
    (&["Find actions"], "查找操作"),
    (
        &["Outside text inputs, terminals and dialogs"],
        "在文本输入框、终端和对话框之外使用",
    ),
    (&["Show diff in workspace tree"], "查看工作空间文件差异"),
    (
        &["Focus a changed file in the workspace tree first"],
        "先在工作空间树中定位到已更改的文件",
    ),
    (&["Original"], "原版"),
    (&["IDEA (Windows)"], "IDEA（Windows）"),
    (
        &["Restart to apply the keymap change."],
        "重启后应用快捷键方案。",
    ),
    (&["Show diff"], "查看差异"),
    (&["Copy relative path"], "复制相对路径"),
    (&["Copy absolute path"], "复制完整路径"),
    (&["Select folder files"], "勾选此目录及子目录的文件"),
    (&["Update project name"], "更新项目名称"),
    (&["Apply selected projects"], "应用所选项目"),
    (
        &["Review imported names. Only selected projects will be updated."],
        "确认导入名称后应用，仅更新已勾选的项目。",
    ),
    (&["Updated project name"], "已更新项目名称"),
    (&["Current name"], "当前名称"),
    (
        &[
            "Multiple projects use this source. The import does not identify a unique project, so their names were kept.",
        ],
        "同一来源对应多个项目，导入配置无法确定唯一目标，已保留原名称。",
    ),
    (
        &["The project changed after the preview. Import it again to review its current name."],
        "项目已在预览后发生变化，请重新导入并确认当前名称。",
    ),
    (
        &[
            "Workspace configuration must be saved before preparing project files. Check configuration folder write access, then retry.",
        ],
        "工作空间配置尚未保存，暂未创建项目文件。请检查配置目录的写入权限后重试。",
    ),
    (
        &[
            "Workspace configuration is not saved. Check configuration folder write access and retry.",
        ],
        "工作空间配置保存失败，请检查配置目录的写入权限后重试。",
    ),
    (&["Retry save"], "重试保存"),
    (&["Saving…"], "正在保存…"),
    (&["Copy details"], "复制详情"),
    (&["Workspace management"], "工作空间管理"),
    (
        &["Each workspace keeps its own projects and branches."],
        "每个空间独立保存项目和分支组合。",
    ),
    (
        &["Organize your projects and keep a branch combination for each task."],
        "保存项目清单与各项目的分支配置。",
    ),
    (&["Add your first project"], "添加第一个项目"),
    (&["A workspace for each task"], "创建工作空间"),
    (
        &["Add Git projects from any folders, or scan a parent folder to select several at once."],
        "可添加任意目录中的 Git 项目，也可扫描父目录后批量勾选。",
    ),
    (
        &["Create a named workspace on the left, then add the projects you need."],
        "在左侧创建并命名工作空间，再添加这项任务需要的项目。",
    ),
    (&["Projects to add"], "待加入项目"),
    (
        &["Select projects and choose their branches before adding."],
        "勾选项目并配置分支，确认后加入当前空间。",
    ),
    (
        &["Check folder access, branch names and whether the branch is already in use."],
        "请检查目录权限、分支名称，以及分支是否已在其他空间使用。",
    ),
    (&["Remove project"], "移除项目"),
    (&["Confirm removal"], "确认移除"),
    (
        &["Remove project from workspace?"],
        "从工作空间移除此项目？",
    ),
    (&["Terminate and remove"], "终止命令并移除"),
    (&["Discard edits and remove"], "放弃编辑并移除"),
    (
        &["Removes it from this workspace. Project files and Git branches are kept."],
        "仅从此工作空间移除，保留项目文件和 Git 分支。",
    ),
    (
        &["Project left this workspace; commit skipped."],
        "项目已离开此工作空间，已跳过提交。",
    ),
    (
        &["Selected workspace files are still being committed."],
        "正在提交工作空间中勾选的文件。",
    ),
    (
        &["Wait for this project's commit to finish before moving or removing it."],
        "请等待该项目的提交完成后，再转移或移除项目。",
    ),
    (&["New Workspace"], "新建工作空间"),
    (
        &["No workspaces yet. Choose New Workspace to create one."],
        "尚无工作空间，点击“新建工作空间”即可创建。",
    ),
    (
        &["No saved workspaces yet. Create one in workspace management, then add projects."],
        "尚无已保存的工作空间。请在工作空间管理中创建，再添加项目。",
    ),
    (
        &[
            "Create and name an empty workspace, then add Git projects from any folders. Each workspace keeps its project list, branches and draft. Use independent project files to work on different branches in multiple windows. IDEA import is optional.",
        ],
        "可以先创建并命名空工作空间，再添加分散在不同目录的 Git 项目。每个空间独立保存项目清单、分支和草稿。选择独立项目文件后，可以同时打开多个空间使用不同分支。也可选用 IDEA 配置导入。",
    ),
    (
        &["Branch or HEAD changed. Select files again before committing."],
        "分支或提交位置已改变，请重新勾选要提交的文件。",
    ),
    (&["Back to project view"], "返回项目视图"),
    (&["Rename current workspace"], "重命名当前空间"),
    (&["Workspace projects"], "工作空间项目"),
    (
        &["Related Git worktrees (advanced)"],
        "关联工作目录（高级）",
    ),
    (&["Manage workspaces"], "工作空间管理"),
    (&["Workspace name"], "工作空间名称"),
    (&["Create workspace"], "创建工作空间"),
    (&["Create and open"], "新建并打开"),
    (&["Saved workspaces"], "已保存的工作空间"),
    (&["Checking unfinished projects…"], "正在检查未保存的项目…"),
    (&["Restore unsaved projects"], "恢复未保存的项目"),
    (&["Restore selected projects"], "恢复选中项目"),
    (&["Ignore selected records"], "忽略选中项"),
    (&["Ignore unavailable records"], "忽略无法恢复的记录"),
    (&["Restored project"], "已恢复项目"),
    (&["Could not restore project"], "无法恢复项目"),
    (
        &[
            "Some unfinished projects could not be validated. Their files are kept; refresh after checking the details.",
        ],
        "部分未保存的项目暂时无法恢复，文件已保留。请查看详细原因后刷新重试。",
    ),
    (
        &["Recovery scan limit reached. Existing project files are kept."],
        "恢复检查已达到数量上限，现有项目文件均已保留。",
    ),
    (
        &["Could not check unfinished projects. Check folder access and try again."],
        "无法检查未保存的项目，请检查目录访问权限后重试。",
    ),
    (
        &["Ignored recovery records. Project files and Git branches are kept."],
        "已忽略恢复提示，项目文件和 Git 分支均已保留。",
    ),
    (
        &[
            "Check current branch and files before selecting. Restoring keeps their current contents.",
        ],
        "请先检查当前分支和文件，再勾选恢复。现有文件将完整保留。",
    ),
    (
        &["This recovery record was ignored. Refresh the list."],
        "此项已被忽略，请刷新恢复列表。",
    ),
    (
        &["This project is already registered. Refresh the recovery list."],
        "此项目已加入工作空间，请刷新恢复列表。",
    ),
    (&["Add existing projects"], "添加现有项目"),
    (&["Scan parent folder"], "扫描父目录"),
    (&["Import IDEA workspace"], "导入 IDEA 工作空间"),
    (&["Add selected projects"], "添加勾选的项目"),
    (&["Branch name"], "分支名称"),
    (&["Branch not loaded"], "分支尚未读取"),
    (&["Create independent files"], "创建独立文件"),
    (&["Prepared independent files"], "已创建独立文件"),
    (
        &[
            "Shared project folders were not opened. Choose independent files in workspace management.",
        ],
        "共享的项目目录未打开。请在工作空间管理中创建独立文件并指定分支。",
    ),
    (
        &[
            "This project shares its folder with another workspace. Choose a branch to prepare independent files; the original files are kept.",
        ],
        "该项目与其他工作空间共用目录。请选择分支以创建独立文件，原有文件会保留。",
    ),
    (&["Independent checkout ✓"], "独立空间文件 ✓"),
    (&["Independent project files"], "独立空间文件"),
    (&["Use current directory"], "使用原有项目文件"),
    (&["Create branch ✓"], "新建分支 ✓"),
    (&["Existing branch"], "已有分支"),
    (&["Working…"], "正在处理…"),
    (&["Added"], "已添加"),
    (&["Unreadable folders"], "无法读取的目录数"),
    (&["Not a Git project"], "该目录不是 Git 项目"),
    (
        &["Create or open a workspace first."],
        "请先创建或打开一个工作空间。",
    ),
    (
        &["No IDEA VCS configuration was found."],
        "所选目录没有 IDEA Git 映射配置。",
    ),
    (
        &["Choose a branch for each independent project."],
        "请为每个独立项目指定已有分支，或勾选新建分支并填写名称。",
    ),
    (
        &["Scan limit reached. Choose a more specific folder to find more projects."],
        "已到达扫描范围上限。如需查找更多项目，请选择更具体的父目录。",
    ),
    (
        &[
            "Projects are independent Git repositories. Scanning never initializes the parent folder.",
        ],
        "各项目保持独立 Git 仓库，扫描不会将父目录初始化为总仓库。",
    ),
    (
        &[
            "Could not register project. Its workspace may have closed or its directory is already in use.",
        ],
        "项目未能保存：工作空间可能已删除，或该项目目录已被其他空间使用。",
    ),
    (
        &[
            "This directory is already used by another workspace. Add it through workspace management and choose an independent branch.",
        ],
        "该目录已被其他工作空间使用，请在工作空间管理中添加项目并指定独立分支。",
    ),
    (
        &["Open repository", "Open Repository"],
        "打开仓库 / IDEA 工作空间",
    ),
    (&["Open Git Repository"], "打开 Git 仓库或 IDEA 工作空间"),
    (
        &["The IDEA workspace has no usable Git repositories."],
        "IDEA 工作空间没有可用的 Git 仓库。",
    ),
    (
        &["Read {count} Git repositories from the IDEA workspace."],
        "已读取 IDEA 工作空间中的 {count} 个 Git 仓库。",
    ),
    (&["Skipped mappings:"], "跳过的映射："),
    (
        &["Could not import IDEA workspace: {details}"],
        "无法导入 IDEA 工作空间：{details}",
    ),
    (&["Clone repository", "Clone Repository"], "克隆仓库"),
    (
        &["Initialize repository", "Initialize Repository"],
        "初始化仓库",
    ),
    (&["Command Palette"], "命令面板"),
    (&["Settings…", "Settings"], "设置"),
    (&["Open Workspace…"], "打开已保存的工作空间…"),
    (&["Open in code editor"], "在代码编辑器中打开"),
    (&["Apply patch…"], "应用补丁…"),
    (&["Check for updates"], "检查更新"),
    (&["Open in file explorer"], "在文件资源管理器中打开"),
    (&["Open remote in web browser"], "在浏览器中打开远程仓库"),
    (&["New window", "New Window"], "新建窗口"),
    (&["Close window", "Close Window"], "关闭窗口"),
    (&["Quit"], "退出"),
    (&["General"], "常规"),
    (&["Appearance"], "外观"),
    (&["Workspaces"], "工作空间"),
    (&["Security & Privacy", "Security / Privacy"], "安全与隐私"),
    (&["Terminal"], "终端"),
    (&["Change tracking", "Change Tracking"], "变更管理"),
    (&["Diff"], "代码对比"),
    (&["File editing", "File Editing"], "文件编辑"),
    (&["Git log", "Git Log"], "Git 日志"),
    (&["Remotes"], "远程仓库"),
    (&["Large files", "Large Files"], "大文件"),
    (&["Tags"], "标签"),
    (&["Maintenance"], "维护"),
    (&["Git activity", "Git Activity"], "Git 操作记录"),
    (&["Git executable", "Git Executable"], "Git 可执行文件"),
    (&["Executables"], "可执行文件"),
    (&["Environment"], "运行环境"),
    (&["Links"], "相关链接"),
    (&["Integrations"], "集成"),
    (&["External code editor"], "外部代码编辑器"),
    (&["Command-line repository opens"], "命令行打开仓库"),
    (
        &["Date and time", "Date & time", "Date & Time"],
        "日期和时间",
    ),
    (&["Language"], "界面语言"),
    (
        &["Restart to apply the language change."],
        "重启应用后语言设置生效。",
    ),
    (&["Date format"], "日期格式"),
    (&["Date timezone"], "日期时区"),
    (&["Show timezone"], "显示时区"),
    (&["Graphics"], "图形"),
    (&["Graphics renderer"], "图形渲染器"),
    (&["Automatic"], "自动"),
    (&["System local"], "系统本地时区"),
    (&["Active window"], "当前窗口"),
    (&["None"], "无"),
    (&["Theme"], "主题"),
    (&["Light"], "浅色"),
    (&["Dark"], "深色"),
    (&["System"], "跟随系统"),
    (&["Font", "Fonts"], "字体"),
    (&["UI scale"], "界面缩放"),
    (&["Density"], "界面密度"),
    (&["Branches"], "分支"),
    (&["Branch"], "分支"),
    (&["Local branches", "Local Branches"], "本地分支"),
    (&["Remote branches", "Remote Branches"], "远程分支"),
    (&["Stashes"], "储藏"),
    (&["Submodules"], "子模块"),
    (&["Worktrees"], "工作树"),
    (&["History"], "提交历史"),
    (&["Changes"], "本地变更"),
    (&["Files"], "文件"),
    (&["Commit"], "提交"),
    (&["Commit Changes"], "提交变更"),
    (&["Stage All Changes"], "暂存所有变更"),
    (&["Unstage All Changes"], "取消暂存所有变更"),
    (&["Commit…"], "提交…"),
    (
        &["Commit and push", "Commit & Push", "Commit & push"],
        "提交并推送",
    ),
    (&["Commit message", "Commit Message"], "提交说明"),
    (&["What changed and why"], "修改了什么，为什么修改"),
    (&["Amend previous commit"], "修订上次提交"),
    (&["Skip hooks"], "跳过钩子"),
    (&["Summary"], "摘要"),
    (&["Description"], "详细说明"),
    (&["Amend"], "修订上次提交"),
    (&["Staged", "Staged changes"], "已暂存"),
    (&["Unstaged", "Unstaged changes"], "未暂存"),
    (&["Untracked", "Untracked files"], "未跟踪文件"),
    (&["Stage"], "暂存"),
    (&["Stg"], "暂"),
    (&["Unstage"], "取消暂存"),
    (&["Unstg", "Ustg"], "取消"),
    (&["Disc"], "丢弃"),
    (&["All"], "全部"),
    (&["Stage all", "Stage All", "Stage all changes"], "全部暂存"),
    (
        &["Unstage all", "Unstage All", "Unstage all changes"],
        "全部取消暂存",
    ),
    (&["Discard"], "丢弃修改"),
    (&["Discard changes"], "丢弃修改"),
    (&["Fetch"], "获取"),
    (&["Pull"], "拉取"),
    (&["Push"], "推送"),
    (&["Refresh"], "刷新"),
    (&["Merge"], "合并"),
    (&["Rebase"], "变基"),
    (&["Cherry-pick"], "拣选提交"),
    (&["Revert"], "还原提交"),
    (&["Reset"], "重置"),
    (&["Stash"], "储藏"),
    (&["Pop stash"], "弹出储藏"),
    (&["Apply stash"], "应用储藏"),
    (&["Create branch", "Create Branch"], "新建分支"),
    (&["Checkout branch", "Checkout Branch"], "切换分支"),
    (&["Delete branch", "Delete Branch"], "删除分支"),
    (&["Rename branch", "Rename Branch"], "重命名分支"),
    (&["Create tag", "Create Tag"], "新建标签"),
    (&["Rebase Onto"], "变基到…"),
    (&["Prune Merged Branches"], "清理已合并的分支"),
    (&["Abort Merge"], "中止合并"),
    (
        &["Continue Rebase, Cherry-Pick, or Revert"],
        "继续变基、拣选或还原",
    ),
    (
        &["Abort Rebase, Cherry-Pick, or Revert"],
        "中止变基、拣选或还原",
    ),
    (&["Force Push"], "强制推送"),
    (&["Push with Annotated Tags"], "推送并附带附注标签"),
    (&["Push with All Tags"], "推送并附带所有标签"),
    (&["Stash Changes"], "储藏变更"),
    (&["Pop Stash"], "弹出储藏"),
    (&["Apply Stash"], "应用储藏"),
    (&["Drop Stash"], "删除储藏"),
    (&["Switch Repository"], "切换仓库"),
    (&["Close Repository Tab"], "关闭仓库标签页"),
    (&["Reload Repository"], "刷新仓库"),
    (&["Fetch ref…"], "获取引用…"),
    (&["Fetch All"], "获取所有远程仓库"),
    (&["Open in External Terminal"], "在外部终端中打开"),
    (&["Toggle Sidebar"], "显示或隐藏侧边栏"),
    (&["Toggle Details Pane"], "显示或隐藏详情面板"),
    (&["Toggle Diff View (Split/Inline)"], "切换并排或统一对比"),
    (&["Toggle Diff Word Wrap"], "切换对比自动换行"),
    (&["Toggle Diff Line Numbers"], "切换对比行号"),
    (&["Toggle Whitespace Characters"], "切换空白字符显示"),
    (&["Toggle Terminal"], "显示或隐藏终端"),
    (&["Previous Repository Tab"], "上一个仓库标签页"),
    (&["Next Repository Tab"], "下一个仓库标签页"),
    (&["Go to"], "转到"),
    (&["Search in Current View"], "在当前视图中搜索"),
    (&["Navigate Back"], "后退"),
    (&["Navigate Forward"], "前进"),
    (&["Prune Local Tags"], "清理本地标签"),
    (&["Open Workspace"], "打开已保存的工作空间"),
    (&["Open Settings"], "打开设置"),
    (&["Quit {app}"], "退出 {app}"),
    (&["Hide {app}"], "隐藏 {app}"),
    (&["Hide Others"], "隐藏其他窗口"),
    (&["Minimize Window"], "最小化窗口"),
    (&["Zoom Window"], "缩放窗口"),
    (&["Toggle Full Screen"], "切换全屏"),
    (&["Increase UI Scale"], "放大界面"),
    (&["Decrease UI Scale"], "缩小界面"),
    (&["Reset UI Scale"], "重置界面缩放"),
    (&["Install Desktop Integration"], "安装桌面集成"),
    (&["Add Remote"], "添加远程仓库"),
    (&["Add Submodule"], "添加子模块"),
    (&["Update Submodules"], "更新子模块"),
    (&["Add Worktree"], "添加工作树"),
    (&["Blame / Annotate"], "查看逐行追溯"),
    (&["Show Reflog"], "显示引用日志"),
    (&["File History"], "文件历史"),
    (&["Keyboard Shortcuts"], "键盘快捷键"),
    (&["Download All LFS Content"], "下载所有 LFS 内容"),
    (
        &["Fetch LFS Objects for All Refs"],
        "获取所有引用的 LFS 对象",
    ),
    (&["Prune Old LFS Objects"], "清理旧的 LFS 对象"),
    (&["Check LFS Objects"], "检查 LFS 对象"),
    (&["Refresh LFS Locks"], "刷新 LFS 锁定状态"),
    (
        &["Enable Git LFS in This Repository"],
        "在此仓库中启用 Git LFS",
    ),
    (
        &["Sync with git-annex Remotes"],
        "与 git-annex 远程仓库同步",
    ),
    (&["Pull with git-annex"], "通过 git-annex 拉取"),
    (&["Push with git-annex"], "通过 git-annex 推送"),
    (&["Get All Annexed Content"], "获取全部 annex 内容"),
    (&["Check Annexed Content"], "检查 annex 内容"),
    (
        &["Switch to Adjusted Branch (Unlocked)"],
        "切换到调整分支（未锁定）",
    ),
    (
        &["Leave git-annex Adjusted Branch"],
        "退出 git-annex 调整分支",
    ),
    (&["Find Unused Annexed Content"], "查找未使用的 annex 内容"),
    (&["Open git-annex Webapp"], "打开 git-annex 网页应用"),
    (
        &["Refresh Annexed Files Left Stale"],
        "刷新过期的 annex 文件",
    ),
    (
        &["Initialize git-annex in This Clone"],
        "在此克隆中初始化 git-annex",
    ),
    (&["Working Copy"], "工作副本"),
    (
        &["Wait for this project's tasks to finish before moving or removing it."],
        "请等待此项目的任务结束，再移动或移除项目。",
    ),
    (&["Completed"], "已完成"),
    (&["Ready"], "就绪"),
    (&["Cancelled"], "已取消"),
    (&["Fast-forward only"], "仅快进"),
    (
        &["Workspace operations are still running."],
        "工作空间任务仍在执行。",
    ),
    (&["Choose remote"], "选择远程"),
    (
        &["Configure an upstream branch before updating this project."],
        "请先为此项目配置上游分支，再进行更新。",
    ),
    (&["View"], "视图"),
    (&["Navigation"], "导航"),
    (&["Window"], "窗口"),
    (&["Help"], "帮助"),
    (&["Results"], "搜索结果"),
    (&["Delete tag"], "删除标签"),
    (&["Resolve conflicts"], "解决冲突"),
    (&["Conflicts"], "冲突"),
    (&["Ours"], "我方"),
    (&["Theirs"], "对方"),
    (&["Base"], "基线"),
    (&["Result"], "合并结果"),
    (&["Accept ours"], "采用我方"),
    (&["Accept theirs"], "采用对方"),
    (&["Mark resolved"], "标记为已解决"),
    (&["Side by side", "Side-by-side"], "并排对比"),
    (&["Unified"], "统一对比"),
    (&["Previous change"], "上一处变更"),
    (&["Next change"], "下一处变更"),
    (&["Previous file"], "上一个文件"),
    (&["Next file"], "下一个文件"),
    (&["Encoding"], "文件编码"),
    (&["Line endings"], "换行符"),
    (&["Reopen with encoding"], "按指定编码重新打开"),
    (&["Save with encoding"], "按指定编码保存"),
    (&["Auto-detect"], "自动检测"),
    (&["Chosen for this file"], "为此文件手动指定"),
    (&["Byte order mark"], "字节顺序标记（BOM）"),
    (&["Valid UTF-8"], "有效的 UTF-8 编码"),
    (&["Detected"], "自动检测结果"),
    (&["Binary"], "二进制文件"),
    (&["Mixed"], "混合"),
    (&["as stored"], "仓库中保存的换行符"),
    (&["No file text is shown"], "当前没有显示文本文件"),
    (
        &["Git stores this file as UTF-8 (working-tree-encoding)"],
        "Git 根据 working-tree-encoding 将此文件保存为 UTF-8",
    ),
    (
        &["Guessed; pick the right encoding if the text looks wrong"],
        "编码为推测结果；如有乱码，请手动选择正确的编码",
    ),
    (
        &["Git keeps line endings as they are"],
        "Git 保留原有换行符",
    ),
    (
        &["Some bytes are not valid in this encoding and show as �"],
        "部分字节不符合当前编码，已显示为 �",
    ),
    (
        &["Saving in this encoding would change bytes; editing is off"],
        "按当前编码保存会改变原始字节，已禁用编辑",
    ),
    (
        &["Save or discard your edits before detecting the encoding again"],
        "请先保存或放弃修改，再重新检测编码",
    ),
    (
        &[
            "Git stores this file as UTF-8 (working-tree-encoding); the choice applies to the working-tree file.",
        ],
        "Git 根据 working-tree-encoding 将此文件保存为 UTF-8；此处选择的编码仅用于工作目录中的文件。",
    ),
    (
        &[
            "Unsaved edits are written in the encoding you pick. Discard them to reopen the file in another encoding.",
        ],
        "未保存的修改将按所选编码写入。若要按其他编码重新读取文件，请先放弃修改。",
    ),
    (
        &["Converts the file the next time it is saved."],
        "下次保存时将文件转换为所选编码。",
    ),
    (&["Save to .gitattributes"], "保存到 .gitattributes"),
    (
        &[
            "Git conversion cannot preserve a UTF-16BE byte-order mark. Save as UTF-16LE with BOM to enable it.",
        ],
        "Git 转换无法保留 UTF-16BE 的 BOM。请先保存为带 BOM 的 UTF-16LE，再启用转换。",
    ),
    (
        &[
            "working-tree-encoding= makes Git store the file as UTF-8 from the next add: run git add --renormalize, old commits keep their bytes, and everyone's Git must support the encoding.",
        ],
        "设置 working-tree-encoding= 后，Git 从下次暂存起将文件保存为 UTF-8。请运行 git add --renormalize；已有提交的字节保持不变，所有协作者使用的 Git 均须支持该编码。",
    ),
    (&["Tab size"], "Tab 宽度"),
    (&["Default"], "默认"),
    (
        &["whitespace=tabwidth in .gitattributes"],
        "来自 .gitattributes 的 whitespace=tabwidth 设置",
    ),
    (
        &["core.whitespace tabwidth in git config"],
        "来自 Git 配置的 core.whitespace tabwidth 设置",
    ),
    (&["Western"], "西欧"),
    (&["Central European"], "中欧"),
    (&["Cyrillic"], "西里尔文"),
    (&["Chinese Simplified"], "简体中文"),
    (&["Chinese Traditional"], "繁体中文"),
    (&["Japanese"], "日文"),
    (&["Korean"], "韩文"),
    (&["Greek"], "希腊文"),
    (&["Turkish"], "土耳其文"),
    (&["Hebrew"], "希伯来文"),
    (&["Arabic"], "阿拉伯文"),
    (&["Baltic"], "波罗的海"),
    (&["Vietnamese"], "越南文"),
    (&["Thai"], "泰文"),
    (&["Other"], "其他"),
    (&["UTF-8 with BOM"], "UTF-8（带 BOM）"),
    (&["UTF-16LE with BOM"], "UTF-16LE（带 BOM）"),
    (&["UTF-16BE with BOM"], "UTF-16BE（带 BOM）"),
    (&["eol in .gitattributes"], ".gitattributes 的 eol 设置"),
    (
        &["text in .gitattributes with core.eol / core.autocrlf"],
        ".gitattributes 的 text 设置及 core.eol / core.autocrlf 配置",
    ),
    (&["Word wrap"], "自动换行"),
    (&["Show line numbers"], "显示行号"),
    (&["Ignore whitespace"], "忽略空白差异"),
    (&["Search"], "搜索"),
    (&["Filter"], "筛选"),
    (&["Name"], "名称"),
    (&["Path"], "路径"),
    (&["Open"], "打开"),
    (&["Close"], "关闭"),
    (&["Cancel"], "取消"),
    (&["Confirm"], "确认"),
    (&["OK"], "确定"),
    (&["Save"], "保存"),
    (&["Save as…"], "另存为…"),
    (&["Apply"], "应用"),
    (&["Delete"], "删除"),
    (&["Remove"], "移除"),
    (&["Add"], "添加"),
    (&["Edit"], "编辑"),
    (&["Rename"], "重命名"),
    (&["Copy"], "复制"),
    (&["Paste"], "粘贴"),
    (&["Cut"], "剪切"),
    (&["Select all"], "全选"),
    (&["Select All"], "全选"),
    (&["Clear"], "清空"),
    (&["Browse…", "Browse..."], "浏览…"),
    (&["Retry"], "重试"),
    (&["Continue"], "继续"),
    (&["Abort"], "中止"),
    (&["Details"], "详情"),
    (&["Loading…", "Loading..."], "正在加载…"),
    (&["No changes"], "没有变更"),
    (&["No unstaged changes"], "没有未暂存的变更"),
    (&["No untracked files"], "没有未跟踪的文件"),
    (&["Nothing staged yet"], "尚未暂存任何文件"),
    (
        &["Edits to tracked files show up here."],
        "已跟踪文件的修改会显示在这里。",
    ),
    (&["New files show up here."], "新文件会显示在这里。"),
    (
        &["Stage files to include them in your commit."],
        "暂存文件后即可将其提交。",
    ),
    (&["Commit staged changes"], "提交已暂存的变更"),
    (
        &["Commit staged changes and push"],
        "提交已暂存的变更并推送",
    ),
    (&["Amend the previous commit"], "修订上一次提交"),
    (&["No repositories"], "没有仓库"),
    (&["Recent repositories"], "最近的仓库"),
    (&["Recent workspaces"], "最近的工作空间"),
    (
        &["Search workspaces and repositories"],
        "搜索工作空间和仓库",
    ),
    (&["No matching workspaces."], "没有匹配的工作空间。"),
    (
        &["No saved workspaces yet. Every window with repositories open is one."],
        "尚未保存工作空间。每个打开仓库的窗口都会成为一个工作空间。",
    ),
    (&["No matching repositories."], "没有匹配的仓库。"),
    (
        &["Repositories you open appear here."],
        "打开过的仓库会显示在这里。",
    ),
    (&["Repositories"], "仓库"),
    (&["Repository"], "仓库"),
    (&["Workspace"], "工作空间"),
    (&["Workspace changes"], "工作空间变更"),
    (&["Sync"], "同步"),
    (&["Update projects"], "更新项目"),
    (&["Push projects"], "推送项目"),
    (&["Update method"], "更新方式"),
    (
        &["Review each project's branch and destination. Projects run one at a time."],
        "请确认各项目的分支与目标，所选项目将逐个执行。",
    ),
    (
        &["Add projects to this workspace before synchronizing."],
        "请先向此工作空间添加项目。",
    ),
    (
        &["Project unavailable. Refresh the review."],
        "项目不可用，请刷新检查。",
    ),
    (
        &["Choose a remote for the first push."],
        "请选择首次推送的远程。",
    ),
    (
        &["Project membership changed. Refresh the review."],
        "项目配置已变化，请刷新检查。",
    ),
    (
        &["Authentication was cancelled. Review and retry this project."],
        "已取消身份验证，请检查后重试此项目。",
    ),
    (
        &["Operation failed. Open the project for details."],
        "操作失败，请打开项目查看详情。",
    ),
    (&["First push"], "首次推送"),
    (&["Open project"], "打开项目"),
    (&["Running…"], "正在执行…"),
    (&["Selected projects"], "已选项目"),
    (&["Review failed projects"], "重新检查失败项目"),
    (&["Update selected projects"], "更新所选项目"),
    (&["Push selected projects"], "推送所选项目"),
    (&["Not open"], "尚未打开"),
    (
        &["Project is not open. Open it from workspace management to retry."],
        "项目尚未打开。可在工作空间管理中打开项目并重试。",
    ),
    (
        &["Save the selected files and wait for file operations to finish before committing."],
        "请先保存所选文件，并等待文件操作完成后再提交。",
    ),
    (
        &["Select a file on the left to view its diff."],
        "选择左侧文件，查看代码对比。",
    ),
    (&["Shared commit message"], "统一提交说明"),
    (&["Selected files"], "已勾选文件"),
    (&["Select file for commit"], "勾选此文件以提交"),
    (&["Select project files"], "勾选项目文件"),
    (
        &["Resolve conflicts before selecting this file."],
        "请先解决此文件的冲突，再勾选提交。",
    ),
    (&["Commit selected files"], "提交勾选文件"),
    (&["Committing…"], "正在提交…"),
    (&["Waiting to commit…"], "等待提交…"),
    (&["Committed"], "已提交"),
    (&["Failed"], "失败"),
    (&["Retry failed repositories"], "重试失败的仓库"),
    (&["Staged + modified"], "已暂存且有修改"),
    (
        &["Each repository creates its own commit. Unselected staged files are preserved."],
        "各仓库分别创建提交，保留未勾选文件的暂存内容。",
    ),
    (&["All branches"], "所有分支"),
    (&["Full reachable"], "完整历史"),
    (&["First-parent"], "仅看主线"),
    (&["No merges"], "隐藏合并提交"),
    (&["Merges only"], "仅合并提交"),
    (&["Current branch"], "当前分支"),
    (&["Author"], "作者"),
    (&["Date", "DATE"], "日期"),
    (&["Message", "MESSAGE"], "提交说明"),
    (&["Reflog"], "引用日志"),
    (&["A (before)"], "A（修改前）"),
    (&["Adding submodule…"], "正在添加子模块…"),
    (&["Advanced"], "高级"),
    (
        &["Annotated tags can be GPG signed and include a message"],
        "附注标签可包含说明，并可使用 GPG 签名。",
    ),
    (&["Annotation message"], "附注说明"),
    (&["Arguments"], "参数"),
    (&["Auto Squash"], "自动压缩提交"),
    (&["B (after)"], "B（修改后）"),
    (&["Base (A, index :1)"], "基准（A，索引 :1）"),
    (&["Binary file conflict"], "二进制文件冲突"),
    (&["Both sides deleted this file"], "双方均已删除此文件"),
    (&["Changes between hashes"], "提交哈希之间的更改"),
    (
        &["Checking local submodule sources…"],
        "正在检查本地子模块来源…",
    ),
    (&["Click to review"], "点击查看"),
    (
        &["Columns may auto-hide in narrow windows."],
        "窗口较窄时，部分列会自动隐藏。",
    ),
    (&["Copies git-annex knows about:"], "git-annex 已知的副本："),
    (
        &["Could not load commits. Click to retry."],
        "无法加载提交，点击重试。",
    ),
    (&["Crate"], "依赖包"),
    (&["Custom Git executable"], "自定义 Git 程序"),
    (&["Custom editor executable"], "自定义编辑器程序"),
    (&["Examples"], "示例"),
    (&["File changed on disk"], "磁盘上的文件已更改"),
    (
        &[
            "Font sizes are measured at 100% UI scale. Each text area can be adjusted independently.",
        ],
        "字号以 100% 界面缩放为基准，各文本区域可分别设置。",
    ),
    (
        &[
            "For example, refs/heads/main or refs/tags/v1.0. The fetched commit is recorded in FETCH_HEAD.",
        ],
        "例如 refs/heads/main 或 refs/tags/v1.0。获取的提交会记录在 FETCH_HEAD 中。",
    ),
    (
        &["Force reuse / bypass collision checks"],
        "强制复用／跳过冲突检查",
    ),
    (&["Force: enabled"], "已启用强制模式"),
    (&["Git executable unavailable"], "Git 程序不可用"),
    (&["Hashes"], "提交哈希"),
    (&["Ignore"], "忽略"),
    (&["Image preview"], "图片预览"),
    (&["Keyboard captured"], "已捕获键盘输入"),
    (&["License"], "许可证"),
    (&["Loading"], "正在加载"),
    (&["Loading commits…"], "正在加载提交…"),
    (&["Loading files…"], "正在加载文件…"),
    (&["Loading older commits…"], "正在加载更早的提交…"),
    (&["Loading repository session"], "正在加载仓库会话"),
    (&["Local (B, index :2)"], "本地（B，索引 :2）"),
    (&["Local (index :2)"], "本地（索引 :2）"),
    (&["MERGING"], "正在合并"),
    (&["Mainline parent"], "主线父提交"),
    (&["Maintenance recommended"], "建议维护仓库"),
    (&["Manage in Workspaces"], "在工作空间中管理"),
    (&["More pinned items"], "更多已固定项"),
    (&["No active repo"], "尚未选择仓库"),
    (&["No conflicts in this file"], "此文件没有冲突"),
    (&["No dependency licenses found."], "未找到依赖许可证。"),
    (&["No errors"], "没有错误"),
    (&["No files match this filter."], "没有符合筛选条件的文件。"),
    (&["No files."], "没有文件。"),
    (&["No image"], "暂无图片"),
    (&["No inner changes."], "没有内部更改。"),
    (&["No interactive commit setup"], "尚未设置交互式提交操作"),
    (&["No matching commands"], "没有匹配的命令"),
    (&["No matching settings"], "没有匹配的设置"),
    (&["No shortcuts found"], "未找到快捷键"),
    (
        &["Not a local branch: the worktree starts on a detached HEAD."],
        "该引用不是本地分支，新工作目录将从分离的 HEAD 开始。",
    ),
    (&["Open Git activity automatically"], "自动打开 Git 活动"),
    (&["Open source licenses"], "开源许可证"),
    (&["Please wait…"], "请稍候…"),
    (&["Preparing…"], "正在准备…"),
    (
        &["Press Enter after editing the path to apply it immediately."],
        "编辑路径后按 Enter 立即应用。",
    ),
    (&["Preview unavailable."], "预览不可用。"),
    (&["Previous session report"], "上次会话报告"),
    (&["Processing image..."], "正在处理图片…"),
    (&["Processing preview..."], "正在处理预览…"),
    (&["Program"], "程序"),
    (&["Ref or refspec"], "引用或引用规格（refspec）"),
    (
        &["Reloading discards your unsaved edits."],
        "重新加载会丢弃尚未保存的编辑。",
    ),
    (&["Remote"], "远程仓库"),
    (&["Remote (C, index :3)"], "远程（C，索引 :3）"),
    (&["Remote (index :3)"], "远程（索引 :3）"),
    (&["Resolved output"], "解决后的内容"),
    (&["Reword commit message"], "修改提交说明"),
    (&["Select a file to view diff"], "选择文件以查看差异"),
    (
        &["Select two rows to compare them, or consecutive rows to see their combined changes."],
        "选择两行进行比较，或选择连续行查看合并后的更改。",
    ),
    (
        &["The update is paused. Continue or abort it before editing."],
        "更新已暂停，请先继续或中止更新，再进行编辑。",
    ),
    (
        &["Try an action, a view, or a key name."],
        "可搜索操作、视图或按键名称。",
    ),
    (&["UI density"], "界面密度"),
    (&["Unavailable"], "不可用"),
    (&["Uncommitted changes"], "未提交的更改"),
    (&["Upstream"], "上游分支"),
    (
        &["Use Cancel if you do not trust this host."],
        "不信任此主机时，请取消。",
    ),
    (&["Version"], "版本"),
    (&["Working tree"], "工作区"),
    (&["Worktree changes"], "工作区变更"),
    (&["markers remain"], "仍有冲突标记"),
    (&["none (root commit)"], "无（根提交）"),
    (&["Add to .gitignore"], "加入 .gitignore"),
    (&["An item with this name already exists"], "已存在同名项"),
    (&["Branch already exists"], "分支已存在"),
    (&["Commit applied change?"], "提交已应用的更改？"),
    (&["Commit applied changes?"], "提交已应用的更改？"),
    (&["Commit cherry-picked commit?"], "提交拣选结果？"),
    (&["Commit cherry-picked commits?"], "提交拣选结果？"),
    (&["Commit revert?"], "提交还原结果？"),
    (&["Delete branch anyway?"], "仍要删除分支？"),
    (&["Delete permanently?"], "永久删除？"),
    (&["Delete remote branch?"], "删除远程分支？"),
    (&["Disable bare mode"], "关闭裸仓库模式"),
    (&["Drop stash?"], "删除储藏？"),
    (&["Force push"], "强制推送"),
    (&["Keyboard shortcuts"], "键盘快捷键"),
    (&["Merge commit?"], "创建合并提交？"),
    (&["Pull: choose strategy"], "拉取：选择处理方式"),
    (&["Remove remote"], "移除远程仓库"),
    (&["Remove submodule"], "移除子模块"),
    (&["Remove worktree"], "移除工作目录"),
    (&["Stage unresolved conflicts"], "暂存尚未解决的冲突"),
    (
        &["These items contain unsaved edits"],
        "所选项包含未保存的编辑",
    ),
    (&["Checking the commit's parents…"], "正在检查父提交…"),
    (
        &["Checking the repository before making changes…"],
        "正在检查仓库，准备进行更改…",
    ),
    (
        &["Commit each cherry-picked commit immediately?"],
        "立即分别提交每个拣选结果？",
    ),
    (
        &["Commit or unstage your staged changes first: a revert needs a clean index."],
        "请先提交或取消暂存已有更改：还原提交需要干净的暂存区。",
    ),
    (
        &["Commit the cherry-picked change immediately?"],
        "立即提交拣选结果？",
    ),
    (
        &["Commit the revert immediately? No stages the reverted changes without committing."],
        "立即提交还原结果？选择“否”会将还原后的更改加入暂存区，但不创建提交。",
    ),
    (
        &["Configured checkout filters may run while working files are created."],
        "创建工作文件时，可能会运行已配置的检出过滤器。",
    ),
    (
        &[
            "Convert this folder into a normal checkout. Git data moves into its .git directory, and working files are created from the HEAD shown above.",
        ],
        "将此文件夹转换为普通工作目录。Git 数据会移入其中的 .git 目录，并根据上方显示的 HEAD 创建工作文件。",
    ),
    (
        &["Disabling bare mode. Keep other Git tools stopped while the repository is converted…"],
        "正在关闭裸仓库模式。仓库转换期间，请保持其他 Git 工具停止运行…",
    ),
    (
        &["Fast-forward isn't possible. Choose whether to merge or rebase."],
        "无法快进，请选择合并或变基。",
    ),
    (
        &["Git resolves the merge with a merge commit when history diverges."],
        "历史发生分歧时，Git 会创建合并提交。",
    ),
    (
        &["Later merges of the same branch will not bring the reverted changes back."],
        "以后再次合并同一分支时，不会重新引入已还原的更改。",
    ),
    (
        &["Merge combines your changes with the upstream branch."],
        "合并会将本地更改与上游分支合并。",
    ),
    (
        &["Rebase replays your commits on the upstream branch."],
        "变基会在上游分支之后重新应用本地提交。",
    ),
    (
        &["Reword and squash steps need commits."],
        "修改提交说明和压缩提交步骤需要已有提交。",
    ),
    (
        &["Save the edits before continuing, or discard the unsaved buffers."],
        "请先保存编辑再继续，或丢弃尚未保存的编辑内容。",
    ),
    (
        &["Staging marks a conflict resolved, so the markers would be committed as file content."],
        "暂存会将冲突标记为已解决，剩余冲突标记也会作为文件内容提交。",
    ),
    (
        &[
            "Stop other Git tools, server jobs, and the git-annex assistant using this repository or its linked worktrees before continuing. Keep them stopped until conversion finishes.",
        ],
        "继续前，请停止使用此仓库及其关联工作目录的其他 Git 工具、服务任务和 git-annex 助手，并保持停止状态直至转换完成。",
    ),
    (
        &["The branch is deleted after the worktree. An unmerged branch asks first."],
        "先移除工作目录，再删除分支；分支尚未合并时会先询问。",
    ),
    (
        &[
            "The upstream branch's tip has not loaded, so there is nothing to check the push against.",
        ],
        "尚未加载上游分支的最新提交，无法检查本次推送。",
    ),
    (
        &["This permanently removes this stash entry."],
        "此操作会永久删除这条储藏记录。",
    ),
    (
        &[
            "This rewrites commit history. Avoid rebasing commits already pushed to a shared branch.",
        ],
        "此操作会重写提交历史，请避免对已推送到共享分支的提交进行变基。",
    ),
    (
        &["This will permanently delete the branch from the remote."],
        "此操作会永久删除远程分支。",
    ),
    (
        &["This will permanently delete the local branch, even if it is not fully merged."],
        "此操作会永久删除本地分支，即使该分支尚未完全合并。",
    ),
    (
        &["Verifying and reopening the repository and its linked worktrees…"],
        "正在验证并重新打开仓库及其关联工作目录…",
    ),
    (
        &["Without fast-forward, it creates a merge commit even when history has not diverged."],
        "禁用快进后，即使历史尚未分歧也会创建合并提交。",
    ),
    (&["Pull blocked by local changes"], "本地修改阻止了拉取"),
    (
        &["Commit or stash your changes, then pull again."],
        "请先提交或储藏修改，再重新拉取。",
    ),
    (&["Review local changes"], "查看本地修改"),
    (&["Back"], "返回"),
    (&["Blame"], "逐行追溯"),
    (&["Browse"], "浏览"),
    (&["Change"], "更改"),
    (&["Change pointer…"], "更改指针…"),
    (&["Checkout"], "检出"),
    (&["Checkout existing"], "检出已有分支"),
    (&["Clone"], "克隆"),
    (&["Confirm location"], "确认位置"),
    (&["Copy command"], "复制命令"),
    (&["Copy output"], "复制输出"),
    (&["Create"], "创建"),
    (&["Delete anyway"], "仍然删除"),
    (&["Delete on remote"], "删除远程分支"),
    (&["Delete permanently"], "永久删除"),
    (&["Delete workspace"], "删除工作空间"),
    (&["Dismiss"], "关闭"),
    (&["Dismiss all"], "全部关闭"),
    (&["Down"], "下移"),
    (&["Drop"], "丢弃"),
    (&["Drop without verified copies"], "未验证副本仍删除"),
    (&["External Mergetool"], "外部合并工具"),
    (&["Force delete"], "强制删除"),
    (&["Force push with lease"], "带租约强制推送"),
    (&["Git Bare"], "Git 裸仓库"),
    (&["Initialize"], "初始化"),
    (&["Keep both"], "保留两者"),
    (&["Later"], "稍后"),
    (&["Load"], "加载"),
    (&["Load all images"], "加载全部图片"),
    (&["Load submodule"], "加载子模块"),
    (&["No"], "否"),
    (&["Not my location"], "这不是我的位置"),
    (&["Open File…"], "打开文件…"),
    (&["Open submodule"], "打开子模块"),
    (&["Open worktree"], "打开工作目录"),
    (&["Read about CVE-2022-39253"], "了解 CVE-2022-39253"),
    (&["Recheck"], "重新检查"),
    (&["Reload"], "重新加载"),
    (&["Reload disk contents…"], "重新加载磁盘内容…"),
    (&["Remind me later"], "稍后提醒"),
    (&["Remove remote and its settings"], "移除远程仓库及其设置"),
    (&["Replace"], "替换"),
    (&["Replace disk contents…"], "替换磁盘内容…"),
    (&["Report Issue"], "反馈问题"),
    (&["Reset All"], "全部重置"),
    (&["Reset conflict markers"], "重置冲突标记"),
    (&["Return to buffer"], "返回编辑内容"),
    (&["Save All"], "全部保存"),
    (&["Save As…"], "另存为…"),
    (&["Save all"], "全部保存"),
    (&["Save message"], "保存说明"),
    (&["Show"], "显示"),
    (&["Show full text"], "显示完整文本"),
    (&["Show line changes"], "显示逐行更改"),
    (&["Skip"], "跳过"),
    (&["Squash"], "压缩提交"),
    (&["Stage anyway"], "仍然暂存"),
    (&["Start"], "开始"),
    (&["Stop focus"], "停止聚焦"),
    (&["Test launch"], "测试启动"),
    (&["Text"], "文本"),
    (&["Up"], "上移"),
    (&["Use Path"], "使用此路径"),
    (&["Where is it?"], "查看副本位置"),
    (&["Wrap"], "自动换行"),
    (&["Yes"], "是"),
    (&["Add remote"], "添加远程仓库"),
    (&["Add submodule"], "添加子模块"),
    (&["Add worktree"], "添加工作目录"),
    (&["Branch (optional)"], "分支（可选）"),
    (&["Change submodule pointer"], "更改子模块指针"),
    (&["Checking submodule trust…"], "正在检查子模块信任状态…"),
    (&["Checkout remote branch"], "检出远程分支"),
    (&["Create branch from stash"], "从储藏新建分支"),
    (&["Create stash"], "创建储藏"),
    (&["Destination parent folder"], "目标父目录"),
    (&["Local branch name"], "本地分支名称"),
    (&["Logical name (optional)"], "逻辑名称（可选）"),
    (&["New branch name"], "新分支名称"),
    (&["Path (relative)"], "相对路径"),
    (&["Pattern"], "匹配规则"),
    (&["Remote branch"], "远程分支"),
    (&["Repository URL / Path"], "仓库 URL／路径"),
    (&["Squash commits"], "压缩多个提交"),
    (
        &["Target ref / branch / tag / commit"],
        "目标引用／分支／标签／提交",
    ),
    (&["Worktree folder"], "工作目录"),
];

#[cfg(test)]
mod tests {
    use super::translate;

    #[test]
    fn translates_ui_text_and_keeps_fallback_and_english() {
        assert_eq!(translate(true, "Commit"), "提交");
        assert_eq!(translate(false, "Commit"), "Commit");
        assert_eq!(translate(true, "Untranslated label"), "Untranslated label");
    }

    #[test]
    fn localized_formats_preserve_captured_data_and_evaluate_arguments_once() {
        let branch = "feature/审批🙂";
        let mut evaluated = 0;
        let chinese =
            crate::i18n::format_for!(true, "Branch {branch}: {}", "分支 {branch}：{}", {
                evaluated += 1;
                "raw Git output"
            });
        assert_eq!(chinese, "分支 feature/审批🙂：raw Git output");
        assert_eq!(evaluated, 1);
        let english =
            crate::i18n::format_for!(false, "Branch {branch}: {}", "分支 {branch}：{}", {
                evaluated += 1;
                "raw Git output"
            });
        assert_eq!(english, "Branch feature/审批🙂: raw Git output");
        assert_eq!(evaluated, 2);
    }

    #[test]
    fn settings_catalog_covers_prose_and_keeps_english_and_unknown_values() {
        assert_eq!(translate(true, "Default UI scale"), "默认界面缩放");
        assert_eq!(
            translate(true, "Use the platform default when possible"),
            "尽可能使用系统默认程序"
        );
        assert_eq!(translate(false, "Default UI scale"), "Default UI scale");
        let mut keys = std::collections::HashSet::new();
        for (key, value) in super::settings::LABELS {
            assert!(!key.is_empty() && !value.is_empty());
            assert!(keys.insert(key), "duplicate {key}");
        }
    }
}
