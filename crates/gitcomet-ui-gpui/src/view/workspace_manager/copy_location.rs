//! Future-copy destination only. This never moves or deletes an existing copy.
use super::{WorkspaceManagerView, components};
use crate::{theme::AppTheme, view::GitCometTooltipExt as _};
use gitcomet_state::session::{Workspace, WorkspaceCopyLocation, WorkspaceId};
use gpui::{AnyElement, Context, Window, div, prelude::*};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct CopyLocationState {
    choosing: bool,
    feedback: Option<(WorkspaceId, String)>,
    pending_directory: Option<(WorkspaceId, PathBuf)>,
}

pub(super) fn for_workspace(
    workspace: &Workspace,
    sources: &[PathBuf],
) -> Option<WorkspaceCopyLocation> {
    workspace
        .copy_root
        .clone()
        .or_else(|| workspace.default_copy_root(sources))
        .map(|root| WorkspaceCopyLocation {
            root,
            workspace_name: workspace.display_name(),
        })
}

pub(super) fn discovery_directory(paths: &[PathBuf], mode: u8) -> Option<PathBuf> {
    let paths: Vec<_> = paths
        .iter()
        .map(|path| {
            let mut path = path.clone();
            if mode == 2 {
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case("vcs.xml"))
                {
                    path.pop();
                }
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(".idea"))
                {
                    path.pop();
                }
            }
            gitcomet_core::path_utils::canonicalize_or_original(path)
        })
        .collect();
    gitcomet_state::session::common_source_directory(&paths)
}

pub(super) fn preparation_error(message: &str) -> Option<String> {
    let summary = if message.contains("namespace contains tracked files") {
        crate::i18n::format!(
            "The copy folder contains tracked files. Choose another location; those files were kept.",
            "副本目录中已有被 Git 跟踪的文件，请另选位置；这些文件已保留。"
        )
    } else if message.contains("ignore rules override") {
        crate::i18n::format!(
            "The project rules prevent excluding copies. Choose a location outside the project.",
            "项目规则使副本目录无法被排除，请在项目外选择保存位置。"
        )
    } else if message.contains("Nested workspace copies") || message.contains("Embedded copy owner")
    {
        crate::i18n::format!(
            "This project does not support copies inside its folder. Choose a location outside the project.",
            "此项目暂不支持在目录内部创建副本，请在项目外选择保存位置。"
        )
    } else if message.contains("Nested workspace destinations") {
        crate::i18n::format!(
            "Copies inside a project must use its .zhiyu/workspaces folder.",
            "项目内部的副本必须使用其 .zhiyu/workspaces 专用目录。"
        )
    } else if message.contains("exceeds 240 characters") {
        crate::i18n::format!(
            "Choose a shorter copy location; the resulting project path is too long.",
            "请选择更短的副本保存位置，生成的项目路径过长。"
        )
    } else if message.contains("copy roots cannot be inside another Git repository")
        || message.contains("outside source repositories and Git metadata")
    {
        crate::i18n::format!(
            "Choose a parent folder outside project repositories and Git metadata.",
            "请选择项目仓库及Git配置目录之外的父目录。"
        )
    } else if message.contains("copy root contains a linked or non-directory component")
        || message.contains("Workspace-copy metadata must be a regular local")
        || message.contains("Embedded copy directory")
    {
        crate::i18n::format!(
            "The copy location contains a linked path or a file. Choose a regular folder.",
            "副本位置包含链接目录或文件，请选择普通目录。"
        )
    } else if message.contains("lock Git info/exclude") {
        crate::i18n::format!(
            "Could not prepare the local exclusion. Finish other Git operations and retry, or choose an external location.",
            "暂时无法设置本地排除规则，请结束其他 Git 操作后重试，或选择项目外的位置。"
        )
    } else if message.contains("Git info/exclude changed") {
        crate::i18n::format!(
            "Local exclusion rules changed during preparation. Refresh and retry.",
            "准备期间本地排除规则发生变化，请刷新后重试。"
        )
    } else if message.contains("Git info/exclude is read-only") {
        crate::i18n::format!(
            "Local exclusion rules are read-only. Choose a location outside the project.",
            "本地排除规则文件只读，请在项目外选择保存位置。"
        )
    } else {
        return None;
    };
    Some(format!("{summary}\n{message}"))
}

