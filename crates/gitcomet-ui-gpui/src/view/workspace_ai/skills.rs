use super::{WorkspaceAi, components};
use crate::{theme::AppTheme, ui_scale::UiScale};
use gitcomet_state::session::workspace_codex_skill as skill;
use gpui::{AnyElement, Context, Window, div, prelude::*};
use std::path::PathBuf;

pub(super) struct SkillState {
    target: Option<PathBuf>,
    busy: bool,
    notice: Option<String>,
}

impl SkillState {
    pub(super) fn load(cx: &mut Context<WorkspaceAi>) -> Self {
        let task = cx.background_spawn(async { skill::default_skills_root() });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.skill.busy = false;
                match result {
                    Ok(path) => this.skill.target = Some(path),
                    Err(error) => this.skill.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            target: None,
            busy: true,
            notice: None,
        }
    }
}

impl WorkspaceAi {
    pub(super) fn skill_controls(&self, theme: AppTheme, cx: &mut Context<Self>) -> AnyElement {
        let scale = UiScale::current(cx);
        let disabled = self.busy || self.skill.busy;
        div().flex().flex_col().gap_2().p(scale.px(12.0))
            .border_1().border_color(theme.colors.stroke.subtle).rounded(scale.px(6.0))
            .child(div().child("Codex 工作空间技能"))
            .child(div().text_color(theme.colors.foreground.secondary)
                .child("让 Codex 按空间名称读取索引并定位实际代码；不修改项目 AGENTS.md 或 Codex 配置文件。"))
            .when_some(self.skill.target.as_ref(), |body, path| body.child(div().child(format!("安装到：{}", path.join(skill::SKILL_NAME).display()))))
            .child(div().flex().flex_wrap().gap_2()
                .child(components::Button::new("workspace_skill_install", "一键配置到 Codex")
                    .style(components::ButtonStyle::Filled).disabled(disabled || self.skill.target.is_none())
                    .on_click(theme, cx, |this, _, _, cx| this.install_skill(cx)))
                .child(components::Button::new("workspace_skill_choose_root", "更改安装目录…")
                    .style(components::ButtonStyle::Outlined).disabled(disabled)
                    .on_click(theme, cx, |this, _, window, cx| this.choose_skill_root(window, cx)))
                .child(components::Button::new("workspace_skill_download", "下载技能包 ZIP…")
                    .style(components::ButtonStyle::Outlined).disabled(disabled)
                    .on_click(theme, cx, |this, _, _, cx| this.download_skill(cx))))
            .when_some(self.skill.notice.as_ref(), |body, notice| body.child(div().child(notice.clone())))
            .child(div().text_color(theme.colors.foreground.secondary)
                .child("原版旧技能可直接更新；自行修改的版本保留原样。若 Codex 未发现新技能，请新建聊天或重启后使用 $zhiyu-workspaces。"))
            .into_any_element()
    }

    fn choose_skill_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.skill.busy || self.busy {
            return;
        }
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择 Codex 的 skills 根目录".into()),
            directory: self.skill.target.clone(),
        });
        cx.spawn_in(window, async move |view, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = view.update_in(cx, |this, _, cx| {
                    if this.skill.busy || this.session_cancel.is_cancelled() {
                        return;
                    }
                    this.skill.target = Some(path);
                    this.skill.notice = None;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn install_skill(&mut self, cx: &mut Context<Self>) {
        if self.skill.busy || self.busy || self.session_cancel.is_cancelled() {
            return;
        }
        let Some(target) = self.skill.target.clone() else {
            return;
        };
        self.skill.busy = true;
        self.skill.notice = None;
        let cancel = self.session_cancel.clone();
        let task = cx.background_spawn(async move {
            cancel
                .check_cancelled()
                .map_err(|error| error.to_string())?;
            skill::install(&target)
        });
        self.finish_skill_task(task, "已配置技能", cx);
    }

    fn download_skill(&mut self, cx: &mut Context<Self>) {
        if self.skill.busy || self.busy || self.session_cancel.is_cancelled() {
            return;
        }
        let base = self
            .entry
            .clone()
            .or_else(|| self.skill.target.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let answer = cx.prompt_for_new_path(&base, Some("zhiyu-workspaces.zip"));
        self.skill.busy = true;
        cx.spawn(async move |view, cx| {
            let answer = answer.await;
            let _ = view.update(cx, |this, cx| {
                if this.session_cancel.is_cancelled() {
                    this.skill.busy = false;
                    return;
                }
                let Ok(Ok(Some(path))) = answer else {
                    this.skill.busy = false;
                    cx.notify();
                    return;
                };
                let store = this.store.clone();
                let cancel = this.session_cancel.clone();
                let task = cx.background_spawn(async move {
                    cancel
                        .check_cancelled()
                        .map_err(|error| error.to_string())?;
                    store
                        .filesystem()
                        .lock()
                        .map_err(|error| error.to_string())?
                        .save(&path, skill::SKILL_ARCHIVE, None, false)
                        .map_err(|error| error.to_string())?;
                    Ok(path)
                });
                this.finish_skill_task(task, "已保存技能包", cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_skill_task(
        &mut self,
        task: gpui::Task<Result<PathBuf, String>>,
        success: &'static str,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.skill.busy = false;
                this.skill.notice = Some(match result {
                    Ok(path) => format!("{success}：{}", path.display()),
                    Err(error) => format!("操作未完成：{error}"),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
