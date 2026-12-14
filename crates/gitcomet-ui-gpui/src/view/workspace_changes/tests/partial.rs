use super::{
    commit_scope::{git, pump_until},
    *,
};
use crate::view::panes::diff::DiffRenderer;
use gitcomet_core::{
    diff_engine::DiffEngine,
    domain::{DiffArea, DiffLineKind},
    services::CancellationToken,
};
use gitcomet_state::{model::Loadable, msg::Msg};

struct Scene {
    _temp: tempfile::TempDir,
    roots: [PathBuf; 2],
    root: Entity<GitCometView>,
    tree: Entity<WorkspaceChangesView>,
    store: AppStore,
    workspace: gitcomet_state::session::WorkspaceId,
}

fn publish(scene: &Scene, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, app| {
        scene.root.update(app, |root, cx| {
            crate::view::test_support::pump_store_events(root, window, cx);
        })
    });
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(16));
    crate::test_support::refresh_and_draw(cx);
}

fn scene(cx: &mut gpui::TestAppContext) -> (Scene, &mut gpui::VisualTestContext) {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("后端 中文"), temp.path().join("前端 中文")]
        .map(gitcomet_core::path_utils::canonicalize_or_original);
    for path in &roots {
        std::fs::create_dir(path).unwrap();
        git(path, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(path, &["config", key, value]);
        }
        let base = format!(
            "fn demo() {{\n{}}}\n",
            (1..=22)
                .map(|i| format!("    let n{i} = {i};\n"))
                .collect::<String>()
        );
        std::fs::write(path.join("审批.rs"), &base).unwrap();
        std::fs::write(path.join("keep.txt"), "base\n").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-qm", "base"]);
        std::fs::write(
            path.join("审批.rs"),
            base.replace(
                "    let n2 = 2;\n",
                "    let n2 = 2;\n    let 新增甲 = 100;\n",
            )
            .replace(
                "    let n20 = 20;\n",
                "    let n20 = 20;\n    let 新增乙 = 200;\n",
            ),
        )
        .unwrap();
        std::fs::write(path.join("keep.txt"), "keep staged\n").unwrap();
        git(path, &["add", "keep.txt"]);
    }
    let workspace = Workspace::native("部分暂存");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let for_view = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(for_view, events, None, window, cx));
    cx.update(|_, app| root.update(app, |view, cx| view.adopt_workspace(workspace, cx)));
    cx.run_until_parked();
    cx.simulate_resize(gpui::size(gpui::px(1600.0), gpui::px(1200.0)));
    cx.update(|_, app| {
        crate::workspaces::register_workspace_projects(
            app,
            id,
            roots.iter().cloned().map(super::prepared_project).collect(),
        );
    });
    store.dispatch(Msg::RestoreSession {
        open_repos: roots.to_vec(),
        active_repo: Some(roots[0].clone()),
    });
    pump_until(cx, "partial fixture did not open", |_| {
        store.snapshot().repos.len() == 2
            && store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == roots[0] && matches!(repo.open, Loadable::Ready(()))
            })
    });
    let status = store.workspace_status(&CancellationToken::new());
    let tree = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.apply_state_snapshot(store.snapshot(), cx);
            root.repositories.manager.open = false;
        });
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| view.receive_status(status, cx));
        tree
    });
    (
        Scene {
            _temp: temp,
            roots,
            root,
            tree,
            store,
            workspace: id,
        },
        cx,
    )
}

fn open(
    scene: &Scene,
    cx: &mut gpui::VisualTestContext,
    area: DiffArea,
    engine: DiffEngine,
) -> (gitcomet_extension_api::DiffPane, Entity<DiffRenderer>) {
    open_at(scene, cx, 0, area, engine)
}

