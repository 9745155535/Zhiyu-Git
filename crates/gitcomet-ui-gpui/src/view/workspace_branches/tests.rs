use super::*;
use gitcomet_state::{session::Workspace, store::AppStore};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn repository(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    std::fs::create_dir(&path).unwrap();
    git(&path, &["init", "-q", "--template=", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "分支测试"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&path, &["config", key, value]);
    }
    std::fs::write(path.join("说明.txt"), "base\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "base"]);
    git(&path, &["branch", "feature/审批"]);
    gitcomet_core::path_utils::canonicalize_or_original(path)
}

fn wait(
    cx: &mut VisualTestContext,
    root: &Entity<GitCometView>,
    mut condition: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(25);
    while !condition(cx) {
        cx.update(|window, app| {
            root.update(app, |view, cx| {
                crate::view::test_support::pump_store_events(view, window, cx);
            })
        });
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(16));
        crate::test_support::refresh_and_draw(cx);

        if Instant::now() >= deadline {
            let details = cx.update(|window, app| {
                let view = root.read(app);
                let worker = view.store.snapshot();
                let repos: Vec<_> = worker.repos.iter().map(|repo| (repo.id, repo.spec.workdir.clone(), repo.open.clone(), repo.head_branch.clone())).collect();
                format!("window={} workspace={:?} worker_active={:?} view_active={:?} repos={repos:?} failures={:?} pending={:?} notices={:?}",
                    window.window_handle().root_entity_type_name(), view.workspace_id, worker.active_repo, view.state.active_repo,
                    worker.repository_open_failures,
                    view.repositories.pending_branch_picker.as_ref().map(|pending| (&pending.target.project.workdir, pending.target.is_current(app))),
                    crate::view::test_support::entry_warnings_for_test(view, app))
            });
            panic!("project branch operation timed out: {details}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    if let Some(index) = selector.strip_prefix("workspace_project_branch_") {
        click(cx, format!("workspace_project_more_{index}").leak());
        cx.simulate_keystrokes("home enter");
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        return;
    }
    if let Some(index) = selector.strip_prefix("workspace_project_remotes_") {
        click(cx, format!("workspace_project_more_{index}").leak());
        cx.simulate_keystrokes("home down enter");
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        return;
    }
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn fixture(
    cx: &mut TestAppContext,
    workspace: Workspace,
    backend: Arc<dyn gitcomet_core::services::GitBackend>,
) -> (Entity<GitCometView>, &mut VisualTestContext, AppStore) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(backend);
    store.disable_repo_monitors_for_test();
    store.dispatch(gitcomet_state::msg::Msg::SetGitRuntimeState(
        AppState::test_default().git_runtime,
    ));
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1500.0), gpui::px(1000.0)));
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |root, cx| {
            root.adopt_workspace(workspace, cx);
            root.open_workspace_manager(window, cx);
        });
        window.activate();
    });
    wait(cx, &root, |cx| {
        cx.update(|_, app| root.read(app).state.git_runtime.is_available())
    });
    (root, cx, retained)
}

fn picker_scope(
    root: &Entity<GitCometView>,
    cx: &mut VisualTestContext,
) -> Option<WorkspaceBranchScope> {
    cx.update(|_, app| {
        match root
            .read(app)
            .popover_host
            .read(app)
            .popover_kind_for_tests()
        {
            Some(PopoverKind::BranchPicker {
                purpose: BranchPickerPurpose::WorkspaceCheckout(scope),
            }) => Some(scope),
            _ => None,
        }
    })
}

