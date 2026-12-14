use super::WorkspaceChangesView;
use crate::view::{GitCometView, test_support::TestBackend};
use gitcomet_core::domain::FileStatusKind;
use gitcomet_state::{
    model::RepoId,
    session::{Workspace, WorkspaceChangesUiState},
    store::{AppStore, WorkspaceFile, WorkspaceRepositoryChanges, WorkspaceRepositoryStatus},
};
use gpui::{AppContext as _, Entity, Window};
use std::{path::PathBuf, sync::Arc};

mod areas;
mod chrome;
pub(in crate::view::workspace_changes) mod commit_scope;
mod dock;
mod index;
pub(super) mod keyboard;
mod keymap;
mod operation_scope;
mod partial;
mod project_opens;
pub(in crate::view::workspace_changes) mod queued;
mod read_snapshot;
mod rename_index;
mod save_feedback;
mod staged_commit;

// These status fixtures describe already prepared private directories. Source
// admission and legacy migration use separate real-Git integration fixtures.
fn prepared_project(path: PathBuf) -> gitcomet_state::session::WorkspaceProject {
    let mut project = gitcomet_state::session::WorkspaceProject::existing(path);
    project.independent = true;
    project
}

#[gpui::test]
fn workspace_change_checkboxes_remain_clickable_and_rows_do_not_overlap_when_zoomed(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("变更缩放"), vec![]);
    cx.simulate_resize(gpui::size(gpui::px(1920.0), gpui::px(1440.0)));
    let changes = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        root.update(app, |root, _| root.repositories.manager.open = false);
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            let mut repo = status(1, "feature/审批", "a");
            let files = &mut repo.changes.as_mut().unwrap().files;
            let mut second = files[0].clone();
            second.path = "排班配置.txt".into();
            files.push(second);
            view.receive_status(vec![repo], cx);
        });
        changes
    });
    for (percent, density) in [100, 125, 150, 200].into_iter().flat_map(|percent| {
        crate::appearance::UiDensity::ALL.map(move |density| (percent, density))
    }) {
        cx.update(|window, app| {
            app.set_global(crate::appearance::Appearance {
                density,
                ui_font_size_px: 24,
                ..Default::default()
            });
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx)
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let mut bottom = gpui::px(0.0);
        for (row, control) in [
            ("workspace_row_0", "workspace_check_repo_0"),
            ("workspace_row_1", "workspace_check_area_1"),
            ("workspace_row_2", "workspace_check_file_2"),
            ("workspace_row_3", "workspace_check_file_3"),
        ] {
            let row = cx
                .debug_bounds(row)
                .unwrap_or_else(|| panic!("missing {row} at {percent}% {density:?}"));
            let check = cx.debug_bounds(control).expect("visible selection control");
            assert!(
                row.top() >= bottom - gpui::px(0.5),
                "overlapping rows at {percent}%"
            );
            assert!(
                check.top() >= row.top() - gpui::px(0.5)
                    && check.bottom() <= row.bottom() + gpui::px(0.5),
                "clipped checkbox at {percent}%"
            );
            bottom = row.bottom();
        }
    }
    for (selector, selected) in [
        ("workspace_check_file_2", 1),
        ("workspace_check_repo_0", 2),
        ("workspace_check_repo_0", 0),
    ] {
        let check = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(check.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        cx.update(|_, app| assert_eq!(changes.read(app).selected.len(), selected));
    }
}

#[gpui::test]
fn workspace_projects_replace_related_directory_list_in_expanded_and_collapsed_sidebar(
    cx: &mut gpui::TestAppContext,
) {
    use crate::view::{CollapsedSidebarSection, branch_sidebar::BranchSidebarRow};
    use gitcomet_state::model::{AppState, Loadable, RepoState};
    let path = PathBuf::from("/native/中文后端");
    let (root, cx) = view_with_workspace(cx, Workspace::native("日常开发"), vec![]);
    let store = cx.update(|_, app| root.read(app).store.clone());
    let mut repo = RepoState::new_opening(
        RepoId(1),
        gitcomet_core::domain::RepoSpec {
            workdir: path.clone(),
        },
    );
    repo.open = Loadable::Ready(());
    repo.head_branch = Loadable::Ready("refactor/审批与排班配置".into());
    repo.upstream_divergence = Loadable::Ready(Some(gitcomet_core::domain::UpstreamDivergence {
        ahead: 2,
        behind: 3,
    }));
    repo.worktrees = Loadable::Ready(Arc::new(vec![gitcomet_core::domain::Worktree {
        path: "/linked/其他分支目录".into(),
        bare: false,
        head: None,
        branch: Some("feature/审批".into()),
        detached: false,
        last_activity: None,
        missing: false,
    }]));
    let state = Arc::new(AppState {
        active_repo: Some(repo.id),
        repos: vec![repo],
        ..AppState::test_default()
    });
    store.replace_snapshot_for_test(state.clone());
    cx.update(|_, app| {
        root.update(app, |root, cx| {
            crate::workspaces::register_workspace_projects(
                cx,
                root.workspace_id.unwrap(),
                vec![prepared_project(path), {
                    let mut project = prepared_project("/native/中文前端".into());
                    project.branch = Some("feature/审批与排班前端".into());
                    project
                }],
            );
            root.ui_model
                .update(cx, |model, cx| model.set_state(state.clone(), cx));
            root.apply_state_snapshot(state, cx);
            root.repositories.manager.open = false;
            root.repositories.changes.open = false;
            root.set_sidebar_collapsed(false, cx);
        })
    });
    crate::test_support::refresh_and_draw(cx);
    assert!(cx.debug_bounds("workspace_sidebar_project_0").is_some());
    cx.update(|_, app| {
        root.update(app, |root, cx| {
            let mut next = (*root.state).clone();
            next.repos[0].upstream_divergence_rev += 1;
            next.repos[0].upstream_divergence =
                Loadable::Ready(Some(gitcomet_core::domain::UpstreamDivergence {
                    ahead: 4,
                    behind: 1,
                }));
            assert!(
                root.apply_state_snapshot(Arc::new(next), cx),
                "background counts must redraw the workspace project list"
            );
        });
    });
    for percent in [100, 125, 150, 200] {
        cx.update(|window, app| {
            app.set_global(crate::appearance::Appearance {
                ui_font_size_px: 20,
                ..Default::default()
            });
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx);
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let row = cx.debug_bounds("workspace_sidebar_row_0").unwrap();
        let next = cx.debug_bounds("workspace_sidebar_row_1").unwrap();
        let name = cx.debug_bounds("workspace_sidebar_project_0").unwrap();
        assert!(cx.debug_bounds("workspace_sidebar_branch_0").is_none());
        let counts = cx.debug_bounds("workspace_sidebar_counts_0").unwrap();
        let tolerance = gpui::px(0.5);
        assert!(
            (name.center().y - counts.center().y).abs() <= tolerance,
            "project and counts must share one line at {percent}%"
        );
        assert!(
            counts.left() > row.left() && counts.right() <= row.right() + tolerance,
            "counts must stay visible at {percent}%"
        );
        let gap = cx.update(|_, app| root.read(app).ui_scale().px(4.0));
        assert_eq!(name.size.height + gap, row.size.height);
        assert!((name.top() - row.top()).abs() <= tolerance);
        let control_height = cx.update(|_, app| {
            crate::view::components::in_row_control_height(root.read(app).ui_scale())
        });
        assert!(
            row.size.height < control_height * 2.0,
            "a project must not retain the former second line"
        );
        assert!(counts.bottom() <= row.bottom() + tolerance);
        assert!(
            row.bottom() <= next.top() + tolerance,
            "virtual rows overlap at {percent}%"
        );
    }
    for (ahead, behind, visible) in [(0, 0, false), (4, 0, true), (0, 2, true)] {
        cx.update(|_, app| {
            root.update(app, |root, cx| {
                let mut state = (*root.state).clone();
                state.repos[0].upstream_divergence_rev += 1;
                state.repos[0].upstream_divergence =
                    Loadable::Ready(Some(gitcomet_core::domain::UpstreamDivergence {
                        ahead,
                        behind,
                    }));
                root.apply_state_snapshot(Arc::new(state), cx);
            })
        });
        crate::test_support::refresh_and_draw(cx);
        assert_eq!(
            cx.debug_bounds("workspace_sidebar_counts_0").is_some(),
            visible
        );
        assert!(
            cx.debug_bounds("workspace_sidebar_counts_1").is_some(),
            "an unloaded project must not masquerade as a confirmed zero"
        );
        assert!(cx.debug_bounds("workspace_sidebar_branch_0").is_none());
    }
    cx.update(|_, app| {
        let sidebar = root.read(app).sidebar_pane.clone();
        sidebar.update(app, |pane, _| {
            let presentation = pane.branch_sidebar_presentation_cached().unwrap();
            assert!(!presentation.rows.iter().any(|row| matches!(
                row,
                BranchSidebarRow::WorktreesHeader { .. }
                    | BranchSidebarRow::WorktreeItem { .. }
                    | BranchSidebarRow::WorktreePlaceholder { .. }
            )));
        })
    });
    cx.update(|_, app| root.update(app, |root, cx| root.set_sidebar_collapsed(true, cx)));
    crate::test_support::refresh_and_draw(cx);
    assert!(
        cx.debug_bounds(CollapsedSidebarSection::Local.element_id())
            .is_some()
    );
    assert!(
        cx.debug_bounds(CollapsedSidebarSection::Worktrees.element_id())
            .is_none()
    );
    store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_project_names_paths_and_controls_stay_separate_when_zoomed(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("缩放验收"), vec![]);
    cx.simulate_resize(gpui::size(gpui::px(1800.0), gpui::px(1200.0)));
    cx.update(|_, app| {
        let id = root.read(app).workspace_id.unwrap();
        let projects = ["业务后端 · 审批与流程服务", "管理前端 · 排班与运营工作台"]
            .into_iter()
            .map(|name| {
                let mut project = prepared_project(PathBuf::from(name));
                project.branch = Some("feature/审批与排班配置".to_owned());
                project
            })
            .collect();
        crate::workspaces::register_workspace_projects(app, id, projects);
    });
    for (percent, density) in [100, 125, 150, 200].into_iter().flat_map(|percent| {
        crate::appearance::UiDensity::ALL.map(move |density| (percent, density))
    }) {
        cx.update(|window, app| {
            app.set_global(crate::appearance::Appearance {
                density,
                ui_font_size_px: 20,
                ..Default::default()
            });
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            root.update(app, |view, cx| {
                view.set_theme(view.theme, cx);
                view.apply_ui_scale_percent(percent, window, cx)
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let viewport = cx
            .debug_bounds("workspace_project_list")
            .expect("project list");
        let mut previous_bottom = viewport.top();
        let tolerance = gpui::px(0.5);
        for (row_selector, name_selector, path_selector, action_selector) in [
            (
                "workspace_project_row_0",
                "workspace_project_0",
                "workspace_project_path_0",
                "workspace_project_more_0",
            ),
            (
                "workspace_project_row_1",
                "workspace_project_1",
                "workspace_project_path_1",
                "workspace_project_more_1",
            ),
        ] {
            let row = cx
                .debug_bounds(row_selector)
                .expect("both project rows stay visible");
            let name = cx.debug_bounds(name_selector).expect("project name");
            let path = cx.debug_bounds(path_selector).expect("project path");
            let remove = cx.debug_bounds(action_selector).expect("project action");
            assert!(
                row.top() >= previous_bottom - tolerance,
                "rows overlap at {percent}%"
            );
            assert!(
                row.bottom() <= viewport.bottom() + tolerance,
                "row clipped at {percent}%"
            );
            assert!(
                name.top() >= row.top() - tolerance && name.bottom() <= path.top() + tolerance,
                "project name and path overlap at {percent}%"
            );
            assert!(
                path.bottom() <= row.bottom() + tolerance,
                "path clipped at {percent}%"
            );
            assert!(
                name.size.width > gpui::px(0.0) && name.right() <= remove.left() + tolerance,
                "project name overlaps its action at {percent}%"
            );
            assert!(
                remove.right() <= row.right() + tolerance,
                "project action clipped at {percent}%"
            );
            previous_bottom = row.bottom();
        }
    }
}

#[gpui::test]
fn saved_projects_remain_visible_without_open_tabs_and_after_failed_scans(
    cx: &mut gpui::TestAppContext,
) {
    let mut workspace = Workspace::native("离线项目");
    let paths: Vec<PathBuf> = ["中文后端", "中文前端"].map(PathBuf::from).into();
    workspace.repositories = paths.clone();
    workspace.projects = Some(paths.iter().cloned().map(prepared_project).collect());
    let (root, cx) = view_with_workspace(cx, workspace, vec![]);
    cx.update(|window, app| {
        root.update(app, |view, cx| {
            // Complete startup, then close the tabs; a pending bootstrap is
            // a different surface from an already opened workspace's Home.
            let mut opened = gitcomet_state::model::AppState::test_default();
            opened.repos = paths
                .iter()
                .enumerate()
                .map(|(index, path)| {
                    let mut repo = gitcomet_state::model::RepoState::new_opening(
                        RepoId(index as u64 + 1),
                        gitcomet_core::domain::RepoSpec {
                            workdir: path.clone(),
                        },
                    );
                    repo.open = gitcomet_state::model::Loadable::Ready(());
                    repo
                })
                .collect();
            opened.active_repo = Some(RepoId(1));
            view.apply_state_snapshot(Arc::new(opened), cx);
            view.apply_state_snapshot(
                Arc::new(gitcomet_state::model::AppState::test_default()),
                cx,
            );
            view.repositories.manager.open = false;
            assert!(!view.has_repo_tabs());
            let saved = crate::workspaces::workspace(cx, view.workspace_id.unwrap()).unwrap();
            assert_eq!(saved.repositories, paths);
        });
        let _ = window.draw(app);
    });
    let button = cx
        .debug_bounds("workspace_mode_changes")
        .expect("changes entry with closed tabs");
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, app| {
        let changes = root
            .read(app)
            .repositories
            .changes
            .view
            .clone()
            .expect("changes view opened");
        changes.update(app, |view, cx| {
            view.receive_status(vec![], cx);
            assert!(view.repositories.is_empty());
            assert_eq!(view.unavailable_projects.len(), 2);
            assert_eq!(view.rows.len(), 2);
            assert_eq!(view.unavailable_projects[0].name, "中文后端");
            let mut failed = status(1, "dev", "a");
            failed.workdir = paths[0].clone();
            failed.changes = Err("无法访问项目目录：原始 Git 错误".into());
            view.receive_status(vec![failed], cx);
            assert_eq!(view.repositories.len(), 1);
            assert_eq!(view.unavailable_projects.len(), 1);
            assert_eq!(view.unavailable_projects[0].workdir, paths[1]);
            assert_eq!(view.rows.len(), 3);
        });
        let _ = window.draw(app);
    });
    assert!(
        cx.debug_bounds("workspace_changes_panel").is_some(),
        "home must not hide saved workspace projects"
    );
}

#[gpui::test]
fn workspace_manager_renames_chinese_names_and_cancel_keeps_the_saved_name(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("日常开发"), vec![]);
    cx.update(|window, app| {
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        let _ = window.draw(app);
    });
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
    };
    click(cx, "workspace_begin_rename");
    let editor = cx.update(|window, app| {
        let manager = root.read(app).repositories.manager.view.clone().unwrap();
        let editor = manager.read(app).rename_editor_for_test();
        assert_eq!(editor.read(app).text(), "日常开发");
        assert!(
            editor.read(app).focus_handle().is_focused(window),
            "rename must focus the name input"
        );
        editor
    });
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("功能开发 · 审批 🧪");
    cx.update(|window, app| {
        assert_eq!(
            editor.read(app).text(),
            "功能开发 · 审批 🧪",
            "typed text must reach the rename input"
        );
        let _ = window.draw(app);
    });
    click(cx, "workspace_rename_current");
    let saved_name = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, app| {
            crate::workspaces::workspace(app, root.read(app).workspace_id.unwrap())
                .unwrap()
                .custom_name
        })
    };
    assert_eq!(saved_name(cx).as_deref(), Some("功能开发 · 审批 🧪"));
    click(cx, "workspace_begin_rename");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("未保存的中文名字");
    cx.update(|window, app| {
        let _ = window.draw(app);
    });
    click(cx, "workspace_cancel_rename");
    assert_eq!(saved_name(cx).as_deref(), Some("功能开发 · 审批 🧪"));
    click(cx, "workspace_begin_rename");
    click(cx, "workspace_rename_current");
    assert!(
        cx.debug_bounds("workspace_begin_rename").is_some(),
        "saving an unchanged name must finish editing"
    );
}

#[gpui::test]
fn workspace_management_removal_is_explicit_and_keeps_project_files(cx: &mut gpui::TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(directory.path().to_path_buf());
    std::fs::write(path.join("中文文件.txt"), "保留内容").unwrap();
    let (root, cx) = view_with_workspace(cx, Workspace::native("管理移除"), vec![]);
    let id = cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project(path.clone())],
        );
        let _ = window.draw(app);
        id
    });
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let bounds = cx.debug_bounds(selector).expect(selector);
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, app| {
            let _ = window.draw(app);
        });
    };
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert_eq!(
        cx.update(|_, app| crate::workspaces::workspace(app, id)
            .unwrap()
            .repositories
            .len()),
        1
    );
    click(cx, "workspace_cancel_remove_0");
    assert_eq!(
        cx.update(|_, app| crate::workspaces::workspace(app, id)
            .unwrap()
            .repositories
            .len()),
        1
    );
    click(cx, "workspace_project_more_0");
    cx.simulate_keystrokes("end enter");
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    click(cx, "workspace_remove_project_0");
    cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, id).unwrap();
        assert_eq!(saved.custom_name.as_deref(), Some("管理移除"));
        assert!(saved.repositories.is_empty());
        assert!(saved.projects.unwrap().is_empty());
    });
    assert_eq!(
        std::fs::read_to_string(path.join("中文文件.txt")).unwrap(),
        "保留内容"
    );
}

