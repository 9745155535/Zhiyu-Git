use super::*;
use gitcomet_state::{model::AppState, msg::Msg, session::WorkspaceProject};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{path::Path, time::Duration};

struct ImportFixture(gpui::WeakEntity<WorkspaceImport>);
impl gpui::Global for ImportFixture {}

pub(super) fn observe(importer: &Entity<WorkspaceImport>, app: &mut gpui::App) {
    app.set_global(ImportFixture(importer.downgrade()));
}

fn importer_ready(
    cx: &mut VisualTestContext,
    ready: impl FnOnce(&WorkspaceImport) -> bool,
) -> bool {
    cx.update(|_, app| {
        app.try_global::<ImportFixture>()
            .and_then(|fixture| fixture.0.upgrade())
            .is_some_and(|importer| ready(importer.read(app)))
    })
}

fn root(cx: &mut TestAppContext) -> (Entity<GitCometView>, &mut VisualTestContext, AppStore) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![]));
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    store.dispatch(Msg::SetGitRuntimeState(
        AppState::test_default().git_runtime,
    ));
    let retained = store.clone();
    let (root, cx) = cx.add_window_view(|window, cx| {
        window.activate();
        GitCometView::new(store, events, None, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(900.0)));
    cx.update(|_, app| crate::app::bind_app_keys_for_test(app));
    (root, cx, retained)
}

fn pump(
    view: &Entity<GitCometView>,
    cx: &mut VisualTestContext,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    for _ in 0..200 {
        cx.update(|window, app| {
            view.update(app, |view, cx| {
                crate::view::test_support::pump_store_events(view, window, cx);
            })
        });
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        if ready(cx) {
            return;
        }
        cx.executor().advance_clock(Duration::from_millis(16));
    }
    assert!(ready(cx), "workspace import UI did not settle");
}

