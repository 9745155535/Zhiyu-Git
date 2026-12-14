//! Toolbar writes remain checkbox-scoped even when navigation or commit mode changes.
use super::commit_scope::{git, pump_until};
use super::{GitCometView, Workspace, WorkspaceChangesView, attach_changes};
use crate::view::workspace_changes::navigation::FileRowKey;
use gitcomet_core::{domain::DiffArea, services::CancellationToken};
use gitcomet_state::{
    model::Loadable,
    msg::Msg,
    store::{AppStore, WorkspaceIndexOperation},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

const FILE: &str = "同名 审批.txt";
struct Fixture {
    _directory: tempfile::TempDir,
    root: Entity<GitCometView>,
    tree: Entity<WorkspaceChangesView>,
    store: AppStore,
    paths: [PathBuf; 2],
    keep: [String; 2],
    heads: [String; 2],
}

fn fixture(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    let directory = tempfile::tempdir().unwrap();
    let paths = ["中文 后端", "中文 前端"].map(|name| {
        let path = directory.path().join(name);
        std::fs::create_dir(&path).unwrap();
        gitcomet_core::path_utils::canonicalize_or_original(path)
    });
    for (i, path) in paths.iter().enumerate() {
        git(path, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(path, &["config", key, value]);
        }
        std::fs::write(path.join(FILE), "base\n").unwrap();
        std::fs::write(path.join("keep.txt"), "base\n").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-qm", "base"]);
        std::fs::write(path.join(FILE), format!("index candidate {i}\n")).unwrap();
        if i == 0 {
            git(path, &["add", "--", FILE]);
            std::fs::write(path.join(FILE), "later worktree\n").unwrap();
        }
        std::fs::write(path.join("keep.txt"), format!("unselected index {i}\n")).unwrap();
        git(path, &["add", "--", "keep.txt"]);
    }
    let keep = paths
        .each_ref()
        .map(|path| git(path, &["ls-files", "--stage", "--", "keep.txt"]));
    let heads = paths
        .each_ref()
        .map(|path| git(path, &["rev-parse", "HEAD"]));
    let workspace = Workspace::native("工具栏操作范围");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|_, app| {
        root.update(app, |root, cx| root.adopt_workspace(workspace, cx));
        assert!(crate::workspaces::register_workspace_projects(
            app,
            id,
            paths
                .iter()
                .cloned()
                .map(gitcomet_state::session::WorkspaceProject::existing)
                .collect()
        ));
    });
    retained.dispatch(Msg::RestoreSession {
        open_repos: paths.to_vec(),
        active_repo: Some(paths[0].clone()),
    });
    pump_until(cx, "toolbar projects did not open", |_| {
        let snapshot = retained.snapshot();
        snapshot.repos.len() == 2
            && paths
                .iter()
                .all(|path| snapshot.repos.iter().any(|repo| repo.spec.workdir == *path))
            && snapshot.repos.iter().any(|repo| {
                repo.spec.workdir == paths[0] && matches!(repo.open, Loadable::Ready(()))
            })
    });
    let status = retained.workspace_status(&CancellationToken::new());
    assert_eq!(status.len(), 2);
    for path in &paths {
        let repo = status.iter().find(|repo| repo.workdir == *path).unwrap();
        assert!(
            repo.changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .any(|file| file.path == Path::new(FILE))
        );
    }
    assert!(
        retained.snapshot().repos.iter().any(|repo| {
            repo.spec.workdir == paths[1] && matches!(repo.open, Loadable::NotLoaded)
        }),
        "scanning the second project must not activate it"
    );
    let tree = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.apply_state_snapshot(retained.snapshot(), cx);
            root.repositories.manager.open = false;
        });
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| view.receive_status(status, cx));
        tree
    });
    cx.simulate_resize(gpui::size(gpui::px(2200.0), gpui::px(1400.0)));
    (
        Fixture {
            _directory: directory,
            root,
            tree,
            store: retained,
            paths,
            keep,
            heads,
        },
        cx,
    )
}

fn select(scene: &Fixture, owners: &[usize], cx: &mut VisualTestContext) {
    let status = scene.store.workspace_status(&CancellationToken::new());
    cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.receive_status(status, cx);
            view.selected = view
                .repositories
                .iter()
                .filter(|repo| owners.iter().any(|i| scene.paths[*i] == repo.workdir))
                .flat_map(|repo| {
                    repo.changes
                        .as_ref()
                        .unwrap()
                        .files
                        .iter()
                        .filter(|file| file.path == Path::new(FILE))
                        .map(|file| WorkspaceChangesView::key(repo, file))
                })
                .collect();
            cx.notify();
        })
    });
    crate::test_support::refresh_and_draw(cx);
}