#[gpui::test]
fn workspace_remote_management_edits_the_selected_project_and_rejects_stale_prompts(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let first = repository(temp.path(), "远程设置 后端");
    let second = repository(temp.path(), "远程设置 前端");
    for path in [&first, &second] {
        git(
            path,
            &[
                "remote",
                "add",
                "origin",
                "https://read.example.invalid/项目.git",
            ],
        );
        git(
            path,
            &[
                "config",
                "remote.origin.pushurl",
                "ssh://writer@example.invalid/项目.git",
            ],
        );
    }
    let second_config = std::fs::read(second.join(".git/config")).unwrap();
    std::fs::write(first.join("说明.txt"), "working\n").unwrap();
    let index = std::fs::read(first.join(".git/index")).unwrap();
    let mut workspace = Workspace::native("多远程配置");
    let id = workspace.id;
    workspace.repositories = vec![first.clone(), second.clone()];
    workspace.projects = Some(vec![
        WorkspaceProject::existing(first.clone()),
        WorkspaceProject::existing(second.clone()),
    ]);
    let (root, cx, store) = fixture(cx, workspace, Arc::new(gitcomet_git_gix::GixBackend));
    click(cx, "workspace_project_remotes_0");
    wait(cx, &root, |cx| {
        cx.debug_bounds("workspace_remotes_push_0").is_some()
    });
    cx.update(|_, app| {
        let remotes = root
            .read(app)
            .popover_host
            .read(app)
            .remote_configuration_for_tests()
            .unwrap();
        assert_eq!(
            remotes[0].fetch_urls,
            ["https://read.example.invalid/项目.git"]
        );
        assert_eq!(
            remotes[0].push_urls,
            ["ssh://writer@example.invalid/项目.git"]
        );
    });
    click(cx, "workspace_remotes_push_0");
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app)
                .popover_host
                .read(app)
                .remote_url_text_for_tests(app)
                == "ssh://writer@example.invalid/项目.git"
        })
    });
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("ssh://new-writer@example.invalid/项目.git");
    click(cx, "edit_remote_url_go");
    wait(cx, &root, |_| {
        git(&first, &["config", "remote.origin.pushurl"])
            == "ssh://new-writer@example.invalid/项目.git"
    });
    assert_eq!(
        git(&first, &["config", "remote.origin.url"]),
        "https://read.example.invalid/项目.git"
    );
    click(cx, "workspace_project_remotes_0");
    wait(cx, &root, |cx| {
        cx.debug_bounds("workspace_remotes_add").is_some()
            && cx.debug_bounds("workspace_remotes_push_0").is_some()
    });
    click(cx, "workspace_remotes_add");
    cx.simulate_input("backup");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("https://backup.example.invalid/项目.git");
    click(cx, "add_remote_go");
    wait(cx, &root, |_| git(&first, &["remote"]).contains("backup"));
    click(cx, "workspace_project_remotes_0");
    wait(cx, &root, |cx| {
        cx.debug_bounds("workspace_remotes_remove_1").is_some()
    });
    click(cx, "workspace_remotes_remove_0");
    click(cx, "remove_remote_go");
    wait(cx, &root, |_| !git(&first, &["remote"]).contains("backup"));
    click(cx, "workspace_project_remotes_0");
    wait(cx, &root, |cx| {
        cx.debug_bounds("workspace_remotes_remove_0").is_some()
    });
    click(cx, "workspace_remotes_remove_0");
    cx.update(|_, app| {
        crate::workspaces::remove_workspace_project(app, id, &first);
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        assert!(
            root.read(app)
                .popover_host
                .read(app)
                .popover_kind_for_tests()
                .is_none()
        )
    });
    assert_eq!(git(&first, &["remote"]), "origin");
    assert_eq!(
        std::fs::read(second.join(".git/config")).unwrap(),
        second_config
    );
    assert_eq!(std::fs::read(first.join(".git/index")).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(first.join("说明.txt")).unwrap(),
        "working\n"
    );
    store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}

