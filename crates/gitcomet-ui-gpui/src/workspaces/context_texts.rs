use super::{Change, ai_context, edit};
use gitcomet_state::session::{Workspace, WorkspaceContextText, WorkspaceId};
use gpui::App;

fn edit_text<T>(
    cx: &mut App,
    id: WorkspaceId,
    action: impl FnOnce(&mut Workspace) -> Result<T, String>,
) -> Result<T, String> {
    let (result, changed) = edit(cx, |manager| {
        let Some(index) = manager.workspace_index(id).filter(|_| manager.enabled) else {
            return (
                (Err("工作空间已不存在，请重新打开。".into()), false),
                Change::None,
            );
        };
        let space = &mut manager.workspaces[index];
        let before = space.contexts.clone();
        let result = action(space);
        let changed = before != space.contexts;
        (
            (result, changed),
            if changed {
                Change::Persist
            } else {
                Change::None
            },
        )
    });
    if changed {
        ai_context::request_workspace(cx, id);
    }
    result
}

pub(crate) fn create_workspace_context(
    cx: &mut App,
    id: WorkspaceId,
) -> Result<WorkspaceContextText, String> {
    edit_text(cx, id, |space| {
        space.enable_project_catalog();
        Ok(space.add_context())
    })
}

pub(crate) fn update_workspace_context(
    cx: &mut App,
    id: WorkspaceId,
    expected: &WorkspaceContextText,
    name: &str,
    content: &str,
) -> Result<WorkspaceContextText, String> {
    edit_text(cx, id, |space| {
        space.update_context(expected, name, content)
    })
}

pub(crate) fn delete_workspace_context(
    cx: &mut App,
    id: WorkspaceId,
    expected: &WorkspaceContextText,
) -> Result<(), String> {
    edit_text(cx, id, |space| space.remove_context(expected))
}
