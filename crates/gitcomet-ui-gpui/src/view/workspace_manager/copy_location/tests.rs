use super::*;
mod defaults;
use crate::view::GitCometView;
use gitcomet_state::{session::WorkspaceProject, store::AppStore};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn open<'a>(
    space: &Workspace,
    store: AppStore,
    events: smol::channel::Receiver<gitcomet_state::msg::StoreEvent>,
    cx: &'a mut TestAppContext,
) -> (
    Entity<GitCometView>,
    Entity<WorkspaceManagerView>,
    &'a mut VisualTestContext,
) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![space.clone()]));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1200.0)));
    let manager = cx.update(|window, app| {
        window.activate();
        root.update(app, |root, cx| {
            root.adopt_workspace(space.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    (root, manager, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn copy_location_setting_roundtrips_without_moving_projects_and_save_failures_stay_visible(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("原始 中文项目");
    std::fs::create_dir(&source).unwrap();
    let source = gitcomet_core::path_utils::canonicalize_or_original(source);
    std::fs::write(source.join("保留.txt"), "原文件").unwrap();
    let project = WorkspaceProject::existing(source.clone());
    let mut space = Workspace::native("日常开发");
    space.repositories = vec![source.clone()];
    space.projects = Some(vec![project.clone()]);
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (_, manager, cx) = open(&space, store, events, cx);
    let chosen = temp.path().join("新的 副本根");
    std::fs::create_dir(&chosen).unwrap();
    click(cx, "workspace_copy_settings_toggle");
    click(cx, "workspace_choose_copy_location");
    let response = chosen.clone();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        assert_eq!(options.directory, Some(source.join(".zhiyu/workspaces")));
        Some(vec![response])
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, space.id).unwrap();
        assert_eq!(saved.copy_root.as_ref(), Some(&chosen));
        assert_eq!(saved.projects.as_ref().unwrap(), &vec![project.clone()]);
        assert_eq!(saved.repositories, vec![source.clone()]);
        let roundtrip: Workspace =
            serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(roundtrip.copy_root, saved.copy_root);
        assert!(
            crate::workspaces::set_workspace_copy_root(
                app,
                space.id,
                Some("relative/folder".into())
            )
            .is_err()
        );
        crate::workspaces::set_workspace_save_result_for_test(app, Err("test write denied".into()));
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_copy_location_retry").is_some());
    click(cx, "workspace_copy_location_retry");
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, space.id)
                .unwrap()
                .copy_root,
            Some(chosen)
        );
        crate::workspaces::set_workspace_save_result_for_test(app, Ok(()));
    });
    click(cx, "workspace_reset_copy_location");
    cx.update(|_, app| {
        assert!(
            crate::workspaces::workspace(app, space.id)
                .unwrap()
                .copy_root
                .is_none()
        );
        assert!(!manager.read(app).busy);
        let saved = crate::workspaces::workspace(app, space.id).unwrap();
        assert_eq!(
            manager
                .read(app)
                .project_copy_location(&saved)
                .unwrap()
                .root,
            source.join(".zhiyu/workspaces")
        );
    });
    assert_eq!(
        std::fs::read_to_string(source.join("保留.txt")).unwrap(),
        "原文件"
    );
    retained.shutdown_for_test().recv().unwrap();
}

fn git(directory: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(directory, args))
        .unwrap()
        .trim()
        .to_string()
}

