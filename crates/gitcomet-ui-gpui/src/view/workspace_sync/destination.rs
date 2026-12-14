//! A reviewed per-project destination; editing it never runs Git.
use super::{Outcome, SyncMode, SyncRow, WorkspaceSyncView, components, tr};
use crate::{theme::AppTheme, ui_scale::UiScale};
use gitcomet_core::{domain::Upstream, network_target::NetworkTarget};
use gitcomet_state::{session::WorkspaceProject, store::WorkspaceSyncPreview};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};

pub(super) fn operation_error(error: String) -> String {
    for (prefix, message) in [
        (
            "The update completed, but saving its tracking branch failed: ",
            "Update completed, but tracking was not saved.",
        ),
        (
            "The push completed, but saving its tracking branch failed: ",
            "Push completed, but tracking was not saved.",
        ),
    ] {
        if let Some((_, detail)) = error.split_once(prefix) {
            return format!("{}\n{detail}", tr(message));
        }
    }
    error
}

#[derive(Clone)]
pub(super) struct DestinationEditor {
    index: usize,
    project: WorkspaceProject,
    preview: WorkspaceSyncPreview,
    mode: SyncMode,
    remote: Option<String>,
    save_tracking: bool,
    error: Option<String>,
}

fn sole_remote(target: &NetworkTarget) -> Option<String> {
    match target.remotes.as_slice() {
        [remote] => Some(remote.clone()),
        _ => None,
    }
}

fn same_source(old: &WorkspaceSyncPreview, new: &WorkspaceSyncPreview) -> bool {
    let (Ok(a), Ok(b)) = (&old.target, &new.target) else {
        return false;
    };
    old.repo_id == new.repo_id
        && old.lifetime == new.lifetime
        && a.workdir == b.workdir
        && a.common_dir == b.common_dir
        && a.branch == b.branch
        && a.upstream == b.upstream
        && a.default_push == b.default_push
        && a.remotes == b.remotes
        && a.configuration_signature == b.configuration_signature
}

impl WorkspaceSyncView {
    pub(super) fn refresh_destination(
        row: &mut SyncRow,
        previous: Option<&WorkspaceSyncPreview>,
        mode: SyncMode,
    ) {
        if row.explicit_destination
            && previous
                .zip(row.preview.as_ref())
                .is_some_and(|(a, b)| same_source(a, b))
        {
            return;
        }
        if row.explicit_destination {
            row.destination = None;
            row.save_tracking = false;
            return;
        }
        let target = row
            .preview
            .as_ref()
            .and_then(|preview| preview.target.as_ref().ok());
        row.destination = target.and_then(|target| match mode {
            SyncMode::Update => target.upstream.clone(),
            SyncMode::Push => match &target.default_push {
                Ok(Some(destination)) => Some(destination.clone()),
                Ok(None) if target.upstream.is_none() => {
                    sole_remote(target).map(|remote| Upstream {
                        remote,
                        branch: target.branch.clone(),
                    })
                }
                _ => None,
            },
        });
        row.save_tracking =
            mode == SyncMode::Push && target.is_some_and(|target| target.upstream.is_none());
    }

    pub(super) fn open_destination(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.running || self.scanning || self.destination_editor.is_some() {
            return;
        }
        let Some(row) = self
            .rows
            .get(index)
            .filter(|row| self.valid_member(row, cx))
        else {
            return;
        };
        let Some(preview) = row.preview.clone().filter(|preview| preview.target.is_ok()) else {
            return;
        };
        let target = preview.target.as_ref().unwrap();
        let initial = row.destination.as_ref().or(target.upstream.as_ref());
        let remote = initial
            .map(|destination| destination.remote.clone())
            .or_else(|| sole_remote(target));
        let branch = initial
            .map(|destination| destination.branch.clone())
            .unwrap_or_else(|| target.branch.clone());
        self.destination_editor = Some(DestinationEditor {
            index,
            project: row.project.clone(),
            preview,
            mode: self.mode,
            remote,
            save_tracking: row.save_tracking,
            error: None,
        });
        self.destination_branch
            .update(cx, |input, cx| input.set_text(branch, cx));
        let focus = self.destination_branch.read(cx).focus_handle();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn editor_row(&self, editor: &DestinationEditor) -> Option<&SyncRow> {
        self.rows.get(editor.index).filter(|row| {
            row.project.id == editor.project.id
                && row.project.workdir == editor.project.workdir
                && row.project.source == editor.project.source
                && row.preview.as_ref() == Some(&editor.preview)
                && editor.mode == self.mode
        })
    }

    fn can_save_destination(&self, cx: &gpui::App) -> bool {
        self.destination_editor.as_ref().is_some_and(|editor| {
            self.editor_row(editor).is_some()
                && editor.preview.target.as_ref().is_ok_and(|target| {
                    editor
                        .remote
                        .as_ref()
                        .is_some_and(|remote| target.remotes.contains(remote))
                })
                && gitcomet_core::branch_name::is_valid_branch_name(
                    self.destination_branch.read(cx).text().trim(),
                )
        })
    }

    fn save_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.destination_editor.clone() else {
            return;
        };
        let allowed = self
            .editor_row(&editor)
            .is_some_and(|row| self.valid_member(row, cx));
        if !allowed || !self.can_save_destination(cx) {
            self.destination_editor.as_mut().unwrap().error = Some(
                tr("Project membership or destination changed. Cancel and refresh the review.")
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        let row = &mut self.rows[editor.index];
        row.destination = Some(Upstream {
            remote: editor.remote.unwrap(),
            branch: self.destination_branch.read(cx).text().trim().to_owned(),
        });
        row.explicit_destination = true;
        row.save_tracking = editor.save_tracking;
        row.selected = true;
        row.outcome = Outcome::Ready;
        self.close_destination(window, cx);
    }

    fn close_destination(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.destination_editor = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn choose_destination_remote(&self, window: &mut Window, cx: &mut Context<Self>) {
        use gitcomet_extension_api::{HostedAction, HostedMenuItem};
        let Some(editor) = self.destination_editor.clone() else {
            return;
        };
        let Some(target) = editor.preview.target.as_ref().ok() else {
            return;
        };
        let Ok(Some(host)) = self.root.read_with(cx, |root, _| {
            root.extension_window
                .as_ref()
                .map(|extension| extension.host())
        }) else {
            return;
        };
        let items = target
            .remotes
            .iter()
            .map(|remote| {
                let weak = cx.weak_entity();
                let remote = remote.clone();
                let editor = editor.clone();
                HostedMenuItem::action(HostedAction::new(remote.clone(), move |cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if !this.owns_workspace(cx) || this.running || this.scanning {
                            return;
                        }
                        if let Some(current) = this.destination_editor.as_mut().filter(|current| {
                            current.project.id == editor.project.id
                                && current.preview == editor.preview
                                && current.mode == editor.mode
                        }) {
                            current.remote = Some(remote.clone());
                            current.error = None;
                            cx.notify();
                        }
                    });
                }))
            })
            .collect();
        let _ = host.open_menu(window.mouse_position(), items, cx);
    }

