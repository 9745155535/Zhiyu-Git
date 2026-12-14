use crate::view::GitCometView;
use gitcomet_state::{session::Workspace, store::AppStore};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct Fixture {
    directory: tempfile::TempDir,
    source: PathBuf,
    head: String,
    index: Vec<u8>,
    first: Workspace,
    second: Workspace,
}

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn fixture() -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("中文 后端");
    std::fs::create_dir(&source).unwrap();
    let source = gitcomet_core::path_utils::canonicalize_or_original(source);
    git(&source, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "验收用户"),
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
    git(&source, &["branch", "feature/审批"]);
    std::fs::write(source.join("说明.txt"), "source staged\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    std::fs::write(source.join("说明.txt"), "source working 🧪\n").unwrap();
    let head = git(&source, &["rev-parse", "HEAD"]);
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let mut first = Workspace::new(vec![source.clone()]);
    first.enable_project_catalog();
    first.custom_name = Some("日常开发".to_owned());
    first.projects.as_mut().unwrap()[0].name = "IDEA 后端映射".to_owned();
    first.changes_ui.draft = "日常草稿".to_owned();
    let mut second = first.clone();
    second.id = gitcomet_state::session::WorkspaceId::new();
    second.custom_name = Some("功能开发".to_owned());
    second.changes_ui.draft = "功能草稿 🧪".to_owned();
    second.changes_ui.collapsed_repositories = vec![source.clone()];
    Fixture {
        directory,
        source,
        head,
        index,
        first,
        second,
    }
}

fn assert_source_kept(fixture: &Fixture) {
    assert_eq!(git(&fixture.source, &["rev-parse", "HEAD"]), fixture.head);
    assert_eq!(git(&fixture.source, &["branch", "--show-current"]), "dev");
    assert_eq!(
        std::fs::read(fixture.source.join(".git/index")).unwrap(),
        fixture.index
    );
    assert_eq!(
        std::fs::read_to_string(fixture.source.join("说明.txt")).unwrap(),
        "source working 🧪\n"
    );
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

fn wait(cx: &mut gpui::VisualTestContext, ready: impl Fn(&mut gpui::VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(cx) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "workspace repair did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn shared_checkout_migration_keeps_current_branch_and_preserves_source_on_failure_and_success(
    cx: &mut gpui::TestAppContext,
) {
    check_migration(cx, false);
}

#[gpui::test]
fn workspace_copy_of_an_open_project_does_not_reenter_workspace_management(
    cx: &mut gpui::TestAppContext,
) {
    check_migration(cx, true);
}

fn check_migration(cx: &mut gpui::TestAppContext, opened_source: bool) {
    let mut fixture = fixture();
    if opened_source {
        fixture.second.projects.as_mut().unwrap()[0].branch = Some("dev".into());
    }
    let id = fixture.second.id;
    cx.update(|app| {
        crate::workspaces::initialize_for_test(
            app,
            vec![fixture.first.clone(), fixture.second.clone()],
        )
    });
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained_store = store.clone();
    if opened_source {
        use gitcomet_state::model::{AppState, Loadable, RepoId, RepoState};
        let mut repo = RepoState::new_opening(
            RepoId(1),
            gitcomet_core::domain::RepoSpec {
                workdir: fixture.source.clone(),
            },
        );
        repo.open = Loadable::Ready(());
        repo.head_branch = Loadable::Ready("dev".into());
        retained_store.replace_snapshot_for_test(Arc::new(AppState {
            active_repo: Some(repo.id),
            repos: vec![repo],
            ..AppState::test_default()
        }));
    }
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1100.0)));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(fixture.second.clone(), cx);
            root.open_workspace_manager(window, cx);
            let manager = root.repositories.manager.view.clone().unwrap();
            manager.update(cx, |manager, _| {
                manager.managed_root = Some(fixture.directory.path().join("独立 文件"))
            });
            manager
        })
    });
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
    });
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("home down down enter");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        let manager = manager.read(app);
        assert_eq!(manager.candidates.len(), 1);
        assert!(manager.candidates[0].branch.read(app).text().is_empty());
        assert!(manager.candidates[0].required && manager.candidates[0].independent);
        assert!(manager.candidates[0].replaces.is_some());
        assert!(!manager.busy);
        let saved = crate::workspaces::workspace(app, id).unwrap();
        assert_eq!(saved.repositories, fixture.second.repositories);
        assert_eq!(saved.projects, fixture.second.projects);
        assert_eq!(saved.changes_ui, fixture.second.changes_ui);
    });
    click(cx, "workspace_add_selected");
    wait(cx, |cx| {
        cx.update(|_, app| {
            !manager.read(app).busy
                && crate::workspaces::workspace(app, id).unwrap().repositories
                    != fixture.second.repositories
        })
    });
    let repaired = cx.update(|_, app| {
        assert_eq!(root.read(app).workspace_id, Some(id));
        assert_eq!(
            root.read(app)
                .repositories
                .manager
                .view
                .as_ref()
                .unwrap()
                .entity_id(),
            manager.entity_id()
        );
        assert_eq!(
            crate::workspaces::workspace(app, fixture.first.id).unwrap(),
            fixture.first
        );
        crate::workspaces::workspace(app, id).unwrap()
    });
    let project = &repaired.projects.as_ref().unwrap()[0];
    assert_eq!(repaired.projects.as_ref().unwrap().len(), 1);
    assert_eq!(project.id, fixture.second.projects.as_ref().unwrap()[0].id);
    assert_eq!(project.name, "IDEA 后端映射");
    assert_eq!(project.branch.as_deref(), Some("dev"));
    assert!(project.independent);
    assert_eq!(git(&project.workdir, &["show", ":说明.txt"]), "base");
    assert_eq!(
        std::fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "base\n"
    );
    assert_ne!(project.workdir, fixture.source);
    assert_eq!(repaired.changes_ui.draft, "功能草稿 🧪");
    assert_eq!(
        repaired.changes_ui.collapsed_repositories,
        vec![project.workdir.clone()]
    );
    assert_eq!(git(&project.workdir, &["branch", "--show-current"]), "dev");
    std::fs::write(project.workdir.join("说明.txt"), "independent edit\n").unwrap();
    assert_source_kept(&fixture);
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("home down down enter");
    cx.run_until_parked();
    cx.update(|_, app| {
        let row = &manager.read(app).candidates[0];
        assert!(!row.independent);
        assert_eq!(row.project.directory, fixture.source);
    });
    click(cx, "workspace_add_selected");
    wait(cx, |cx| {
        cx.update(|_, app| {
            !manager.read(app).busy
                && crate::workspaces::workspace(app, id).unwrap().repositories
                    == vec![fixture.source.clone()]
        })
    });
    cx.update(|_, app| {
        let restored = crate::workspaces::workspace(app, id)
            .unwrap()
            .projects
            .unwrap()
            .remove(0);
        assert!(!restored.uses_independent_copy());
        assert_eq!(restored.id, project.id);
        assert_eq!(restored.source, fixture.source);
    });
    assert_eq!(
        std::fs::read_to_string(project.workdir.join("说明.txt")).unwrap(),
        "independent edit\n"
    );
    assert_source_kept(&fixture);
    retained_store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}

