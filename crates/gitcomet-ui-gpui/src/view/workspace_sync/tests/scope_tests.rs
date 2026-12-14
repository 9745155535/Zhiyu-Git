//! Scope labels follow real entry points, row choices and reviewed destinations.
use super::destination_tests::native_root;
use super::*;

fn tracking_without_transport(path: &Path) {
    git(
        path,
        &["update-ref", "refs/remotes/origin/feature/审批", "HEAD"],
    );
    git(path, &["config", "branch.feature/审批.remote", "origin"]);
    git(
        path,
        &[
            "config",
            "branch.feature/审批.merge",
            "refs/heads/feature/审批",
        ],
    );
}

fn assert_scope(
    root: &Entity<GitCometView>,
    cx: &mut VisualTestContext,
    mode: SyncMode,
    selected: usize,
    unavailable: usize,
) {
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_sync_workspace_name").is_some());
    assert!(cx.debug_bounds("workspace_sync_scope_mode").is_some());
    let selected_selector = format!("workspace_sync_selected_count_{selected}").leak();
    let unavailable_selector = format!("workspace_sync_unavailable_count_{unavailable}").leak();
    assert!(
        cx.debug_bounds(selected_selector).is_some(),
        "the drawn selection summary must update"
    );
    assert!(
        cx.debug_bounds(unavailable_selector).is_some(),
        "the drawn availability summary must update"
    );
    cx.update(|_, app| {
        let sync = root
            .read(app)
            .repositories
            .changes
            .sync
            .as_ref()
            .unwrap()
            .read(app);
        assert_eq!(sync.mode, mode);
        assert_eq!(sync.sync_workspace_name(app), "远程目标");
        assert_eq!(sync.scope_summary().selected, selected);
        assert_eq!(sync.scope_summary().unavailable, unavailable);
    });
}

#[gpui::test]
fn workspace_sync_project_scope_and_mode_switch_keep_the_current_project_only(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, first_remote) = fixture(temp.path(), "范围 后端");
    let (second, second_remote) = fixture(temp.path(), "范围 前端");
    for path in [&first, &second] {
        tracking_without_transport(path);
    }
    let original = [
        git(&first, &["rev-parse", "HEAD"]),
        git(&second, &["rev-parse", "HEAD"]),
    ];
    let (root, cx, store) = native_root(cx, &[first.clone(), second.clone()]);
    click(cx, "push_main");
    wait_for_review(&root, cx, SyncMode::Push);
    assert_scope(&root, cx, SyncMode::Push, 1, 0);
    click(cx, "workspace_sync_update");
    wait_for_review(&root, cx, SyncMode::Update);
    assert_scope(&root, cx, SyncMode::Update, 1, 0);
    cx.update(|_, app| {
        let view = root
            .read(app)
            .repositories
            .changes
            .sync
            .as_ref()
            .unwrap()
            .read(app);
        assert!(view.rows[0].selected && !view.rows[1].selected);
        assert_eq!(view.scope_summary().ready, 1);
        assert_eq!(view.rows[0].destination.as_ref().unwrap().remote, "origin");
        assert_eq!(
            view.rows[0].destination.as_ref().unwrap().branch,
            "feature/审批"
        );
    });
    // A user's explicit additional selection survives a mode change too.
    click(cx, "workspace_sync_select_1");
    assert_scope(&root, cx, SyncMode::Update, 2, 0);
    click(cx, "workspace_sync_push");
    wait_for_review(&root, cx, SyncMode::Push);
    assert_scope(&root, cx, SyncMode::Push, 2, 0);
    click(cx, "workspace_sync_select_0");
    assert_scope(&root, cx, SyncMode::Push, 1, 0);
    click(cx, "workspace_sync_update");
    wait_for_review(&root, cx, SyncMode::Update);
    assert_scope(&root, cx, SyncMode::Update, 1, 0);
    cx.update(|_, app| {
        let view = root
            .read(app)
            .repositories
            .changes
            .sync
            .as_ref()
            .unwrap()
            .read(app);
        assert!(!view.rows[0].selected && view.rows[1].selected);
        assert!(!view.running && view.current.is_none());
    });
    for (index, path) in [&first, &second].into_iter().enumerate() {
        assert_eq!(git(path, &["rev-parse", "HEAD"]), original[index]);
        assert_eq!(
            std::fs::read_to_string(path.join("审批.txt")).unwrap(),
            "中文草稿 🙂\n"
        );
    }
    for remote in [&first_remote, &second_remote] {
        assert!(git(remote, &["for-each-ref"]).is_empty());
    }
    store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_sync_global_scope_reports_unavailable_remotes_and_tracks_explicit_choices(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let (first, origin) = fixture(temp.path(), "双远程 后端");
    let (second, second_remote) = fixture(temp.path(), "可更新 前端");
    let backup = temp.path().join("备份.git");
    std::fs::create_dir(&backup).unwrap();
    git(&backup, &["init", "--bare", "-q", "-b", "main"]);
    git(
        &first,
        &["remote", "add", "backup", backup.to_str().unwrap()],
    );
    tracking_without_transport(&second);
    let config = std::fs::read(first.join(".git/config")).unwrap();
    let (root, cx, store) = native_root(cx, &[first.clone(), second]);
    click(cx, "workspace_mode_sync");
    wait_for_review(&root, cx, SyncMode::Update);
    assert_scope(&root, cx, SyncMode::Update, 1, 1);
    click(cx, "workspace_sync_push");
    wait_for_review(&root, cx, SyncMode::Push);
    assert_scope(&root, cx, SyncMode::Push, 1, 1);
    cx.update(|_, app| {
        let view = root
            .read(app)
            .repositories
            .changes
            .sync
            .as_ref()
            .unwrap()
            .read(app);
        assert!(view.rows[0].destination.is_none() && !view.rows[0].selected);
        assert!(view.rows[1].selected);
        assert_eq!(view.scope_summary().ready, 1);
    });
    click(cx, "workspace_sync_destination_0");
    assert!(
        cx.debug_bounds("workspace_sync_choose_remote_hint")
            .is_some()
    );
    click(cx, "workspace_sync_destination_remote");
    cx.simulate_keystrokes("home enter");
    cx.run_until_parked();
    click(cx, "workspace_sync_destination_save");
    assert_scope(&root, cx, SyncMode::Push, 2, 0);
    cx.update(|_, app| {
        let view = root
            .read(app)
            .repositories
            .changes
            .sync
            .as_ref()
            .unwrap()
            .read(app);
        assert_eq!(view.rows[0].destination.as_ref().unwrap().remote, "backup");
        assert_eq!(
            view.rows[0].destination.as_ref().unwrap().branch,
            "feature/审批"
        );
        assert_eq!(view.scope_summary().ready, 2);
        assert!(!view.running && view.current.is_none());
    });
    click(cx, "workspace_sync_select_1");
    assert_scope(&root, cx, SyncMode::Push, 1, 0);
    assert_eq!(std::fs::read(first.join(".git/config")).unwrap(), config);
    for remote in [&origin, &backup, &second_remote] {
        assert!(git(remote, &["for-each-ref"]).is_empty());
    }
    store.shutdown_for_test().recv().unwrap();
}
