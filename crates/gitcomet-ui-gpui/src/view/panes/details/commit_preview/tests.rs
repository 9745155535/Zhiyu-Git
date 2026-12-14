use super::*;
use crate::view::test_support::{TestBackend, push_test_state};
use gitcomet_core::{domain::RepoSpec, services::GitBackend as _};
use gitcomet_state::{model::RepoState, session::Workspace, store::AppStore};
use gpui::Entity;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Fixture {
    _directory: tempfile::TempDir,
    store: AppStore,
    view: Entity<GitCometView>,
    commit: CommitId,
}

fn setup(cx: &mut gpui::TestAppContext) -> (Fixture, &mut gpui::VisualTestContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let git = |args: &[&str]| crate::test_support::git(path, args);
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Preview"]);
    git(&["config", "user.email", "preview@example.com"]);
    git(&["config", "commit.gpgsign", "false"]);
    git(&["config", "core.autocrlf", "false"]);
    std::fs::write(path.join("a.rs"), "fn original() {}\n").unwrap();
    std::fs::write(path.join("b.rs"), "fn other() {}\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "Initial"]);
    std::fs::write(path.join("a.rs"), "pub fn preview_token() {}\n").unwrap();
    std::fs::write(path.join("b.rs"), "pub fn other_token() {}\n").unwrap();
    git(&["commit", "-qam", "Preview changes"]);
    let commit = CommitId(
        String::from_utf8(git(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned()
            .into(),
    );
    let repository = gitcomet_git_gix::GixBackend.open(path).unwrap();
    let mut repo = RepoState::new_opening(RepoId(1), repository.spec().clone());
    repo.open = Loadable::Ready(());
    repo.repository_mode = Some(gitcomet_core::domain::RepositoryMode::WorkingTree);
    repo.history_state.selected_commit = Some(commit.clone());
    repo.history_state.commit_details =
        Loadable::Ready(Arc::new(repository.commit_details(&commit).unwrap()));
    repo.history_state.commit_details_rev = 1;
    let mut space = Workspace::new(vec![repo.spec.workdir.clone()]);
    space.enable_project_catalog();
    let workspace_id = space.id;
    cx.update(|app| {
        crate::view::extension_host::install(
            gitcomet_extension_api::Registry::build(vec![]).unwrap(),
            app,
        );
        crate::workspaces::initialize_for_test(app, vec![space]);
    });
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let repo_id = repo.id;
    store.replace_snapshot_for_test(Arc::new(AppState {
        active_repo: Some(repo.id),
        repos: vec![repo],
        ..AppState::test_default()
    }));
    store.insert_repo_for_test(repo_id, repository);
    let store_for_view = store.clone();
    let (view, cx) = cx
        .add_window_view(|window, cx| GitCometView::new(store_for_view, events, None, window, cx));
    cx.update(|window, app| {
        let state = store.snapshot();
        let workdir = state.repos[0].spec.workdir.clone();
        crate::workspaces::sync_window(
            app,
            window.window_handle().window_id(),
            Some(workspace_id),
            vec![workdir.clone()],
            Some(workdir),
        );
        view.update(app, |root, cx| {
            root.set_workspace_id(Some(workspace_id), cx);
            push_test_state(root, state, cx);
        });
    });
    cx.run_until_parked();
    (
        Fixture {
            _directory: directory,
            store,
            view,
            commit,
        },
        cx,
    )
}

fn request(
    fixture: &Fixture,
    path: &str,
    cx: &mut gpui::VisualTestContext,
) -> CommitPreviewRequest {
    cx.update(|_, app| {
        fixture
            .view
            .read(app)
            .details_pane
            .read(app)
            .commit_preview_request(
                RepoId(1),
                DiffTarget::commit(fixture.commit.clone(), path.into()),
                app,
            )
            .unwrap()
    })
}

fn preview(fixture: &Fixture, path: &str, cx: &mut gpui::VisualTestContext) {
    cx.update(|_, app| {
        fixture
            .view
            .read(app)
            .details_pane
            .clone()
            .update(app, |details, cx| {
                details.preview_commit_file(
                    RepoId(1),
                    DiffTarget::commit(fixture.commit.clone(), path.into()),
                    cx,
                );
            })
    });
}

fn pump(fixture: &Fixture, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, app| {
        fixture.view.update(app, |root, cx| {
            push_test_state(root, fixture.store.snapshot(), cx)
        });
        let _ = window.draw(app);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn commit_preview_loads_real_diff_without_changing_central_target(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = setup(cx);
    preview(&fixture, "a.rs", cx);
    let deadline = Instant::now() + Duration::from_secs(10);
    let pane = loop {
        pump(&fixture, cx);
        let pane = cx.update(|_, app| {
            fixture
                .view
                .read(app)
                .details_pane
                .read(app)
                .commit_preview
                .current
                .as_ref()
                .and_then(|preview| preview.pane.clone())
        });
        if let Some(pane) = pane
            && cx.update(|_, app| !pane.is_loading(app))
        {
            break pane;
        }
        assert!(
            Instant::now() < deadline,
            "real commit preview did not finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        fixture.store.snapshot().repos[0]
            .diff_state
            .diff_target
            .is_none()
    );
    cx.update(|_, app| {
        pane.set_search("preview_token", app);
        assert!(
            pane.search_matches(app) > 0,
            "preview contains the actual committed text"
        );
    });
    assert_eq!(fixture.store.snapshot().repos[0].diff_sessions.len(), 1);
    let mut state = (*fixture.store.snapshot()).clone();
    state.repos[0].history_state.selected_commit = None;
    fixture.store.replace_snapshot_for_test(Arc::new(state));
    drop(pane);
    pump(&fixture, cx);
    assert!(cx.update(|_, app| {
        fixture
            .view
            .read(app)
            .details_pane
            .read(app)
            .commit_preview
            .current
            .is_none()
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !fixture.store.snapshot().repos[0].diff_sessions.is_empty() {
        pump(&fixture, cx);
        assert!(
            Instant::now() < deadline,
            "dropping the preview must close only its session"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn commit_preview_rejects_old_sequence_and_reopened_repository(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = setup(cx);
    preview(&fixture, "a.rs", cx);
    let old = cx.update(|_, app| {
        fixture
            .view
            .read(app)
            .details_pane
            .read(app)
            .commit_preview
            .current
            .as_ref()
            .unwrap()
            .request
            .clone()
    });
    preview(&fixture, "b.rs", cx);
    cx.update(|_, app| {
        let details = fixture.view.read(app).details_pane.read(app);
        assert!(!details.preview_request_is_current(&old, app));
    });
    cx.update(|_, app| {
        fixture
            .view
            .update(app, |root, cx| root.create_commit_file_preview(old, cx))
    });
    assert_eq!(
        cx.update(|_, app| fixture
            .view
            .read(app)
            .details_pane
            .read(app)
            .commit_file_preview_target()
            .cloned()),
        Some(DiffTarget::commit(fixture.commit.clone(), "b.rs".into()))
    );
    cx.update(|_, app| {
        if let Some(pane) = fixture
            .view
            .read(app)
            .details_pane
            .read(app)
            .commit_preview
            .current
            .as_ref()
            .and_then(|preview| preview.pane.as_ref())
        {
            assert_eq!(
                pane.target(app),
                Some(DiffTarget::commit(fixture.commit.clone(), "b.rs".into()))
            );
        }
    });
    let fresh = request(&fixture, "b.rs", cx);
    cx.update(|_, app| {
        let mut state = (*fixture.store.snapshot()).clone();
        let current = state.repos[0].clone();
        let mut reopened = RepoState::new_opening(
            current.id,
            RepoSpec {
                workdir: current.spec.workdir.clone(),
            },
        );
        reopened.history_state = current.history_state.clone();
        state.repos[0] = reopened;
        assert!(
            !fresh.matches_state(&state, app),
            "same directory with a new lifetime is not the old repository"
        );
        state.repos[0] = current;
        state.repos[0].history_state.selected_commit = Some(CommitId("different".into()));
        assert!(!fresh.matches_state(&state, app));
    });
}

#[gpui::test]
fn commit_preview_full_diff_checks_authoritative_repository_lifetime(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = setup(cx);
    let captured = request(&fixture, "a.rs", cx);
    let mut state = (*fixture.store.snapshot()).clone();
    let current = state.repos[0].clone();
    let mut reopened = RepoState::new_opening(current.id, current.spec.clone());
    reopened.history_state = current.history_state;
    state.repos[0] = reopened;
    fixture.store.replace_snapshot_for_test(Arc::new(state));
    // Leave the view on its old snapshot: the root must still reject the action.
    cx.update(|window, app| {
        fixture.view.update(app, |root, cx| {
            root.open_commit_file_diff_request(captured, window, cx);
        })
    });
    assert!(
        fixture.store.snapshot().repos[0]
            .diff_state
            .diff_target
            .is_none()
    );
}

#[gpui::test]
fn commit_preview_keeps_preferences_but_rejects_same_path_project_replacement(
    cx: &mut gpui::TestAppContext,
) {
    let (fixture, cx) = setup(cx);
    let captured = request(&fixture, "a.rs", cx);
    let mut project = captured.project.clone().unwrap();
    project.name = "Renamed project".into();
    project.branch = Some("display hint".into());
    project.history = None;
    assert!(same_project(captured.project.as_ref(), Some(&project)));
    project.id = WorkspaceProject::existing(project.workdir.clone()).id;
    assert!(!same_project(captured.project.as_ref(), Some(&project)));
    cx.update(|window, app| {
        let mut replacement =
            crate::workspaces::workspace_for_window(app, window.window_handle().window_id())
                .unwrap();
        assert!(crate::workspaces::remove_workspace_project(
            app,
            replacement.id,
            &captured.workdir
        ));
        assert!(crate::workspaces::register_workspace_projects(
            app,
            replacement.id,
            vec![project.clone()]
        ));
        assert!(
            !captured.matches_state(&fixture.store.snapshot(), app),
            "replacing a project at the same path invalidates the old identity"
        );
        replacement.id = WorkspaceId::new();
        replacement.projects = Some(vec![project]);
        let new_id = replacement.id;
        assert!(crate::workspaces::register_native_workspace(
            app,
            replacement
        ));
        crate::workspaces::sync_window(
            app,
            window.window_handle().window_id(),
            Some(new_id),
            vec![captured.workdir.clone()],
            Some(captured.workdir.clone()),
        );
        assert!(
            !captured.matches_state(&fixture.store.snapshot(), app),
            "same repository in another space cannot reuse a preview request"
        );
    });
}
