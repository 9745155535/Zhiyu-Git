use super::{Change, edit, replace_if_changed, update_workspace, workspaces};
use gitcomet_state::session::{Workspace, WorkspaceId, WorkspaceProject};
use gpui::App;
use std::borrow::BorrowMut;

pub(crate) fn native_project_navigation(cx: &App, window: gpui::WindowId) -> bool {
    super::native_workspaces_enabled(cx)
        && super::with_workspace_for_window(cx, window, |workspace| workspace.projects.is_some())
            .unwrap_or(false)
}

pub(crate) fn project_name_for_window(
    cx: &App,
    window: gpui::WindowId,
    workdir: &std::path::Path,
) -> Option<gpui::SharedString> {
    super::with_workspace_for_window(cx, window, |workspace| {
        workspace
            .project_name(workdir)
            .map(|name| gpui::SharedString::from(name.to_owned()))
    })
    .flatten()
}

pub(crate) fn enable_workspace_catalog<C: BorrowMut<App>>(cx: &mut C, id: WorkspaceId) -> bool {
    update_workspace(cx, id, Workspace::enable_project_catalog)
}

pub(crate) fn checkout_available_for(cx: &App, id: WorkspaceId, workdir: &std::path::Path) -> bool {
    let independent = workspaces(cx)
        .iter()
        .find(|workspace| workspace.id == id)
        .and_then(|workspace| workspace.projects.as_ref())
        .and_then(|projects| projects.iter().find(|project| project.workdir == workdir))
        .is_some_and(WorkspaceProject::uses_independent_copy);
    checkout_available_for_usage(cx, id, workdir, independent)
}

fn checkout_available_for_usage(
    cx: &App,
    id: WorkspaceId,
    workdir: &std::path::Path,
    independent: bool,
) -> bool {
    let saved = workspaces(cx);
    let others: Vec<_> = saved
        .iter()
        .filter(|workspace| {
            workspace.id != id && workspace.repositories.iter().any(|path| path == workdir)
        })
        .collect();
    if others.iter().any(|workspace| {
        independent
            || workspace.projects.as_ref().is_some_and(|projects| {
                projects
                    .iter()
                    .any(|project| project.workdir == workdir && project.uses_independent_copy())
            })
    }) {
        return false;
    }
    if !others.is_empty() {
        return true;
    }
    saved.iter().any(|workspace| {
        workspace.id == id && workspace.repositories.iter().any(|path| path == workdir)
    }) || !crate::app::checkout_reserved_by_other_window(cx, id, workdir)
}

/// Restore shared original directories while protecting exclusively owned copies.
pub(crate) fn workspace_restore_paths(
    cx: &App,
    id: Option<WorkspaceId>,
    paths: Vec<std::path::PathBuf>,
) -> Vec<std::path::PathBuf> {
    let workspace = id.and_then(|id| super::workspace(cx, id));
    paths
        .into_iter()
        .filter(|path| {
            id.is_none_or(|id| checkout_available_for(cx, id, path))
                && workspace.as_ref().is_none_or(|workspace| {
                    workspace.projects.as_ref().is_none_or(|projects| {
                        projects.iter().any(|project| project.workdir == *path)
                    })
                })
        })
        .collect()
}

pub(crate) fn workspace_needs_checkout_repair(cx: &App, workspace: &Workspace) -> bool {
    workspace
        .repositories
        .iter()
        .any(|path| !checkout_available_for(cx, workspace.id, path))
}

/// Replace a conflicted catalog entry only after Git has prepared its checkout.
/// Retain the project identity, name, position, draft, and collapsed folders.
pub(crate) fn replace_workspace_checkout(
    cx: &mut App,
    id: WorkspaceId,
    original: &WorkspaceProject,
    mut prepared: WorkspaceProject,
) -> bool {
    if prepared.workdir == original.workdir
        || prepared.source != original.source
        || (prepared.uses_independent_copy() && (!prepared.managed || !prepared.independent))
        || !checkout_available_for_usage(
            cx,
            id,
            &prepared.workdir,
            prepared.uses_independent_copy(),
        )
    {
        return false;
    }
    update_workspace(cx, id, |workspace| {
        workspace.enable_project_catalog();
        let Some(project) = workspace
            .projects
            .as_mut()
            .unwrap()
            .iter_mut()
            .find(|project| {
                let mut expected = original.clone();
                expected.history.clone_from(&project.history);
                *project == &expected
            })
        else {
            return false;
        };
        if workspace.repositories.contains(&prepared.workdir) {
            return false;
        }
        prepared.id = original.id;
        prepared.name.clone_from(&original.name);
        prepared.history.clone_from(&project.history);
        for path in &mut workspace.repositories {
            if *path == original.workdir {
                path.clone_from(&prepared.workdir);
            }
        }
        if workspace.active_repository.as_ref() == Some(&original.workdir) {
            workspace.active_repository = Some(prepared.workdir.clone());
        }
        for path in &mut workspace.changes_ui.collapsed_repositories {
            if *path == original.workdir {
                path.clone_from(&prepared.workdir);
            }
        }
        for (path, _) in &mut workspace.changes_ui.collapsed_folders {
            if *path == original.workdir {
                path.clone_from(&prepared.workdir);
            }
        }
        *project = prepared;
        true
    })
}

