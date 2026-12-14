use super::*;

pub(super) fn branch_row(
    scene: &Scene,
    cx: &mut gpui::VisualTestContext,
    expected: crate::view::branch_sidebar::BranchMenuTarget,
) -> (&'static str, gpui::Bounds<gpui::Pixels>) {
    let pane = cx.update(|_, app| scene.root.read(app).sidebar_pane.clone());
    let ix = cx.update(|_, app| {
        pane.update(app, |pane, cx| {
            assert!(pane.is_workspace_project_mode());
            pane.set_collapsed_keys_for_test(&[]);
            let rows = pane.branch_sidebar_presentation_cached().unwrap();
            let ix = rows
                .rows
                .iter()
                .position(|row| {
                    matches!(
                        row,
                        crate::view::branch_sidebar::BranchSidebarRow::Branch { target, .. }
                            if *target == expected
                    )
                })
                .expect("the local branch must be listed");
            cx.notify();
            ix
        })
    });
    crate::test_support::refresh_and_draw(cx);
    let badge = format!("branch_worktree_badge_{ix}").leak();
    assert!(
        cx.debug_bounds(badge).is_none(),
        "workspace rows hide associated directories"
    );
    // Sticky copies share the row's group selector; this descendant identifies
    // only the natural tree hit target and bubbles clicks to that same row.
    let row = format!("sidebar_branch_icon_Tree_{ix}").leak();
    let bounds = cx
        .debug_bounds(row)
        .expect("local branch row must be visible");
    (row, bounds)
}

fn double_click_local_branch(scene: &Scene, cx: &mut gpui::VisualTestContext, name: &str) {
    double_click_branch(
        scene,
        cx,
        crate::view::branch_sidebar::BranchMenuTarget::local(name),
    );
}