#[gpui::test]
fn workspace_removed_projects_cannot_submit_stale_selections_or_retries(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("提交范围"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        let path = PathBuf::from("项目1");
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project(path.clone())],
        );
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            let repo = status(1, "dev", "a");
            view.receive_status(vec![repo.clone()], cx);
            view.selected.insert(WorkspaceChangesView::key(
                &repo,
                &repo.changes.as_ref().unwrap().files[0],
            ));
            view.message
                .update(cx, |input, cx| input.set_text("保持草稿", cx));
            let mut plans = view.submissions();
            view.bind_submission_projects(&mut plans, cx);
            let plan = plans.remove(0);
            view.failed.insert(plan.repo_id, plan.clone());
            assert!(view.plan_is_owned(&plan, cx));
            crate::workspaces::remove_workspace_project(cx, id, &path);
            assert!(!view.plan_is_owned(&plan, cx));
            view.submit(true, cx);
            assert!(!view.committing);
            assert!(view.selected.is_empty());
            assert!(view.failed.is_empty());
            assert!(view.repositories.is_empty());
            assert_eq!(view.message.read(cx).text(), "保持草稿");
        });
    });
}

#[gpui::test]
fn workspace_retry_checks_saved_head_after_an_intervening_scan_error(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("失败重试"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(
            app,
            id,
            vec![prepared_project("项目1".into())],
        );
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            let repo = status(1, "dev", "a");
            view.receive_status(vec![repo.clone()], cx);
            view.selected.insert(WorkspaceChangesView::key(
                &repo,
                &repo.changes.as_ref().unwrap().files[0],
            ));
            let plan = view.submissions().remove(0);
            view.failed.insert(plan.repo_id, plan);
            let mut unreadable = repo;
            unreadable.changes = Err("暂时无法读取".into());
            view.receive_status(vec![unreadable], cx);
            assert_eq!(view.failed.len(), 1);
            view.receive_status(vec![status(1, "feature/审批", "new")], cx);
            assert!(view.failed.is_empty());
            assert!(view.selected.is_empty());
        });
    });
}

