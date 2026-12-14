//! The workspace Diff header follows the preview's repository, not the active tab.
use super::{GitCometTooltipExt as _, GitCometView, workspace_branches};
use crate::{i18n::tr, ui_scale::UiScale};
use gitcomet_core::domain::DiffArea;
use gpui::{AnyElement, FontWeight, div, prelude::*};

impl GitCometView {
    pub(super) fn workspace_preview_header(&self, cx: &mut gpui::Context<Self>) -> AnyElement {
        let theme = self.theme;
        let scale = UiScale::current(cx);
        let preview = self.repositories.changes.preview.as_ref();
        let repo = preview.and_then(|preview| {
            self.state
                .repos
                .iter()
                .find(|repo| repo.id == preview.repo_id && repo.lifetime() == preview.lifetime)
        });
        let captured = preview.and_then(|preview| preview.project.as_ref());
        let project = repo.and_then(|repo| {
            let (workspace, expected) = captured?;
            crate::workspaces::workspace_for_window(cx, self.window_handle.window_id())
                .filter(|space| space.id == *workspace)
                .and_then(|space| space.projects)
                .and_then(|projects| {
                    projects.into_iter().find(|p| {
                        p.id == expected.id
                            && p.workdir == expected.workdir
                            && p.workdir == repo.spec.workdir
                            && p.source == expected.source
                            && p.usage() == expected.usage()
                    })
                })
        });
        let stale = captured.is_some() && project.is_none();
        let name = captured.map(|(_, p)| p.name.clone()).or_else(|| {
            repo.and_then(|repo| repo.spec.workdir.file_name())
                .map(|name| name.to_string_lossy().into_owned())
        });
        let path = preview
            .and_then(|p| p.path.as_ref())
            .map(|p| p.display().to_string());
        let branch = repo.and_then(|repo| repo.head_branch.ready()).cloned();
        let mut header = div()
            .id("workspace_preview_header")
            .debug_selector(|| "workspace_preview_header".to_owned())
            .flex_none()
            .h(scale.px(48.0))
            .px(scale.px(20.0))
            .flex()
            .items_center()
            .gap(scale.px(12.0))
            .min_w(scale.px(0.0))
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .text_size(theme.design_text(18.0))
            .text_color(theme.colors.foreground.primary);
        if let Some(name) = name {
            header = header
                .child(super::icons::svg_icon(
                    "icons/folder.svg",
                    theme.colors.foreground.primary,
                    scale.px(22.0),
                ))
                .child(
                    div()
                        .flex_none()
                        .max_w(scale.px(200.0))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name),
                )
                .child(
                    div()
                        .text_color(theme.colors.foreground.secondary)
                        .child("/"),
                );
        }
        header = header.child(
            div()
                .debug_selector(|| "workspace_preview_relative_path".to_owned())
                .flex_1()
                .min_w(scale.px(0.0))
                .truncate()
                .child(path.unwrap_or_default()),
        );
        if let Some(preview) = preview {
            header = header.gitcomet_tooltip(theme, preview.label.clone().into());
            if let Some(area) = preview.area {
                header = header.child(
                    div()
                        .flex_none()
                        .text_size(theme.design_text(14.0))
                        .text_color(theme.colors.foreground.secondary)
                        .child(tr(match area {
                            DiffArea::Staged => "Staged",
                            DiffArea::Unstaged => "Unstaged",
                        })),
                );
            }
        }
        if stale {
            header = header.child(
                div()
                    .flex_none()
                    .text_size(theme.design_text(14.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(crate::i18n::format!(
                        "Project changed. Reselect the file.",
                        "项目已变化，请重新选择文件。"
                    )),
            );
        } else if let Some(project) = project {
            header = header.child(workspace_branches::branch_button(
                "workspace_preview_branch".into(),
                project,
                branch,
                workspace_branches::BranchButtonOptions {
                    max_width: Some(180.0),
                    disabled: repo.is_none(),
                    composite: false,
                },
                cx.weak_entity(),
                cx,
            ));
        }
        header.into_any_element()
    }
}
