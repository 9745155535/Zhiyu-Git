use super::*;
use crate::view::GitCometView;
use gitcomet_state::{
    msg::StoreEvent,
    session::{Workspace, WorkspaceProject},
    store::{AppStore, workspace_projects::WorkspaceProjectRequest},
};
use gpui::Entity;
use std::{
    path::Path,
    time::{Duration, Instant},
};

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    root: PathBuf,
    workspace: Workspace,
    others: Vec<Workspace>,
    prepared: WorkspaceProject,
    source_head: String,
    source_index: Vec<u8>,
}

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn fixture(repair: bool) -> (Fixture, AppStore, smol::channel::Receiver<StoreEvent>) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("原始 中文后端");
    std::fs::create_dir(&source).unwrap();
    let source = gitcomet_core::path_utils::canonicalize_or_original(source);
    git(&source, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&source, &["config", key, value]);
    }
    std::fs::write(source.join("说明.txt"), "base\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    git(&source, &["commit", "-qm", "base"]);
    std::fs::write(source.join("说明.txt"), "staged\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    std::fs::write(source.join("说明.txt"), "source working 🧪\n").unwrap();
    let source_head = git(&source, &["rev-parse", "HEAD"]);
    let source_index = std::fs::read(source.join(".git/index")).unwrap();
    let mut workspace = Workspace::native("功能开发");
    let mut others = vec![];
    if repair {
        let mut original = WorkspaceProject::existing(source.clone());
        original.name = "IDEA 后端别名".to_owned();
        workspace.repositories = vec![source.clone()];
        workspace.active_repository = Some(source.clone());
        workspace.projects = Some(vec![original.clone()]);
        workspace.changes_ui.draft = "功能草稿 🧪\r\n".into();
        workspace.changes_ui.collapsed_repositories = vec![source.clone()];
        let mut daily = Workspace::native("日常开发");
        daily.repositories = vec![source.clone()];
        daily.projects = Some(vec![original]);
        others.push(daily);
    }
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let root = temp.path().join("工作空间 文件");
    let request = WorkspaceProjectRequest {
        source: source.clone(),
        name: "中文后端".into(),
        branch: (!repair).then(|| "feature/恢复".into()),
        create_branch: !repair,
    };
    let original = workspace
        .projects
        .as_ref()
        .and_then(|projects| projects.first());
    let prepared = store
        .prepare_workspace_project_replacing(
            workspace.id,
            &request,
            &root,
            &CancellationToken::new(),
            original,
        )
        .unwrap();
    std::fs::write(prepared.workdir.join("说明.txt"), "pending edits 🧪\r\n").unwrap();
    (
        Fixture {
            _temp: temp,
            source,
            root,
            workspace,
            others,
            prepared,
            source_head,
            source_index,
        },
        store,
        events,
    )
}

fn window<'a>(
    fixture: &Fixture,
    store: AppStore,
    events: smol::channel::Receiver<StoreEvent>,
    cx: &'a mut gpui::TestAppContext,
) -> (
    Entity<GitCometView>,
    Entity<WorkspaceManagerView>,
    &'a mut gpui::VisualTestContext,
) {
    let mut spaces = fixture.others.clone();
    spaces.push(fixture.workspace.clone());
    cx.update(|app| crate::workspaces::initialize_for_test(app, spaces));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1200.0)));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(fixture.workspace.clone(), cx);
            root.open_workspace_manager(window, cx);
            let manager = root.repositories.manager.view.clone().unwrap();
            manager.update(cx, |manager, cx| {
                manager.managed_root = Some(fixture.root.clone());
                manager.refresh_recovery(cx);
            });
            manager
        })
    });
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).recovery.scanning)
    });
    (root, manager, cx)
}