fn availability(scene: &Fixture, expected: [bool; 2], cx: &mut VisualTestContext) {
    cx.update(|_, app| {
        let view = scene.tree.read(app);
        let scope: Vec<_> = view.selected.iter().cloned().collect();
        for (operation, expected) in [
            WorkspaceIndexOperation::Stage,
            WorkspaceIndexOperation::Unstage,
        ]
        .into_iter()
        .zip(expected)
        {
            assert_eq!(
                view.checked_index_available(&scope, operation),
                expected,
                "{operation:?}"
            );
        }
    });
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

fn wait(scene: &Fixture, cx: &mut VisualTestContext, ready: impl Fn() -> bool) {
    pump_until(cx, "toolbar index write did not finish", |cx| {
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
            && ready()
    });
}

fn assert_preserved(scene: &Fixture) {
    for (i, path) in scene.paths.iter().enumerate() {
        assert_eq!(
            git(path, &["ls-files", "--stage", "--", "keep.txt"]),
            scene.keep[i]
        );
        assert_eq!(git(path, &["rev-parse", "HEAD"]), scene.heads[i]);
    }
    assert_eq!(
        std::fs::read_to_string(scene.paths[0].join(FILE)).unwrap(),
        "later worktree\n"
    );
    assert_eq!(
        std::fs::read_to_string(scene.paths[1].join(FILE)).unwrap(),
        "index candidate 1\n"
    );
}

#[gpui::test]
fn checked_toolbar_respects_single_sided_partial_and_cross_project_index_scope(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = fixture(cx);
    select(&scene, &[1], cx);
    availability(&scene, [true, false], cx);
    let before = scene
        .paths
        .each_ref()
        .map(|path| std::fs::read(path.join(".git/index")).unwrap());
    click(cx, "workspace_toolbar_unstage");
    for (path, bytes) in scene.paths.iter().zip(&before) {
        assert_eq!(&std::fs::read(path.join(".git/index")).unwrap(), bytes);
    }
    click(cx, "workspace_toolbar_stage");
    wait(&scene, cx, || {
        git(&scene.paths[1], &["show", &format!(":{FILE}")]) == "index candidate 1"
    });
    assert_eq!(
        std::fs::read(scene.paths[0].join(".git/index")).unwrap(),
        before[0]
    );
    availability(&scene, [false, true], cx);
    let staged_only = std::fs::read(scene.paths[1].join(".git/index")).unwrap();
    click(cx, "workspace_toolbar_stage");
    assert_eq!(
        std::fs::read(scene.paths[1].join(".git/index")).unwrap(),
        staged_only
    );

    select(&scene, &[0], cx);
    availability(&scene, [true, true], cx);
    click(cx, "workspace_toolbar_stage");
    wait(&scene, cx, || {
        git(&scene.paths[0], &["show", &format!(":{FILE}")]) == "later worktree"
    });
    assert_eq!(
        std::fs::read(scene.paths[1].join(".git/index")).unwrap(),
        staged_only
    );
    availability(&scene, [false, true], cx);
    click(cx, "workspace_toolbar_unstage");
    wait(&scene, cx, || {
        git(&scene.paths[0], &["show", &format!(":{FILE}")]) == "base"
    });
    availability(&scene, [true, false], cx);

    // Both projects have the same relative name; only the first has unstaged work.
    select(&scene, &[0, 1], cx);
    cx.update(|_, app| {
        let view = scene.tree.read(app);
        let plans = view.index_plans(
            &view.selected.iter().cloned().collect::<Vec<_>>(),
            WorkspaceIndexOperation::Stage,
        );
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].workdir, scene.paths[0]);
        assert_eq!(plans[0].selection.paths, [PathBuf::from(FILE)]);
    });
    click(cx, "workspace_toolbar_stage");
    wait(&scene, cx, || {
        git(&scene.paths[0], &["show", &format!(":{FILE}")]) == "later worktree"
    });
    assert_eq!(
        std::fs::read(scene.paths[1].join(".git/index")).unwrap(),
        staged_only
    );
    assert_preserved(&scene);
}

