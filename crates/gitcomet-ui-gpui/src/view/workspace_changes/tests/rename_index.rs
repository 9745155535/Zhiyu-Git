use super::commit_scope::{git, pump_until};
use super::{GitCometView, Workspace, WorkspaceChangesView, attach_changes};
use crate::view::workspace_changes::TreeRow;
use gitcomet_core::{
    domain::{DiffArea, FileStatusKind},
    services::CancellationToken,
};
use gitcomet_state::{
    model::Loadable,
    msg::Msg,
    session::WorkspaceProject,
    store::{AppStore, WorkspaceIndexOperation},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{path::PathBuf, sync::Arc};

const OLD: &str = "原名称.txt";
const NEW: &str = "新名称.txt";

struct Fixture {
    _directory: tempfile::TempDir,
    _root: Entity<GitCometView>,
    tree: Entity<WorkspaceChangesView>,
    store: AppStore,
    path: PathBuf,
    content: String,
    keep_entry: String,
    head: String,
}

fn fixture(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("中文 重命名项目");
    std::fs::create_dir(&path).unwrap();
    let path = gitcomet_core::path_utils::canonicalize_or_original(path);
    git(&path, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.quotePath", "false"),
        ("diff.renames", "true"),
        ("status.renames", "true"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&path, &["config", key, value]);
    }
    let base = (1..=30)
        .map(|line| format!("base line {line}\n"))
        .collect::<String>();
    std::fs::write(path.join(OLD), &base).unwrap();
    std::fs::write(path.join("keep.txt"), "keep base\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "base"]);
    let head = git(&path, &["rev-parse", "HEAD"]);
    git(&path, &["mv", "--", OLD, NEW]);
    let content = format!("{base}后来工作区的修改\n");
    std::fs::write(path.join(NEW), &content).unwrap();
    std::fs::write(path.join("keep.txt"), "unselected staged content\n").unwrap();
    git(&path, &["add", "--", "keep.txt"]);
    let keep_entry = git(&path, &["ls-files", "--stage", "--", "keep.txt"]);
    let workspace = Workspace::native("区域重命名暂存");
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
            vec![WorkspaceProject::existing(path.clone())]
        ));
    });
    retained.dispatch(Msg::RestoreSession {
        open_repos: vec![path.clone()],
        active_repo: Some(path.clone()),
    });
    pump_until(cx, "rename repository did not open", |_| {
        retained
            .snapshot()
            .repos
            .iter()
            .any(|repo| matches!(repo.open, Loadable::Ready(())))
    });
    let status = retained.workspace_status(&CancellationToken::new());
    let file = status[0]
        .changes
        .as_ref()
        .unwrap()
        .files
        .iter()
        .find(|file| file.path == std::path::Path::new(NEW))
        .unwrap();
    assert_eq!(file.staged_kind, Some(FileStatusKind::Renamed));
    assert_eq!(file.unstaged_kind, Some(FileStatusKind::Modified));
    assert_eq!(file.old_path.as_deref(), Some(std::path::Path::new(OLD)));
    let tree = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.apply_state_snapshot(retained.snapshot(), cx);
            root.repositories.manager.open = false;
        });
        let tree = attach_changes(&root, window, app);
        tree.update(app, |view, cx| view.receive_status(status, cx));
        tree
    });
    (
        Fixture {
            _directory: directory,
            _root: root,
            tree,
            store: retained,
            path,
            content,
            keep_entry,
            head,
        },
        cx,
    )
}

fn run(scene: &Fixture, operation: WorkspaceIndexOperation, cx: &mut VisualTestContext) {
    let status = scene.store.workspace_status(&CancellationToken::new());
    let area = match operation {
        WorkspaceIndexOperation::Stage => DiffArea::Unstaged,
        WorkspaceIndexOperation::Unstage => DiffArea::Staged,
    };
    cx.update(|_, app| scene.tree.update(app, |view, cx| {
        view.receive_status(status, cx);
        let row = view.rows.iter().position(|row| matches!(row, TreeRow::File(repo, file, _, scope)
            if *scope == area && view.repositories[*repo].changes.as_ref().unwrap().files[*file].path == std::path::Path::new(NEW))).unwrap();
        let scope = view.row_index_scope(row, operation);
        let mut plans = view.index_plans(&scope, operation);
        assert_eq!(plans.len(), 1);
        let mut expected = match operation { WorkspaceIndexOperation::Stage => vec![PathBuf::from(NEW)], WorkspaceIndexOperation::Unstage => vec![PathBuf::from(OLD), PathBuf::from(NEW)] };
        expected.sort();
        assert_eq!(plans[0].selection.paths, expected);
        assert!(!plans[0].selection.paths.contains(&PathBuf::from("keep.txt")));
        view.bind_submission_projects(&mut plans, cx);
        view.update_index(plans, operation, cx);
    }));
    pump_until(cx, "rename index operation did not finish", |cx| {
        cx.update(|_, app| {
            let view = scene.tree.read(app);
            !view.committing && !view.scanning
        }) && match operation {
            WorkspaceIndexOperation::Stage => {
                git(&scene.path, &["show", &format!(":{NEW}")]) == scene.content.trim()
            }
            WorkspaceIndexOperation::Unstage => {
                git(&scene.path, &["diff", "--cached", "--name-only"]) == "keep.txt"
            }
        }
    });
    cx.update(|_, app| {
        assert!(
            scene
                .tree
                .read(app)
                .outcomes
                .values()
                .all(|message| !message.starts_with(crate::i18n::tr("Failed")))
        )
    });
    assert_eq!(
        git(&scene.path, &["ls-files", "--stage", "--", "keep.txt"]),
        scene.keep_entry
    );
    assert_eq!(
        git(&scene.path, &["show", ":keep.txt"]),
        "unselected staged content"
    );
    assert_eq!(
        std::fs::read_to_string(scene.path.join(NEW)).unwrap(),
        scene.content
    );
    assert!(
        !scene.path.join(OLD).exists(),
        "index operations keep working files"
    );
    assert_eq!(git(&scene.path, &["rev-parse", "HEAD"]), scene.head);
    assert_eq!(git(&scene.path, &["branch", "--show-current"]), "dev");
}

#[gpui::test]
fn staging_a_worktree_edit_after_staged_rename_keeps_other_index_entries_and_unstages_the_pair(
    cx: &mut TestAppContext,
) {
    let (scene, cx) = fixture(cx);
    run(&scene, WorkspaceIndexOperation::Stage, cx);
    assert_eq!(
        git(&scene.path, &["show", &format!(":{NEW}")]),
        scene.content.trim()
    );
    assert!(
        git(
            &scene.path,
            &["diff", "--cached", "--name-status", "--find-renames"]
        )
        .contains(OLD)
    );
    run(&scene, WorkspaceIndexOperation::Unstage, cx);
    assert_eq!(
        git(&scene.path, &["diff", "--cached", "--name-only"]),
        "keep.txt"
    );
    assert!(!git(&scene.path, &["ls-files", "--", OLD]).is_empty());
    assert!(git(&scene.path, &["ls-files", "--", NEW]).is_empty());
    scene.store.shutdown_for_test().recv().unwrap();
}