// The drawer intentionally scrolls on a normal-height display. Exercise that
// scrolling before clicking instead of sending pointer events behind its footer.
fn reveal(
    cx: &mut VisualTestContext,
    selector: &'static str,
) -> Option<gpui::Bounds<gpui::Pixels>> {
    let viewport = cx.debug_bounds("workspace_import_scroll_body")?;
    for step in 0..24 {
        if let Some(bounds) = cx.debug_bounds(selector) {
            let center = bounds.center();
            let fixed_footer = matches!(
                selector,
                "workspace_import_apply" | "workspace_import_close"
            );
            if fixed_footer || (center.y >= viewport.top() && center.y <= viewport.bottom()) {
                return Some(bounds);
            }
        }
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: gpui::point(viewport.left() + gpui::px(4.0), viewport.center().y),
            delta: gpui::ScrollDelta::Pixels(gpui::point(
                gpui::px(0.0),
                gpui::px(if step == 0 { 20_000.0 } else { -120.0 }),
            )),
            ..Default::default()
        });
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
    }
    let candidates = cx.update(|_, app| {
        app.try_global::<ImportFixture>()
            .and_then(|fixture| fixture.0.upgrade())
            .map(|importer| {
                let importer = importer.read(app);
                let scroll = importer.scroll.0.borrow();
                (
                    importer.entries.len(),
                    scroll.base_handle.bounds(),
                    scroll.base_handle.offset(),
                )
            })
    });
    panic!("missing or clipped {selector}: drawer body={viewport:?}, candidates={candidates:?}");
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = if selector == "workspace_import_open" {
        cx.debug_bounds(selector)
    } else {
        reveal(cx, selector)
    }
    .unwrap_or_else(|| panic!("missing or clipped {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn space(root: &Path, name: &str, projects: &[(&str, &str)]) -> Workspace {
    let mut space = Workspace::native(name);
    let projects: Vec<_> = projects
        .iter()
        .map(|(name, directory)| {
            let mut project = WorkspaceProject::existing(root.join(directory));
            project.name = (*name).into();
            project.source = root.join("原项目").join(name);
            project.independent = true;
            project.usage = Some(gitcomet_state::session::WorkspaceProjectUsage::Independent);
            project.branch = Some("stale-hint-must-not-checkout".into());
            project
        })
        .collect();
    space.repositories = projects
        .iter()
        .map(|project| project.workdir.clone())
        .collect();
    space.active_repository = space.repositories.first().cloned();
    space.projects = Some(projects);
    space
}

#[gpui::test]
fn workspace_import_entry_works_without_a_current_workspace(cx: &mut TestAppContext) {
    let (view, cx, store) = root(cx);
    cx.update(|window, app| view.update(app, |root, cx| root.open_workspace_manager(window, cx)));
    pump(&view, cx, |cx| {
        cx.debug_bounds("workspace_import_open").is_some()
    });
    click(cx, "workspace_import_open");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    cx.update(|_, app| assert!(crate::workspaces::workspaces(app).is_empty()));
    assert!(store.snapshot().repos.is_empty());
    store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_import_keeps_groups_missing_project_records_and_ids_without_opening_repositories(
    cx: &mut TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let directory = gitcomet_core::path_utils::canonicalize_or_original(temp.path().to_owned());
    let first = space(
        &directory,
        "日常开发",
        &[("后端", "日常/后端"), ("前端", "日常/前端")],
    );
    let second = space(&directory, "紧急修复", &[("后端", "修复/后端")]);
    let bytes = workspace_manifest::encode_workspaces(&[first.clone(), second.clone()], &directory)
        .unwrap();
    std::fs::write(
        directory.join(workspace_manifest::WORKSPACE_MANIFEST_FILE),
        bytes,
    )
    .unwrap();
    let invalid = directory.join("损坏的空间");
    std::fs::create_dir(&invalid).unwrap();
    std::fs::write(
        invalid.join(workspace_manifest::WORKSPACE_MANIFEST_FILE),
        b"not a manifest",
    )
    .unwrap();
    let (view, cx, store) = root(cx);
    cx.update(|window, app| open_parent(view.downgrade(), directory.clone(), window, app));
    pump(&view, cx, |cx| {
        importer_ready(cx, |importer| {
            importer.operation.is_none() && importer.entries.len() == 2
        })
    });
    assert!(
        reveal(cx, "workspace_import_select_1").is_some(),
        "second scanned workspace must be reachable by scrolling the drawer body"
    );
    assert!(
        reveal(cx, "workspace_import_issues").is_some(),
        "scan diagnostics must be reachable by scrolling"
    );
    click(cx, "workspace_import_select_all");
    click(cx, "workspace_import_apply");
    pump(&view, cx, |cx| {
        cx.update(|_, app| crate::workspaces::workspaces(app).len() == 2)
    });
    cx.update(|_, app| {
        let saved = crate::workspaces::workspaces(app);
        for original in [&first, &second] {
            let imported = saved.iter().find(|space| space.id == original.id).unwrap();
            assert_eq!(
                imported.projects.as_ref().unwrap().len(),
                original.projects.as_ref().unwrap().len()
            );
            assert!(!imported.restore_on_launch);
            for (actual, expected) in imported
                .projects
                .as_ref()
                .unwrap()
                .iter()
                .zip(original.projects.as_ref().unwrap())
            {
                assert_eq!(actual.id, expected.id);
                assert_eq!(actual.workdir, expected.workdir);
                assert_eq!(actual.source, expected.source);
                assert!(actual.uses_independent_copy());
                assert!(!actual.managed);
                assert!(actual.branch.is_none() && actual.head.is_none());
            }
        }
        assert!(view.read(app).workspace_id.is_none());
    });
    assert!(store.snapshot().repos.is_empty());
    pump(&view, cx, |cx| {
        importer_ready(cx, |importer| {
            importer.operation.is_none()
                && importer
                    .entries
                    .iter()
                    .all(|entry| entry.status == Status::Imported)
        })
    });
    assert!(
        reveal(cx, "workspace_import_status_1_imported").is_some(),
        "the imported workspace outcome must remain reachable"
    );
    click(cx, "workspace_import_rescan");
    pump(&view, cx, |cx| {
        importer_ready(cx, |importer| {
            importer.operation.is_none()
                && importer.entries.len() == 2
                && importer
                    .entries
                    .iter()
                    .all(|entry| entry.status == Status::AlreadyImported)
        })
    });
    assert!(reveal(cx, "workspace_import_status_0_already_imported").is_some());
    assert!(reveal(cx, "workspace_import_status_1_already_imported").is_some());
    click(cx, "workspace_import_select_all");
    click(cx, "workspace_import_apply");
    cx.update(|_, app| assert_eq!(crate::workspaces::workspaces(app).len(), 2));
    assert!(store.snapshot().repos.is_empty());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_import_existing_id_is_not_replaced_or_merged_by_shared_source() {
    let temp = tempfile::tempdir().unwrap();
    let original = space(temp.path(), "开发", &[("后端", "开发/后端")]);
    let bytes = workspace_manifest::encode_workspaces(std::slice::from_ref(&original), temp.path())
        .unwrap();
    let candidate = workspace_manifest::decode_manifest(
        &bytes,
        &temp
            .path()
            .join(workspace_manifest::WORKSPACE_MANIFEST_FILE),
    )
    .unwrap()
    .remove(0);
    assert_eq!(
        model::availability(&candidate, &[original]),
        Status::AlreadyImported
    );
}

#[test]
fn workspace_import_same_id_changed_membership_or_paths_is_blocked_but_viewing_state_is_not() {
    let temp = tempfile::tempdir().unwrap();
    let original = space(
        temp.path(),
        "开发",
        &[("后端", "开发/后端"), ("前端", "开发/前端")],
    );
    let bytes = workspace_manifest::encode_workspaces(std::slice::from_ref(&original), temp.path())
        .unwrap();
    let candidate = workspace_manifest::decode_manifest(
        &bytes,
        &temp
            .path()
            .join(workspace_manifest::WORKSPACE_MANIFEST_FILE),
    )
    .unwrap()
    .remove(0);
    for change in 0..5 {
        let mut saved = candidate.workspace.clone();
        let projects = saved.projects.as_mut().unwrap();
        match change {
            0 => projects[0].workdir = temp.path().join("另一目录"),
            1 => projects[0].source = temp.path().join("另一来源"),
            2 => projects[0].usage = Some(gitcomet_state::session::WorkspaceProjectUsage::Original),
            3 => {
                projects.pop();
            }
            _ => projects[0].id = WorkspaceProject::existing(projects[0].workdir.clone()).id,
        }
        assert!(matches!(
            model::availability(&candidate, &[saved]),
            Status::Blocked(_)
        ));
    }
    let mut renamed = candidate.workspace.clone();
    renamed.custom_name = Some("重命名".into());
    renamed.changes_ui.draft = "独立草稿".into();
    renamed.projects.as_mut().unwrap().reverse();
    for project in renamed.projects.as_mut().unwrap() {
        project.name = "显示别名".into();
        project.branch = Some("other-branch".into());
    }
    assert_eq!(
        model::availability(&candidate, &[renamed]),
        Status::AlreadyImported
    );
}
