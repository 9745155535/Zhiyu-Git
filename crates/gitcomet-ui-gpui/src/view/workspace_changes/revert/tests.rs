use super::{RevertReview, WorkspaceChangesView};
use crate::view::workspace_changes::tests::{
    commit_scope::{git, pump_until},
    queued::{Scene, scene},
};
use gitcomet_core::{
    filesystem::{Operation, OperationId, Request},
    workspace_revert::WorkspaceRevertMode,
};
use gpui::WeakEntity;
use std::{
    cell::RefCell,
    sync::{Arc, mpsc},
};

fn open(scene: &Scene, both: bool, cx: &mut gpui::VisualTestContext) -> WeakEntity<RevertReview> {
    open_files(scene, both, false, cx)
}

fn open_files(
    scene: &Scene,
    both: bool,
    all_files: bool,
    cx: &mut gpui::VisualTestContext,
) -> WeakEntity<RevertReview> {
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        scene.tree.update(app, |view, cx| {
            let scope: Vec<_> = view
                .repositories
                .iter()
                .filter(|repo| both || repo.workdir == scene.roots[0])
                .flat_map(|repo| repo.changes.as_ref().unwrap().files.iter()
                    .filter(move |file| all_files || file.path == std::path::Path::new("审批.txt"))
                    .map(move |file| WorkspaceChangesView::key(repo, file)))
                .collect();
            view.navigation.files = (0..view.rows.len()).filter_map(|index| match view.row_key(index) { Some(super::super::navigation::CursorKey::File(key)) if scope.contains(&key.file) => Some(key), _ => None }).collect();
            let index = view.rows.iter().position(|row| matches!(row, super::super::TreeRow::File(repo, _, _, _) if view.repositories[*repo].workdir == scene.roots[0])).unwrap();
            view.open_tree_menu(index, gpui::point(gpui::px(120.0), gpui::px(120.0)), window, cx);
        })
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.simulate_keystrokes("end up enter");
    pump_until(cx, "revert confirmation did not open", |cx| {
        cx.update(|_, app| {
            scene
                .tree
                .read(app)
                .revert_review
                .as_ref()
                .and_then(|review| review.upgrade())
                .is_some()
        })
    });
    let review = cx.update(|_, app| scene.tree.read(app).revert_review.clone().unwrap());
    pump_until(cx, "revert preview did not complete", |cx| {
        review
            .read_with(cx, |review, _| !review.scanning)
            .unwrap_or(false)
    });
    crate::test_support::refresh_and_draw(cx);
    review
}

fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx.debug_bounds(id).unwrap();
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn workspace_revert_success_rejects_reopened_repository_but_accepts_dormant_instance(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = scene.store.snapshot();
    let request = cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            let repo = &view.repositories[0];
            let key = WorkspaceChangesView::key(repo, &repo.changes.as_ref().unwrap().files[0]);
            let plans = view.revert_plans(&[key], cx).unwrap();
            view.capture_writes(plans, cx).remove(0)
        })
    });
    assert!(request.identity_is_live());
    let mut reopened = (*original).clone();
    let repo = reopened
        .repos
        .iter_mut()
        .find(|repo| repo.id == request.plan.repo_id)
        .unwrap();
    *repo = gitcomet_state::model::RepoState::new_opening(repo.id, repo.spec.clone());
    assert_ne!(repo.lifetime(), request.plan.lifetime);
    scene.store.replace_snapshot_for_test(Arc::new(reopened));
    cx.update(|_, app| {
        scene.tree.update(app, |owner, cx| {
            super::execution::present_success(
                owner,
                request.clone(),
                "stale success sentinel".into(),
                cx,
            );
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        assert!(
            !scene
                .root
                .read(app)
                .toast_host
                .read(app)
                .toasts_for_tests(app)
                .iter()
                .any(|(_, message)| message.contains("stale success sentinel"))
        )
    });

    let mut dormant = (*original).clone();
    let repo = dormant
        .repos
        .iter_mut()
        .find(|repo| repo.id == request.plan.repo_id)
        .unwrap();
    repo.open = gitcomet_state::model::Loadable::NotLoaded;
    repo.set_backend_parked_for_test(true);
    scene.store.replace_snapshot_for_test(Arc::new(dormant));
    cx.update(|_, app| {
        scene.tree.update(app, |owner, cx| {
            super::execution::present_success(
                owner,
                request.clone(),
                "dormant success sentinel".into(),
                cx,
            );
        })
    });
    cx.run_until_parked();
    cx.update(|_, app| {
        assert!(
            scene
                .root
                .read(app)
                .toast_host
                .read(app)
                .toasts_for_tests(app)
                .iter()
                .any(|(_, message)| message.contains("dormant success sentinel"))
        )
    });
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_hosted_dialog_keeps_content_input_focus_and_supports_escape(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    let (scene, cx) = scene(cx);
    let input = std::rc::Rc::new(RefCell::new(None));
    let exposed = input.clone();
    cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        window.activate();
        let host = scene
            .root
            .read(app)
            .extension_window
            .as_ref()
            .unwrap()
            .host();
        host.open_dialog(
            "Input focus",
            move |window, app| {
                let input =
                    app.new(|cx| super::components::TextInput::new(Default::default(), window, cx));
                let focus = input.read(app).focus_handle();
                window.focus(&focus, app);
                exposed.replace(Some(input.clone()));
                input.into()
            },
            app,
        )
        .unwrap();
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    cx.update(|window, app| {
        assert!(
            input
                .borrow()
                .as_ref()
                .unwrap()
                .read(app)
                .focus_handle()
                .is_focused(window)
        )
    });
    cx.simulate_keystrokes("a");
    cx.run_until_parked();
    cx.update(|_, app| assert_eq!(input.borrow().as_ref().unwrap().read(app).text(), "a"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, app| assert!(!scene.root.read(app).popover_host.read(app).is_open()));
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_staged_additions_require_explicit_trash_confirmation(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let root = &scene.roots[0];
    std::fs::write(root.join("新增.txt"), "新文件已暂存\n").unwrap();
    git(root, &["add", "新增.txt"]);
    std::fs::write(root.join("新增.txt"), "新文件后续修改\n").unwrap();
    let statuses = scene
        .store
        .workspace_status(&gitcomet_core::services::CancellationToken::new());
    cx.update(|_, app| {
        scene
            .tree
            .update(app, |view, cx| view.receive_status(statuses, cx))
    });
    let review = open_files(&scene, false, true, cx);
    click(cx, "workspace_revert_include_index");
    pump_until(cx, "staged revert preview did not complete", |cx| {
        review
            .read_with(cx, |review, _| !review.scanning)
            .unwrap_or(false)
    });
    review
        .read_with(cx, |review, app| {
            assert_eq!(review.mode, WorkspaceRevertMode::IncludeStaging);
            assert!(!review.ready(app));
            assert!(
                review.previews[0]
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .paths()
                    .iter()
                    .any(|path| path.action
                        == gitcomet_state::store::WorkspaceRevertAction::TrashRequired)
            );
        })
        .unwrap();
    click(cx, "workspace_revert_start");
    assert!(root.join("新增.txt").exists());
    assert_eq!(git(root, &["show", ":审批.txt"]), "已暂存");
    click(cx, "workspace_revert_trash");
    click(cx, "workspace_revert_start");
    pump_until(cx, "staged revert did not finish", |cx| {
        review
            .read_with(cx, |review, _| review.finished)
            .unwrap_or(false)
    });
    assert!(!root.join("新增.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("审批.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(git(root, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        std::fs::read_to_string(scene.roots[1].join("审批.txt")).unwrap(),
        "保留未暂存\n"
    );
    let recovered = scene
        .store
        .filesystem()
        .lock()
        .unwrap()
        .execute(Request::new(Operation::Undo), |_| {});
    assert!(recovered.succeeded(), "{recovered:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("新增.txt")).unwrap(),
        "新文件后续修改\n"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("审批.txt")).unwrap(),
        "保留未暂存\n"
    );
    assert_eq!(git(root, &["diff", "--cached", "--name-only"]), "");
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_refuses_selected_files_with_unsaved_document_edits(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let review = open(&scene, false, cx);
    let index = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    let path = scene.roots[0].join("审批.txt");
    let document = cx.update(|_, app| {
        let documents = scene.root.read(app).ui_model.read(app).documents.clone();
        let repo = scene
            .store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == scene.roots[0])
            .unwrap()
            .id;
        let document = documents.create(
            gitcomet_core::filesystem::DocumentIdentity(path.clone()),
            Some(repo),
        );
        document.seat_text(1, Some(2), app);
        document.retain_text("尚未保存的编辑".into(), 0, 1);
        assert!(documents.dirty_paths(repo).contains(&path));
        document
    });
    click(cx, "workspace_revert_start");
    review
        .read_with(cx, |review, app| {
            assert!(!review.running && !review.finished);
            assert!(!scene.tree.read(app).committing);
        })
        .unwrap();
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        index
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "保留未暂存\n");
    drop(document);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_confirmation_controls_fit_a_small_window_at_chinese_scales(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    cx.simulate_resize(gpui::size(gpui::px(1282.0), gpui::px(799.0)));
    let _review = open(&scene, true, cx);
    for percent in [100, 125, 150] {
        cx.update(|window, app| {
            crate::ui_scale::set_window_percent(
                app,
                window.window_handle().window_id(),
                Some(percent),
            );
            scene.root.update(app, |root, cx| {
                root.set_theme(root.theme, cx);
                root.apply_ui_scale_percent(percent, window, cx);
            });
        });
        crate::test_support::refresh_and_draw(cx);
        for id in [
            "workspace_revert_start",
            "extension_dialog_close",
            "workspace_revert_keep_index",
            "workspace_revert_include_index",
        ] {
            let bounds = cx.debug_bounds(id).unwrap();
            assert!(
                bounds.top() >= gpui::px(0.0) && bounds.bottom() <= gpui::px(799.0),
                "{id} outside window at {percent}%: {bounds:?}"
            );
            assert!(
                bounds.left() >= gpui::px(0.0) && bounds.right() <= gpui::px(1282.0),
                "{id} too wide at {percent}%: {bounds:?}"
            );
        }
    }
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_confirmation_keeps_multi_project_navigation_separate_from_commit_checks(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let indices = scene
        .roots
        .each_ref()
        .map(|root| std::fs::read(root.join(".git/index")).unwrap());
    let review = open(&scene, true, cx);
    review
        .read_with(cx, |review, app| {
            assert_eq!(review.requests.len(), 2);
            assert_eq!(review.mode, WorkspaceRevertMode::KeepStaging);
            assert!(review.ready(app));
            assert!(
                review
                    .previews
                    .iter()
                    .all(|preview| preview.as_ref().unwrap().is_ok())
            );
            assert!(scene.tree.read(app).selected.is_empty());
            let files = &scene.tree.read(app).navigation.files;
            assert_eq!(
                files.len(),
                3,
                "the partial file has both staged and unstaged rows"
            );
            let physical: std::collections::HashSet<_> =
                files.iter().map(|key| &key.file).collect();
            assert_eq!(
                physical.len(),
                2,
                "revert stays scoped to two physical files"
            );
        })
        .unwrap();
    let token = review
        .read_with(cx, |review, _| review.cancellation.clone())
        .unwrap();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    // No redraw: rendering may still retain the old view, but the closed
    // dialog must already have revoked its work before another worker resumes.
    cx.update(|_, app| assert!(!scene.root.read(app).popover_host.read(app).is_open()));
    assert!(token.is_cancelled());
    for (index, root) in scene.roots.iter().enumerate() {
        assert_eq!(
            std::fs::read(root.join(".git/index")).unwrap(),
            indices[index]
        );
        assert_eq!(
            std::fs::read_to_string(root.join("审批.txt")).unwrap(),
            "保留未暂存\n"
        );
    }
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_confirmed_file_restore_keeps_index_and_neighboring_project(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let index = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    let other_index = std::fs::read(scene.roots[1].join(".git/index")).unwrap();
    let head = git(&scene.roots[0], &["rev-parse", "HEAD"]);
    let review = open(&scene, false, cx);
    click(cx, "workspace_revert_start");
    pump_until(cx, "confirmed revert did not finish", |cx| {
        review
            .read_with(cx, |review, _| review.finished)
            .unwrap_or(false)
    });
    assert_eq!(
        std::fs::read_to_string(scene.roots[0].join("审批.txt")).unwrap(),
        "已暂存\n"
    );
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        index
    );
    assert_eq!(
        std::fs::read_to_string(scene.roots[1].join("审批.txt")).unwrap(),
        "保留未暂存\n"
    );
    assert_eq!(
        std::fs::read(scene.roots[1].join(".git/index")).unwrap(),
        other_index
    );
    assert_eq!(git(&scene.roots[0], &["rev-parse", "HEAD"]), head);
    review
        .read_with(cx, |review, app| {
            assert!(
                review.results[0]
                    .as_ref()
                    .unwrap()
                    .contains(crate::i18n::tr("Reverted selected changes."))
            );
            assert!(!scene.tree.read(app).committing);
            assert!(scene.tree.read(app).in_flight.is_empty());
            assert!(
                !scene
                    .tree
                    .read(app)
                    .outcomes
                    .values()
                    .any(|message| message.contains(crate::i18n::tr("Reverted selected changes.")))
            );
            assert!(
                scene
                    .root
                    .read(app)
                    .toast_host
                    .read(app)
                    .toasts_for_tests(app)
                    .iter()
                    .any(
                        |(kind, message)| *kind == crate::view::components::ToastKind::Success
                            && message.contains(crate::i18n::tr("Reverted selected changes."))
                    )
            );
        })
        .unwrap();
    let restored = scene
        .store
        .filesystem()
        .lock()
        .unwrap()
        .execute(Request::new(Operation::Undo), |_| {});
    assert!(restored.succeeded());
    assert_eq!(
        std::fs::read_to_string(scene.roots[0].join("审批.txt")).unwrap(),
        "保留未暂存\n"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_cancelled_ui_job_releases_busy_state_before_a_fresh_review(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let review = open(&scene, true, cx);
    let indices = scene
        .roots
        .each_ref()
        .map(|root| std::fs::read(root.join(".git/index")).unwrap());
    cx.update(|window, app| {
        review
            .update(app, |review, cx| {
                review.start(cx);
                assert!(review.running);
            })
            .unwrap();
        assert!(scene.tree.read(app).committing);
        let host = scene.root.read(app).popover_host.clone();
        host.update(app, |host, cx| {
            host.close_popover_and_restore_focus(window, cx)
        });
    });
    pump_until(cx, "cancelled revert kept the workspace busy", |cx| {
        cx.update(|_, app| {
            let view = scene.tree.read(app);
            !view.committing && !view.scanning && view.in_flight.is_empty()
        })
    });
    for (index, root) in scene.roots.iter().enumerate() {
        assert_eq!(
            std::fs::read(root.join(".git/index")).unwrap(),
            indices[index]
        );
        assert_eq!(
            std::fs::read_to_string(root.join("审批.txt")).unwrap(),
            "保留未暂存\n"
        );
    }
    let fresh = open(&scene, false, cx);
    assert!(
        fresh
            .read_with(cx, |review, app| review.ready(app))
            .unwrap()
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_revert_closing_review_revokes_a_write_already_waiting_for_the_repo(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let review = open(&scene, false, cx);
    let (request, preview, token) = review
        .read_with(cx, |review, _| {
            (
                review.requests[0].clone(),
                review.previews[0]
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unwrap()
                    .clone(),
                review.cancellation.clone(),
            )
        })
        .unwrap();
    let gate = scene
        .store
        .workspace_mutation_gate_for_test(request.plan.repo_id, request.plan.lifetime)
        .unwrap();
    let guard = gate.write().unwrap();
    let owners = Arc::strong_count(&gate);
    let index = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    let worker_request = request.clone();
    let worker_token = token.clone();
    let store = scene.store.clone();
    let (finished, result) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        finished
            .send(worker_request.apply_revert(
                &store,
                &preview,
                false,
                OperationId::allocate(),
                &worker_token,
            ))
            .unwrap()
    });
    pump_until(cx, "revert write did not wait for the repository", |_| {
        Arc::strong_count(&gate) > owners
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, app| assert!(!scene.root.read(app).popover_host.read(app).is_open()));
    assert!(token.is_cancelled());
    drop(guard);
    let received = RefCell::new(None);
    pump_until(cx, "cancelled revert did not finish", |_| {
        match result.try_recv() {
            Ok(value) => {
                received.replace(Some(value));
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(error) => panic!("{error}"),
        }
    });
    worker.join().unwrap();
    let outcome = received.into_inner().unwrap().unwrap();
    assert!(matches!(
        outcome.result.unwrap_err().kind(),
        gitcomet_core::error::ErrorKind::Cancelled
    ));
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        index
    );
    assert_eq!(
        std::fs::read_to_string(scene.roots[0].join("审批.txt")).unwrap(),
        "保留未暂存\n"
    );
    let fresh = open(&scene, false, cx);
    assert!(
        fresh
            .read_with(cx, |review, app| review.ready(app))
            .unwrap()
    );
    scene.store.shutdown_for_test().recv().unwrap();
}
