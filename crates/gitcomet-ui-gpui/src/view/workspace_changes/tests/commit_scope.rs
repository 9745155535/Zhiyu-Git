use super::{GitCometView, Workspace, WorkspaceChangesView, attach_changes};
use gitcomet_state::{msg::Msg, store::AppStore};
use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

pub(in crate::view::workspace_changes) fn git(path: &Path, args: &[&str]) -> String {
    let result = gitcomet_core::test_support::git_fixture::git_command()
        .arg("-C")
        .arg(path)
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

pub(in crate::view::workspace_changes) fn pump_until(
    cx: &mut gpui::VisualTestContext,
    description: &str,
    mut ready: impl FnMut(&mut gpui::VisualTestContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !ready(cx) {
        cx.run_until_parked();
        assert!(Instant::now() < deadline, "{description}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn workspace_queued_commit_rechecks_ownership_after_an_earlier_repository_finishes(
    cx: &mut gpui::TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let a = gitcomet_core::path_utils::canonicalize_or_original(directory.path().join("中文后端"));
    let b = gitcomet_core::path_utils::canonicalize_or_original(directory.path().join("中文前端"));
    for path in [&a, &b] {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "验收"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(path, &["config", key, value]);
        }
        std::fs::write(path.join("说明.txt"), "base\n").unwrap();
        git(path, &["add", "--", "说明.txt"]);
        git(path, &["commit", "-qm", "base"]);
        std::fs::write(path.join("说明.txt"), "待提交 🧪\n").unwrap();
    }
    let heads = [
        git(&a, &["rev-parse", "HEAD"]),
        git(&b, &["rev-parse", "HEAD"]),
    ];
    let workspace = Workspace::native("排队提交");
    let id = workspace.id;
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![workspace.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let store_for_view = store.clone();
    let (root, cx) = cx
        .add_window_view(|window, cx| GitCometView::new(store_for_view, events, None, window, cx));
    cx.update(|_, app| root.update(app, |view, cx| view.adopt_workspace(workspace, cx)));
    cx.run_until_parked();
    cx.update(|_, app| {
        crate::workspaces::register_workspace_projects(
            app,
            id,
            [a.clone(), b.clone()]
                .into_iter()
                .map(super::prepared_project)
                .collect(),
        );
    });
    store.dispatch(Msg::RestoreSession {
        open_repos: vec![a.clone(), b.clone()],
        active_repo: Some(a.clone()),
    });
    pump_until(cx, "repositories did not open", |_| {
        store.snapshot().repos.len() == 2
            && store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == a
                    && matches!(repo.open, gitcomet_state::model::Loadable::Ready(()))
            })
    });
    let scanned = store.workspace_status(&gitcomet_core::services::CancellationToken::new());
    assert!(scanned.iter().all(|repo| repo.changes.is_ok()));
    let first_repo_id = scanned
        .iter()
        .find(|repo| repo.workdir == a)
        .unwrap()
        .repo_id;
    let b_index = std::fs::read(b.join(".git/index")).unwrap();
    let removed = Rc::new(Cell::new(false));
    let (changes, _scope_observer) = cx.update(|window, app| {
        crate::app::bind_app_keys_for_test(app);
        crate::app::bind_text_input_keys_for_test(app);
        root.update(app, |view, cx| {
            view.apply_state_snapshot(store.snapshot(), cx);
            view.repositories.manager.open = false;
        });
        let changes = attach_changes(&root, window, app);
        let removed = removed.clone();
        let second = b.clone();
        let observer = root.update(app, |_, cx| {
            cx.observe(&changes, move |root, changes, cx| {
                let committed = changes
                    .read(cx)
                    .outcomes
                    .get(&first_repo_id)
                    .is_some_and(|result| result.starts_with(crate::i18n::tr("Committed")));
                if committed && !removed.replace(true) {
                    assert!(root.workspace_commit_in_progress(Some(&second), cx));
                    assert!(crate::workspaces::remove_workspace_project(cx, id, &second));
                }
            })
        });
        changes.update(app, |view, cx| {
            view.receive_status(scanned, cx);
            for repo in &view.repositories {
                for file in &repo.changes.as_ref().unwrap().files {
                    view.selected.insert(WorkspaceChangesView::key(repo, file));
                }
            }
            view.message
                .update(cx, |input, cx| input.set_text("独立提交", cx));
        });
        let focus = root.read(app).repository_view_focus.clone();
        window.focus(&focus, app);
        window.activate();
        let _ = window.draw(app);
        (changes, observer)
    });
    cx.simulate_keystrokes("secondary-enter");
    cx.run_until_parked();
    assert!(!cx.update(|_, app| changes.read(app).committing));
    assert_eq!(
        git(&a, &["rev-parse", "HEAD"]),
        heads[0],
        "a shortcut outside the message field must not commit"
    );
    cx.update(|window, app| {
        let focus = changes.read(app).message.read(app).focus_handle().clone();
        window.focus(&focus, app);
        let _ = window.draw(app);
    });
    cx.simulate_keystrokes("secondary-enter");
    pump_until(cx, "workspace commits did not finish", |cx| {
        cx.update(|_, app| !changes.read(app).committing)
    });
    assert!(
        removed.get(),
        "first result notification must exercise the ownership change"
    );
    assert_ne!(git(&a, &["rev-parse", "HEAD"]), heads[0]);
    assert_eq!(git(&b, &["rev-parse", "HEAD"]), heads[1]);
    assert_eq!(std::fs::read(b.join(".git/index")).unwrap(), b_index);
    assert_eq!(
        std::fs::read_to_string(b.join("说明.txt")).unwrap(),
        "待提交 🧪\n"
    );
}
