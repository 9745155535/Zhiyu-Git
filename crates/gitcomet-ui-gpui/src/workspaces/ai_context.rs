//! One ordered writer per application; later batches always use the latest catalog.
use super::{WorkspaceManager, workspaces};
use gitcomet_core::{filesystem::Filesystem, services::CancellationToken};
use gitcomet_state::session::workspace_ai_context::{EntryKind, io};
use gpui::{App, AppContext as _, BorrowAppContext as _};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct AiIndexSync {
    running: bool,
    pending: BTreeMap<PathBuf, EntryKind>,
    errors: BTreeMap<PathBuf, String>,
    filesystem: Arc<Mutex<Filesystem>>,
}
impl gpui::Global for AiIndexSync {}

#[cfg(test)]
pub(crate) fn is_running(cx: &App) -> bool {
    cx.try_global::<AiIndexSync>()
        .is_some_and(|state| state.running)
}

pub(crate) fn errors(cx: &App) -> Vec<String> {
    cx.try_global::<AiIndexSync>()
        .map(|state| {
            state
                .errors
                .iter()
                .map(|(path, error)| format!("{}：{error}", path.display()))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn request(cx: &mut App) {
    let entries: Vec<_> = workspaces(cx)
        .into_iter()
        .filter_map(|space| {
            let projects = space.projects.as_ref()?;
            if !projects
                .iter()
                .any(|project| project.uses_independent_copy())
            {
                return None;
            }
            let root = space.default_copy_root(&[])?;
            if space.directory.is_none()
                && !projects.iter().any(|project| {
                    project.uses_independent_copy() && project.workdir.starts_with(&root)
                })
            {
                return None;
            }
            let entry = root.parent()?.parent()?.to_owned();
            let kind = if projects.iter().any(|project| project.source == entry) {
                EntryKind::SingleProject
            } else {
                EntryKind::ParentDirectory
            };
            Some((entry, kind))
        })
        .collect();
    enqueue(cx, entries);
}

/// Context changes also synchronize original-directory spaces and removal of
/// their last text. The workspace identity is captured before the UI switches.
pub(crate) fn request_workspace(cx: &mut App, id: gitcomet_state::session::WorkspaceId) {
    let Some(space) = super::workspace(cx, id) else {
        return;
    };
    let Some(root) = space.default_copy_root(&[]) else {
        return;
    };
    let Some(entry) = root
        .parent()
        .and_then(|path| path.parent())
        .map(|path| path.to_owned())
    else {
        return;
    };
    let kind = if space
        .projects
        .as_ref()
        .is_some_and(|projects| projects.iter().any(|project| project.source == entry))
    {
        EntryKind::SingleProject
    } else {
        EntryKind::ParentDirectory
    };
    enqueue(cx, vec![(entry, kind)]);
}

fn enqueue(cx: &mut App, entries: Vec<(PathBuf, EntryKind)>) {
    if entries.is_empty() {
        return;
    }
    if cx.try_global::<AiIndexSync>().is_none() {
        cx.set_global(AiIndexSync::default());
    }
    let start = cx.update_global::<AiIndexSync, _>(|state, _| {
        for (entry, kind) in entries {
            state
                .pending
                .entry(entry)
                .and_modify(|current| {
                    if kind == EntryKind::ParentDirectory {
                        *current = kind;
                    }
                })
                .or_insert(kind);
        }
        if state.running {
            false
        } else {
            state.running = true;
            true
        }
    });
    if !start {
        return;
    }
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        loop {
            let job = cx.update(|app| {
                let spaces = workspaces(app);
                app.update_global::<AiIndexSync, _>(|state, _| {
                    if state.pending.is_empty() {
                        state.running = false;
                        return None;
                    }
                    Some((
                        std::mem::take(&mut state.pending),
                        spaces,
                        state.filesystem.clone(),
                    ))
                })
            });
            let Some((entries, spaces, filesystem)) = job else {
                break;
            };
            let results = cx
                .background_spawn(async move {
                    entries
                        .into_iter()
                        .map(|(entry, kind)| {
                            let result = io::synchronize(
                                entry.clone(),
                                kind,
                                spaces.clone(),
                                &filesystem,
                                &CancellationToken::new(),
                            );
                            (entry, result)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            cx.update(|app| {
                app.update_global::<AiIndexSync, _>(|state, _| {
                    for (entry, result) in results {
                        match result {
                            Ok(()) => {
                                state.errors.remove(&entry);
                            }
                            Err(error) => {
                                state.errors.insert(entry, error);
                            }
                        }
                    }
                });
                app.update_global::<WorkspaceManager, _>(|_, _| {});
            });
        }
    })
    .detach();
}