/// Transfer catalog ownership as one edit before the receiving window opens
/// the checkout. Temporary source-store snapshots cannot re-add it afterwards.
pub(crate) fn transfer_workspace_project(
    cx: &mut App,
    source_window: gpui::WindowId,
    target_window: gpui::WindowId,
    path: &std::path::Path,
) -> bool {
    edit(cx, |manager| {
        if !manager.enabled {
            return (true, Change::None);
        }
        let target_id = manager
            .window_workspaces
            .get(&target_window)
            .copied()
            .unwrap_or_default();
        let Some(source_id) = manager.window_workspaces.get(&source_window).copied() else {
            // A temporary tab may already belong to this saved destination.
            // Consolidating it closes the temporary window without creating a
            // second catalog or borrowing another workspace's checkout.
            let destination_owns_path = manager.workspace_index(target_id).is_some_and(|index| {
                manager.workspaces[index]
                    .repositories
                    .iter()
                    .any(|root| root == path)
            });
            return (destination_owns_path, Change::None);
        };
        let Some(source_index) = manager.workspace_index(source_id) else {
            return (false, Change::None);
        };
        if source_id == target_id
            || manager.workspaces.iter().any(|workspace| {
                workspace.id != source_id
                    && workspace.id != target_id
                    && workspace.repositories.iter().any(|root| root == path)
            })
        {
            return (false, Change::None);
        }
        let project = manager.workspaces[source_index]
            .projects
            .as_ref()
            .and_then(|projects| projects.iter().find(|project| project.workdir == path))
            .cloned()
            .unwrap_or_else(|| WorkspaceProject::existing(path.to_path_buf()));
        if !manager.workspaces[source_index]
            .repositories
            .iter()
            .any(|root| root == path)
        {
            return (false, Change::None);
        }
        let source = &mut manager.workspaces[source_index];
        source.enable_project_catalog();
        source.repositories.retain(|root| root != path);
        source
            .projects
            .as_mut()
            .unwrap()
            .retain(|project| project.workdir != path);
        if source.active_repository.as_deref() == Some(path) {
            source.active_repository = source.repositories.first().cloned();
        }
        let target_index = if let Some(index) = manager.workspace_index(target_id) {
            index
        } else {
            let mut target = Workspace::new(Vec::new());
            target.id = target_id;
            target.enable_project_catalog();
            target.last_activation_order = manager.allocate_activation_order();
            manager.workspaces.push(target);
            manager.workspaces.len() - 1
        };
        let target = &mut manager.workspaces[target_index];
        target.enable_project_catalog();
        if !target.repositories.contains(&project.workdir) {
            target.repositories.push(project.workdir.clone());
            target.projects.as_mut().unwrap().push(project);
        }
        manager.window_workspaces.insert(target_window, target_id);
        (true, Change::Persist)
    })
}

pub(crate) fn create_native_workspace<C: BorrowMut<App>>(
    cx: &mut C,
    name: &str,
) -> Option<Workspace> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    edit(cx, |manager| {
        if !manager.enabled {
            return (None, Change::None);
        }
        let mut workspace = Workspace::native(name);
        workspace.last_activation_order = manager.allocate_activation_order();
        manager.workspaces.push(workspace.clone());
        (Some(workspace), Change::Persist)
    })
}

pub(crate) fn register_native_workspace(cx: &mut App, workspace: Workspace) -> bool {
    edit(cx, |manager| {
        if !manager.enabled
            || manager
                .workspaces
                .iter()
                .any(|saved| saved.id == workspace.id)
        {
            return (false, Change::None);
        }
        manager.workspaces.push(workspace);
        (true, Change::Persist)
    })
}

/// Changes only the destination for future copies; existing project paths and
/// source directories are deliberately left untouched. Saving uses the same
/// ordered writer/error feedback as all other workspace settings.
pub(crate) fn set_workspace_copy_root<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    root: Option<std::path::PathBuf>,
) -> Result<bool, String> {
    if root.as_ref().is_some_and(|path| !path.is_absolute()) {
        return Err(crate::i18n::format!(
            "Choose an absolute folder for new project copies.",
            "请选择新项目副本的绝对目录。"
        ));
    }
    if super::workspace(cx.borrow_mut(), workspace_id).is_none() {
        return Err(crate::i18n::format!(
            "The workspace no longer exists.",
            "工作空间已不存在，请重新打开。"
        ));
    }
    Ok(update_workspace(cx, workspace_id, |workspace| {
        replace_if_changed(&mut workspace.copy_root, root)
    }))
}

pub(crate) fn remember_workspace_directory(
    cx: &mut App,
    id: WorkspaceId,
    directory: std::path::PathBuf,
) -> bool {
    if !directory.is_absolute() {
        return false;
    }
    update_workspace(cx, id, |workspace| {
        if workspace.directory.is_some() {
            return false;
        }
        workspace.directory = Some(directory);
        true
    })
}

