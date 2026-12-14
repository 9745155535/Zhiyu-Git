//! Retirement intent survives coalesced writes, late Git workers and restart.
use super::{Change, ManagerState, WorkspaceManager, edit, lock};
use gitcomet_state::session::{Workspace, workspace_recovery};
use gpui::App;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Default)]
pub(super) struct CheckoutRetirements {
    paths: Mutex<BTreeSet<PathBuf>>,
}

pub(super) fn tracked_checkouts(workspaces: &[Workspace]) -> BTreeSet<PathBuf> {
    // A managed folder may have been opened through generic Ctrl+O. Track
    // membership rather than its old flag, so removal still suppresses a
    // pending receipt. Paths outside the managed root never write receipts.
    workspaces
        .iter()
        .flat_map(|workspace| workspace.repositories.iter().cloned())
        .collect()
}

pub(super) fn record_removed_checkouts(manager: &mut ManagerState) {
    let live: BTreeSet<_> = manager
        .workspaces
        .iter()
        .flat_map(|workspace| &workspace.repositories)
        .collect();
    lock(&manager.recovery.paths).extend(
        manager
            .tracked_checkouts
            .iter()
            .filter(|path| !live.contains(path))
            .cloned(),
    );
    manager.tracked_checkouts = tracked_checkouts(&manager.workspaces);
}

pub(super) fn persist_snapshot(
    workspaces: &[Workspace],
    recovery: &CheckoutRetirements,
) -> Result<(), String> {
    // An older snapshot can observe later intent; the session transaction
    // filters out its still-live paths before persisting retirement metadata.
    let retired = lock(&recovery.paths).clone();
    match workspace_recovery::persist_workspaces_with_retirements(workspaces, &retired) {
        Ok(Some(retired)) => {
            if let Some(root) = gitcomet_state::session::managed_workspaces_root() {
                for error in
                    workspace_recovery::acknowledge_workspace_receipts(&root, workspaces, &retired)
                {
                    eprintln!("Failed to update workspace recovery record: {error}");
                }
            }
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(error) => Err(format!(
            "{}\n{error}",
            workspace_recovery::workspace_configuration_file()
                .map(|path| path.display().to_string())
                .unwrap_or_default()
        )),
    }
}

pub(crate) fn pending_checkout_retirements(cx: &App) -> BTreeSet<PathBuf> {
    cx.try_global::<WorkspaceManager>()
        .map(|manager| lock(&manager.state.borrow().recovery.paths).clone())
        .unwrap_or_default()
}

pub(crate) fn ignore_workspace_recovery(cx: &mut App, workdir: &Path) -> bool {
    edit(cx, |manager| {
        if !manager.enabled
            || manager
                .workspaces
                .iter()
                .any(|workspace| workspace.repositories.iter().any(|path| path == workdir))
        {
            return (false, Change::None);
        }
        let inserted = lock(&manager.recovery.paths).insert(workdir.to_path_buf());
        (inserted, Change::of(inserted, false))
    })
}

#[cfg(test)]
mod tests;
