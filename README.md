# 枝域 Git

**让多个项目、多个分支和多个开发环境井然有序。**

枝域 Git 是一款面向中文开发者的 Git 图形客户端，基于开源项目 GitComet 改造，围绕多项目协作、工作空间管理和日常代码审查优化使用体验。

你可以将后端、前端、移动端等多个仓库组织到同一个工作空间，集中查看变更、管理分支和执行提交；也可以为不同任务创建独立副本，分别开展开发、测试和问题修复。

## 主要功能

- **中文界面**：统一的中文菜单、设置和操作反馈。
- **多项目工作空间**：集中管理多个 Git 仓库，支持扫描父目录添加项目。
- **原目录与独立副本**：直接使用现有代码目录，也可按需创建隔离的工作副本。
- **完整变更管理**：查看差异、暂存、取消暂存、提交和回退所选更改。
- **分支与远程管理**：浏览提交图谱、筛选分支，管理多个远程仓库和上游关系。
- **AI 开发环境映射**：明确工作空间、项目与实际代码目录的对应关系，便于 AI 定位开发环境。
- **工作空间上下文**：创建、命名、编辑和删除文本，通过配套技能供 AI 读取当前空间的约定与说明。

## 下载

在 [GitHub Releases](https://github.com/9745155535/Zhiyu-Git/releases) 下载 Windows x64 便携包与 `zhiyu-workspaces` 技能，解压便携包后运行 **枝域 Git.exe**。正式包由 GitHub Actions 从版本标签构建，附带 SHA256 校验文件；当前不提供代码签名。

[v0.4.0 发布说明](docs/releases/zhiyu-v0.4.0.md) 列出本次功能、使用方式和已知限制。

## 开发状态

当前重点完善 Windows 中文体验，项目仍在持续开发与测试中。

## 上游与开源许可

枝域 Git 基于 [GitComet](https://github.com/Auto-Explore/GitComet) 开发，遵循 **GNU Affero General Public License Version 3（AGPL-3.0-only）**，保留上游版权及第三方声明。

- [开源许可证](LICENSE-AGPL-3.0)
- [第三方声明](NOTICE)
- [贡献指南](CONTRIBUTING.md)
- [AI 使用政策](AI_POLICY.md)

本项目使用 OpenAI Codex 等 AI 工具辅助开发。

上游版权：Copyright (C) 2026 AutoExplore Oy
上游联系邮箱：info@autoexplore.ai
