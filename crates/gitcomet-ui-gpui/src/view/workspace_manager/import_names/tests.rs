use super::*;
use crate::view::GitCometView;
use gitcomet_state::store::AppStore;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

#[test]
fn idea_name_import_matches_an_existing_checkout_or_one_source_without_guessing() {
    let mut space = Workspace::native("功能开发");
    let mut saved = WorkspaceProject::existing("/managed/审批".into());
    saved.source = "/source/后端".into();
    space.repositories = vec![saved.workdir.clone()];
    space.projects = Some(vec![saved.clone()]);
    let found = DiscoveredProject {
        name: "IDEA 中文后端".into(),
        directory: saved.source.clone(),
    };
    assert!(
        existing_name_import(Some(&space), &found, false)
            .unwrap()
            .is_none()
    );
    let import = existing_name_import(Some(&space), &found, true)
        .unwrap()
        .unwrap();
    assert_eq!(import.workspace, space.id);
    assert_eq!(import.expected, saved);
    let mut second = WorkspaceProject::existing("/managed/排班".into());
    second.source = saved.source.clone();
    space.projects.as_mut().unwrap().push(second);
    assert!(existing_name_import(Some(&space), &found, true).is_err());
    let exact = DiscoveredProject {
        name: "直接路径别名".into(),
        directory: saved.workdir.clone(),
    };
    assert_eq!(
        existing_name_import(Some(&space), &exact, true)
            .unwrap()
            .unwrap()
            .expected,
        saved
    );
}

#[gpui::test]
fn idea_name_import_rejects_stale_catalog_entries_and_generic_add_keeps_the_imported_name(
    cx: &mut gpui::TestAppContext,
) {
    let mut space = Workspace::native("审批");
    let mut project = WorkspaceProject::existing("/managed/后端".into());
    project.independent = true;
    project.name = "我的名称".into();
    project.branch = Some("feature/审批".into());
    space.repositories = vec![project.workdir.clone()];
    space.projects = Some(vec![project.clone()]);
    space.changes_ui.draft = "保留草稿 🧪".into();
    cx.update(|app| {
        crate::workspaces::initialize_for_test(app, vec![space.clone()]);
        let mut stale = project.clone();
        stale.name = "过期名称".into();
        assert!(!crate::workspaces::rename_workspace_project_from_import(
            app,
            space.id,
            &stale,
            "错误覆盖"
        ));
        assert!(crate::workspaces::rename_workspace_project_from_import(
            app,
            space.id,
            &project,
            "IDEA 映射名称"
        ));
        assert!(!crate::workspaces::rename_workspace_project_from_import(
            app,
            space.id,
            &project,
            "晚到的覆盖"
        ));
        let mut generic = WorkspaceProject::existing(project.workdir.clone());
        generic.independent = true;
        assert!(crate::workspaces::register_workspace_projects(
            app,
            space.id,
            vec![generic]
        ));
        let current = crate::workspaces::workspace(app, space.id).unwrap();
        let mut expected = project.clone();
        expected.name = "IDEA 映射名称".into();
        assert_eq!(current.projects.as_ref().unwrap(), &[expected]);
        assert_eq!(current.repositories, space.repositories);
        assert_eq!(current.changes_ui, space.changes_ui);
    });
}

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn snapshot(path: &Path) -> (String, String, Vec<u8>, Vec<u8>) {
    let index = git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    (
        git(path, &["rev-parse", "HEAD"]),
        git(path, &["branch", "--show-current"]),
        std::fs::read(index).unwrap(),
        std::fs::read(path.join("说明.txt")).unwrap(),
    )
}

