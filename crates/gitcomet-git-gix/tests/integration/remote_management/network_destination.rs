use super::*;
use gitcomet_core::{domain::Upstream, services::CancellationToken};

fn assert_destination(
    repo: &dyn gitcomet_core::services::GitRepository,
    path: &Path,
    remote: &str,
    branch: &str,
) {
    let before = fs::read(path.join(".git/config")).unwrap();
    assert_eq!(
        repo.configured_push_destination(&CancellationToken::new())
            .unwrap(),
        Some(Upstream {
            remote: remote.into(),
            branch: branch.into()
        })
    );
    assert_eq!(fs::read(path.join(".git/config")).unwrap(), before);
}

#[test]
fn configured_push_destination_respects_remote_precedence_modes_and_exact_mapping() {
    let _guard = remote_management_test_lock();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    init_repo_with_user(path);
    run_git(path, &["symbolic-ref", "HEAD", "refs/heads/feature/审批"]);
    run_git(path, &["commit", "--allow-empty", "-qm", "seed"]);
    run_git(
        path,
        &[
            "remote",
            "add",
            "origin",
            "https://origin.example.invalid/a.git",
        ],
    );
    run_git(
        path,
        &[
            "remote",
            "add",
            "backup",
            "https://backup.example.invalid/a.git",
        ],
    );
    run_git(path, &["config", "branch.feature/审批.remote", "origin"]);
    run_git(
        path,
        &[
            "config",
            "branch.feature/审批.merge",
            "refs/heads/feature/审批",
        ],
    );
    let repo = GixBackend.open(path).unwrap();
    assert_destination(repo.as_ref(), path, "origin", "feature/审批");
    run_git(path, &["config", "remote.pushDefault", "backup"]);
    assert_destination(repo.as_ref(), path, "backup", "feature/审批");
    run_git(
        path,
        &["config", "branch.feature/审批.pushRemote", "origin"],
    );
    assert_destination(repo.as_ref(), path, "origin", "feature/审批");
    run_git(
        path,
        &["config", "branch.feature/审批.merge", "refs/heads/release"],
    );
    assert!(
        repo.configured_push_destination(&CancellationToken::new())
            .is_err()
    );
    run_git(path, &["config", "push.default", "upstream"]);
    assert_destination(repo.as_ref(), path, "origin", "release");
    run_git(path, &["config", "push.default", "current"]);
    assert_destination(repo.as_ref(), path, "origin", "feature/审批");
    run_git(
        path,
        &[
            "config",
            "remote.origin.push",
            "refs/heads/feature/审批:refs/heads/deploy/审批",
        ],
    );
    assert_destination(repo.as_ref(), path, "origin", "deploy/审批");
    run_git(
        path,
        &[
            "config",
            "--add",
            "remote.origin.push",
            "refs/heads/other:refs/heads/other",
        ],
    );
    assert!(
        repo.configured_push_destination(&CancellationToken::new())
            .is_err()
    );
    assert!(run_git_capture(path, &["for-each-ref", "refs/remotes"]).is_empty());
}

#[test]
fn configured_push_destination_requires_a_choice_for_matching_force_and_missing_remotes() {
    let _guard = remote_management_test_lock();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path();
    init_repo_with_user(path);
    run_git(path, &["symbolic-ref", "HEAD", "refs/heads/dev"]);
    run_git(path, &["commit", "--allow-empty", "-qm", "seed"]);
    let repo = GixBackend.open(path).unwrap();
    assert_eq!(
        repo.configured_push_destination(&CancellationToken::new())
            .unwrap(),
        None
    );
    run_git(
        path,
        &[
            "remote",
            "add",
            "origin",
            "https://origin.example.invalid/a.git",
        ],
    );
    assert_eq!(
        repo.configured_push_destination(&CancellationToken::new())
            .unwrap(),
        None
    );
    for mode in ["matching", "nothing"] {
        run_git(path, &["config", "push.default", mode]);
        assert!(
            repo.configured_push_destination(&CancellationToken::new())
                .is_err()
        );
    }
    for spec in [
        "+refs/heads/dev:refs/heads/dev",
        "refs/heads/*:refs/heads/*",
    ] {
        run_git(path, &["config", "remote.origin.push", spec]);
        assert!(
            repo.configured_push_destination(&CancellationToken::new())
                .is_err()
        );
    }
    run_git(path, &["config", "branch.dev.pushRemote", "missing"]);
    assert!(
        repo.configured_push_destination(&CancellationToken::new())
            .is_err()
    );
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(repo.configured_push_destination(&cancelled).is_err());
}