impl WorkspaceManagerView {
    pub(super) fn default_directory(&self, workspace: &Workspace) -> Option<PathBuf> {
        if workspace.directory.is_none()
            && workspace.repositories.is_empty()
            && let Some((_, path)) = self
                .copy_location
                .pending_directory
                .as_ref()
                .filter(|(id, _)| *id == workspace.id)
        {
            return Some(path.clone());
        }
        let sources: Vec<_> = self
            .candidates
            .iter()
            .map(|row| {
                row.replaces.as_ref().map_or_else(
                    || row.project.directory.clone(),
                    |project| project.source.clone(),
                )
            })
            .collect();
        workspace
            .default_copy_root(&sources)
            .and_then(|root| root.parent()?.parent().map(std::path::Path::to_path_buf))
    }

    pub(super) fn remember_discovery_directory(
        &mut self,
        workspace: &Workspace,
        directory: PathBuf,
    ) {
        if workspace.directory.is_none() && workspace.repositories.is_empty() {
            self.copy_location.pending_directory = Some((workspace.id, directory));
        }
    }
    pub(super) fn project_copy_location(
        &self,
        workspace: &Workspace,
    ) -> Option<WorkspaceCopyLocation> {
        let sources: Vec<_> = self
            .candidates
            .iter()
            .map(|row| {
                row.replaces.as_ref().map_or_else(
                    || row.project.directory.clone(),
                    |project| project.source.clone(),
                )
            })
            .collect();
        if workspace.directory.is_none()
            && workspace.repositories.is_empty()
            && let Some((_, directory)) = self
                .copy_location
                .pending_directory
                .as_ref()
                .filter(|(id, _)| *id == workspace.id)
        {
            return Some(WorkspaceCopyLocation {
                root: workspace
                    .copy_root
                    .clone()
                    .unwrap_or_else(|| directory.join(".zhiyu/workspaces")),
                workspace_name: workspace.display_name(),
            });
        }
        for_workspace(workspace, &sources)
    }
    /// Preview only the resolved parent; preparation allocates the final IDs.
    pub(super) fn candidate_copy_destination(
        &self,
        row: &super::Candidate,
        app: &gpui::App,
    ) -> String {
        let Some(space) = self.current(app) else {
            return String::new();
        };
        let Some(root) = self.managed_root.as_ref() else {
            return super::tr("Project-copy storage is unavailable.").to_owned();
        };
        let Some(location) = self.project_copy_location(&space) else {
            return crate::i18n::format!(
                "Choose the opened folder for new copies.",
                "请选择打开的文件夹，作为新副本的保存位置。"
            );
        };
        let layout =
            gitcomet_state::session::WorkspaceCopyLayout::new(&location, &row.project.name);
        match gitcomet_state::session::workspace_copy_destination(
            root,
            Some(&layout),
            space.id,
            row.replaces
                .as_ref()
                .map_or(space.id.as_uuid(), |project| project.id),
            space.id.as_uuid(),
        ) {
            Ok(path) => crate::i18n::format!(
                "{} / automatically allocated project folder ({})",
                "{} / 自动创建的项目目录（{}）",
                path.parent().unwrap().display(),
                row.project.name,
            ),
            Err(error) => crate::i18n::format!(
                "Destination unavailable: {error}",
                "目标位置不可用：{error}"
            ),
        }
    }