fn view_with_workspace(
    cx: &mut gpui::TestAppContext,
    workspace: Workspace,
    others: Vec<Workspace>,
) -> (Entity<GitCometView>, &mut gpui::VisualTestContext) {
    let mut saved = others;
    saved.push(workspace.clone());
    cx.update(|app| crate::workspaces::initialize_for_test(app, saved));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let (view, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|_, app| view.update(app, |view, cx| view.adopt_workspace(workspace, cx)));
    cx.run_until_parked();
    (view, cx)
}

fn attach_changes(
    view: &Entity<GitCometView>,
    window: &mut Window,
    app: &mut gpui::App,
) -> Entity<WorkspaceChangesView> {
    view.update(app, |root, cx| {
        let weak = cx.weak_entity();
        let store = root.store.clone();
        let ui_model = root.ui_model.clone();
        let changes = cx.new(|cx| WorkspaceChangesView::new(weak, store, ui_model, window, cx));
        root.repositories.changes.open = true;
        root.repositories.changes.view = Some(changes.clone());
        changes
    })
}

#[gpui::test]
fn branch_changes_update_the_saved_combination_without_requiring_a_tab_switch(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("保存分支组合"), vec![]);
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            let id = view.workspace_id.unwrap();
            let paths: Vec<PathBuf> = ["项目1", "项目2"].map(PathBuf::from).into();
            crate::workspaces::register_workspace_projects(
                cx,
                id,
                paths.iter().cloned().map(prepared_project).collect(),
            );
            let mut state = gitcomet_state::model::AppState::test_default();
            state.active_repo = Some(RepoId(1));
            for (index, workdir) in paths.iter().enumerate() {
                let mut repo = gitcomet_state::model::RepoState::new_opening(
                    RepoId(index as u64 + 1),
                    gitcomet_core::domain::RepoSpec {
                        workdir: workdir.clone(),
                    },
                );
                repo.open = gitcomet_state::model::Loadable::Ready(());
                repo.head_branch = gitcomet_state::model::Loadable::Ready("dev".to_owned());
                state.repos.push(repo);
            }
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert_eq!(
                crate::workspaces::workspace(cx, id)
                    .unwrap()
                    .projects
                    .unwrap()[0]
                    .branch
                    .as_deref(),
                Some("dev")
            );
            state.repos[0].head_branch =
                gitcomet_state::model::Loadable::Ready("feature/审批".to_owned());
            view.apply_state_snapshot(Arc::new(state), cx);
            let saved = crate::workspaces::workspace(cx, id).unwrap();
            let projects = saved.projects.unwrap();
            assert_eq!(projects[0].branch.as_deref(), Some("feature/审批"));
            assert_eq!(projects[1].branch.as_deref(), Some("dev"));
            assert_eq!(saved.repositories, paths);
        })
    });
}