fn wait(cx: &mut gpui::VisualTestContext, ready: impl Fn(&mut gpui::VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(cx) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "recovery did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    crate::test_support::refresh_and_draw(cx);
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn source_unchanged(fixture: &Fixture) {
    assert_eq!(
        git(&fixture.source, &["rev-parse", "HEAD"]),
        fixture.source_head
    );
    assert_eq!(git(&fixture.source, &["branch", "--show-current"]), "dev");
    assert_eq!(
        std::fs::read(fixture.source.join(".git/index")).unwrap(),
        fixture.source_index
    );
    assert_eq!(
        std::fs::read_to_string(fixture.source.join("说明.txt")).unwrap(),
        "source working 🧪\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.prepared.workdir.join("说明.txt")).unwrap(),
        "pending edits 🧪\r\n"
    );
}

#[gpui::test]
fn workspace_recovery_restores_pending_projects_and_ignore_keeps_files_and_survives_refresh(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, store, events) = fixture(false);
    let (root, manager, cx) = window(&fixture, store, events, cx);
    cx.update(|_, app| {
        assert_eq!(manager.read(app).recovery.candidates.len(), 1);
        assert!(
            crate::workspaces::workspace(app, fixture.workspace.id)
                .unwrap()
                .repositories
                .is_empty()
        );
    });
    click(cx, "workspace_recovery_restore");
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).busy && !manager.read(app).recovery.scanning)
    });
    let retained = cx.update(|_, app| {
        let workspace = crate::workspaces::workspace(app, fixture.workspace.id).unwrap();
        assert_eq!(workspace.projects.as_ref().unwrap()[0], fixture.prepared);
        root.read(app).store.clone()
    });
    let request = WorkspaceProjectRequest {
        source: fixture.source.clone(),
        name: "另一个未保存项目".into(),
        branch: Some("feature/忽略".into()),
        create_branch: true,
    };
    let orphan = retained
        .prepare_workspace_project(
            fixture.workspace.id,
            &request,
            &fixture.root,
            &CancellationToken::new(),
        )
        .unwrap();
    cx.update(|_, app| manager.update(app, |manager, cx| manager.refresh_recovery(cx)));
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).recovery.scanning)
    });
    click(cx, "workspace_recovery_ignore");
    cx.update(|_, app| {
        assert!(crate::workspaces::pending_checkout_retirements(app).contains(&orphan.workdir));
        assert_eq!(
            crate::workspaces::workspace(app, fixture.workspace.id)
                .unwrap()
                .repositories
                .len(),
            1
        );
        manager.update(app, |manager, cx| manager.refresh_recovery(cx));
    });
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).recovery.scanning)
    });
    cx.update(|_, app| assert!(manager.read(app).recovery.candidates.is_empty()));
    assert!(orphan.workdir.join("说明.txt").is_file());
    let broken = retained
        .prepare_workspace_project(
            fixture.workspace.id,
            &WorkspaceProjectRequest {
                source: fixture.source.clone(),
                name: "损坏记录".into(),
                branch: Some("feature/损坏记录".into()),
                create_branch: true,
            },
            &fixture.root,
            &CancellationToken::new(),
        )
        .unwrap();
    let record = broken.workdir.with_file_name(format!(
        "{}.project.json",
        broken.workdir.file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(record, b"not json").unwrap();
    cx.update(|_, app| manager.update(app, |manager, cx| manager.refresh_recovery(cx)));
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).recovery.scanning)
    });
    cx.update(|_, app| {
        assert_eq!(
            manager.read(app).recovery.unavailable,
            vec![broken.workdir.clone()]
        )
    });
    click(cx, "workspace_recovery_ignore_unavailable");
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).recovery.scanning)
    });
    cx.update(|_, app| {
        assert!(manager.read(app).recovery.notes.is_empty());
        assert!(crate::workspaces::pending_checkout_retirements(app).contains(&broken.workdir));
    });
    assert!(broken.workdir.join("说明.txt").is_file());
    source_unchanged(&fixture);
    retained.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_recovery_rechecks_branch_before_replacing_and_preserves_identity_draft_and_folds(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, store, events) = fixture(true);
    let (root, manager, cx) = window(&fixture, store, events, cx);
    git(
        &fixture.prepared.workdir,
        &["checkout", "-q", "-b", "feature/实际分支"],
    );
    click(cx, "workspace_recovery_restore");
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).busy && !manager.read(app).recovery.scanning)
    });
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, fixture.workspace.id)
                .unwrap()
                .repositories,
            fixture.workspace.repositories
        );
        assert!(manager.read(app).recovery.selected.is_empty());
        assert!(manager.read(app).recovery.candidates[0].branch_changed);
    });
    click(cx, "workspace_recovery_project_0");
    click(cx, "workspace_recovery_restore");
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).busy && !manager.read(app).recovery.scanning)
    });
    let retained = cx.update(|_, app| {
        let workspace = crate::workspaces::workspace(app, fixture.workspace.id).unwrap();
        let project = &workspace.projects.as_ref().unwrap()[0];
        assert_eq!(
            project.id,
            fixture.workspace.projects.as_ref().unwrap()[0].id
        );
        assert_eq!(project.name, "IDEA 后端别名");
        assert_eq!(project.branch.as_deref(), Some("feature/实际分支"));
        assert_eq!(
            workspace.changes_ui.draft,
            fixture.workspace.changes_ui.draft
        );
        assert_eq!(
            workspace.changes_ui.collapsed_repositories,
            vec![fixture.prepared.workdir.clone()]
        );
        assert_eq!(
            workspace.repositories,
            vec![fixture.prepared.workdir.clone()]
        );
        assert_eq!(
            crate::workspaces::workspace(app, fixture.others[0].id).unwrap(),
            fixture.others[0]
        );
        root.read(app).store.clone()
    });
    source_unchanged(&fixture);
    retained.shutdown_for_test().recv().unwrap();
}