#[gpui::test]
fn workspace_branch_button_opens_a_sleeping_project_and_switches_its_actual_branch(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let first = repository(temp.path(), "后端");
    let second = repository(temp.path(), "前端");
    std::fs::write(first.join("说明.txt"), "first staged\n").unwrap();
    git(&first, &["add", "."]);
    std::fs::write(first.join("说明.txt"), "first working\n").unwrap();
    let index = std::fs::read(first.join(".git/index")).unwrap();
    let mut workspace = Workspace::native("分支组合");
    workspace.repositories = vec![first.clone(), second.clone()];
    workspace.projects = Some(vec![
        WorkspaceProject::existing(first.clone()),
        WorkspaceProject::existing(second.clone()),
    ]);
    let id = workspace.id;
    let project_id = workspace.projects.as_ref().unwrap()[1].id.as_u128();
    let (root, cx, store) = fixture(cx, workspace, Arc::new(gitcomet_git_gix::GixBackend));
    click(cx, "workspace_project_branch_1");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    let scope = picker_scope(&root, cx).unwrap();
    assert_eq!(scope.project, project_id);
    cx.update(|_, app| {
        assert!(scope.is_current(app, &store.snapshot()));
        assert_eq!(root.read(app).active_repo().unwrap().spec.workdir, second);
    });
    cx.simulate_input("feature/审批");
    cx.run_until_parked();
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app)
                .active_repo()
                .is_some_and(|repo| matches!(repo.branches, Loadable::Ready(_)))
        })
    });
    click(cx, "picker_prompt_item_1");
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            crate::workspaces::workspace(app, id)
                .unwrap()
                .projects
                .unwrap()[1]
                .branch
                .as_deref()
                == Some("feature/审批")
        })
    });
    assert_eq!(git(&second, &["branch", "--show-current"]), "feature/审批");
    assert_eq!(git(&first, &["branch", "--show-current"]), "dev");
    assert_eq!(std::fs::read(first.join(".git/index")).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(first.join("说明.txt")).unwrap(),
        "first working\n"
    );
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, id).unwrap().repositories,
            vec![first.clone(), second.clone()]
        )
    });
    click(cx, "workspace_project_branch_1");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    let document = cx.update(|_, app| {
        let owner = root.read(app).ui_model.read(app).documents.clone();
        let document = owner.create(
            gitcomet_core::filesystem::DocumentIdentity(second.join("说明.txt")),
            Some(scope.repo_id),
        );
        document.seat_text(10, None, app);
        document.edit(20, None, app);
        document.retain_text("unsaved editor text".into(), 3, 20);
        document
    });
    cx.simulate_input("dev");
    cx.run_until_parked();
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app)
                .active_repo()
                .is_some_and(|repo| matches!(repo.branches, Loadable::Ready(_)))
        })
    });
    click(cx, "picker_prompt_item_0");
    assert!(picker_scope(&root, cx).is_none());
    assert_eq!(git(&second, &["branch", "--show-current"]), "feature/审批");
    assert!(document.read().dirty());
    cx.update(|_, app| document.edit(10, None, app));
    click(cx, "workspace_mode_log");
    assert!(cx.debug_bounds("workspace_sidebar_branch_0").is_none());
    click(cx, "workspace_sidebar_project_0");
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app).active_repo().is_some_and(|repo| {
                repo.spec.workdir == first && matches!(repo.branches, Loadable::Ready(_))
            })
        })
    });
    click(cx, "branch_badge");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    let first_scope = picker_scope(&root, cx).unwrap();
    assert_ne!(first_scope.project, project_id);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    std::fs::write(second.join("说明.txt"), "second project preview\n").unwrap();
    click(cx, "workspace_mode_changes");
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app)
                .repositories
                .changes
                .view
                .as_ref()
                .is_some_and(|tree| {
                    tree.read(app)
                        .file_row_for_test(
                            &second,
                            std::path::Path::new("说明.txt"),
                            gitcomet_core::domain::DiffArea::Unstaged,
                        )
                        .is_some()
                })
        })
    });
    let row = cx.update(|_, app| {
        root.read(app)
            .repositories
            .changes
            .view
            .as_ref()
            .unwrap()
            .read(app)
            .file_row_for_test(
                &second,
                std::path::Path::new("说明.txt"),
                gitcomet_core::domain::DiffArea::Unstaged,
            )
            .unwrap()
    });
    let bounds = cx
        .debug_bounds(format!("workspace_row_{row}").leak())
        .unwrap();
    cx.simulate_click(
        gpui::point(bounds.left() + gpui::px(100.0), bounds.center().y),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        let view = root.read(app);
        assert_eq!(
            view.active_repo().unwrap().spec.workdir,
            first,
            "previewing another project's file must not change the active project"
        );
        let preview = view.repositories.changes.preview.as_ref().unwrap();
        assert_eq!(
            preview.path.as_deref(),
            Some(std::path::Path::new("说明.txt"))
        );
        assert_eq!(
            preview.area,
            Some(gitcomet_core::domain::DiffArea::Unstaged)
        );
        assert_eq!(preview.project.as_ref().unwrap().1.id.as_u128(), project_id);
    });
    click(cx, "workspace_preview_branch");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    assert_eq!(picker_scope(&root, cx).unwrap().project, project_id);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(git(&first, &["show", ":说明.txt"]), "first staged");
    assert_eq!(
        std::fs::read_to_string(first.join("说明.txt")).unwrap(),
        "first working\n"
    );
    click(cx, "workspace_mode_manage");
    click(cx, "workspace_project_branch_1");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    cx.update(|_, app| {
        crate::workspaces::remove_workspace_project(app, id, &second);
    });
    cx.run_until_parked();
    assert!(picker_scope(&root, cx).is_none());
    assert_eq!(git(&second, &["branch", "--show-current"]), "feature/审批");
    store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}