    fn choose_copy_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.copy_location.choosing {
            return;
        }
        let Some(workspace) = self.current(cx) else {
            return;
        };
        let before = workspace.copy_root.clone();
        let id = workspace.id;
        let response = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                crate::i18n::format!(
                    "Choose the location for new project copies",
                    "选择新项目副本的保存位置"
                )
                .into(),
            ),
            directory: self
                .project_copy_location(&workspace)
                .map(|location| location.root),
        });
        self.copy_location.choosing = true;
        self.copy_location.feedback = None;
        let view = cx.weak_entity();
        window.spawn(cx, async move |cx| {
            let result = response.await;
            let _ = view.update(cx, |this, cx| {
                this.copy_location.choosing = false;
                let unchanged = this.current(cx).is_some_and(|space| space.id == id && space.copy_root == before);
                if unchanged && !this.busy {
                    match result {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.into_iter().next() {
                                this.apply_copy_location(id, Some(path), cx);
                            }
                        }
                        Ok(Ok(None)) => {},
                        error => this.copy_location.feedback = Some((id, crate::i18n::format!(
                            "Could not choose the folder. Try again. Details: {error:?}",
                            "未能选择目录，请重试。详情：{error:?}"
                        ))),
                    }
                } else {
                    this.copy_location.feedback = Some((id, crate::i18n::format!(
                        "The workspace or location changed while choosing. The selection was not applied.",
                        "选择期间工作空间或保存位置已改变，本次选择未应用。"
                    )));
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn apply_copy_location(
        &mut self,
        id: WorkspaceId,
        root: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.current(cx).is_none_or(|space| space.id != id) {
            return;
        }
        match crate::workspaces::set_workspace_copy_root(cx, id, root) {
            Ok(_) => {
                self.copy_location.feedback = None;
                // Also retries a failed previous write when the chosen value is
                // unchanged. The UI reads ordered save results; it never treats
                // an in-memory update or a barrier alone as proof of durability.
                crate::workspaces::retry_workspace_save(cx);
            }
            Err(error) => self.copy_location.feedback = Some((id, error)),
        }
        cx.notify();
    }

    pub(super) fn copy_location_section(
        &self,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(space) = self.current(cx) else {
            return div().into_any_element();
        };
        let scale = crate::ui_scale::UiScale::current(cx);
        let id = space.id;
        let configured = space.copy_root.is_some();
        let path = self
            .project_copy_location(&space)
            .map(|location| location.root);
        let path = path.as_ref().map_or_else(
            || {
                crate::i18n::format!(
                    "Choose the folder opened for this workspace",
                    "请选择此工作空间打开的文件夹"
                )
            },
            |path| path.display().to_string(),
        );
        let saving = crate::workspaces::workspace_save_retrying(cx);
        let error = crate::workspaces::workspace_save_error(cx);
        div().id("workspace_copy_location").debug_selector(|| "workspace_copy_location".to_owned())
            .flex_none().flex().flex_col().gap_1().min_w(scale.px(0.0))
            .p_3().rounded(gpui::px(theme.radii.panel))
            .bg(theme.colors.surface.panel).border_1().border_color(theme.colors.stroke.subtle)
            .child(div().flex().items_center().gap_2().flex_wrap()
                .child(crate::i18n::format!("New-copy location", "新副本保存位置"))
                .child(div().flex_1())
                .child(components::Button::new("workspace_choose_copy_location", crate::i18n::format!("Choose folder…", "选择目录…"))
                    .style(components::ButtonStyle::Outlined).disabled(self.busy || self.copy_location.choosing)
                    .on_click(theme, cx, |this, _, window, cx| this.choose_copy_location(window, cx)))
                .child(components::Button::new("workspace_reset_copy_location", crate::i18n::format!("Use default", "恢复默认"))
                    .style(components::ButtonStyle::Subtle).disabled(self.busy || self.copy_location.choosing || !configured)
                    .on_click(theme, cx, move |this, _, _, cx| this.apply_copy_location(id, None, cx))))
            .child(div().id("workspace_copy_location_path").min_w(scale.px(0.0)).text_size(theme.design_text(16.0))
                .truncate().child(path.clone()).gitcomet_tooltip(theme, path.into()))
            .child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!(
                    "By default, copies live under .zhiyu/workspaces in the opened folder, grouped by workspace and project. Existing copies stay where they are; only committed content is copied.",
                    "默认保存在打开文件夹的 .zhiyu/workspaces 下，按工作空间和项目分组；已有副本保持原位，只复制已提交内容。"
                )))
            .when(saving, |d| d.child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!("Saving workspace settings…", "正在保存工作空间设置…"))))
            .when(!saving && error.is_some(), |d| d.child(div().flex().items_center().gap_2()
                .child(div().id("workspace_copy_location_save_error").flex_1().min_w(scale.px(0.0)).text_size(theme.design_text(16.0)).text_color(theme.colors.status.danger.foreground)
                    .child(crate::i18n::format!("Settings are not saved. Check configuration-folder permissions, then retry.", "设置尚未保存，请检查配置目录权限后重试。"))
                    .gitcomet_tooltip(theme, error.clone().unwrap_or_default().into()))
                .child(components::Button::new("workspace_copy_location_retry", crate::i18n::format!("Retry save", "重试保存"))
                    .style(components::ButtonStyle::Outlined).on_click(theme, cx, |_, _, _, cx| crate::workspaces::retry_workspace_save(cx)))))
            .when_some(self.copy_location.feedback.as_ref().filter(|(workspace, _)| *workspace == id), |d, (_, text)| {
                d.child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.status.danger.foreground).child(text.clone()))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
