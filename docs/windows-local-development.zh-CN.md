# Windows 本地开发

本分支的 Windows 入口是 `scripts/windows/dev.ps1`。日常改动使用本地增量编译，GitHub Actions 用于独立验证和分发打包。

## 环境

需要 Rust MSVC 工具链、Visual Studio 2022 Build Tools 的 C++ 桌面组件和 Windows SDK，以及 Git for Windows、CMake、Ninja、NASM、Python 3。完整检查还使用 jq、Git LFS 和 cargo-nextest。Rust 版本由仓库的 `rust-toolchain.toml` 指定。

脚本会寻找 Visual Studio 自带的 CMake 和 Ninja，并补充安装后持久化的 PATH。环境安装完成后，在仓库根目录执行：

```powershell
.\scripts\windows\dev.ps1 doctor
```

## 日常命令

```powershell
# 快速检查编译错误
.\scripts\windows\dev.ps1 check

# 增量编译；输出 target\debug\枝域 Git.exe
.\scripts\windows\dev.ps1 build

# 编译并启动
.\scripts\windows\dev.ps1 run

# 基础、核心和状态层测试；可以按名称筛选
.\scripts\windows\dev.ps1 test -Filter workspace

# UI 测试，复用开发构建的依赖
.\scripts\windows\dev.ps1 ui-test -Filter workspaces

# 格式、目录规模、身份、UI 结构、文档、许可和依赖边界检查
.\scripts\windows\dev.ps1 preflight

# 与 CI 对应的三个生产代码功能组合
.\scripts\windows\dev.ps1 clippy

# 发布构建；输出 target\release\枝域 Git.exe
.\scripts\windows\dev.ps1 release
```

常规重编译前先退出使用同一输出文件的应用，避免 Windows 文件占用。首次编译需要下载和构建依赖；后续会复用 `target` 缓存。开发构建用于调试，性能比较应使用相同配置的发布构建。

脚本默认最多使用 12 个编译任务。UI 测试默认最多并行 4 项，因为每项测试还会创建后台执行器和 Git 进程。需要调整时，在当前 PowerShell 设置 `CARGO_BUILD_JOBS` 或 `RUST_TEST_THREADS`；脚本尊重已有值。

UI 测试请优先通过上述脚本运行，由 Cargo 设置测试所需的工作目录；直接在仓库根目录执行生成的 UI 测试程序，会使依赖相对 `src` 路径的检查失败。软件界面的 100%、125%、150%、200% 缩放布局检查，也不能替代 Windows 显示缩放和输入法的原生窗口验收。

仓库转换测试要求没有继承 `GIT_CONFIG_COUNT` 等进程级 Git 配置覆盖。否则转换保护会报告 `overrides repository discovery`，即使测试仓库本身有效。本地曾在这种环境下出现两项转换测试失败；在独立测试子进程中移除继承的覆盖项后，两项均通过。复核时隔离测试进程的环境，保留程序的保护检查及用户的 Git 配置。

## Windows 打包

打包脚本使用已有程序，不会替你重新编译。先完成当前源码的发布构建，再生成 ZIP 和 MSI：

```powershell
.\scripts\windows\dev.ps1 release
.\scripts\windows\setup-wix.ps1
.\scripts\windows\package.ps1 -Format All
```

输出默认位于 `dist/local`，每个包附带 SHA-256 文件。ZIP 中运行 `枝域 Git.exe`；MSI 的主程序和开始菜单入口也叫“枝域 Git”，沿用独立的 GitComet-IDEA 安装目录记录和升级标识。安装目录内保留 `gitcomet-idea.exe` 兼容副本，供旧 Git 工具命令继续使用；它不新增开始菜单入口。系统 PATH 是安装向导中的可选功能，默认不启用。包中含 AGPL、NOTICE 和 WiX 许可文本。

本地开发包在 `BUILD.json` 记录可执行文件指纹、文件时间与打包时工作树信息；这些信息不能单独证明预编译程序与当前源码对应。用旧程序验证打包流程时，应另设 `-BinaryPath` 与 `-OutputDirectory target/installer-smoke`，验收记录不能代替最新程序的功能验证。

