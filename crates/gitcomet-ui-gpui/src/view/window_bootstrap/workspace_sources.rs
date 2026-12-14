//! Validate new source entries before opening them in a native workspace.
use super::{App, GitCometViewMode, SharedString, filter_initial_entries, session};
use std::path::PathBuf;

pub(super) fn prepare(
    cx: &App,
    mode: GitCometViewMode,
    workspace_id: Option<session::WorkspaceId>,
    ui: &mut session::UiSession,
    initial: &mut Option<PathBuf>,
) -> (Vec<SharedString>, Vec<PathBuf>) {
    if mode != GitCometViewMode::Normal {
        return (Vec::new(), Vec::new());
    }
    let denials = filter_initial_entries(cx, workspace_id, ui, initial);
    let mut sources = Vec::new();
    if !crate::workspaces::native_workspaces_enabled(cx) {
        return (denials, sources);
    }
    if workspace_id.is_none() {
        sources.append(&mut ui.open_repos);
        ui.active_repo = None;
    }
    if let Some(path) = initial.as_ref() {
        let saved = workspace_id.and_then(|id| crate::workspaces::workspace(cx, id));
        let registered = saved
            .as_ref()
            .is_some_and(|workspace| workspace.repositories.contains(path));
        if !registered {
            if !sources.contains(path) {
                sources.push(path.clone());
            }
            ui.open_repos.retain(|root| root != path);
            if ui.active_repo.as_ref() == Some(path) {
                ui.active_repo = None;
            }
            *initial = None;
        }
    }
    (denials, sources)
}
