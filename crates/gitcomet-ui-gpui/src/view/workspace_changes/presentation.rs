//! A blank preview must not imply that unscanned or failed projects are clean.
use super::{GitCometTooltipExt as _, WorkspaceChangesView, components};
use crate::theme::AppTheme;
use gpui::{div, prelude::*, px};

#[derive(Default)]
pub(super) struct RefreshState {
    pub(super) has_snapshot: bool,
    pub(super) manual: bool,
    pub(super) request: Option<gitcomet_core::filesystem::OperationId>,
}

impl WorkspaceChangesView {
    pub(super) fn render_notice(
        &self,
        base: gpui::Stateful<gpui::Div>,
        slot: (usize, usize),
        message: String,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        let (repo_ix, row_ix) = slot;
        let scale = crate::ui_scale::UiScale::current(cx);
        let repo = &self.repositories[repo_ix];
        let repo_id = repo.repo_id;
        let lifetime = repo.lifetime;
        let path = repo.workdir.clone();
        let dismissible = self.outcomes.get(&repo_id) == Some(&message);
        let retryable =
            repo.changes.is_err() && self.scan_failure_message(repo).as_ref() == Some(&message);
        let retry_path = path.clone();
        let expected = message.clone();
        let project =
            crate::workspaces::with_workspace_for_window(cx, self.window_id, |workspace| {
                workspace
                    .projects
                    .as_ref()?
                    .iter()
                    .find(|project| project.workdir == path)
                    .map(|project| project.id)
            })
            .flatten();
        base.pl(scale.px(38.0))
            .gap_1()
            .text_color(theme.colors.foreground.secondary)
            .child(
                div()
                    .id(("workspace_notice_text", row_ix))
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .child(message.clone())
                    .gitcomet_tooltip(theme, message.into()),
            )
            .when(dismissible, |row| {
                row.child(
                    components::Button::new(format!("workspace_dismiss_outcome_{row_ix}"), "")
                        .start_slot(crate::view::icons::svg_icon(
                            "icons/generic_close.svg",
                            theme.colors.foreground.secondary,
                            scale.px(12.0),
                        ))
                        .style(components::ButtonStyle::Subtle)
                        .on_click(theme, cx, move |this, _, _, cx| {
                            cx.stop_propagation();
                            let current_project = crate::workspaces::with_workspace_for_window(
                                cx,
                                this.window_id,
                                |workspace| {
                                    workspace
                                        .projects
                                        .as_ref()?
                                        .iter()
                                        .find(|project| project.workdir == path)
                                        .map(|project| project.id)
                                },
                            )
                            .flatten();
                            if this.owns_workspace(cx)
                                && project == current_project
                                && this.repositories.iter().any(|repo| {
                                    repo.repo_id == repo_id
                                        && repo.lifetime == lifetime
                                        && repo.workdir == path
                                })
                                && this.outcomes.get(&repo_id) == Some(&expected)
                            {
                                this.outcomes.remove(&repo_id);
                                this.rebuild_rows();
                                cx.notify();
                            }
                        })
                        .h(components::in_row_control_height(scale))
                        .gitcomet_tooltip(theme, crate::i18n::tr("Close").into()),
                )
            })
            .when(retryable, |row| {
                row.child(
                    components::Button::new(
                        format!("workspace_retry_read_{row_ix}"),
                        crate::i18n::format!("Retry", "重试"),
                    )
                    .style(components::ButtonStyle::Subtle)
                    .disabled(self.committing || self.scanning)
                    .on_click(theme, cx, move |this, _, _, cx| {
                        cx.stop_propagation();
                        let current = crate::workspaces::with_workspace_for_window(
                            cx,
                            this.window_id,
                            |workspace| {
                                workspace
                                    .projects
                                    .as_ref()?
                                    .iter()
                                    .find(|project| project.workdir == retry_path)
                                    .map(|project| project.id)
                            },
                        )
                        .flatten();
                        if this.owns_workspace(cx)
                            && current == project
                            && this.repositories.iter().any(|repo| {
                                repo.repo_id == repo_id
                                    && repo.lifetime == lifetime
                                    && repo.workdir == retry_path
                                    && repo.changes.is_err()
                            })
                        {
                            this.refresh_from_user(cx);
                        }
                    })
                    .h(components::in_row_control_height(scale)),
                )
            })
            .into_any_element()
    }

    pub(in crate::view) fn preview_placeholder(&self, cx: &gpui::App) -> &'static str {
        if (self.scanning && !self.refresh_state.has_snapshot) || !self.owns_workspace(cx) {
            "Checking workspace changes…"
        } else if !self.unavailable_projects.is_empty()
            || self.repositories.iter().any(|repo| repo.changes.is_err())
        {
            "Some projects could not be read. Check the project list."
        } else if self.repositories.iter().any(|repo| {
            repo.changes
                .as_ref()
                .is_ok_and(|changes| !changes.files.is_empty())
        }) {
            "Select a file on the left to view its diff."
        } else {
            "The current workspace has no uncommitted changes."
        }
    }
}
