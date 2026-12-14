//! Local branch actions stay in the selected project and never alter another checkout.
use super::*;

fn git_output(repo: &Path, args: &[&str]) -> String {
    let output = gitcomet_core::test_support::git_fixture::git_command()
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Main worktree on `main` (two commits), linked worktree on `feature` (first commit).
pub(in crate::store) fn repo_with_linked_worktree() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path().join("repo");
    fs::create_dir_all(&repo).expect("repo dir");
    run_git(&repo, &["init", "-q", "-b", "main"]);
    run_git(&repo, &["config", "commit.gpgsign", "false"]);
    run_git(&repo, &["config", "user.name", "Test User"]);
    run_git(&repo, &["config", "user.email", "test@example.com"]);
    fs::write(repo.join("a.txt"), "one\n").expect("write a.txt");
    run_git(&repo, &["add", "a.txt"]);
    run_git(&repo, &["commit", "-q", "-m", "init"]);
    run_git(&repo, &["branch", "feature"]);
    fs::write(repo.join("b.txt"), "two\n").expect("write b.txt");
    run_git(&repo, &["add", "b.txt"]);
    run_git(&repo, &["commit", "-q", "-m", "second"]);
    let worktree = dir.path().join("feature-worktree");
    run_git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            worktree.to_str().expect("utf-8 path"),
            "feature",
        ],
    );
    (
        dir,
        canonicalize_or_original(repo),
        canonicalize_or_original(worktree),
    )
}