    pub(super) fn destination_panel(
        &mut self,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.destination_editor.clone()?;
        let target = editor.preview.target.as_ref().ok()?;
        let tracking = target
            .upstream
            .as_ref()
            .map(|upstream| format!("{}/{}", upstream.remote, upstream.branch))
            .unwrap_or_else(|| tr("No tracking branch").to_owned());
        let scale = UiScale::current(cx);
        let mark = if editor.save_tracking {
            components::SelectionMark::Checked
        } else {
            components::SelectionMark::Unchecked
        };
        Some(div().id("workspace_sync_destination_editor").flex_none().flex().flex_col().gap_2().p_3().border_b_1().border_color(theme.colors.stroke.subtle)
            .child(format!("{} · {} · {}", tr(match self.mode { SyncMode::Update => "Update source", SyncMode::Push => "Push destination" }), editor.project.name, target.branch))
            .child(div().flex().items_center().gap_2()
                .child(components::Button::new("workspace_sync_destination_remote", editor.remote.clone().unwrap_or_else(|| tr("Choose remote").to_owned())).style(components::ButtonStyle::Subtle).on_click(theme, cx, |this, _, window, cx| this.choose_destination_remote(window, cx)).min_w(scale.px(100.0)))
                .child(div().flex_1().min_w(px(0.0)).child(self.destination_branch.clone())))
            .children(Self::destination_choice_hint(&editor, target, theme))
            .child(format!("{}: {tracking}", tr("Current tracking branch")))
            .child(components::Button::new("workspace_sync_save_tracking", tr("Save this destination as the branch's tracking target after success"))
                .style(components::ButtonStyle::Subtle).start_slot(components::ButtonSlot::custom(move |disabled| components::selection_mark(theme, scale, mark, disabled)))
                .on_click(theme, cx, |this, _, _, cx| { if let Some(editor) = this.destination_editor.as_mut() { editor.save_tracking = !editor.save_tracking; cx.notify(); } }))
            .child(div().text_size(theme.ui_text(12.0)).text_color(theme.colors.foreground.secondary).child(tr("Applying this target does not run Git. Unchecked tracking keeps the current branch configuration.")))
            .when_some(editor.error, |panel, error| panel.child(div().debug_selector(|| "workspace_sync_destination_error".to_owned()).child(error)))
            .child(div().flex().justify_end().gap_2()
                .child(components::Button::new("workspace_sync_destination_cancel", tr("Cancel")).style(components::ButtonStyle::Subtle).on_click(theme, cx, |this, _, window, cx| this.close_destination(window, cx)))
                .child(components::Button::new("workspace_sync_destination_save", tr("Apply target")).style(components::ButtonStyle::Filled).disabled(!self.can_save_destination(cx)).on_click(theme, cx, |this, _, window, cx| this.save_destination(window, cx))))
            .into_any_element())
    }

    fn destination_choice_hint(
        editor: &DestinationEditor,
        target: &NetworkTarget,
        theme: AppTheme,
    ) -> Option<AnyElement> {
        (editor.remote.is_none() && target.remotes.len() > 1).then(|| {
            div()
                .debug_selector(|| "workspace_sync_choose_remote_hint".to_owned())
                .text_size(theme.design_text(14.0))
                .text_color(theme.colors.foreground.secondary)
                .child(match editor.mode {
                    SyncMode::Push => crate::i18n::format!(
                        "This project has multiple remotes. Choose the remote for this push.",
                        "此项目有多个远程仓库，请选择本次推送的目标。"
                    ),
                    SyncMode::Update => crate::i18n::format!(
                        "This project has multiple remotes. Choose the remote for this update.",
                        "此项目有多个远程仓库，请选择本次拉取的来源。"
                    ),
                })
                .into_any_element()
        })
    }
}