#[gpui::test]
fn staged_mode_cannot_reuse_old_checked_targets_or_fall_back_to_highlighted_files(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = fixture(cx);
    select(&scene, &[0], cx);
    let (checked, highlighted) = cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            let repo = view
                .repositories
                .iter()
                .find(|repo| repo.workdir == scene.paths[1])
                .unwrap();
            let file = repo
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .find(|file| file.path == Path::new(FILE))
                .unwrap();
            let highlighted = FileRowKey {
                file: WorkspaceChangesView::key(repo, file),
                area: DiffArea::Unstaged,
            };
            view.navigation.files.insert(highlighted.clone());
            let checked = view.selected.clone();
            view.set_commit_mode(true, cx);
            (checked, highlighted)
        })
    });
    availability(&scene, [false, false], cx);
    let before = scene
        .paths
        .each_ref()
        .map(|path| std::fs::read(path.join(".git/index")).unwrap());
    for selector in [
        "workspace_toolbar_stage",
        "workspace_toolbar_unstage",
        "workspace_toolbar_revert",
    ] {
        click(cx, selector);
        cx.update(|_, app| {
            let view = scene.tree.read(app);
            assert!(!view.committing);
            assert_eq!(view.selected, checked);
            assert_eq!(view.navigation.files.len(), 1);
            assert!(view.navigation.files.contains(&highlighted));
            assert!(!scene.root.read(app).popover_host.read(app).is_open());
        });
        for (path, bytes) in scene.paths.iter().zip(&before) {
            assert_eq!(&std::fs::read(path.join(".git/index")).unwrap(), bytes);
        }
    }
    cx.update(|_, app| {
        scene
            .tree
            .update(app, |view, cx| view.set_commit_mode(false, cx))
    });
    availability(&scene, [true, true], cx);
    assert_preserved(&scene);
}

#[gpui::test]
fn checked_partial_file_explains_and_commits_worktree_without_consuming_other_index_entries(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = fixture(cx);
    select(&scene, &[0], cx);
    let other_index = std::fs::read(scene.paths[1].join(".git/index")).unwrap();
    cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.message
                .update(cx, |input, cx| input.set_text("完整文件提交", cx));
            assert!(view.commit_scope_summary().contains(&crate::i18n::format!(
                "1 files include unstaged changes",
                "1 项包含未暂存更改"
            )));
            assert!(
                view.commit_action_hint(cx)
                    .contains(&crate::i18n::format!("unstaged", "未暂存"))
            );
        });
    });
    click(cx, "workspace_commit");
    wait(&scene, cx, || {
        git(&scene.paths[0], &["rev-parse", "HEAD"]) != scene.heads[0]
    });
    assert_eq!(
        git(&scene.paths[0], &["show", &format!("HEAD:{FILE}")]),
        "later worktree"
    );
    assert_eq!(git(&scene.paths[0], &["diff", "HEAD", "--", FILE]), "");
    assert_eq!(
        git(&scene.paths[0], &["ls-files", "--stage", "--", "keep.txt"]),
        scene.keep[0]
    );
    assert_eq!(git(&scene.paths[0], &["show", "HEAD:keep.txt"]), "base");
    assert_eq!(git(&scene.paths[1], &["rev-parse", "HEAD"]), scene.heads[1]);
    assert_eq!(
        std::fs::read(scene.paths[1].join(".git/index")).unwrap(),
        other_index
    );
    cx.update(|_, app| {
        assert_eq!(
            scene.tree.read(app).message.read(app).text(),
            "完整文件提交"
        )
    });
}

#[gpui::test]
fn blocked_commit_explains_missing_message_and_targets_without_writing_or_losing_draft(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = fixture(cx);
    let indexes = scene
        .paths
        .each_ref()
        .map(|path| std::fs::read(path.join(".git/index")).unwrap());
    let expected = cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.selected.clear();
            view.message.update(cx, |input, cx| input.set_text("", cx));
            let reason = view.commit_action_hint(cx);
            view.submit(false, cx);
            reason
        })
    });
    cx.update(|_, app| {
        assert!(
            scene
                .root
                .read(app)
                .toast_host
                .read(app)
                .toasts_for_tests(app)
                .iter()
                .any(|(_, message)| message == &expected)
        )
    });
    let expected = cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.message
                .update(cx, |input, cx| input.set_text("仍保留的草稿", cx));
            let reason = view.commit_action_hint(cx);
            view.submit(false, cx);
            assert!(!view.committing);
            assert!(view.selected.is_empty());
            reason
        })
    });
    cx.update(|_, app| {
        assert_eq!(
            scene.tree.read(app).message.read(app).text(),
            "仍保留的草稿"
        );
        assert!(
            scene
                .root
                .read(app)
                .toast_host
                .read(app)
                .toasts_for_tests(app)
                .iter()
                .any(|(_, message)| message == &expected)
        );
    });
    for (path, index) in scene.paths.iter().zip(indexes) {
        assert_eq!(std::fs::read(path.join(".git/index")).unwrap(), index);
    }
    assert_preserved(&scene);
}