此分支的开发包允许同版本覆盖安装，以便继续使用尚未更改 Cargo 版本号的构建；首次正式发布后应递增版本。MSI 保存安装目录供升级时复用，不包含配置或工作空间数据目录的删除操作。

2026-12-09 已用两份开发构建验证同版本升级：从中文及空格目录中的旧程序升级到界面重设计版本，第二次安装没有再传入安装路径，仍自动沿用原目录。中文空间名称、中文表情草稿、中文语言设置和 125% 缩放的配置文件字节保持不变；安装后的程序指纹与新版构建一致，PATH 功能未启用、系统 PATH 未改变。原生新版界面观感验收仍待完成，这项安装验证不能代替界面验收。可复核记录见 `target/installer-upgrade-latest.json`。

2026-12-10 已完成当前改造源码的本地 `release` 构建，首次完整优化编译耗时 36 分 50 秒。发布候选和 ZIP／MSI 位于 `target/release-candidate-16ea7d216c12`，构建记录为 `target/current-release-build.json`。219 项修改／新增 Rust 与 Cargo 输入在编译和打包期间保持一致；两包内的实际程序 SHA-256 均为 `16ea7d216c12d0cdebc16c1675602118e7b86fd3def11ea629c17cf6486f7d8f`。中文及空格目录下的版本命令、打包、MSI 只读检查和内容提取通过，归档指纹、许可证、版本、快捷方式、升级身份和 PATH 可选设置均已核对。本轮没有运行安装程序，当前发布版的实际安装／升级和原生界面验收仍待完成。

WiX 工具版本沿用仓库发布流程的 3.14.1，工具 ZIP 固定 SHA-256 并解压在 `target/tools`。来源见 [WiX 3.14.1 发布页](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm)；同版本覆盖行为见 [MajorUpgrade 属性说明](https://docs.firegiant.com/wix3/xsd/wix/majorupgrade/)。

## 隔离试用

该阶段的开发预览为 `target/native-preview-3209fbef4e27/gitcomet.exe`，包含常用静态界面、文件菜单／日期中文化及批量更新失败后的恢复修复；当时完整界面回归 4472 项通过、0 项失败、21 项原有忽略。前批完整状态层 1781 项通过、0 项失败、9 项原有忽略，75 项后端／Cargo 输入保持一致，因此当时沿用其结果。记录为 `target/chinese-presentation-preview.json`；这是历史构建，上面的 `16ea7d216c12` 发布包也不包含后续改动。

2026-12-11 当前便携试用入口和验证范围见[改造计划](idea-transformation-plan.zh-CN.md#当前试用交付设置与终端编辑器中文补漏)。对应程序指纹为 `dbb074e74ac4367e430433c37ea6fdfaf2d3df81dea3db1b579b1b8c9a005462`，完整 UI 4572 项通过；当前 MSI 位于 `dist/installers/0.3.6-dbb074e74ac4-24bd9d394f27/枝域 Git-0.3.6-windows-x64-dbb074e74ac4.msi`。已离线核对中文功能树和摘要、程序／图标／许可证内容、唯一正式快捷方式、旧 `gitcomet-idea.exe` 命令兼容副本、同版本及跨语言升级规则、安装目录复用和 PATH 可选设置；实际安装／升级没有执行。核验记录为 `target/installer-compat-zh-verification.json`。用户已要求先确认整套 UI，原生窗口、输入法和显示缩放操作继续暂缓。

为本地试验指定独立配置目录，可避免改变日常窗口的工作区和草稿：

```powershell
$env:GITCOMET_PROFILE_ROOT = Join-Path $PWD 'target\试用配置'
& .\target\debug\gitcomet.exe
```

在新终端启动应用会继续使用正常配置。分支使用独立的 `gitcomet-idea` 应用身份；中文为默认界面语言，可在设置中切换英文并重启。语言切换不会修改仓库文件的编码。

## 验证与发布

提交前按 [CONTRIBUTING.md](../CONTRIBUTING.md#testing) 选择与修改相关的检查。`test` 命令只覆盖列出的三个包，不能代替后端和 UI 的所有检查。原生交互还需实际检查中文输入、Diff、窗口恢复和多仓库提交结果。

发布或推送前，需要遵守 [AI_POLICY.md](../AI_POLICY.md#agents) 的人工审阅要求。CI 的缓存和打包不会替代本地验收。
