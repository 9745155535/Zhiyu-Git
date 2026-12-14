//! Ordered save results reach the UI without blocking it or replaying snapshots.
use super::{
    Change, WorkspaceManager, WorkspaceWriter, edit,
    recovery::{self, CheckoutRetirements},
};
use gpui::{App, BorrowAppContext};
use std::sync::Arc;

pub(super) fn spawn_writer(
    cx: &mut App,
    recovery: Arc<CheckoutRetirements>,
) -> Arc<WorkspaceWriter> {
    let results = listen_for_save_results(cx, recovery.clone());
    WorkspaceWriter::spawn(Box::new(move |workspaces| {
        let result = recovery::persist_snapshot(workspaces, &recovery);
        let _ = results.try_send(result);
    }))
}

fn listen_for_save_results(
    cx: &mut App,
    expected: Arc<CheckoutRetirements>,
) -> smol::channel::Sender<Result<(), String>> {
    let (sender, receiver) = smol::channel::unbounded();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        while let Ok(result) = receiver.recv().await {
            let expected = expected.clone();
            cx.update(move |app| apply_save_result(app, &expected, result));
        }
    })
    .detach();
    sender
}

fn apply_save_result(
    cx: &mut App,
    expected: &Arc<CheckoutRetirements>,
    result: Result<(), String>,
) {
    let Some(manager) = cx.try_global::<WorkspaceManager>() else {
        return;
    };
    let changed = {
        let mut state = manager.state.borrow_mut();
        if !Arc::ptr_eq(&state.recovery, expected) {
            return;
        }
        let error = result.err();
        let changed = state.save_error != error || state.save_retrying;
        state.save_error = error;
        state.save_retrying = false;
        changed
    };
    if changed {
        cx.update_global::<WorkspaceManager, _>(|_, _| {});
    }
}

pub(crate) fn retry_workspace_save(cx: &mut App) {
    edit(cx, |manager| {
        if !manager.enabled {
            return ((), Change::None);
        }
        manager.save_retrying = manager.writer.is_some();
        ((), Change::Persist)
    });
}

pub(crate) fn workspace_save_barrier(cx: &App) -> gpui::Task<()> {
    let writer = cx
        .try_global::<WorkspaceManager>()
        .and_then(|manager| manager.state.borrow().writer.clone());
    cx.background_executor().spawn(async move {
        if let Some(writer) = writer {
            writer.finish_pending();
        }
    })
}

pub(crate) fn workspace_save_error(cx: &App) -> Option<String> {
    cx.try_global::<WorkspaceManager>()
        .and_then(|manager| manager.state.borrow().save_error.clone())
}

pub(crate) fn workspace_save_retrying(cx: &App) -> bool {
    cx.try_global::<WorkspaceManager>()
        .is_some_and(|manager| manager.state.borrow().save_retrying)
}

#[cfg(test)]
pub(crate) fn set_workspace_save_result_for_test(cx: &mut App, result: Result<(), String>) {
    let expected = cx
        .global::<WorkspaceManager>()
        .state
        .borrow()
        .recovery
        .clone();
    apply_save_result(cx, &expected, result);
}

#[cfg(test)]
mod tests;