pub(in crate::store) fn wait_until(description: &str, ready: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn open_repo_and_wait(store: &AppStore, path: &Path) -> RepoId {
    let expected = canonicalize_or_original(path.to_path_buf());
    store.dispatch(Msg::OpenRepo(path.to_path_buf()));
    wait_until("repository to open", || {
        let snapshot = store.snapshot();
        snapshot
            .active_repo
            .and_then(|id| snapshot.repos.iter().find(|repo| repo.id == id))
            .is_some_and(|repo| {
                repo.spec.workdir == expected && matches!(repo.open, Loadable::Ready(()))
            })
    });
    store.snapshot().active_repo.expect("active repo")
}

fn assert_no_error_diagnostics(store: &AppStore, repo_id: RepoId) {
    let snapshot = store.snapshot();
    let repo = snapshot
        .repos
        .iter()
        .find(|repo| repo.id == repo_id)
        .expect("origin repo state");
    let errors: Vec<_> = repo
        .feedback
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.kind == DiagnosticKind::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
}

#[test]
fn checkout_of_an_occupied_branch_reports_its_location_without_opening_another_tab() {
    let (_dir, repo, worktree) = repo_with_linked_worktree();
    fs::write(repo.join("a.txt"), "origin unstaged\n").unwrap();
    fs::write(repo.join("keep-new.txt"), "origin staged\n").unwrap();
    run_git(&repo, &["add", "keep-new.txt"]);
    fs::write(worktree.join("a.txt"), "other directory\n").unwrap();
    let index = git_output(&repo, &["ls-files", "--stage"]);
    let other_index = git_output(&worktree, &["ls-files", "--stage"]);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let repo_id = open_repo_and_wait(&store, &repo);

    store.dispatch(Msg::CheckoutBranch {
        repo_id,
        name: "feature".to_string(),
    });

    let location = worktree.display().to_string().replace('\\', "/");
    wait_until("occupied checkout to fail in its original project", || {
        store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .is_some_and(|repo| {
                repo.local_actions_in_flight == 0
                    && repo
                        .feedback
                        .diagnostics
                        .iter()
                        .any(|entry| entry.kind == DiagnosticKind::Error)
            })
    });
    let snapshot = store.snapshot();
    let feedback = &snapshot
        .repos
        .iter()
        .find(|repo| repo.id == repo_id)
        .unwrap()
        .feedback;
    assert!(
        feedback
            .diagnostics
            .iter()
            .any(|entry| entry.kind == DiagnosticKind::Error
                && entry.message.contains("feature")
                && entry.message.replace('\\', "/").contains(&location)),
        "checkout feedback: {:?}",
        feedback.diagnostics
    );
    assert_eq!(store.snapshot().active_repo, Some(repo_id));
    assert_eq!(store.snapshot().repos.len(), 1);
    assert_eq!(
        git_output(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main",
        "nothing is checked out in the origin worktree"
    );
    assert_eq!(
        git_output(&worktree, &["branch", "--show-current"]),
        "feature"
    );
    assert_eq!(git_output(&repo, &["ls-files", "--stage"]), index);
    assert_eq!(git_output(&worktree, &["ls-files", "--stage"]), other_index);
    assert_eq!(
        fs::read_to_string(repo.join("a.txt")).unwrap(),
        "origin unstaged\n"
    );
    assert_eq!(
        fs::read_to_string(worktree.join("a.txt")).unwrap(),
        "other directory\n"
    );
}

#[test]
fn checkout_of_an_existing_available_branch_selects_it_without_a_creation_prompt() {
    let (_dir, repo, _worktree) = repo_with_linked_worktree();
    run_git(&repo, &["branch", "available"]);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let repo_id = open_repo_and_wait(&store, &repo);
    store.dispatch(Msg::CheckoutBranch {
        repo_id,
        name: "available".into(),
    });
    wait_until("existing branch checkout", || {
        store.snapshot().repos.iter().any(|repo| {
            repo.id == repo_id
                && matches!(&repo.head_branch, Loadable::Ready(name) if name == "available")
                && repo.local_actions_in_flight == 0
        })
    });
    assert_eq!(
        git_output(&repo, &["branch", "--show-current"]),
        "available"
    );
    assert_eq!(store.snapshot().active_repo, Some(repo_id));
    assert_eq!(store.snapshot().repos.len(), 1);
    assert!(store.snapshot().branch_exists_prompt.is_none());
    assert_no_error_diagnostics(&store, repo_id);
}

#[test]
fn checkout_refuses_an_unfinished_clean_merge_and_keeps_its_index_and_work_files() {
    let (_dir, repo, _worktree) = repo_with_linked_worktree();
    run_git(&repo, &["checkout", "-qb", "merge-side"]);
    fs::write(repo.join("side.txt"), "merge result\n").unwrap();
    run_git(&repo, &["add", "side.txt"]);
    run_git(&repo, &["commit", "-qm", "side"]);
    run_git(&repo, &["checkout", "-q", "main"]);
    run_git(&repo, &["branch", "available"]);
    run_git(&repo, &["merge", "--no-ff", "--no-commit", "merge-side"]);
    let merge_head = fs::read(repo.join(".git/MERGE_HEAD")).unwrap();
    let working_file = fs::read(repo.join("side.txt")).unwrap();
    let index = git_output(&repo, &["ls-files", "--stage"]);
    let head = git_output(&repo, &["rev-parse", "HEAD"]);
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let repo_id = open_repo_and_wait(&store, &repo);
    store.dispatch(Msg::CheckoutBranch {
        repo_id,
        name: "available".into(),
    });
    wait_until("unfinished operation checkout rejection", || {
        store.snapshot().repos.iter().any(|repo| {
            repo.id == repo_id
                && repo.local_actions_in_flight == 0
                && repo.feedback.diagnostics.iter().any(|entry| {
                    entry.kind == DiagnosticKind::Error
                        && entry.message.contains("Finish the current Git operation")
                })
        })
    });
    assert_eq!(git_output(&repo, &["branch", "--show-current"]), "main");
    assert_eq!(git_output(&repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(git_output(&repo, &["ls-files", "--stage"]), index);
    assert_eq!(fs::read(repo.join(".git/MERGE_HEAD")).unwrap(), merge_head);
    assert_eq!(fs::read(repo.join("side.txt")).unwrap(), working_file);
    assert_eq!(store.snapshot().repos.len(), 1);
}

#[derive(Debug, PartialEq, Eq)]
struct ProtectedCheckout {
    head: String,
    refs: String,
    config: String,
    index: Vec<u8>,
    tracked: Vec<u8>,
    added: Vec<u8>,
}

fn protected_checkout_snapshot(path: &Path) -> ProtectedCheckout {
    let index = PathBuf::from(git_output(path, &["rev-parse", "--absolute-git-dir"])).join("index");
    ProtectedCheckout {
        head: git_output(path, &["symbolic-ref", "HEAD"]),
        refs: git_output(
            path,
            &[
                "for-each-ref",
                "--format=%(refname) %(objectname) %(upstream)",
            ],
        ),
        config: git_output(path, &["config", "--local", "--list"]),
        index: fs::read(index).unwrap(),
        tracked: fs::read(path.join("a.txt")).unwrap(),
        added: fs::read(path.join("keep-new.txt")).unwrap(),
    }
}

fn assert_branch_action_keeps_both_directories(
    repo: &Path,
    worktree: &Path,
    action: impl FnOnce(RepoId) -> Msg,
) {
    for path in [repo, worktree] {
        fs::write(
            path.join("keep-new.txt"),
            format!("staged at {}", path.display()),
        )
        .unwrap();
        run_git(path, &["add", "keep-new.txt"]);
        fs::write(
            path.join("a.txt"),
            format!("unstaged at {}", path.display()),
        )
        .unwrap();
    }
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let repo_id = open_repo_and_wait(&store, repo);
    wait_until("initial repository reads to settle", || {
        !store.snapshot().repos[0].loads_in_flight.any_in_flight()
    });
    let before = (
        protected_checkout_snapshot(repo),
        protected_checkout_snapshot(worktree),
    );
    store.dispatch(action(repo_id));
    wait_until("occupied branch action to refuse", || {
        let state = store.snapshot();
        let repo = &state.repos[0];
        repo.local_actions_in_flight == 0
            && repo.feedback.diagnostics.iter().any(|entry| {
                entry.kind == DiagnosticKind::Error
                    && entry.message.contains("feature")
                    && entry.message.contains(&worktree.display().to_string())
            })
    });
    assert_eq!(store.snapshot().active_repo, Some(repo_id));
    assert_eq!(store.snapshot().repos.len(), 1);
    assert_eq!(store.snapshot().repos[0].spec.workdir, repo);
    assert_eq!(
        (
            protected_checkout_snapshot(repo),
            protected_checkout_snapshot(worktree)
        ),
        before,
        "HEAD, refs, tracking configuration, index and both working directories must stay intact"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn overwrite_of_branch_held_by_linked_worktree_preserves_both_directories() {
    let (_dir, repo, worktree) = repo_with_linked_worktree();
    assert_branch_action_keeps_both_directories(&repo, &worktree, |repo_id| {
        Msg::CreateBranchAndCheckout {
            repo_id,
            name: "feature".into(),
            target: "main".into(),
            force: true,
        }
    });
}

#[test]
fn rename_onto_branch_held_by_linked_worktree_preserves_source_and_target() {
    let (_dir, repo, worktree) = repo_with_linked_worktree();
    run_git(&repo, &["branch", "renamed-source", "main"]);
    assert_branch_action_keeps_both_directories(&repo, &worktree, |repo_id| Msg::RenameBranch {
        repo_id,
        old_name: "renamed-source".into(),
        new_name: "feature".into(),
        force: true,
    });
}

#[test]
fn overwrite_from_remote_branch_held_by_linked_worktree_preserves_tracking() {
    let (dir, repo, worktree) = repo_with_linked_worktree();
    let origin = dir.path().join("origin.git");
    fs::create_dir_all(&origin).unwrap();
    run_git(&origin, &["init", "-q", "--bare"]);
    run_git(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    run_git(
        &repo,
        &["update-ref", "refs/remotes/origin/feature", "main"],
    );
    run_git(&repo, &["config", "branch.feature.remote", "origin"]);
    run_git(
        &repo,
        &["config", "branch.feature.merge", "refs/heads/feature"],
    );
    assert_branch_action_keeps_both_directories(&repo, &worktree, |repo_id| {
        Msg::CreateBranchAndCheckout {
            repo_id,
            name: "feature".into(),
            target: "origin/feature".into(),
            force: true,
        }
    });
}

/// A list and a session on a linked worktree read that checkout through the
/// real backend: its edit is listed and diffed while History stays as it was.
#[test]
fn a_linked_worktrees_changes_and_diff_load_from_its_own_checkout() {
    use crate::diff_session::{ChangeSource, DiffSessionMsg, DiffViewId};
    let (_dir, repo, worktree) = repo_with_linked_worktree();
    fs::write(worktree.join("a.txt"), "one\nlinked edit\n").expect("edit the worktree");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    // This tests explicit linked-worktree loads, not filesystem notifications.
    // Watcher refreshes would race the history baseline and fixture teardown.
    store.disable_repo_monitors_for_test();
    let repo_id = open_repo_and_wait(&store, &repo);
    let state = |store: &AppStore| {
        store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .cloned()
            .expect("repository")
    };
    // Open readiness precedes background metadata (including Git tool probes).
    // Let those finish before taking a stable history baseline.
    wait_until("initial repository loads", || {
        store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .is_some_and(|repo| !repo.loads_in_flight.any_in_flight())
    });
    let before = state(&store);
    let lifetime = before.lifetime();
    let history = (
        before.diff_state.diff_target_rev,
        before.navigation.main_history.entries.len(),
    );

    let (list, pane) = (DiffViewId::next(), DiffViewId::next());
    let source = ChangeSource::linked_worktree(
        worktree.clone(),
        gitcomet_core::domain::DiffArea::Unstaged,
        true,
    );
    store.dispatch(Msg::DiffSession(DiffSessionMsg::OpenChanges {
        repo_id,
        lifetime,
        view: list,
        source: source.clone(),
    }));
    wait_until("the linked worktree's changes", || {
        state(&store)
            .change_lists
            .get(&list)
            .is_some_and(|list| !list.is_loading() && !matches!(list.files, Loadable::NotLoaded))
    });
    let files = match &state(&store).change_lists[&list].files {
        Loadable::Ready(files) => files.as_ref().clone(),
        other => panic!("changes did not load: {other:?}"),
    };
    let paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(
        paths,
        vec![PathBuf::from("a.txt")],
        "the main checkout is clean"
    );

    store.dispatch(Msg::DiffSession(DiffSessionMsg::Open {
        repo_id,
        lifetime,
        view: pane,
        target: source.target_for(&files[0], None),
        request: None,
    }));
    wait_until("the linked file's diff", || {
        state(&store)
            .diff_sessions
            .get(&pane)
            .is_some_and(|session| !matches!(session.diff, Loadable::Loading | Loadable::NotLoaded))
    });
    let after = state(&store);
    let Loadable::Ready(diff) = &after.diff_sessions[&pane].diff else {
        panic!(
            "the diff did not load: {:?}",
            after.diff_sessions[&pane].diff
        );
    };
    assert!(
        diff.lines
            .iter()
            .any(|line| line.text.as_ref().contains("linked edit")),
        "the diff reads the linked checkout"
    );
    assert_eq!(after.diff_state.diff_target, None);
    assert_eq!(
        (
            after.diff_state.diff_target_rev,
            after.navigation.main_history.entries.len(),
        ),
        history
    );
}

#[test]
fn rapid_linked_worktree_switches_and_reopening_finish_with_the_correct_checkout() {
    let (_dir, main, linked) = repo_with_linked_worktree();
    fs::write(main.join("b.txt"), "main staged edit\n").unwrap();
    run_git(&main, &["add", "b.txt"]);
    fs::write(linked.join("a.txt"), "linked unstaged edit\n").unwrap();
    fs::write(linked.join("linked-only.txt"), "linked untracked\n").unwrap();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let main_id = open_repo_and_wait(&store, &main);
    let linked_id = open_repo_and_wait(&store, &linked);
    let settled = |id| {
        let snapshot = store.snapshot();
        snapshot.active_repo == Some(id)
            && snapshot
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .is_some_and(|repo| {
                    !repo.loads_in_flight.any_foreground_in_flight()
                        && matches!(repo.status, Loadable::Ready(_))
                        && matches!(repo.head_branch, Loadable::Ready(_))
                })
    };
    wait_until("initial linked foreground loads", || settled(linked_id));
    for id in [main_id, linked_id, main_id, linked_id] {
        store.dispatch(Msg::SetActiveRepo { repo_id: id });
        wait_until("settled linked checkout switch", || settled(id));
        let snapshot = store.snapshot();
        let repo = snapshot.repos.iter().find(|repo| repo.id == id).unwrap();
        let status = repo.status.ready().unwrap();
        if id == main_id {
            assert_eq!(repo.head_branch.ready().unwrap(), "main");
            assert_eq!(status.staged.len(), 1);
            assert!(status.unstaged.is_empty());
        } else {
            assert_eq!(repo.head_branch.ready().unwrap(), "feature");
            assert!(status.staged.is_empty());
            assert_eq!(status.unstaged.len(), 2);
        }
    }
    for _ in 0..20 {
        store.dispatch(Msg::SetActiveRepo { repo_id: main_id });
        store.dispatch(Msg::SetActiveRepo { repo_id: linked_id });
    }
    store.dispatch(Msg::CloseRepo { repo_id: main_id });
    wait_until("old checkout to close", || {
        store.snapshot().repos.iter().all(|repo| repo.id != main_id)
    });
    let reopened = open_repo_and_wait(&store, &main);
    assert_ne!(reopened, main_id);
    wait_until("reopened foreground and background loads", || {
        settled(reopened)
            && store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == reopened)
                .is_some_and(|repo| !repo.loads_in_flight.any_in_flight())
    });
    let snapshot = store.snapshot();
    assert!(snapshot.repos.iter().all(|repo| repo.id != main_id));
    let repo = snapshot
        .repos
        .iter()
        .find(|repo| repo.id == reopened)
        .unwrap();
    assert_eq!(repo.head_branch.ready().unwrap(), "main");
    assert_eq!(repo.status.ready().unwrap().staged.len(), 1);
    assert!(repo.status.ready().unwrap().unstaged.is_empty());
    assert!(
        repo.worktree_dirty
            .ready()
            .unwrap()
            .iter()
            .any(|summary| summary.path == linked && summary.modified == 1 && summary.added == 1)
    );
    assert_no_error_diagnostics(&store, reopened);
}
