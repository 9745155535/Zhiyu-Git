use super::super::write_scope::WorkspaceWrite;
use super::{
    commit_scope::{git, pump_until},
    *,
};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{model::Loadable, msg::Msg, store::WorkspaceIndexOperation};
use std::{cell::RefCell, sync::mpsc};

#[derive(Clone, Copy, Debug)]
enum Write {
    Stage,
    Unstage,
    Selected,
    Staged,
}

pub(in crate::view::workspace_changes) struct Scene {
    _temp: tempfile::TempDir,
    pub(in crate::view::workspace_changes) roots: [PathBuf; 2],
    pub(in crate::view::workspace_changes) root: Entity<GitCometView>,
    pub(in crate::view::workspace_changes) tree: Entity<WorkspaceChangesView>,
    pub(in crate::view::workspace_changes) store: AppStore,
    pub(in crate::view::workspace_changes) workspace: gitcomet_state::session::WorkspaceId,
}

pub(in crate::view::workspace_changes) fn scene(
    cx: &mut gpui::TestAppContext,
) -> (Scene, &mut gpui::VisualTestContext) {
    let temp = tempfile::tempdir().unwrap();
    let roots = [
        temp.path().join("排队项目 中文"),
        temp.path().join("相邻项目 中文"),
    ]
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
        std::fs::write(path.join("审批.txt"), "base\n").unwrap();
        git(path, &["add", "."]);
        git(path, &["commit", "-qm", "base"]);
    }
    std::fs::write(roots[0].join("审批.txt"), "已暂存\n").unwrap();
    git(&roots[0], &["add", "."]);
    for path in &roots {
        std::fs::write(path.join("审批.txt"), "保留未暂存\n").unwrap();
    }
    let workspace = Workspace::native("排队保护");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let for_view = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(for_view, events, None, window, cx));
    cx.update(|_, app| root.update(app, |root, cx| root.adopt_workspace(workspace, cx)));
    cx.run_until_parked();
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
    pump_until(cx, "queued projects did not open", |_| {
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
        tree.update(app, |view, cx| {
            view.receive_status(status, cx);
            view.message
                .update(cx, |input, cx| input.set_text("排队提交", cx));
        });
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

fn start(scene: &Scene, kind: Write, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            let repo = view
                .repositories
                .iter()
                .find(|repo| repo.workdir == scene.roots[0])
                .unwrap();
            let file = repo
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .find(|file| file.path == std::path::Path::new("审批.txt"))
                .unwrap();
            let key = WorkspaceChangesView::key(repo, file);
            match kind {
                Write::Stage | Write::Unstage => {
                    let operation = if matches!(kind, Write::Stage) {
                        WorkspaceIndexOperation::Stage
                    } else {
                        WorkspaceIndexOperation::Unstage
                    };
                    let mut plans = view.index_plans(&[key], operation);
                    view.bind_submission_projects(&mut plans, cx);
                    view.update_index(plans, operation, cx);
                }
                Write::Selected | Write::Staged => {
                    view.selected.clear();
                    view.selected.insert(key);
                    view.ui_state.commit_staged = matches!(kind, Write::Staged);
                    view.submit(false, cx);
                }
            }
            assert!(view.committing, "{kind:?} did not schedule");
        })
    });
}

fn capture(scene: &Scene, kind: Write, cx: &mut gpui::VisualTestContext) -> Arc<WorkspaceWrite> {
    cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            let repo = view
                .repositories
                .iter()
                .find(|repo| repo.workdir == scene.roots[0])
                .unwrap();
            let file = repo
                .changes
                .as_ref()
                .unwrap()
                .files
                .iter()
                .find(|file| file.path == std::path::Path::new("审批.txt"))
                .unwrap();
            let key = WorkspaceChangesView::key(repo, file);
            let mut plans = match kind {
                Write::Stage | Write::Unstage => view.index_plans(
                    &[key],
                    if matches!(kind, Write::Stage) {
                        WorkspaceIndexOperation::Stage
                    } else {
                        WorkspaceIndexOperation::Unstage
                    },
                ),
                Write::Selected | Write::Staged => {
                    view.selected.clear();
                    view.selected.insert(key);
                    view.ui_state.commit_staged = matches!(kind, Write::Staged);
                    view.submissions()
                }
            };
            view.bind_submission_projects(&mut plans, cx);
            let mut requests = view.capture_writes(plans, cx);
            assert_eq!(requests.len(), 1);
            requests.remove(0)
        })
    })
}

fn execute(
    request: &WorkspaceWrite,
    store: &AppStore,
    kind: Write,
) -> gitcomet_core::services::Result<()> {
    match kind {
        Write::Stage => request.update_index(store, WorkspaceIndexOperation::Stage),
        Write::Unstage => request.update_index(store, WorkspaceIndexOperation::Unstage),
        Write::Selected | Write::Staged => request.commit(store, "排队提交").map(|_| ()),
    }
}