fn open_at(
    scene: &Scene,
    cx: &mut gpui::VisualTestContext,
    project: usize,
    area: DiffArea,
    engine: DiffEngine,
) -> (gitcomet_extension_api::DiffPane, Entity<DiffRenderer>) {
    let status = scene.store.workspace_status(&CancellationToken::new());
    cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.receive_status(status, cx);
            let owner = view
                .repositories
                .iter()
                .position(|repo| repo.workdir == scene.roots[project])
                .unwrap();
            let file = view.repositories[owner]
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .position(|file| file.path == std::path::Path::new("审批.rs"))
                .unwrap();
            view.open_file_area(owner, file, area, cx);
        })
    });
    let pane = cx.update(|_, app| {
        scene
            .root
            .read(app)
            .repositories
            .changes
            .preview
            .as_ref()
            .unwrap()
            .pane
            .clone()
            .unwrap()
    });
    cx.update(|_, app| {
        pane.set_engine_override(Some(engine), app);
        pane.set_layout(gitcomet_extension_api::DiffLayout::Inline, app);
    });
    pump_until(cx, "workspace partial pane did not load", |cx| {
        publish(scene, cx);
        cx.update(|_, app| !pane.is_loading(app))
    });
    let renderer = cx.update(|window, app| {
        pane.view()
            .downcast::<crate::view::hosted::diff_pane::DiffPaneView>()
            .unwrap_or_else(|_| panic!("hosted diff"))
            .update(app, |pane, cx| pane.renderer_for_test(window, cx))
    });
    pump_until(cx, "workspace partial rows did not load", |cx| {
        publish(scene, cx);
        cx.update(|_, app| {
            renderer.read(app).diff_visible_len() > 0
                && renderer.read(app).diff_stage_gutter_area() == Some(area)
        })
    });
    (pane, renderer)
}

fn first_add(renderer: &DiffRenderer) -> usize {
    if renderer.structural_diff_active() {
        (0..renderer.diff_visible_len())
            .find(|visible| {
                renderer
                    .diff_mapped_ix_for_visible_ix(*visible)
                    .and_then(|row| renderer.file_diff_inline_row(row))
                    .is_some_and(|row| row.new_line == Some(4))
            })
            .expect("first structural addition")
    } else {
        let source = (0..renderer.patch_diff_row_len())
            .find(|row| {
                renderer.patch_diff_row(*row).is_some_and(|row| {
                    row.kind == DiffLineKind::Add && row.text.as_ref().contains("新增甲")
                })
            })
            .expect("first added patch line");
        (0..renderer.diff_visible_len())
            .find(|visible| {
                renderer
                    .diff_src_ixs_for_visible_ix(*visible)
                    .contains(&source)
            })
            .expect("visible addition")
    }
}