#[gpui::test]
fn returning_from_management_reactivates_the_changes_poller(cx: &mut gpui::TestAppContext) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("返回变更视图"), vec![]);
    let changes = cx.update(|window, app| {
        let changes = attach_changes(&root, window, app);
        root.update(app, |view, cx| view.open_workspace_manager(window, cx));
        assert!(!changes.read(app).active);
        let _ = window.draw(app);
        changes
    });
    let back = cx
        .debug_bounds("workspace_manager_back")
        .expect("return button");
    cx.simulate_click(back.center(), gpui::Modifiers::default());
    cx.update(|_, app| {
        assert!(!root.read(app).repositories.manager.open);
        assert!(changes.read(app).active);
    });
}

#[gpui::test]
fn reusing_a_window_resets_surfaces_and_an_old_view_cannot_overwrite_the_new_workspace(
    cx: &mut gpui::TestAppContext,
) {
    let alpha = Workspace::native("日常开发");
    let alpha_id = alpha.id;
    let mut beta = Workspace::native("功能开发");
    beta.changes_ui.draft = "功能空间草稿 🧪".into();
    let beta_id = beta.id;
    let (root, cx) = view_with_workspace(cx, alpha, vec![beta.clone()]);
    let old = cx.update(|window, app| attach_changes(&root, window, app));
    let old_manager = cx.update(|_, app| root.read(app).repositories.manager.view.clone().unwrap());
    cx.update(|_, app| {
        old.update(app, |view, cx| {
            view.message
                .update(cx, |input, cx| input.set_text("日常空间草稿 🧪", cx));
            view.ui_state.panel_width = 570;
            view.ui_state
                .collapsed_repositories
                .push(PathBuf::from("旧目录"));
            view.save_ui_state(cx);
            view.selected
                .insert((RepoId(1), 1, PathBuf::from("旧文件")));
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            crate::workspaces::release_window_workspace(cx, view.window_handle.window_id());
            view.adopt_workspace(beta, cx);
            assert!(!view.repositories.changes.open);
            assert!(view.repositories.changes.view.is_none());
            assert!(view.repositories.changes.preview.is_none());
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        assert_ne!(
            root.read(app).repositories.manager.view.as_ref().unwrap(),
            &old_manager
        );
        old.update(app, |view, cx| {
            assert!(!view.active);
            assert!(view.cancellation.is_cancelled());
            view.message
                .update(cx, |input, cx| input.set_text("过期回调", cx));
            view.save_ui_state(cx);
        });
    });
    cx.run_until_parked();
    cx.update(|window, app| {
        assert_eq!(
            crate::workspaces::workspace(app, alpha_id)
                .unwrap()
                .changes_ui
                .draft,
            "日常空间草稿 🧪"
        );
        assert_eq!(
            crate::workspaces::workspace(app, beta_id)
                .unwrap()
                .changes_ui
                .draft,
            "功能空间草稿 🧪"
        );
        let new = attach_changes(&root, window, app);
        let state = new.read(app);
        assert_eq!(state.message.read(app).text(), "功能空间草稿 🧪");
        assert_eq!(
            state.ui_state.panel_width,
            WorkspaceChangesUiState::default().panel_width
        );
        assert!(state.ui_state.collapsed_repositories.is_empty());
        assert!(state.selected.is_empty());
        assert!(state.failed.is_empty());
    });
}

fn status(repo: u64, branch: &str, head: &str) -> WorkspaceRepositoryStatus {
    WorkspaceRepositoryStatus {
        repo_id: RepoId(repo),
        lifetime: 1,
        workdir: PathBuf::from(format!("项目{repo}")),
        changes: Ok(WorkspaceRepositoryChanges {
            staged_fingerprint: None,
            head: Some(gitcomet_core::domain::CommitId(head.into())),
            branch: Some(branch.into()),
            files: vec![WorkspaceFile {
                path: "说明.txt".into(),
                old_path: None,
                staged: false,
                unstaged: true,
                staged_kind: None,
                unstaged_kind: Some(FileStatusKind::Modified),
                kind: FileStatusKind::Modified,
            }],
        }),
    }
}

#[gpui::test]
fn branch_head_or_lifetime_changes_clear_only_affected_selections_and_retries(
    cx: &mut gpui::TestAppContext,
) {
    let mut workspace = Workspace::native("开发");
    workspace.repositories = vec![PathBuf::from("项目1"), PathBuf::from("项目2")];
    workspace.projects = Some(
        workspace
            .repositories
            .iter()
            .cloned()
            .map(prepared_project)
            .collect(),
    );
    // The synthetic status fixtures do not require bootstrapping real tabs.
    let (root, cx) = view_with_workspace(cx, Workspace::native("开发"), vec![]);
    cx.update(|window, app| {
        let id = root.read(app).workspace_id.unwrap();
        crate::workspaces::register_workspace_projects(app, id, workspace.projects.unwrap());
        let changes = attach_changes(&root, window, app);
        changes.update(app, |view, cx| {
            let original = vec![status(1, "dev", "a"), status(2, "dev", "b")];
            view.receive_status(original.clone(), cx);
            view.selected.extend(original.iter().map(|repo| {
                WorkspaceChangesView::key(repo, &repo.changes.as_ref().unwrap().files[0])
            }));
            let plans = view.submissions();
            assert_eq!(plans.len(), 2);
            for plan in plans {
                view.failed.insert(plan.repo_id, plan);
            }
            view.ui_state.draft = "草稿保留".into();
            view.receive_status(original, cx);
            assert_eq!(view.selected.len(), 2, "ordinary refresh preserves choices");
            assert_eq!(view.failed.len(), 2);
            view.receive_status(vec![status(1, "功能/审批", "c"), status(2, "dev", "b")], cx);
            assert_eq!(view.selected.len(), 1);
            assert!(view.selected.iter().all(|k| k.0 == RepoId(2)));
            assert!(!view.failed.contains_key(&RepoId(1)));
            assert!(view.failed.contains_key(&RepoId(2)));
            assert_eq!(view.ui_state.draft, "草稿保留");
            assert!(view.outcomes[&RepoId(1)].contains(crate::i18n::tr(
                "Branch or HEAD changed. Select files again before committing."
            )));
            view.receive_status(
                vec![status(1, "功能/审批", "c"), status(2, "dev", "new")],
                cx,
            );
            assert!(view.selected.is_empty());
            assert!(view.failed.is_empty());
            view.selected
                .insert((RepoId(1), 1, PathBuf::from("说明.txt")));
            let mut reopened = status(1, "功能/审批", "c");
            reopened.lifetime = 2;
            view.receive_status(vec![reopened], cx);
            assert!(view.selected.is_empty());
        });
    });
}
