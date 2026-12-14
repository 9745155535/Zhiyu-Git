use super::{RevertReview, components, error_text};
use crate::{i18n::tr, theme::AppTheme, ui_scale::UiScale};
use gitcomet_core::workspace_revert::WorkspaceRevertMode;
use gitcomet_state::store::WorkspaceRevertAction;
use gpui::{AnyElement, Render, Window, div, prelude::*};

impl Render for RevertReview {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        let selected_mode = self.mode;
        let list_height = (window.viewport_size().height - scale.px(440.0))
            .clamp(scale.px(60.0), scale.px(260.0));
        div().debug_selector(|| "workspace_revert_review".into())
            .flex().flex_col().gap_2().w_full().min_w(scale.px(0.0))
            .text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.primary)
            .child(div().child(tr("Reverts only the listed files' uncommitted changes. Commit history is preserved.")))
            .child(div().flex().flex_wrap().gap_2().children([
                (WorkspaceRevertMode::KeepStaging, "workspace_revert_keep_index", "Keep staging"),
                (WorkspaceRevertMode::IncludeStaging, "workspace_revert_include_index", "Include selected staging"),
            ].into_iter().map(|(mode, id, label)| {
                components::Button::new(id, tr(label)).style(components::ButtonStyle::Subtle)
                    .start_slot(components::ButtonSlot::custom(move |disabled| components::selection_mark(theme, scale,
                        if selected_mode == mode { components::SelectionMark::Checked } else { components::SelectionMark::Unchecked }, disabled)))
                    .disabled(self.scanning || self.running || self.finished)
                    .on_click(theme, cx, move |review, _, _, cx| { review.mode = mode; review.prepare(cx); })
            })))
            .child(div().text_color(theme.colors.foreground.secondary).child(tr(match self.mode {
                WorkspaceRevertMode::KeepStaging => "Keep staging; restore working files from the staging area",
                WorkspaceRevertMode::IncludeStaging => "Include selected staged changes; restore files from HEAD",
            })))
            .child(div().id("workspace_revert_paths").debug_selector(|| "workspace_revert_paths".into())
                .max_h(list_height).overflow_y_scroll().flex().flex_col().gap_2()
                .children((0..self.requests.len()).map(|index| self.project_row(index, theme))))
            .child(components::Button::new("workspace_revert_trash", tr("Move listed new files to Trash (otherwise keep them)"))
                .style(components::ButtonStyle::Subtle)
                .start_slot(components::ButtonSlot::custom({ let selected = self.trash_files; move |disabled| components::selection_mark(theme, scale,
                    if selected { components::SelectionMark::Checked } else { components::SelectionMark::Unchecked }, disabled) }))
                .disabled(self.scanning || self.running || self.finished)
                .on_click(theme, cx, |review, _, _, cx| { review.trash_files = !review.trash_files; cx.notify(); }))
            .child(div().text_color(theme.colors.foreground.secondary).child(tr("Files can be recovered through Undo. Including staging changes the selected index entries; file Undo does not restore staging. Closing this dialog cancels unfinished work.")))
            .when(!self.current(cx), |panel| panel.child(div().text_color(theme.colors.status.warning.foreground)
                .child(tr("The selected files or project changed. Refresh and select them again."))))
            .when_some(self.notice.clone(), |panel, message| panel.child(div().text_color(theme.colors.status.warning.foreground).child(message)))
            .child(components::Button::new("workspace_revert_start", tr(if self.running { "Reverting…" } else if self.finished { "Finished" } else { "Revert listed changes" }))
                .disabled(!self.ready(cx)).on_click(theme, cx, |review, _, _, cx| review.start(cx)))
    }
}

impl RevertReview {
    fn project_row(&self, index: usize, theme: AppTheme) -> AnyElement {
        let request = &self.requests[index];
        let name = request
            .plan
            .project
            .as_ref()
            .map(|project| project.name.clone())
            .unwrap_or_else(|| {
                request
                    .plan
                    .workdir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        let mut row = div()
            .flex()
            .flex_col()
            .gap_1()
            .border_t_1()
            .border_color(theme.colors.stroke.subtle)
            .pt_2()
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(name))
            .child(
                div()
                    .text_color(theme.colors.foreground.secondary)
                    .child(request.plan.workdir.to_string_lossy().into_owned()),
            );
        match &self.previews[index] {
            None => row = row.child(tr("Checking selected files…")),
            Some(Err(error)) => {
                row = row
                    .child(
                        div()
                            .text_color(theme.colors.status.danger.foreground)
                            .child(error_text(error)),
                    )
                    .children(
                        request
                            .plan
                            .selection
                            .paths
                            .iter()
                            .map(|path| div().child(path.to_string_lossy().into_owned())),
                    )
            }
            Some(Ok(preview)) => {
                row = row.children(preview.paths().iter().map(|path| {
                    let action = match path.action {
                        WorkspaceRevertAction::Restore => "Restore working file",
                        WorkspaceRevertAction::TrashRequired => {
                            "New staged file: requires Trash confirmation"
                        }
                        WorkspaceRevertAction::TrashOptional if self.trash_files => {
                            "New file: move to Trash"
                        }
                        WorkspaceRevertAction::TrashOptional => "New file: keep",
                        WorkspaceRevertAction::Keep if path.index_changed => {
                            "Restore selected staging; working file already matches"
                        }
                        WorkspaceRevertAction::Keep => "Already matches; no file changes",
                    };
                    div()
                        .flex()
                        .flex_col()
                        .child(path.path.to_string_lossy().into_owned())
                        .child(
                            div()
                                .text_color(theme.colors.foreground.secondary)
                                .child(tr(action)),
                        )
                }));
            }
        }
        row.when_some(self.results[index].clone(), |row, result| {
            row.child(div().child(result))
        })
        .into_any_element()
    }
}
