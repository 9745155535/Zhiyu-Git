use super::*;

fn backup(root: &Path, path: &Path) -> PathBuf {
    let backup = root.join("备用 remote.git");
    std::fs::create_dir(&backup).unwrap();
    git(&backup, &["init", "--bare", "-q", "-b", "main"]);
    git(path, &["remote", "add", "backup", backup.to_str().unwrap()]);
    backup
}

#[test]
fn checked_explicit_push_uses_only_the_reviewed_remote_and_keeps_tracking_and_dirty_files() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "推送 项目");
    let origin = local_remote(temp.path(), &path);
    let backup = backup(temp.path(), &path);
    git(&path, &["push", "-q", "origin", "main"]);
    git(&path, &["config", "branch.main.pushRemote", "origin"]);
    let origin_head = git(&origin, &["rev-parse", "refs/heads/main"]);
    std::fs::write(path.join("审批.txt"), "staged\n").unwrap();
    git(&path, &["add", "审批.txt"]);
    std::fs::write(path.join("审批.txt"), "working\n").unwrap();
    let index = git(&path, &["ls-files", "--stage"]);
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    let request = CheckedNetworkCommand::push_to(
        lifetime,
        read(&path),
        Upstream {
            remote: "backup".into(),
            branch: "feature/审批".into(),
        },
        false,
    )
    .unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(
        git(&backup, &["rev-parse", "refs/heads/feature/审批"]),
        git(&path, &["rev-parse", "HEAD"])
    );
    assert_eq!(git(&origin, &["rev-parse", "refs/heads/main"]), origin_head);
    assert_eq!(git(&path, &["config", "branch.main.remote"]), "origin");
    assert_eq!(
        git(&path, &["config", "branch.main.merge"]),
        "refs/heads/main"
    );
    assert_eq!(git(&path, &["config", "branch.main.pushRemote"]), "origin");
    assert_eq!(git(&path, &["ls-files", "--stage"]), index);
    assert_eq!(
        std::fs::read_to_string(path.join("审批.txt")).unwrap(),
        "working\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

fn prepared_pull(root: &Path) -> (PathBuf, String) {
    let path = fixture(root, "拉取 项目");
    let origin = local_remote(root, &path);
    let backup = backup(root, &path);
    git(&path, &["push", "-q", "origin", "main"]);
    let collaborator = root.join("协作者");
    git(
        root,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            collaborator.to_str().unwrap(),
        ],
    );
    git(&collaborator, &["config", "user.name", "Test"]);
    git(
        &collaborator,
        &["config", "user.email", "test@example.invalid"],
    );
    git(&collaborator, &["config", "commit.gpgsign", "false"]);
    std::fs::write(collaborator.join("来自备份.txt"), "remote\n").unwrap();
    git(&collaborator, &["add", "."]);
    git(&collaborator, &["commit", "-qm", "remote change"]);
    git(
        &collaborator,
        &[
            "push",
            "-q",
            backup.to_str().unwrap(),
            "HEAD:refs/heads/review/审批",
        ],
    );
    let head = git(&collaborator, &["rev-parse", "HEAD"]);
    git(
        &path,
        &[
            "remote",
            "set-url",
            "origin",
            root.join("不可用的来源.git").to_str().unwrap(),
        ],
    );
    (path, head)
}

#[test]
fn checked_explicit_pull_uses_its_source_and_changes_tracking_only_when_requested() {
    let temp = tempfile::tempdir().unwrap();
    let (path, head) = prepared_pull(temp.path());
    std::fs::write(path.join("本地.txt"), "local\n").unwrap();
    let source = Upstream {
        remote: "backup".into(),
        branch: "review/审批".into(),
    };
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    let request = CheckedNetworkCommand::pull_from(
        lifetime,
        read(&path),
        source.clone(),
        PullMode::FastForwardOnly,
        false,
    )
    .unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&path, &["config", "branch.main.remote"]), "origin");
    assert_eq!(
        git(&path, &["config", "branch.main.merge"]),
        "refs/heads/main"
    );
    let request = CheckedNetworkCommand::pull_from(
        lifetime,
        read(&path),
        source,
        PullMode::FastForwardOnly,
        true,
    )
    .unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Succeeded
    );
    assert_eq!(git(&path, &["config", "branch.main.remote"]), "backup");
    assert_eq!(
        git(&path, &["config", "branch.main.merge"]),
        "refs/heads/review/审批"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("本地.txt")).unwrap(),
        "local\n"
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn checked_explicit_destination_rejects_a_changed_push_policy_before_contacting_remotes() {
    let temp = tempfile::tempdir().unwrap();
    let path = fixture(temp.path(), "配置变更 项目");
    local_remote(temp.path(), &path);
    let backup = backup(temp.path(), &path);
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    let request = CheckedNetworkCommand::push_to(
        lifetime,
        read(&path),
        Upstream {
            remote: "backup".into(),
            branch: "main".into(),
        },
        false,
    )
    .unwrap();
    git(&path, &["config", "push.followTags", "true"]);
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Failed
    );
    assert!(git(&backup, &["for-each-ref"]).is_empty());
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn checked_explicit_pull_reports_completed_update_when_tracking_cannot_be_saved() {
    let temp = tempfile::tempdir().unwrap();
    let (path, head) = prepared_pull(temp.path());
    git(
        &path,
        &[
            "config",
            "remote.backup.fetch",
            "+refs/heads/other:refs/remotes/backup/other",
        ],
    );
    let (store, _events, id, lifetime) = store_with_inactive(temp.path(), &path);
    let request = CheckedNetworkCommand::pull_from(
        lifetime,
        read(&path),
        Upstream {
            remote: "backup".into(),
            branch: "review/审批".into(),
        },
        PullMode::FastForwardOnly,
        true,
    )
    .unwrap();
    dispatch(&store, id, &request);
    assert_eq!(
        finished(&store, id, &request),
        GitHookOperationStatus::Failed
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&path, &["config", "branch.main.remote"]), "origin");
    assert!(
        store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == id)
            .unwrap()
            .feedback
            .last_error
            .as_ref()
            .unwrap()
            .contains("The update completed")
    );
    store.shutdown_for_test().recv().unwrap();
}