#[gpui::test]
fn batch_copy_uses_selected_root_for_every_project_and_keeps_original_changes(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let mut space = Workspace::native("功能 开发");
    let selected_root = temp.path().join("可读 副本");
    std::fs::create_dir(&selected_root).unwrap();
    space.copy_root = Some(selected_root.clone());
    let mut projects = Vec::new();
    for name in ["后端", "前端"] {
        let source = temp.path().join(name);
        std::fs::create_dir(&source).unwrap();
        let source = gitcomet_core::path_utils::canonicalize_or_original(source);
        git(&source, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(&source, &["config", key, value]);
        }
        std::fs::write(source.join("说明.txt"), "committed\n").unwrap();
        git(&source, &["add", "--", "说明.txt"]);
        git(&source, &["commit", "-qm", "base"]);
        std::fs::write(source.join("说明.txt"), "keep original changes\n").unwrap();
        let mut project = WorkspaceProject::existing(source);
        project.name = name.into();
        projects.push(project);
    }
    space.repositories = projects
        .iter()
        .map(|project| project.workdir.clone())
        .collect();
    space.projects = Some(projects.clone());
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, manager, cx) = open(&space, store, events, cx);
    let previews = cx.update(|window, app| {
        manager.update(app, |manager, cx| {
            manager.managed_root = Some(temp.path().join("内部 恢复记录"));
            manager.plan_project_copies(
                projects
                    .iter()
                    .map(|project| {
                        (
                            super::super::DiscoveredProject {
                                name: project.name.clone(),
                                directory: project.source.clone(),
                            },
                            Some(project.clone()),
                        )
                    })
                    .collect(),
                window,
                cx,
            );
            let previews = manager
                .candidates
                .iter()
                .map(|row| {
                    (
                        row.project.name.clone(),
                        manager.candidate_copy_destination(row, cx),
                    )
                })
                .collect::<Vec<_>>();
            manager.add(cx);
            previews
        })
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        cx.update(|window, app| {
            root.update(app, |root, cx| {
                crate::view::test_support::pump_store_events(root, window, cx)
            })
        });
        if cx.update(|_, app| !manager.read(app).busy) {
            break;
        }
        assert!(Instant::now() < deadline, "batch copy did not finish");
        std::thread::sleep(Duration::from_millis(10));
    }
    let saved = cx.update(|_, app| crate::workspaces::workspace(app, space.id).unwrap());
    assert_eq!(saved.projects.as_ref().unwrap().len(), 2);
    for original in projects {
        let actual = saved
            .projects
            .as_ref()
            .unwrap()
            .iter()
            .find(|project| project.id == original.id)
            .unwrap();
        let normalized_root =
            gitcomet_core::path_utils::canonicalize_or_original(selected_root.clone());
        assert!(
            actual.workdir.starts_with(&normalized_root),
            "{}",
            actual.workdir.display()
        );
        assert!(
            actual
                .workdir
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("功能 开发-")
        );
        let preview = &previews
            .iter()
            .find(|(name, _)| name == &actual.name)
            .unwrap()
            .1;
        assert!(
            preview.starts_with(&actual.workdir.parent().unwrap().display().to_string()),
            "preview={preview}, actual={:?}",
            actual.workdir
        );
        assert!(preview.contains("自动") || preview.contains("automatically"));
        assert_eq!(git(&actual.workdir, &["branch", "--show-current"]), "dev");
        assert_eq!(
            std::fs::read_to_string(actual.workdir.join("说明.txt")).unwrap(),
            "committed\n"
        );
        assert_eq!(
            std::fs::read_to_string(original.workdir.join("说明.txt")).unwrap(),
            "keep original changes\n"
        );
    }
    retained.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn copying_only_independent_projects_is_a_noop_and_keeps_pending_additions(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let mut space = Workspace::native("独立空间");
    let mut project = WorkspaceProject::existing(directory.path().join("已有副本"));
    project.independent = true;
    space.repositories = vec![project.workdir.clone()];
    space.projects = Some(vec![project]);
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (_, manager, cx) = open(&space, store, events, cx);
    let (input, messages) = cx.update(|window, app| {
        manager.update(app, |manager, cx| {
            manager.plan_project_copies(
                vec![(
                    super::super::DiscoveredProject {
                        name: "尚未添加的项目".into(),
                        directory: directory.path().join("新来源"),
                    },
                    None,
                )],
                window,
                cx,
            );
            manager.candidates[0]
                .branch
                .update(cx, |input, cx| input.set_text("feature/保留输入", cx));
            (
                manager.candidates[0].branch.clone(),
                manager.messages.clone(),
            )
        })
    });
    click(cx, "workspace_copy_originals");
    cx.update(|window, app| {
        manager.update(app, |manager, cx| {
            manager.copy_original_projects(window, cx);
            manager.plan_project_copies(Vec::new(), window, cx);
            assert_eq!(manager.candidates.len(), 1);
            assert_eq!(manager.candidates[0].branch.entity_id(), input.entity_id());
            assert_eq!(
                manager.candidates[0].branch.read(cx).text(),
                "feature/保留输入"
            );
            assert!(manager.candidates[0].selected);
            assert_eq!(manager.messages, messages);
            assert!(!manager.busy);
        })
    });
    retained.shutdown_for_test().recv().unwrap();
}