#[gpui::test]
fn workspace_native_toolbar_has_one_branch_entry_and_tracking_prompts_keep_project_scope(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let first = repository(temp.path(), "跟踪设置 后端");
    let second = repository(temp.path(), "跟踪设置 前端");
    git(
        &first,
        &["remote", "add", "origin", second.to_str().unwrap()],
    );
    let configuration = std::fs::read(first.join(".git/config")).unwrap();
    let mut workspace = Workspace::native("分支入口");
    workspace.repositories = vec![first.clone(), second.clone()];
    workspace.active_repository = Some(first.clone());
    workspace.projects = Some(vec![
        WorkspaceProject::existing(first.clone()),
        WorkspaceProject::existing(second),
    ]);
    let id = workspace.id;
    let (root, cx, store) = fixture(cx, workspace, Arc::new(gitcomet_git_gix::GixBackend));
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app).active_repo().is_some_and(|repo| {
                repo.spec.workdir == first
                    && matches!(repo.branches, Loadable::Ready(_))
                    && matches!(repo.remotes, Loadable::Ready(_))
            })
        })
    });
    click(cx, "workspace_mode_log");
    assert!(cx.debug_bounds("branch_badge").is_some());
    assert!(cx.debug_bounds("upstream_badge").is_none());
    assert!(cx.debug_bounds("upstream_arrow").is_none());
    click(cx, "branch_badge");
    wait(cx, &root, |cx| picker_scope(&root, cx).is_some());
    let scope = picker_scope(&root, cx).unwrap();
    click(cx, "branch_tracking_settings");
    cx.update(|_, app| assert!(matches!(root.read(app).popover_host.read(app).popover_kind_for_tests(), Some(PopoverKind::UpstreamPicker {repo_id, branch}) if repo_id == scope.repo_id && branch == "dev")));
    wait(cx, &root, |cx| {
        cx.debug_bounds("upstream_create_new").is_some()
    });
    click(cx, "upstream_create_new");
    cx.update(|_, app| assert!(matches!(root.read(app).popover_host.read(app).popover_kind_for_tests(), Some(PopoverKind::PushSetUpstreamPrompt {configure_only_for: Some(branch), ..}) if branch == "dev")));
    cx.update(|_, app| crate::workspaces::remove_workspace_project(app, id, &first));
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        assert!(
            root.read(app)
                .popover_host
                .read(app)
                .popover_kind_for_tests()
                .is_none()
        )
    });
    assert_eq!(
        std::fs::read(first.join(".git/config")).unwrap(),
        configuration
    );
    assert_eq!(git(&first, &["branch", "--show-current"]), "dev");
    store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_branch_load_failure_does_not_open_another_project_branch_picker(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let base = gitcomet_core::path_utils::canonicalize_or_original(temp.path().to_path_buf());
    let path = base.join("未加载项目");
    let opened = repository(temp.path(), "当前项目");
    std::fs::create_dir(&path).unwrap();
    let mut workspace = Workspace::native("加载失败");
    workspace.repositories = vec![opened.clone(), path.clone()];
    workspace.projects = Some(vec![
        WorkspaceProject::existing(opened.clone()),
        WorkspaceProject::existing(path.clone()),
    ]);
    let (root, cx, store) = fixture(cx, workspace, Arc::new(gitcomet_git_gix::GixBackend));
    cx.update(|_, app| {
        root.update(app, |root, cx| {
            root.activate_or_open_repo_path(opened.clone(), cx)
        });
    });
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            root.read(app).active_repo().is_some_and(|repo| {
                repo.spec.workdir == opened && matches!(repo.open, Loadable::Ready(()))
            })
        })
    });
    click(cx, "workspace_project_branch_1");
    wait(cx, &root, |cx| {
        cx.update(|_, app| {
            store
                .snapshot()
                .repository_open_failures
                .contains_key(&path)
                && root.read(app).repositories.pending_branch_picker.is_none()
        })
    });
    assert!(picker_scope(&root, cx).is_none());
    cx.update(|_, app| {
        let view = root.read(app);
        assert_eq!(view.active_repo().unwrap().spec.workdir, opened);
        let notices = crate::view::test_support::entry_warnings_for_test(view, app);
        assert!(notices.iter().any(|notice| {
            notice.contains(tr("Could not load project branches")) && notice.contains("未加载项目")
        }));
    });
    store
        .shutdown_for_test()
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
}