#[gpui::test]
fn batch_project_copies_keep_successes_and_retry_only_failed_projects(
    cx: &mut gpui::TestAppContext,
) {
    check_batch_copies(cx, false);
}

#[gpui::test]
fn workspace_batch_copies_of_open_projects_keep_the_manager_and_continue_after_failure(
    cx: &mut gpui::TestAppContext,
) {
    check_batch_copies(cx, true);
}

fn check_batch_copies(cx: &mut gpui::TestAppContext, opened_source: bool) {
    let mut fixture = fixture();
    if opened_source {
        fixture.second.projects.as_mut().unwrap()[0].branch = Some("dev".into());
    }
    let broken =
        gitcomet_core::path_utils::canonicalize_or_original(fixture.directory.path().to_path_buf())
            .join("前端 待修复");
    std::fs::create_dir(&broken).unwrap();
    fixture.second.repositories.push(broken.clone());
    fixture.second.projects.as_mut().unwrap().push(
        gitcomet_state::session::WorkspaceProject::existing(broken.clone()),
    );
    let id = fixture.second.id;
    cx.update(|app| {
        crate::workspaces::initialize_for_test(
            app,
            vec![fixture.first.clone(), fixture.second.clone()],
        )
    });
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    if opened_source {
        use gitcomet_state::model::{AppState, Loadable, RepoId, RepoState};
        let mut repo = RepoState::new_opening(
            RepoId(1),
            gitcomet_core::domain::RepoSpec {
                workdir: fixture.source.clone(),
            },
        );
        repo.open = Loadable::Ready(());
        repo.head_branch = Loadable::Ready("dev".into());
        retained.replace_snapshot_for_test(Arc::new(AppState {
            active_repo: Some(repo.id),
            repos: vec![repo],
            ..AppState::test_default()
        }));
    }
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1200.0)));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(fixture.second.clone(), cx);
            root.open_workspace_manager(window, cx);
            let manager = root.repositories.manager.view.clone().unwrap();
            manager.update(cx, |manager, _| {
                manager.managed_root = Some(fixture.directory.path().join("副本"))
            });
            manager
        })
    });
    click(cx, "workspace_copy_originals");
    cx.update(|_, app| {
        let manager = manager.read(app);
        assert_eq!(manager.candidates.len(), 2);
        assert!(
            manager.candidates.iter().all(|row| row.selected
                && row.independent
                && row.branch.read(app).text().is_empty())
        );
    });
    click(cx, "workspace_add_selected");
    wait(cx, |cx| cx.update(|_, app| !manager.read(app).busy));
    let first_copy = cx.update(|_, app| {
        assert_eq!(root.read(app).workspace_id, Some(id));
        assert_eq!(
            root.read(app)
                .repositories
                .manager
                .view
                .as_ref()
                .unwrap()
                .entity_id(),
            manager.entity_id()
        );
        let space = crate::workspaces::workspace(app, id).unwrap();
        assert_eq!(space.projects.as_ref().unwrap().len(), 2);
        let project = space.projects.unwrap().remove(0);
        assert!(project.uses_independent_copy());
        assert_eq!(project.branch.as_deref(), Some("dev"));
        let manager = manager.read(app);
        assert_eq!(manager.candidates.len(), 1);
        assert_eq!(manager.candidates[0].project.directory, broken);
        let counts = manager.tasks.counts();
        assert_eq!((counts.total, counts.succeeded, counts.failed, counts.queued, counts.running), (2, 1, 1, 0, 0));
        let batch = manager.tasks.batch().unwrap();
        assert_eq!(batch.workspace, id);
        assert!(batch.tasks.iter().any(|task| matches!(&task.status,
            crate::view::workspace_manager::tasks::Status::Failed(error) if !error.trim().is_empty())));
        assert!(batch.tasks.iter().any(|task| matches!(&task.status,
            crate::view::workspace_manager::tasks::Status::Succeeded(done) if done.id == project.id && done.workdir == project.workdir)));
        project
    });
    assert!(cx.debug_bounds("workspace_task_summary").is_some());
    click(cx, "workspace_task_expand");
    assert!(cx.debug_bounds("workspace_task_0").is_none());
    assert!(cx.debug_bounds("workspace_task_summary").is_some());
    click(cx, "workspace_task_expand");
    assert!(cx.debug_bounds("workspace_task_0").is_some());
    click(cx, "workspace_task_review");
    cx.update(|_, app| {
        assert!(
            !manager.read(app).busy,
            "reviewing failures must not execute them"
        );
        assert!(
            manager
                .read(app)
                .candidates
                .iter()
                .all(|row| row.selected && row.project.directory == broken)
        );
    });
    assert_source_kept(&fixture);
    git(&broken, &["init", "-q", "-b", "hotfix"]);
    git(&broken, &["config", "user.name", "Test"]);
    git(&broken, &["config", "user.email", "test@example.invalid"]);
    git(&broken, &["config", "commit.gpgsign", "false"]);
    std::fs::write(broken.join("新文件.txt"), "untracked\n").unwrap();
    click(cx, "workspace_add_selected");
    wait(cx, |cx| {
        cx.update(|_, app| !manager.read(app).busy && manager.read(app).candidates.is_empty())
    });
    let second_copy = cx.update(|_, app| {
        let projects = crate::workspaces::workspace(app, id)
            .unwrap()
            .projects
            .unwrap();
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0], first_copy);
        assert_eq!(projects[1].branch.as_deref(), Some("hotfix"));
        assert_ne!(projects[1].workdir, broken);
        assert!(!projects[1].workdir.join("新文件.txt").exists());
        assert_eq!(
            std::fs::read_to_string(broken.join("新文件.txt")).unwrap(),
            "untracked\n"
        );
        assert!(git(&projects[1].workdir, &["status", "--porcelain"]).is_empty());
        assert_eq!(
            crate::workspaces::workspace(app, fixture.first.id).unwrap(),
            fixture.first
        );
        let counts = manager.read(app).tasks.counts();
        assert_eq!((counts.total, counts.succeeded, counts.failed), (1, 1, 0));
        assert!(
            !manager.read(app).tasks.batch().unwrap().expanded,
            "successful batches collapse automatically"
        );
        projects[1].clone()
    });
    click(cx, "workspace_task_expand");
    click(cx, "workspace_task_open_0");
    wait(cx, |_| {
        retained.snapshot().active_repo.is_some_and(|active| {
            retained
                .snapshot()
                .repos
                .iter()
                .any(|repo| repo.id == active && repo.spec.workdir == second_copy.workdir)
        })
    });
    assert_source_kept(&fixture);
    retained.shutdown_for_test().recv().unwrap();
}
