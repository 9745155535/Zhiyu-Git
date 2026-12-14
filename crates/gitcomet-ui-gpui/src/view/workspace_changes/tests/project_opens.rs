use super::{GitCometView, TestBackend, Workspace, view_with_workspace};
use gitcomet_state::{
    model::{AppState, Loadable, RepoId, RepoState},
    store::AppStore,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn repo(id: u64, path: &Path, open: Loadable<()>) -> RepoState {
    let mut repo = RepoState::new_opening(
        RepoId(id),
        gitcomet_core::domain::RepoSpec {
            workdir: path.to_path_buf(),
        },
    );
    repo.open = open;
    repo
}

#[gpui::test]
fn workspace_new_project_is_saved_only_after_validation_and_failed_opens_do_not_erase_saved_projects(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("打开校验"), vec![]);
    let valid = PathBuf::from("新项目");
    let private = PathBuf::from("独立工作目录/新项目");
    let invalid = PathBuf::from("无权访问的目录");
    let unavailable = PathBuf::from("已有但暂时不可用的项目");
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            let id = view.workspace_id.unwrap();
            view.open_repo_path_locally(valid.clone(), cx);
            view.remember_imported_project_names(
                [(valid.clone(), "IDEA 映射名称".to_owned())]
                    .into_iter()
                    .collect(),
                cx,
            );
            assert!(
                crate::workspaces::workspace(cx, id)
                    .unwrap()
                    .repositories
                    .is_empty()
            );
            let mut state = AppState::test_default();
            state.active_repo = Some(RepoId(1));
            state.repos.push(repo(1, &valid, Loadable::Loading));
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert!(
                crate::workspaces::workspace(cx, id)
                    .unwrap()
                    .repositories
                    .is_empty()
            );
            assert!(!view.pending_repo_open_reservations.contains_key(&valid));
            assert!(view.workspace_source_requests().contains(&valid));
            // Even a ready original is not an authorization to adopt it.
            state.repos[0].open = Loadable::Ready(());
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert!(
                crate::workspaces::workspace(cx, id)
                    .unwrap()
                    .repositories
                    .is_empty()
            );
            let mut prepared = gitcomet_state::session::WorkspaceProject::existing(private.clone());
            prepared.source = valid.clone();
            prepared.name = "IDEA 映射名称".into();
            prepared.independent = true;
            prepared.managed = true;
            assert!(crate::workspaces::register_prepared_workspace_project(
                cx, id, prepared, None
            ));
            view.open_repo_path_locally(private.clone(), cx);
            state.repos = vec![repo(1, &private, Loadable::Ready(()))];
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert_eq!(
                crate::workspaces::workspace(cx, id).unwrap().repositories,
                vec![private.clone()]
            );
            assert!(!view.pending_repo_open_reservations.contains_key(&valid));
            assert_eq!(
                crate::workspaces::workspace(cx, id)
                    .unwrap()
                    .projects
                    .unwrap()[0]
                    .name,
                "IDEA 映射名称"
            );
            crate::workspaces::register_workspace_projects(
                cx,
                id,
                vec![gitcomet_state::session::WorkspaceProject::existing(
                    unavailable.clone(),
                )],
            );
            view.open_repo_path_locally(invalid.clone(), cx);
            // The first fake backend open may already have failed. This
            // completion must be newer than this request's observed revision.
            let failure_revision = state.repo_open_failure_revision.saturating_add(1);
            state.active_repo = Some(RepoId(2));
            state.repos.push(repo(
                2,
                &invalid,
                Loadable::Error("permission denied".into()),
            ));
            state.repos.push(repo(
                3,
                &unavailable,
                Loadable::Error("temporarily unavailable".into()),
            ));
            state.repo_open_failure_revision = failure_revision;
            state.repo_open_failures =
                Arc::new([(invalid.clone(), failure_revision)].into_iter().collect());
            view.apply_state_snapshot(Arc::new(state), cx);
            let saved = crate::workspaces::workspace(cx, id).unwrap();
            assert_eq!(
                saved.repositories,
                vec![private.clone(), unavailable.clone()]
            );
            assert!(!view.pending_repo_open_reservations.contains_key(&invalid));
        })
    });
}

#[gpui::test]
fn workspace_unregistered_ready_repository_is_not_adopted_as_an_original_directory(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    let path = PathBuf::from("启动参数中的项目");
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            let mut state = AppState::test_default();
            state.active_repo = Some(RepoId(1));
            state.repos.push(repo(1, &path, Loadable::Loading));
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert!(view.workspace_id.is_none());
            state.repos[0].open = Loadable::Ready(());
            view.apply_state_snapshot(Arc::new(state), cx);
            assert!(view.workspace_id.is_none());
            assert!(crate::workspaces::workspaces(cx).is_empty());
        })
    });
}