fn run(cx: &mut gpui::TestAppContext, kind: Write) {
    let (scene, cx) = scene(cx);
    let status = scene.store.workspace_status(&CancellationToken::new());
    let repo = status
        .iter()
        .find(|repo| repo.workdir == scene.roots[0])
        .unwrap();
    let indices = scene
        .roots
        .each_ref()
        .map(|root| std::fs::read(root.join(".git/index")).unwrap());
    let heads = scene
        .roots
        .each_ref()
        .map(|root| git(root, &["rev-parse", "HEAD"]));
    let request = capture(&scene, kind, cx);
    assert!(request.is_live());
    let gate = scene
        .store
        .workspace_mutation_gate_for_test(repo.repo_id, repo.lifetime)
        .unwrap();
    let guard = gate.write().unwrap();
    let owners = Arc::strong_count(&gate);
    let operation = Arc::clone(&request);
    let store = scene.store.clone();
    let (finished, result) = mpsc::channel();
    // Use the same immutable request as the product, on a real worker: the
    // deterministic GPUI scheduler runs synchronous background polls inline.
    let worker = std::thread::spawn(move || {
        finished.send(execute(&operation, &store, kind)).unwrap();
    });
    pump_until(cx, "workspace write never waited on the held gate", |_| {
        Arc::strong_count(&gate) > owners
    });
    cx.update(|_, app| {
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
        // The repository lifetime is unchanged: this exercises catalog revocation,
        // rather than an incidental repository close or HEAD change.
        assert!(
            scene
                .store
                .snapshot()
                .repos
                .iter()
                .any(|live| live.id == repo.repo_id && live.lifetime() == repo.lifetime)
        );
    });
    assert!(!request.is_live());
    drop(guard);
    let received = RefCell::new(None);
    pump_until(
        cx,
        "revoked workspace write did not finish",
        |_| match result.try_recv() {
            Ok(value) => {
                received.replace(Some(value));
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(error) => panic!("{kind:?}: {error}"),
        },
    );
    worker.join().unwrap();
    let error = received.into_inner().unwrap().unwrap_err();
    assert!(
        matches!(error.kind(), gitcomet_core::error::ErrorKind::Cancelled),
        "{kind:?}: {error}"
    );
    for (index, root) in scene.roots.iter().enumerate() {
        assert_eq!(
            std::fs::read(root.join(".git/index")).unwrap(),
            indices[index],
            "{kind:?}"
        );
        assert_eq!(git(root, &["rev-parse", "HEAD"]), heads[index]);
        assert_eq!(
            std::fs::read_to_string(root.join("审批.txt")).unwrap(),
            "保留未暂存\n"
        );
    }
    cx.update(|_, app| {
        assert!(
            scene.tree.read(app).failed.is_empty(),
            "old failures must not become retries for the replacement"
        );
        assert!(scene.root.read(app).workspace_id == Some(scene.workspace));
    });
    let scan = scene.store.workspace_status(&CancellationToken::new());
    cx.update(|_, app| {
        scene
            .tree
            .update(app, |view, cx| view.receive_status(scan, cx))
    });
    // A new user request for the replacement is still usable.
    start(&scene, kind, cx);
    pump_until(cx, "fresh workspace write did not finish", |cx| {
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
    });
    match kind {
        Write::Stage => assert_eq!(git(&scene.roots[0], &["show", ":审批.txt"]), "保留未暂存"),
        Write::Unstage => assert_eq!(git(&scene.roots[0], &["show", ":审批.txt"]), "base"),
        Write::Selected => assert_eq!(
            git(&scene.roots[0], &["show", "HEAD:审批.txt"]),
            "保留未暂存"
        ),
        Write::Staged => assert_eq!(git(&scene.roots[0], &["show", "HEAD:审批.txt"]), "已暂存"),
    }
    assert_eq!(
        std::fs::read(scene.roots[1].join(".git/index")).unwrap(),
        indices[1]
    );
    assert_eq!(git(&scene.roots[1], &["rev-parse", "HEAD"]), heads[1]);
    scene.store.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn workspace_gate_queued_stage_cannot_transfer_to_a_readded_project(cx: &mut gpui::TestAppContext) {
    run(cx, Write::Stage);
}
#[gpui::test]
fn workspace_gate_queued_unstage_cannot_transfer_to_a_readded_project(
    cx: &mut gpui::TestAppContext,
) {
    run(cx, Write::Unstage);
}
#[gpui::test]
fn workspace_gate_queued_selected_commit_cannot_transfer_to_a_readded_project(
    cx: &mut gpui::TestAppContext,
) {
    run(cx, Write::Selected);
}
#[gpui::test]
fn workspace_gate_queued_staged_commit_cannot_transfer_to_a_readded_project(
    cx: &mut gpui::TestAppContext,
) {
    run(cx, Write::Staged);
}

#[gpui::test]
fn workspace_cancelled_commit_does_not_leave_waiting_or_retry_state_on_the_replacement(
    cx: &mut gpui::TestAppContext,
) {
    let (scene, cx) = scene(cx);
    let head = git(&scene.roots[0], &["rev-parse", "HEAD"]);
    let index = std::fs::read(scene.roots[0].join(".git/index")).unwrap();
    let repo_id = cx.update(|_, app| {
        scene.tree.update(app, |view, cx| {
            view.ui_state.commit_staged = true;
            view.submit(false, cx);
            assert!(view.committing);
            assert!(view.in_flight.contains(&scene.roots[0]));
            let repo_id = view
                .repositories
                .iter()
                .find(|repo| repo.workdir == scene.roots[0])
                .unwrap()
                .repo_id;
            crate::workspaces::remove_workspace_project(cx, scene.workspace, &scene.roots[0]);
            crate::workspaces::register_workspace_projects(
                cx,
                scene.workspace,
                vec![super::prepared_project(scene.roots[0].clone())],
            );
            repo_id
        })
    });
    pump_until(cx, "cancelled UI commit did not settle", |cx| {
        cx.update(|_, app| !scene.tree.read(app).committing && !scene.tree.read(app).scanning)
    });
    assert_eq!(git(&scene.roots[0], &["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read(scene.roots[0].join(".git/index")).unwrap(),
        index
    );
    cx.update(|_, app| {
        let view = scene.tree.read(app);
        assert!(!view.failed.contains_key(&repo_id));
        assert!(!view.outcomes.contains_key(&repo_id));
    });
    scene.store.shutdown_for_test().recv().unwrap();
}
