//! Real checkouts exercise the same delayed completion boundary as the manager worker.
use super::*;
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    model::Loadable,
    msg::Msg,
    session::Workspace,
    store::{AppStore, workspace_projects::WorkspaceProjectRequest},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct Scene {
    _directory: tempfile::TempDir,
    source: PathBuf,
    other: PathBuf,
    receipts: PathBuf,
    first: WorkspaceId,
    second: WorkspaceId,
    root: Entity<GitCometView>,
    manager: Entity<WorkspaceManagerView>,
    store: AppStore,
    source_index: Vec<u8>,
}

fn git(path: &Path, args: &[&str]) -> String {
    String::from_utf8(crate::test_support::git(path, args))
        .unwrap()
        .trim()
        .to_owned()
}

fn wait(
    cx: &mut VisualTestContext,
    store: &AppStore,
    description: &str,
    mut ready: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(cx) {
        cx.run_until_parked();
        if Instant::now() >= deadline {
            let snapshot = store.snapshot();
            let repositories: Vec<_> = snapshot.repos.iter().map(|repo| format!(
                "id={:?} lifetime={} path={:?} open={:?} branch={:?} head={:?} branches={:?} error={:?}",
                repo.id, repo.lifetime(), repo.spec.workdir, repo.open, repo.head_branch,
                repo.head_commit_id(), repo.branches, repo.feedback.last_error
            )).collect();
            panic!(
                "{description}; runtime={:?}; active={:?}; repos={repositories:?}",
                snapshot.git_runtime, snapshot.active_repo
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn scene(cx: &mut TestAppContext) -> (Scene, &mut VisualTestContext) {
    let directory = tempfile::tempdir().unwrap();
    let paths = ["中文 原项目", "另一个 项目"].map(|name| {
        let path = directory.path().join(name);
        std::fs::create_dir(&path).unwrap();
        let path = gitcomet_core::path_utils::canonicalize_or_original(path);
        git(&path, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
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
        path
    });
    let [source, other] = paths;
    std::fs::write(source.join("说明.txt"), "source staged\n").unwrap();
    git(&source, &["add", "--", "说明.txt"]);
    std::fs::write(source.join("说明.txt"), "source working\n").unwrap();
    std::fs::write(source.join("未跟踪.txt"), "kept\n").unwrap();
    let source_index = std::fs::read(source.join(".git/index")).unwrap();
    let mut first = Workspace::new(vec![source.clone(), other.clone()]);
    first.enable_project_catalog();
    first.active_repository = Some(source.clone());
    let mut second = Workspace::new(vec![other.clone()]);
    second.enable_project_catalog();
    second.active_repository = Some(other.clone());
    let first_id = first.id;
    let second_id = second.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![first.clone(), second]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|_, app| root.update(app, |root, cx| root.adopt_workspace(first, cx)));
    retained.dispatch(Msg::RestoreSession {
        open_repos: vec![source.clone(), other.clone()],
        active_repo: Some(source.clone()),
    });
    wait(cx, &retained, "active original did not open", |_| {
        let snapshot = retained.snapshot();
        snapshot.repos.len() == 2
            && snapshot.repos.iter().any(|repo| {
                repo.spec.workdir == source
                    && snapshot.active_repo == Some(repo.id)
                    && matches!(repo.open, Loadable::Ready(()))
                    && matches!(&repo.head_branch, Loadable::Ready(branch) if branch == "dev")
                    && repo.head_commit_id().is_some()
            })
    });
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.apply_state_snapshot(retained.snapshot(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    let receipts = directory.path().join("副本存储");
    (
        Scene {
            _directory: directory,
            source,
            other,
            receipts,
            first: first_id,
            second: second_id,
            root,
            manager,
            store: retained,
            source_index,
        },
        cx,
    )
}

fn original(scene: &Scene, cx: &mut VisualTestContext) -> WorkspaceProject {
    cx.update(|_, app| {
        crate::workspaces::workspace(app, scene.first)
            .unwrap()
            .projects
            .unwrap()
            .into_iter()
            .find(|project| project.workdir == scene.source)
            .unwrap()
    })
}

fn capture(
    scene: &Scene,
    original: &WorkspaceProject,
    cx: &mut VisualTestContext,
) -> Option<PreparedProjectNavigation> {
    cx.update(|_, app| {
        PreparedProjectNavigation::capture(scene.root.read(app), scene.first, original, app)
    })
}

fn prepare(scene: &Scene, replaces: Option<&WorkspaceProject>) -> WorkspaceProject {
    scene
        .store
        .prepare_saved_workspace_project_at(
            scene.first,
            &WorkspaceProjectRequest {
                source: scene.source.clone(),
                name: "后台结果".into(),
                branch: None,
                create_branch: false,
            },
            &scene.receipts,
            None,
            &CancellationToken::new(),
            replaces,
        )
        .unwrap()
}

fn finish(
    scene: &Scene,
    project: &WorkspaceProject,
    original: Option<&WorkspaceProject>,
    intent: Option<PreparedProjectNavigation>,
    cx: &mut VisualTestContext,
) {
    cx.update(|_, app| {
        assert!(crate::workspaces::register_prepared_workspace_project(
            app,
            scene.first,
            project.clone(),
            original
        ));
        scene.manager.update(app, |manager, cx| {
            manager.finish_prepared_project(scene.first, project.clone(), original, intent, cx)
        });
    });
    cx.run_until_parked();
}

fn select_other(scene: &Scene, cx: &mut VisualTestContext) {
    let repo = scene
        .store
        .snapshot()
        .repos
        .iter()
        .find(|repo| repo.spec.workdir == scene.other)
        .unwrap()
        .id;
    scene.store.dispatch(Msg::SetActiveRepo { repo_id: repo });
    wait(cx, &scene.store, "other project did not activate", |_| {
        let snapshot = scene.store.snapshot();
        snapshot.active_repo == Some(repo)
            && snapshot
                .repos
                .iter()
                .any(|entry| entry.id == repo && matches!(entry.open, Loadable::Ready(())))
    });
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.apply_state_snapshot(scene.store.snapshot(), cx)
        })
    });
}

fn active_path(scene: &Scene) -> Option<PathBuf> {
    let snapshot = scene.store.snapshot();
    snapshot
        .active_repo
        .and_then(|id| snapshot.repos.iter().find(|repo| repo.id == id))
        .map(|repo| repo.spec.workdir.clone())
}

fn assert_source_kept(scene: &Scene) {
    assert_eq!(
        std::fs::read(scene.source.join(".git/index")).unwrap(),
        scene.source_index
    );
    assert_eq!(
        std::fs::read_to_string(scene.source.join("说明.txt")).unwrap(),
        "source working\n"
    );
    assert_eq!(
        std::fs::read_to_string(scene.source.join("未跟踪.txt")).unwrap(),
        "kept\n"
    );
}

#[gpui::test]
fn prepared_copy_keeps_a_later_selected_project_and_explicit_open_rechecks_membership(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let original = original(&scene, cx);
    let intent = capture(&scene, &original, cx);
    let prepared = prepare(&scene, Some(&original));
    select_other(&scene, cx);
    finish(&scene, &prepared, Some(&original), intent, cx);
    assert_eq!(active_path(&scene), Some(scene.other.clone()));
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, scene.first)
                .unwrap()
                .active_repository,
            Some(scene.other.clone())
        )
    });
    assert_source_kept(&scene);
    let target = cx.update(|_, app| {
        PreparedProjectOpenTarget::capture(scene.root.read(app), scene.first, &prepared, app)
            .unwrap()
    });
    cx.update(|_, app| {
        scene
            .root
            .update(app, |root, cx| assert!(target.open(root, cx)))
    });
    wait(
        cx,
        &scene.store,
        "explicit result open did not activate the copy",
        |_| active_path(&scene) == Some(prepared.workdir.clone()),
    );
    let target = cx.update(|_, app| {
        PreparedProjectOpenTarget::capture(scene.root.read(app), scene.first, &prepared, app)
            .unwrap()
    });
    let repository = scene
        .store
        .snapshot()
        .repos
        .iter()
        .find(|repo| repo.spec.workdir == prepared.workdir)
        .unwrap()
        .id;
    scene.store.dispatch(Msg::CloseRepo {
        repo_id: repository,
    });
    wait(cx, &scene.store, "result repository did not close", |_| {
        scene
            .store
            .snapshot()
            .repos
            .iter()
            .all(|repo| repo.id != repository)
    });
    scene
        .store
        .dispatch(Msg::OpenRepo(prepared.workdir.clone()));
    wait(
        cx,
        &scene.store,
        "same result directory did not reopen",
        |_| {
            scene.store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == prepared.workdir
                    && repo.id != repository
                    && matches!(repo.open, Loadable::Ready(()))
            })
        },
    );
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.apply_state_snapshot(scene.store.snapshot(), cx);
            assert!(
                !target.open(root, cx),
                "an old result action must not acquire a reopened repository"
            );
        })
    });
    let target = cx.update(|_, app| {
        PreparedProjectOpenTarget::capture(scene.root.read(app), scene.first, &prepared, app)
            .unwrap()
    });
    cx.update(|_, app| {
        assert!(crate::workspaces::remove_workspace_project(
            app,
            scene.first,
            &prepared.workdir
        ));
        let mut replacement = prepared.clone();
        replacement.id = WorkspaceProject::existing(prepared.workdir.clone()).id;
        assert!(crate::workspaces::register_workspace_projects(
            app,
            scene.first,
            vec![replacement]
        ));
        scene
            .root
            .update(app, |root, cx| assert!(!target.open(root, cx)));
    });
    assert_source_kept(&scene);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn active_original_migration_retargets_only_its_unchanged_repository(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    let original = original(&scene, cx);
    let intent = capture(&scene, &original, cx);
    let prepared = prepare(&scene, Some(&original));
    finish(&scene, &prepared, Some(&original), intent, cx);
    wait(
        cx,
        &scene.store,
        "active original was not retargeted to its copy",
        |_| active_path(&scene) == Some(prepared.workdir.clone()),
    );
    assert!(
        scene
            .store
            .snapshot()
            .repos
            .iter()
            .all(|repo| repo.spec.workdir != original.workdir)
    );
    cx.update(|_, app| {
        let saved = crate::workspaces::workspace(app, scene.first).unwrap();
        assert_eq!(saved.active_repository, Some(prepared.workdir.clone()));
        assert!(
            saved
                .projects
                .unwrap()
                .iter()
                .any(|project| project.id == original.id && project.workdir == prepared.workdir)
        );
    });
    assert_eq!(git(&prepared.workdir, &["status", "--porcelain"]), "");
    assert_source_kept(&scene);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn background_add_and_cross_workspace_copy_completion_only_register_results(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = scene(cx);
    select_other(&scene, cx);
    let addition = prepare(&scene, None);
    finish(&scene, &addition, None, None, cx);
    assert_eq!(active_path(&scene), Some(scene.other.clone()));
    let original = original(&scene, cx);
    let intent = capture(&scene, &original, cx);
    let prepared = prepare(&scene, Some(&original));
    cx.update(|_, app| {
        let second = crate::workspaces::workspace(app, scene.second).unwrap();
        scene
            .root
            .update(app, |root, cx| root.adopt_workspace(second, cx));
    });
    select_other(&scene, cx);
    finish(&scene, &prepared, Some(&original), intent, cx);
    cx.update(|_, app| {
        assert_eq!(scene.root.read(app).workspace_id, Some(scene.second));
        assert!(
            crate::workspaces::workspace(app, scene.first)
                .unwrap()
                .projects
                .unwrap()
                .iter()
                .any(|project| same_project(project, &prepared))
        );
        assert!(
            PreparedProjectOpenTarget::capture(scene.root.read(app), scene.first, &prepared, app)
                .is_none()
        );
    });
    assert_eq!(active_path(&scene), Some(scene.other.clone()));
    assert_source_kept(&scene);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn changed_active_branch_is_not_closed_or_retargeted_by_an_earlier_copy(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    let before = original(&scene, cx);
    let intent = capture(&scene, &before, cx);
    let prepared = prepare(&scene, Some(&before));
    let repository = scene.store.snapshot().active_repo.unwrap();
    git(&scene.source, &["checkout", "-q", "feature/审批"]);
    scene.store.dispatch(Msg::ReloadRepo {
        repo_id: repository,
    });
    wait(cx, &scene.store, "changed branch did not load", |_| {
        scene.store.snapshot().repos.iter().any(|repo| {
            repo.id == repository
                && matches!(&repo.head_branch, Loadable::Ready(branch) if branch == "feature/审批")
        })
    });
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.apply_state_snapshot(scene.store.snapshot(), cx)
        })
    });
    let current = original(&scene, cx);
    finish(&scene, &prepared, Some(&current), intent, cx);
    assert_eq!(active_path(&scene), Some(scene.source.clone()));
    assert!(
        scene
            .store
            .snapshot()
            .repos
            .iter()
            .any(|repo| repo.id == repository)
    );
    assert_eq!(
        git(&scene.source, &["branch", "--show-current"]),
        "feature/审批"
    );
    assert_eq!(git(&scene.source, &["show", ":说明.txt"]), "source staged");
    assert_eq!(
        std::fs::read_to_string(scene.source.join("说明.txt")).unwrap(),
        "source working\n"
    );
    assert_eq!(git(&prepared.workdir, &["branch", "--show-current"]), "dev");
    cx.update(|_, app| {
        assert!(
            crate::workspaces::workspace(app, scene.first)
                .unwrap()
                .projects
                .unwrap()
                .iter()
                .any(|project| same_project(project, &prepared))
        )
    });
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn newer_commit_on_the_same_branch_keeps_the_current_original_selected(cx: &mut TestAppContext) {
    let (scene, cx) = scene(cx);
    let before = original(&scene, cx);
    let intent = capture(&scene, &before, cx);
    let starting_head = git(&scene.source, &["rev-parse", "HEAD"]);
    assert_eq!(
        intent.as_ref().unwrap().head.as_ref().unwrap().as_ref(),
        starting_head
    );
    let prepared = prepare(&scene, Some(&before));
    git(&scene.source, &["commit", "-qm", "source advanced on dev"]);
    let next_head = git(&scene.source, &["rev-parse", "HEAD"]);
    let index = git(&scene.source, &["ls-files", "--stage"]);
    assert_ne!(next_head, starting_head);
    let repository = scene.store.snapshot().active_repo.unwrap();
    scene.store.dispatch(Msg::ReloadRepo {
        repo_id: repository,
    });
    wait(cx, &scene.store, "new source commit did not load", |_| {
        scene.store.snapshot().repos.iter().any(|repo| {
            repo.id == repository
                && repo
                    .head_commit_id()
                    .is_some_and(|head| head.as_ref() == next_head)
        })
    });
    cx.update(|_, app| {
        scene.root.update(app, |root, cx| {
            root.apply_state_snapshot(scene.store.snapshot(), cx)
        })
    });
    let current = original(&scene, cx);
    finish(&scene, &prepared, Some(&current), intent, cx);
    assert_eq!(active_path(&scene), Some(scene.source.clone()));
    assert_eq!(git(&scene.source, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&scene.source, &["rev-parse", "HEAD"]), next_head);
    assert_eq!(git(&scene.source, &["ls-files", "--stage"]), index);
    assert_eq!(
        git(&prepared.workdir, &["rev-parse", "HEAD"]),
        starting_head
    );
    assert_eq!(
        std::fs::read_to_string(scene.source.join("说明.txt")).unwrap(),
        "source working\n"
    );
    assert_eq!(
        std::fs::read_to_string(scene.source.join("未跟踪.txt")).unwrap(),
        "kept\n"
    );
    scene.store.shutdown_for_test().recv().unwrap();
}