fn wait(
    cx: &mut gpui::VisualTestContext,
    manager: &gpui::Entity<WorkspaceManagerView>,
    root: &gpui::Entity<GitCometView>,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        cx.update(|window, app| {
            root.update(app, |root, cx| {
                crate::view::test_support::pump_store_events(root, window, cx)
            })
        });
        cx.executor().advance_clock(Duration::from_millis(2));
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        if !cx.update(|_, app| manager.read(app).busy)
            && cx.debug_bounds("workspace_add_existing").is_some()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "workspace manager did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn idea_name_import_reviews_and_renames_the_independent_project_without_creating_or_touching_files(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().join("IDEA 配置");
    let source = parent.join("IDEA 中文后端");
    std::fs::create_dir_all(&source).unwrap();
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
    let managed = temp.path().join("独立 功能文件");
    git(
        &source,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature/审批",
            managed.to_str().unwrap(),
        ],
    );
    let managed = gitcomet_core::path_utils::canonicalize_or_original(managed);
    for (path, value) in [
        (&source, "日常未保存 🧪\r\n"),
        (&managed, "功能未保存 🧪\r\n"),
    ] {
        std::fs::write(path.join("说明.txt"), "staged\n").unwrap();
        git(path, &["add", "--", "说明.txt"]);
        std::fs::write(path.join("说明.txt"), value).unwrap();
    }
    std::fs::create_dir(parent.join(".idea")).unwrap();
    std::fs::write(parent.join(".idea/vcs.xml"), r#"<project><component name="VcsDirectoryMappings"><mapping directory="$PROJECT_DIR$/IDEA 中文后端" vcs="Git" /></component></project>"#).unwrap();
    let source_before = snapshot(&source);
    let managed_before = snapshot(&managed);
    let mut project = WorkspaceProject::existing(managed.clone());
    project.source = source.clone();
    project.name = "我的功能后端".into();
    project.managed = true;
    project.branch = Some("feature/审批".into());
    project.head = Some(managed_before.0.clone());
    let mut space = Workspace::native("功能开发");
    space.repositories = vec![managed.clone()];
    space.projects = Some(vec![project.clone()]);
    space.changes_ui.draft = "审批提交草稿 🧪".into();
    space.changes_ui.collapsed_repositories = vec![managed.clone()];
    let mut daily = Workspace::native("日常开发");
    daily.repositories = vec![source.clone()];
    daily.projects = Some(vec![WorkspaceProject::existing(source.clone())]);
    cx.update(|app| {
        crate::workspaces::initialize_for_test(app, vec![daily.clone(), space.clone()])
    });
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1100.0)));
    let managed_root = temp.path().join("不得创建的目录");
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(space.clone(), cx);
            root.open_workspace_manager(window, cx);
            let manager = root.repositories.manager.view.clone().unwrap();
            manager.update(cx, |view, _| view.managed_root = Some(managed_root.clone()));
            manager
        })
    });
    cx.update(|_, app| manager.update(app, |view, cx| view.discover(vec![source.clone()], 0, cx)));
    wait(cx, &manager, &root);
    cx.update(|_, app| assert!(manager.read(app).candidates[0].name_import.is_none()));
    cx.update(|_, app| {
        manager.update(app, |view, cx| {
            view.discover(vec![parent.clone()], 2, cx);
            view.cancellation.cancel();
        })
    });
    wait(cx, &manager, &root);
    cx.update(|_, app| {
        assert!(!manager.read(app).busy);
        assert!(
            manager
                .read(app)
                .candidates
                .iter()
                .all(|row| row.name_import.is_none())
        );
        manager.update(app, |view, cx| view.discover(vec![parent.clone()], 2, cx));
    });
    wait(cx, &manager, &root);
    cx.update(|_, app| {
        let row = &manager.read(app).candidates[0];
        assert!(row.selected && !row.required && !row.independent);
        assert_eq!(row.name_import.as_ref().unwrap().expected, project);
    });
    let diagnostics = cx.update(|_, app| {
        format!(
            "manager_open={}, runtime={:?}",
            root.read(app).repositories.manager.open,
            root.read(app).state.git_runtime
        )
    });
    assert!(
        cx.debug_bounds("workspace_import_current_name_0").is_some(),
        "{diagnostics}; candidate_row={:?}",
        cx.debug_bounds("workspace_candidate_row_0")
    );
    assert!(cx.debug_bounds("workspace_branch_0").is_none());
    click(cx, "workspace_candidate_0");
    click(cx, "workspace_add_selected");
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, space.id)
                .unwrap()
                .projects,
            space.projects
        )
    });
    click(cx, "workspace_candidate_0");
    click(cx, "workspace_add_selected");
    cx.update(|_, app| {
        let current = crate::workspaces::workspace(app, space.id).unwrap();
        let mut renamed = project.clone();
        renamed.name = "IDEA 中文后端".into();
        assert_eq!(current.projects.as_ref().unwrap(), &[renamed]);
        assert_eq!(current.repositories, space.repositories);
        assert_eq!(current.changes_ui, space.changes_ui);
        assert_eq!(
            crate::workspaces::workspace(app, daily.id)
                .unwrap()
                .projects,
            daily.projects
        );
        assert!(manager.read(app).candidates.is_empty());
        assert!(!manager.read(app).busy);
    });
    assert!(!managed_root.exists());
    assert_eq!(snapshot(&source), source_before);
    assert_eq!(snapshot(&managed), managed_before);
    retained.shutdown_for_test().recv().unwrap();
}