/// Registration is explicit; viewing another worktree must not add a project.
pub(crate) fn register_prepared_workspace_project(
    cx: &mut App,
    workspace_id: WorkspaceId,
    project: WorkspaceProject,
    replaces: Option<&WorkspaceProject>,
) -> bool {
    if project.managed && super::pending_checkout_retirements(cx).contains(&project.workdir) {
        return false;
    }
    let independent = project.uses_independent_copy();
    let accepted = if let Some(original) = replaces {
        replace_workspace_checkout(cx, workspace_id, original, project)
    } else {
        register_workspace_projects(cx, workspace_id, vec![project])
    };
    if accepted && independent {
        // The caller may still remember the opened folder after registration.
        cx.defer(super::ai_context::request);
    }
    accepted
}

/// Registration is explicit; viewing another worktree must not add a project.
pub(crate) fn register_workspace_projects<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    projects: Vec<WorkspaceProject>,
) -> bool {
    if projects.iter().any(|project| {
        !checkout_available_for_usage(
            cx.borrow_mut(),
            workspace_id,
            &project.workdir,
            project.uses_independent_copy(),
        )
    }) {
        return false;
    }
    if !workspaces(cx.borrow_mut())
        .iter()
        .any(|workspace| workspace.id == workspace_id)
    {
        return false;
    }
    update_workspace(cx, workspace_id, |workspace| {
        let mut changed = workspace.enable_project_catalog();
        let catalog = workspace.projects.as_mut().unwrap();
        for project in projects {
            if let Some(existing) = catalog.iter_mut().find(|p| p.workdir == project.workdir) {
                // A later generic open must not erase an imported display name.
                if existing.name.is_empty() {
                    existing.name = project.name;
                    changed = true;
                }
                continue;
            }
            if !workspace.repositories.contains(&project.workdir) {
                workspace.repositories.push(project.workdir.clone());
            }
            catalog.push(project);
            changed = true;
        }
        changed
    });
    true
}

/// Forget membership only. Checkouts, branches and repository contents remain.
pub(crate) fn remove_workspace_project<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    workdir: &std::path::Path,
) -> bool {
    update_workspace(cx, workspace_id, |workspace| {
        if !workspace.repositories.iter().any(|path| path == workdir) {
            return false;
        }
        workspace.enable_project_catalog();
        workspace.repositories.retain(|path| path != workdir);
        workspace
            .projects
            .as_mut()
            .unwrap()
            .retain(|project| project.workdir != workdir);
        if workspace.active_repository.as_deref() == Some(workdir) {
            workspace.active_repository = workspace.repositories.first().cloned();
        }
        workspace.changes_ui = workspace.changes_ui.retained_for(&workspace.repositories);
        true
    })
}

pub(crate) fn set_workspace_project_name<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    workdir: &std::path::Path,
    name: &str,
) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    update_workspace(cx, workspace_id, |workspace| {
        workspace.enable_project_catalog();
        let Some(project) = workspace
            .projects
            .as_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p.workdir == workdir)
        else {
            return false;
        };
        replace_if_changed(&mut project.name, name.to_owned())
    })
}

/// Apply a reviewed import name only to the exact catalog entry previewed.
pub(crate) fn rename_workspace_project_from_import<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    expected: &WorkspaceProject,
    name: &str,
) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    edit(cx, |manager| {
        let Some(index) = manager
            .workspace_index(workspace_id)
            .filter(|_| manager.enabled)
        else {
            return (false, Change::None);
        };
        let Some(project) = manager.workspaces[index]
            .projects
            .as_mut()
            .and_then(|projects| {
                projects.iter_mut().find(|project| {
                    let mut reviewed = expected.clone();
                    reviewed.history.clone_from(&project.history);
                    **project == reviewed
                })
            })
        else {
            return (false, Change::None);
        };
        let changed = replace_if_changed(&mut project.name, name.to_owned());
        (true, Change::of(changed, false))
    })
}

/// Observe only a catalog project's checkout. Navigation to an unrelated Git
/// worktree cannot rewrite the saved branch combination or membership.
pub(crate) fn record_workspace_project_branch<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    workdir: &std::path::Path,
    branch: Option<String>,
) -> bool {
    update_workspace(cx, workspace_id, |workspace| {
        let Some(project) = workspace
            .projects
            .as_mut()
            .and_then(|projects| projects.iter_mut().find(|p| p.workdir == workdir))
        else {
            return false;
        };
        replace_if_changed(&mut project.branch, branch)
    })
}

pub(crate) fn record_workspace_project_history<C: BorrowMut<App>>(
    cx: &mut C,
    workspace_id: WorkspaceId,
    project_id: u128,
    workdir: &std::path::Path,
    view: gitcomet_state::session::WorkspaceHistoryView,
) -> bool {
    update_workspace(cx, workspace_id, |workspace| {
        let Some(project) = workspace.projects.as_mut().and_then(|projects| {
            projects
                .iter_mut()
                .find(|project| project.id.as_u128() == project_id && project.workdir == workdir)
        }) else {
            return false;
        };
        replace_if_changed(&mut project.history, Some(view))
    })
}
