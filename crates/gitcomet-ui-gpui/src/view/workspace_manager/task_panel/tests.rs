use crate::view::{GitCometView, test_support::TestBackend};
use gitcomet_state::{session::Workspace, store::AppStore};
use std::sync::Arc;

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .expect("task control must be visible");
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn cancellation_waits_for_the_running_result_and_keeps_tracking_until_the_worker_finishes(
    cx: &mut gpui::TestAppContext,
) {
    let workspace = Workspace::native("任务面板 中文");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1100.0)));
    let manager = cx.update(|window, app| {
        window.activate();
        root.update(app, |root, cx| {
            root.adopt_workspace(workspace, cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    let keys = [root.entity_id(), manager.entity_id()];
    let batch = cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            let batch = manager
                .tasks
                .begin(
                    id,
                    vec![(keys[0], "当前任务".into()), (keys[1], "后续任务".into())],
                )
                .unwrap();
            assert!(manager.tasks.start(batch, id, keys[0]));
            manager.busy = true;
            manager.running_batch = Some(batch);
            cx.notify();
            batch
        })
    });
    click(cx, "workspace_task_cancel");
    cx.update(|_, app| {
        let manager = manager.read(app);
        assert!(manager.cancellation.is_cancelled());
        let counts = manager.tasks.counts();
        assert_eq!(
            (
                counts.running,
                counts.queued,
                counts.cancelled,
                counts.failed
            ),
            (1, 0, 1, 0)
        );
        assert!(manager.busy);
    });
    assert!(cx.debug_bounds("workspace_task_dismiss").is_none());
    // The real worker reports cancellation before its final lifecycle callback.
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            assert!(manager.tasks.confirm_cancelled(batch, id, keys[0]));
            cx.notify();
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(
        cx.debug_bounds("workspace_task_dismiss").is_none(),
        "settled rows cannot erase tracking while the worker is still finishing"
    );
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            manager.busy = false;
            manager.running_batch = None;
            cx.notify();
        })
    });
    click(cx, "workspace_task_dismiss");
    cx.update(|_, app| assert!(manager.read(app).tasks.batch().is_none()));
    assert!(cx.debug_bounds("workspace_task_summary").is_none());
    // A later directory scan must retain its own cancellation entry, even
    // when the previous batch's terminal results are still available.
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            let old = manager
                .tasks
                .begin(id, vec![(keys[0], "旧任务".into())])
                .unwrap();
            manager.tasks.cancel_remaining(old, id);
            manager.cancellation = gitcomet_core::services::CancellationToken::new();
            manager.busy = true;
            assert!(manager.running_batch.is_none());
            assert!(manager.candidates.is_empty());
            cx.notify();
        });
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_task_summary").is_none());
    click(cx, "workspace_cancel_operation");
    cx.update(|_, app| assert!(manager.read(app).cancellation.is_cancelled()));
    assert!(retained.snapshot().repos.is_empty());
    retained.shutdown_for_test().recv().unwrap();
}