fn run_partial_roundtrip(cx: &mut gpui::TestAppContext, engine: DiffEngine) {
    let (scene, cx) = scene(cx);
    let other_index = std::fs::read(scene.roots[1].join(".git/index")).unwrap();
    let working = std::fs::read(scene.roots[0].join("审批.rs")).unwrap();
    let (_pane, renderer) = open(&scene, cx, DiffArea::Unstaged, engine);
    cx.update(|_, app| {
        renderer.update(app, |pane, cx| {
            assert_eq!(
                pane.structural_diff_active(),
                engine == DiffEngine::Difftastic
            );
            assert!(!pane.store.policy.allow_edit);
            // Direct dispatch must not bypass the owner, even through a
            // retained copy of the pane's store from an older menu.
            let repo_id = pane.store.binding.unwrap().repo_id;
            pane.store.dispatch(Msg::StageHunk {repo_id, patch: b"diff --git a/keep.txt b/keep.txt\n--- a/keep.txt\n+++ b/keep.txt\n@@ -1 +1 @@\n-keep staged\n+must not apply\n".to_vec().into()});
            let row = first_add(pane);
            pane.stage_or_unstage_diff_line(row, DiffLineKind::Add, cx);
        })
    });
    pump_until(cx, "partial workspace stage did not finish", |cx| {
        publish(&scene, cx);
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
            && git(&scene.roots[0], &["show", ":审批.rs"]).contains("新增甲")
    });
    let index = git(&scene.roots[0], &["show", ":审批.rs"]);
    assert!(!index.contains("新增乙"));
    let (_staged, renderer) = open(&scene, cx, DiffArea::Staged, engine);
    cx.update(|_, app| {
        renderer.update(app, |pane, cx| {
            let row = first_add(pane);
            pane.stage_or_unstage_diff_line(row, DiffLineKind::Add, cx);
        })
    });
    pump_until(cx, "partial workspace unstage did not finish", |cx| {
        publish(&scene, cx);
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
            && git(&scene.roots[0], &["show", ":审批.rs"])
                == git(&scene.roots[0], &["show", "HEAD:审批.rs"])
    });
    assert_eq!(
        std::fs::read(scene.roots[0].join("审批.rs")).unwrap(),
        working
    );
    assert_eq!(git(&scene.roots[0], &["show", ":keep.txt"]), "keep staged");
    assert_eq!(
        std::fs::read(scene.roots[1].join(".git/index")).unwrap(),
        other_index
    );
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_line_engine_partially_stages_and_unstages_without_affecting_other_hunks(
    cx: &mut gpui::TestAppContext,
) {
    run_partial_roundtrip(cx, DiffEngine::LineByLine);
}

#[gpui::test]
fn workspace_structural_engine_partially_stages_and_unstages_without_affecting_other_hunks(
    cx: &mut gpui::TestAppContext,
) {
    run_partial_roundtrip(cx, DiffEngine::Difftastic);
}

#[gpui::test]
fn workspace_partial_stage_in_an_inactive_project_does_not_activate_or_modify_its_neighbor(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let active = scene.store.snapshot().active_repo;
    let untouched = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    let working = std::fs::read(scene.roots[1].join("审批.rs")).unwrap();
    let (_pane, renderer) = open_at(&scene, cx, 1, DiffArea::Unstaged, DiffEngine::LineByLine);
    cx.update(|_, app| {
        renderer.update(app, |pane, cx| {
            let row = first_add(pane);
            pane.stage_or_unstage_diff_line(row, DiffLineKind::Add, cx);
        })
    });
    pump_until(cx, "inactive project did not partially stage", |cx| {
        publish(&scene, cx);
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
            && git(&scene.roots[1], &["show", ":审批.rs"]).contains("新增甲")
    });
    assert_eq!(scene.store.snapshot().active_repo, active);
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        untouched
    );
    assert_eq!(
        std::fs::read(scene.roots[1].join("审批.rs")).unwrap(),
        working
    );
    assert!(!git(&scene.roots[1], &["show", ":审批.rs"]).contains("新增乙"));
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_old_partial_handler_cannot_write_after_project_replacement(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let (_pane, renderer) = open(&scene, cx, DiffArea::Unstaged, DiffEngine::LineByLine);
    let before = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    cx.update(|_, app| {
        let (handler, change) = {
            let pane = renderer.read(app);
            let row = first_add(pane);
            let binding = pane.store.binding.unwrap();
            let live = scene.store.snapshot();
            let session = &live
                .repos
                .iter()
                .find(|repo| repo.id == binding.repo_id)
                .unwrap()
                .diff_sessions[&binding.view];
            let patch = pane
                .diff_stage_gutter_patch(row, DiffLineKind::Add)
                .unwrap();
            let change = gitcomet_state::store::WorkspaceDiffChange {
                repo_id: binding.repo_id,
                lifetime: binding.lifetime,
                view: binding.view,
                file_rev: session.diff_file_rev,
                generation: session.generation,
                target: session.target.clone(),
                patch: gitcomet_state::store::WorkspaceDiffPatch::Unified {
                    bytes: patch.as_bytes().into(),
                    reverse: false,
                },
            };
            (
                pane.hosted_decor
                    .as_ref()
                    .unwrap()
                    .options
                    .on_index_change
                    .clone()
                    .unwrap(),
                change,
            )
        };
        assert!(crate::workspaces::remove_workspace_project(
            app,
            scene.workspace,
            &scene.roots[0]
        ));
        crate::workspaces::register_workspace_projects(
            app,
            scene.workspace,
            vec![super::prepared_project(scene.roots[0].clone())],
        );
        handler(change, app);
        assert!(!scene.tree.read(app).committing);
    });
    cx.run_until_parked();
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        before
    );
    scene.store.shutdown_for_test().recv().unwrap();
}
