use super::super::{initialize_for_test, set_workspace_name, workspace};
use super::*;
use gitcomet_state::session::{self, Workspace};

#[test]
fn workspace_save_barrier_finishes_inflight_and_latest_pending_writes_without_replay() {
    use std::{
        sync::{Mutex, mpsc},
        time::Duration,
    };
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let release_rx = Mutex::new(release_rx);
    let saved = Arc::new(Mutex::new(Vec::new()));
    let results = saved.clone();
    let writer = WorkspaceWriter::spawn(Box::new(move |spaces| {
        let name = spaces[0].display_name();
        if name == "保存中" {
            started_tx.send(()).unwrap();
            release_rx
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
        results.lock().unwrap().push(name);
    }));
    writer.enqueue(vec![Workspace::native("保存中")]);
    started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    writer.enqueue(vec![Workspace::native("已过期队列")]);
    writer.enqueue(vec![Workspace::native("最新空间 🧪")]);
    let barrier_writer = writer.clone();
    let barrier = std::thread::spawn(move || barrier_writer.finish_pending());
    release_tx.send(()).unwrap();
    barrier.join().unwrap();
    writer.finish_pending();
    assert_eq!(*saved.lock().unwrap(), ["保存中", "最新空间 🧪"]);
}

#[gpui::test]
fn workspace_save_results_notify_the_current_manager_and_ignore_old_writer_results(
    cx: &mut gpui::TestAppContext,
) {
    let space = Workspace::native("功能开发");
    let (expected, results) = cx.update(|app| {
        initialize_for_test(app, vec![space.clone()]);
        let expected = app
            .global::<WorkspaceManager>()
            .state
            .borrow()
            .recovery
            .clone();
        let results = listen_for_save_results(app, expected.clone());
        (expected, results)
    });
    results
        .try_send(Err("中文路径：无写入权限 🧪".to_owned()))
        .unwrap();
    cx.run_until_parked();
    cx.update(|app| {
        assert_eq!(
            workspace_save_error(app).as_deref(),
            Some("中文路径：无写入权限 🧪")
        );
        app.global::<WorkspaceManager>()
            .state
            .borrow_mut()
            .save_retrying = true;
        apply_save_result(app, &expected, Err("中文路径：无写入权限 🧪".to_owned()));
        assert!(!workspace_save_retrying(app));
        apply_save_result(app, &expected, Ok(()));
        assert!(workspace_save_error(app).is_none());
        initialize_for_test(app, vec![space]);
    });
    results.try_send(Err("旧窗口的错误".to_owned())).unwrap();
    cx.run_until_parked();
    cx.update(|app| assert!(workspace_save_error(app).is_none()));
}

#[gpui::test]
fn workspace_save_retry_writes_the_latest_snapshot_and_recovers_from_a_real_io_failure(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let obstacle = temp.path().join("配置目录");
    std::fs::write(&obstacle, b"keep this file").unwrap();
    let path = obstacle.join("session.json");
    let space = Workspace::native("第一次名称");
    let writes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let expected = cx.update(|app| {
        initialize_for_test(app, vec![space.clone()]);
        let expected = app
            .global::<WorkspaceManager>()
            .state
            .borrow()
            .recovery
            .clone();
        let path = path.clone();
        let writes = writes.clone();
        // Use the real atomic session writer with a deterministic synchronous
        // transport; UI result handling is tested independently above.
        let writer = Arc::new(WorkspaceWriter {
            pending: Default::default(),
            wake: Default::default(),
            writing: Default::default(),
            worker_running: std::sync::atomic::AtomicBool::new(false),
            sink: Box::new(move |spaces| {
                let result = session::persist_workspaces_to_path(spaces, &path)
                    .map_err(|error| error.to_string());
                writes.lock().unwrap().push(result);
            }),
        });
        app.global::<WorkspaceManager>().state.borrow_mut().writer = Some(writer);
        retry_workspace_save(app);
        assert!(workspace_save_retrying(app));
        expected
    });
    cx.update(|app| {
        let result = writes.lock().unwrap().remove(0);
        assert!(result.is_err());
        apply_save_result(app, &expected, result);
        assert!(workspace_save_error(app).is_some());
        set_workspace_name(app, space.id, "修复后保存最新名称 🧪");
        writes.lock().unwrap().clear();
    });
    let backup = temp.path().join("原文件备份");
    std::fs::rename(&obstacle, &backup).unwrap();
    std::fs::create_dir(&obstacle).unwrap();
    cx.update(|app| {
        retry_workspace_save(app);
        assert!(workspace_save_retrying(app));
        let result = writes.lock().unwrap().remove(0);
        assert!(result.is_ok());
        apply_save_result(app, &expected, result);
        assert!(!workspace_save_retrying(app));
        assert!(workspace_save_error(app).is_none());
        assert_eq!(
            workspace(app, space.id).unwrap().display_name(),
            "修复后保存最新名称 🧪"
        );
    });
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved["workspaces"][0]["custom_name"],
        "修复后保存最新名称 🧪"
    );
    assert_eq!(std::fs::read(&backup).unwrap(), b"keep this file");
}