#[gpui::test]
fn workspace_failed_first_open_does_not_create_a_sticky_anonymous_catalog(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    let path = PathBuf::from("失败目录");
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            view.open_repo_path_locally(path.clone(), cx);
            let mut state = AppState::test_default();
            state.active_repo = Some(RepoId(1));
            state.repos.push(repo(1, &path, Loadable::Loading));
            view.apply_state_snapshot(Arc::new(state.clone()), cx);
            assert!(view.workspace_id.is_none());
            assert!(crate::workspaces::workspaces(cx).is_empty());
            state.repos[0].open = Loadable::Error("permission denied".into());
            state.repo_open_failure_revision = 1;
            state.repo_open_failures = Arc::new([(path.clone(), 1)].into_iter().collect());
            view.apply_state_snapshot(Arc::new(state), cx);
            assert!(view.workspace_id.is_none());
            assert!(crate::workspaces::workspaces(cx).is_empty());
        })
    });
}

#[gpui::test]
fn workspace_pending_source_does_not_reserve_the_original_checkout(cx: &mut gpui::TestAppContext) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("等待打开"), vec![]);
    let path = PathBuf::from("慢速加载的项目");
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            view.open_repo_path_locally(path.clone(), cx);
            let second = crate::workspaces::create_native_workspace(cx, "另一个空间").unwrap();
            assert!(crate::workspaces::checkout_available_for(
                cx, second.id, &path
            ));
            assert!(view.workspace_source_requests().contains(&path));
            assert!(
                crate::workspaces::workspace(cx, view.workspace_id.unwrap())
                    .unwrap()
                    .repositories
                    .is_empty()
            );
            let mut failure = AppState::test_default();
            failure
                .repos
                .push(repo(1, &path, Loadable::Error("permission denied".into())));
            failure.repo_open_failure_revision = 1;
            failure.repo_open_failures = Arc::new([(path.clone(), 1)].into_iter().collect());
            view.apply_state_snapshot(Arc::new(failure), cx);
            assert!(
                crate::workspaces::checkout_available_for(cx, second.id, &path),
                "a failed temporary tab is not a pending checkout reservation"
            );
            assert!(
                crate::workspaces::workspace(cx, second.id)
                    .unwrap()
                    .repositories
                    .is_empty()
            );
        })
    });
}

#[gpui::test]
fn workspace_two_pending_sources_can_share_an_original_without_adopting_it(
    cx: &mut gpui::TestAppContext,
) {
    let (root, cx) = view_with_workspace(cx, Workspace::native("先打开的空间"), vec![]);
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let other = cx
        .cx
        .add_window(|window, cx| GitCometView::new(store, events, None, window, cx));
    let path = PathBuf::from("竞争打开的中文目录");
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            view.open_repo_path_locally(path.clone(), cx)
        });
        other
            .update(app, |view, _, cx| {
                view.open_repo_path_locally(path.clone(), cx);
                let mut state = AppState::test_default();
                state.active_repo = Some(RepoId(2));
                state.repos.push(repo(2, &path, Loadable::Ready(())));
                view.apply_state_snapshot(Arc::new(state), cx);
                assert!(
                    view.workspace_id.is_none(),
                    "a ready original must not become the second workspace's working directory"
                );
            })
            .unwrap();
        root.update(app, |view, cx| {
            let mut state = AppState::test_default();
            state.active_repo = Some(RepoId(1));
            state.repos.push(repo(1, &path, Loadable::Ready(())));
            view.apply_state_snapshot(Arc::new(state), cx);
            let workspace = crate::workspaces::workspace(cx, view.workspace_id.unwrap()).unwrap();
            assert!(workspace.repositories.is_empty());
            assert!(view.workspace_source_requests().contains(&path));
            assert_eq!(crate::workspaces::workspaces(cx).len(), 1);
        });
    });
}

#[gpui::test]
fn workspace_anonymous_ready_open_cannot_create_a_second_catalog_for_an_owned_checkout(
    cx: &mut gpui::TestAppContext,
) {
    let path = PathBuf::from("已有空间使用的目录");
    let mut owner = Workspace::native("已有空间");
    owner.repositories = vec![path.clone()];
    owner.projects = Some(vec![gitcomet_state::session::WorkspaceProject::existing(
        path.clone(),
    )]);
    let owner_id = owner.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![owner]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.update(|_, app| {
        root.update(app, |view, cx| {
            let mut state = AppState::test_default();
            state.active_repo = Some(RepoId(1));
            state.repos.push(repo(1, &path, Loadable::Ready(())));
            view.apply_state_snapshot(Arc::new(state), cx);
            assert!(view.workspace_id.is_none());
            let workspaces = crate::workspaces::workspaces(cx);
            assert_eq!(workspaces.len(), 1);
            assert_eq!(workspaces[0].id, owner_id);
            assert_eq!(workspaces[0].repositories, vec![path.clone()]);
        })
    });
}