fn double_click_branch(
    scene: &Scene,
    cx: &mut gpui::VisualTestContext,
    target: crate::view::branch_sidebar::BranchMenuTarget,
) {
    let expected = target.clone();
    let (row, bounds) = branch_row(scene, cx, target);
    let pane = cx.update(|_, app| scene.root.read(app).sidebar_pane.clone());
    let scroll = cx.update(|_, app| pane.read(app).list_scroll_for_test());
    let viewport = scroll.bounds();
    // A natural row can be inside the viewport yet covered by bottom-stuck
    // section headers. Center it as the single-click navigation fixture does.
    let offset = scroll.offset();
    let next = (offset.y + viewport.center().y - bounds.center().y)
        .clamp(-scroll.max_offset().y, gpui::px(0.0));
    scroll.set_offset(gpui::point(offset.x, next));
    cx.update(|_, app| pane.update(app, |_, cx| cx.notify()));
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(row)
        .expect("branch must remain drawn after scrolling");
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::default());
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(row)
        .expect("the natural tree target remains drawn");
    assert!(
        viewport.contains(&bounds.center()),
        "activate the visible branch row"
    );
    let count = cx.update(|_, app| {
        pane.update(app, |pane, _| {
            pane.branch_sidebar_presentation_cached()
                .unwrap()
                .rows
                .len()
        })
    });
    for ix in 0..count {
        let selector = format!("sidebar_sticky_header_{ix}").leak();
        assert!(
            !cx.debug_bounds(selector)
                .is_some_and(|overlay| overlay.contains(&bounds.center())),
            "the branch hit target is covered by {selector}"
        );
    }
    for selector in ["sidebar_more_pins_top", "sidebar_more_pins_bottom"] {
        assert!(
            !cx.debug_bounds(selector)
                .is_some_and(|overlay| overlay.contains(&bounds.center())),
            "the branch hit target is covered by {selector}"
        );
    }
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    crate::test_support::refresh_and_draw(cx);
    cx.update(|_, app| {
        assert_eq!(
            pane.read(app)
                .selected_branch()
                .map(|selection| selection.target.clone()),
            Some(expected)
        )
    });
    assert_eq!(cx.debug_bounds(row), Some(bounds));
    cx.simulate_event(gpui::MouseDownEvent {
        position: bounds.center(),
        button: gpui::MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_event(gpui::MouseUpEvent {
        position: bounds.center(),
        button: gpui::MouseButton::Left,
        click_count: 2,
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn workspace_branch_double_click_guards_dirty_and_pending_editor_buffers(
    cx: &mut gpui::TestAppContext,
) {
    use crate::view::{branch_sidebar::BranchMenuTarget, documents::buffers::BufferSave};
    use gitcomet_core::filesystem::{DocumentIdentity, OperationId};
    let (scene, cx) = scene(cx);
    let before = reviewed_files(&scene);
    let repo_id = scene.store.snapshot().active_repo.unwrap();
    let document = cx.update(|_, app| {
        let owner = scene.root.read(app).ui_model.read(app).documents.clone();
        let document = owner.create(DocumentIdentity(scene.path.join("保留.txt")), Some(repo_id));
        document.seat_text(10, None, app);
        document.edit(20, None, app);
        document.retain_text("unsaved editor text".into(), 3, 20);
        document
    });
    for target in [
        BranchMenuTarget::local("功能/排班"),
        BranchMenuTarget::remote("origin", "审批"),
    ] {
        double_click_branch(&scene, cx, target);
        publish(&scene.root, cx);
        assert_eq!(reviewed_files(&scene), before);
        cx.update(|_, app| {
            let view = scene.root.read(app);
            assert!(!view.popover_host.read(app).is_open());
            assert!(document.read().dirty());
            assert!(
                crate::view::test_support::entry_warnings_for_test(view, app)
                    .iter()
                    .any(|message| message
                        == crate::i18n::tr(
                            "Save project editor changes before changing branches."
                        ))
            );
        });
    }
    cx.update(|_, app| {
        document.edit(10, None, app);
        assert!(!document.read().dirty());
        assert!(document.begin_save(
            BufferSave::new(OperationId(8101), scene.path.join("保留.txt"), 10),
            "pending save".into(),
            app,
        ));
    });
    double_click_local_branch(&scene, cx, "功能/排班");
    publish(&scene.root, cx);
    assert_eq!(reviewed_files(&scene), before);
    cx.update(|_, app| {
        let view = scene.root.read(app);
        assert!(!view.project_branch_edits_ready(repo_id, app));
        assert!(document.read().saving().is_some());
        assert!(document.finish_save(OperationId(8101), Ok(None), app));
    });
    // The same real row remains usable once edits and the pending write are settled.
    double_click_local_branch(&scene, cx, "功能/排班");
    pump(
        cx,
        &scene.root,
        "a clean editor should allow branch checkout",
        |cx| {
            publish(&scene.root, cx);
            matches!(&scene.store.snapshot().repos[0].head_branch, Loadable::Ready(name) if name == "功能/排班")
        },
    );
    let after = reviewed_files(&scene);
    assert_eq!((after.1, after.2), (before.1, before.2));
    assert_eq!(
        git(&scene.path, &["symbolic-ref", "--short", "HEAD"]),
        "功能/排班"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_remote_branch_double_click_keeps_guards_through_the_checkout_prompt(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let before = reviewed_files(&scene);
    double_click_branch(
        &scene,
        cx,
        crate::view::branch_sidebar::BranchMenuTarget::remote("origin", "审批"),
    );
    assert!(cx.debug_bounds("checkout_remote_branch_go").is_some());
    let document = cx.update(|_, app| {
        let owner = scene.root.read(app).ui_model.read(app).documents.clone();
        let document = owner.create(
            gitcomet_core::filesystem::DocumentIdentity(scene.path.join("保留.txt")),
            scene.store.snapshot().active_repo,
        );
        document.seat_text(10, None, app);
        document.edit(20, None, app);
        document.retain_text("edit made after opening the prompt".into(), 0, 20);
        document
    });
    click(cx, "checkout_remote_branch_go");
    publish(&scene.root, cx);
    assert_eq!(reviewed_files(&scene), before);
    cx.update(|_, app| {
        assert!(document.read().dirty());
        assert!(!scene.root.read(app).popover_host.read(app).is_open());
        document.edit(10, None, app);
    });
    double_click_branch(
        &scene,
        cx,
        crate::view::branch_sidebar::BranchMenuTarget::remote("origin", "审批"),
    );
    assert!(cx.debug_bounds("checkout_remote_branch_go").is_some());
    cx.update(|_, app| {
        assert!(crate::workspaces::remove_workspace_project(
            app,
            scene.spaces[0].id,
            &scene.path
        ));
    });
    cx.run_until_parked();
    publish(&scene.root, cx);
    assert!(cx.debug_bounds("checkout_remote_branch_go").is_none());
    assert_eq!(reviewed_files(&scene), before);
    assert!(!git(&scene.path, &["for-each-ref", "refs/heads/审批"]).contains("refs/heads/审批"));
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_branch_activation_identity_rejects_reopened_repository_and_other_space(
    cx: &mut gpui::TestAppContext,
) {
    use crate::view::workspace_branches::SidebarCheckoutTarget;
    let (scene, cx) = scene(cx);
    let before = reviewed_files(&scene);
    let target = cx.update(|window, app| {
        let snapshot = scene.store.snapshot();
        let repo = &snapshot.repos[0];
        let target = SidebarCheckoutTarget::capture(repo, window.window_handle().window_id(), app);
        assert!(target.is_current(app, &snapshot));
        let mut reopened =
            gitcomet_state::model::RepoState::new_opening(repo.id, repo.spec.clone());
        reopened.open = Loadable::Ready(());
        let mut state = snapshot.as_ref().clone();
        state.repos[0] = reopened;
        assert!(
            !target.is_current(app, &state),
            "same ID and directory with a new lifetime is stale"
        );
        target
    });
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.adopt_workspace(scene.spaces[1].clone(), cx)
        })
    });
    publish(&scene.root, cx);
    cx.update(|window, app| {
        let host = scene.root.read(app).popover_host.clone();
        host.update(app, |host, cx| {
            host.activate_sidebar_checkout(
                target,
                crate::view::branch_sidebar::BranchMenuTarget::local("功能/排班"),
                window,
                cx,
            )
        });
    });
    publish(&scene.root, cx);
    assert_eq!(reviewed_files(&scene), before);
    assert_eq!(
        git(&scene.path, &["symbolic-ref", "--short", "HEAD"]),
        "dev"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_branch_double_click_stays_in_the_project_and_preserves_other_directories(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let linked = tempfile::tempdir().unwrap();
    let linked_path = gitcomet_core::path_utils::canonicalize_or_original(linked.path().to_owned());
    git(
        &scene.path,
        &[
            "worktree",
            "add",
            "-q",
            linked_path.to_str().unwrap(),
            "功能/审批",
        ],
    );
    std::fs::write(linked_path.join("关联.txt"), "other staged\n").unwrap();
    git(&linked_path, &["add", "."]);
    std::fs::write(linked_path.join("关联.txt"), "other unstaged\n").unwrap();
    let linked_index = PathBuf::from(git(&linked_path, &["rev-parse", "--git-path", "index"]));
    let linked_before = (
        git(&linked_path, &["rev-parse", "HEAD"]),
        std::fs::read(&linked_index).unwrap(),
        std::fs::read(linked_path.join("关联.txt")).unwrap(),
    );
    let source_before = reviewed_files(&scene);
    let refs_before = git(&scene.path, &["show-ref"]);
    let repo_id = scene.store.snapshot().active_repo.unwrap();
    scene.store.dispatch(Msg::LoadWorktrees { repo_id });
    pump(
        cx,
        &scene.root,
        "the occupied directory was not loaded",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0]
                .worktrees
                .ready()
                .is_some_and(|trees| {
                    trees
                        .iter()
                        .any(|tree| tree.branch.as_deref() == Some("功能/审批"))
                })
        },
    );

    double_click_local_branch(&scene, cx, "功能/审批");
    pump(
        cx,
        &scene.root,
        "occupied branch double click did not report its refusal",
        |cx| {
            publish(&scene.root, cx);
            scene.store.snapshot().repos[0]
                .feedback
                .last_error
                .as_ref()
                .is_some_and(|error| error.contains("功能/审批"))
        },
    );
    assert_eq!(reviewed_files(&scene), source_before);
    assert_eq!(
        git(&scene.path, &["symbolic-ref", "--short", "HEAD"]),
        "dev"
    );
    cx.simulate_keystrokes("escape");
    publish(&scene.root, cx);

    double_click_local_branch(&scene, cx, "功能/排班");
    pump(
        cx,
        &scene.root,
        "an available local branch did not switch",
        |cx| {
            publish(&scene.root, cx);
            matches!(&scene.store.snapshot().repos[0].head_branch, Loadable::Ready(name) if name == "功能/排班")
        },
    );
    let source_after = reviewed_files(&scene);
    assert_eq!(
        (source_after.1, source_after.2),
        (source_before.1, source_before.2)
    );
    assert_eq!(
        git(&scene.path, &["symbolic-ref", "--short", "HEAD"]),
        "功能/排班"
    );
    assert_eq!(git(&scene.path, &["show-ref"]), refs_before);
    assert_eq!(
        git(&linked_path, &["symbolic-ref", "--short", "HEAD"]),
        "功能/审批"
    );
    assert_eq!(
        (
            git(&linked_path, &["rev-parse", "HEAD"]),
            std::fs::read(linked_index).unwrap(),
            std::fs::read(linked_path.join("关联.txt")).unwrap(),
        ),
        linked_before
    );
    let snapshot = scene.store.snapshot();
    assert_eq!(
        snapshot.repos.len(),
        1,
        "no other repository tab may be added"
    );
    assert_eq!(snapshot.active_repo, Some(repo_id));
    assert_eq!(snapshot.repos[0].spec.workdir, scene.path);
    cx.update(|_, app| {
        for space in &scene.spaces {
            let saved = crate::workspaces::workspace(app, space.id).unwrap();
            assert_eq!(saved.repositories, space.repositories);
            assert_eq!(
                saved.projects.as_ref().unwrap()[0].id,
                space.projects.as_ref().unwrap()[0].id
            );
        }
    });
    scene.store.shutdown_for_test().recv().unwrap();
}
