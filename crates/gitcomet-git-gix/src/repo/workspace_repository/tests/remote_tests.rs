use super::*;

#[test]
fn enabled_worktree_configuration_without_an_optional_file_is_a_valid_copy_source() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    git(&source, &["config", "extensions.worktreeConfig", "true"]);
    assert!(!source.join(".git/config.worktree").exists());
    let original_index = std::fs::read(source.join(".git/index")).unwrap();
    let target = temp.path().join("private");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&target, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&target, &["branch", "--show-current"]), "dev");
    assert_eq!(
        std::fs::read(target.join("文件.txt")).unwrap(),
        std::fs::read(source.join("文件.txt")).unwrap()
    );
    assert_eq!(
        git(&target, &["remote", "get-url", "origin"]),
        git(&source, &["remote", "get-url", "origin"])
    );
    assert_eq!(
        std::fs::read(source.join(".git/index")).unwrap(),
        original_index
    );
    assert!(!source.join(".git/config.worktree").exists());
}

#[test]
fn push_only_and_multiple_url_remotes_keep_every_destination_and_their_scope() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    for name in ["upload-a.git", "upload-b.git"] {
        let path = temp.path().join(name);
        std::fs::create_dir(&path).unwrap();
        git(&path, &["init", "-q", "--bare"]);
        git(
            &source,
            &[
                "config",
                "--add",
                "remote.upload.pushurl",
                &format!("../{name}"),
            ],
        );
    }
    for url in [
        "https://example.invalid/a.git",
        "https://example.invalid/b.git",
    ] {
        git(&source, &["config", "--add", "remote.fanout.url", url]);
    }
    let target = temp.path().join("private");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&target, &CancellationToken::new())
        .unwrap();
    assert!(
        !command(&target, &["config", "--get", "remote.upload.url"])
            .status
            .success()
    );
    let pushes = git(&target, &["remote", "get-url", "--push", "--all", "upload"]);
    assert_eq!(pushes.lines().count(), 2);
    for (actual, name) in pushes.lines().zip(["upload-a.git", "upload-b.git"]) {
        assert_eq!(
            Path::new(actual).canonicalize().unwrap(),
            temp.path().join(name).canonicalize().unwrap()
        );
    }
    git(&target, &["push", "upload", "dev"]);
    for name in ["upload-a.git", "upload-b.git"] {
        assert_eq!(
            git(&temp.path().join(name), &["rev-parse", "refs/heads/dev"]),
            git(&source, &["rev-parse", "dev"])
        );
    }
    assert_eq!(
        git(&target, &["remote", "get-url", "--all", "fanout"]),
        git(&source, &["remote", "get-url", "--all", "fanout"])
    );
    assert_eq!(
        git(&target, &["remote", "get-url", "--push", "--all", "fanout"]),
        git(&source, &["remote", "get-url", "--push", "--all", "fanout"])
    );
    assert_eq!(
        git(&source, &["config", "--get-all", "remote.upload.pushurl"]),
        "../upload-a.git\n../upload-b.git"
    );
}

#[test]
fn multiline_remote_urls_stop_the_copy_before_creating_a_misleading_destination() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    git(
        &source,
        &[
            "config",
            "remote.origin.url",
            "https://example.invalid/a\nhttps://example.invalid/b",
        ],
    );
    let target = temp.path().join("private");
    let error = GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&target, &CancellationToken::new())
        .unwrap_err();
    assert!(error.to_string().contains("must fit on one line"));
    assert!(!target.exists());
    assert_eq!(
        git(&source, &["config", "remote.origin.url"]),
        "https://example.invalid/a\nhttps://example.invalid/b"
    );
}

#[test]
fn relative_fetch_and_push_urls_keep_the_original_destinations_in_another_directory() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    for name in ["fetch.git", "push.git"] {
        std::fs::create_dir(temp.path().join(name)).unwrap();
        git(&temp.path().join(name), &["init", "-q", "--bare"]);
    }
    git(&source, &["remote", "set-url", "origin", "../fetch.git"]);
    git(
        &source,
        &["remote", "set-url", "--push", "origin", "../push.git"],
    );
    git(&source, &["push", "../fetch.git", "dev"]);
    git(&source, &["config", "push.default", "current"]);
    git(&source, &["config", "pull.rebase", "true"]);
    let container = temp.path().join("another place");
    std::fs::create_dir(&container).unwrap();
    let target = container.join("private");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&target, &CancellationToken::new())
        .unwrap();
    let fetch = git(&target, &["remote", "get-url", "origin"]);
    let push = git(&target, &["remote", "get-url", "--push", "origin"]);
    assert_eq!(
        Path::new(&fetch).canonicalize().unwrap(),
        temp.path().join("fetch.git").canonicalize().unwrap()
    );
    assert_eq!(
        Path::new(&push).canonicalize().unwrap(),
        temp.path().join("push.git").canonicalize().unwrap()
    );
    git(&target, &["fetch", "origin"]);
    git(&target, &["push", "origin", "dev"]);
    assert_eq!(
        git(
            &temp.path().join("push.git"),
            &["rev-parse", "refs/heads/dev"]
        ),
        git(&source, &["rev-parse", "dev"])
    );
    assert_eq!(git(&target, &["config", "push.default"]), "current");
    assert_eq!(git(&target, &["config", "pull.rebase"]), "true");
    assert_eq!(
        git(&source, &["remote", "get-url", "origin"]),
        "../fetch.git"
    );
    assert_eq!(
        git(&source, &["remote", "get-url", "--push", "origin"]),
        "../push.git"
    );
}

#[test]
fn local_url_rewrites_keep_distinct_effective_push_destinations_without_seed_paths() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    git(
        &source,
        &["remote", "set-url", "origin", "team:backend.git"],
    );
    git(&source, &["config", "--unset-all", "remote.origin.pushurl"]);
    git(
        &source,
        &[
            "config",
            "url.https://fetch.example.invalid/.insteadOf",
            "team:",
        ],
    );
    git(
        &source,
        &[
            "config",
            "url.ssh://push.example.invalid/.pushInsteadOf",
            "team:",
        ],
    );
    let target = temp.path().join("private");
    copy(
        &source,
        &target,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    for push in [false, true] {
        let args = if push {
            vec!["remote", "get-url", "--push", "origin"]
        } else {
            vec!["remote", "get-url", "origin"]
        };
        assert_eq!(git(&target, &args), git(&source, &args));
    }
    assert_eq!(
        git(&target, &["remote", "get-url", "origin"]),
        "https://fetch.example.invalid/backend.git"
    );
    assert_eq!(
        git(&target, &["remote", "get-url", "--push", "origin"]),
        "ssh://push.example.invalid/backend.git"
    );
    assert_eq!(git(&target, &["branch", "--show-current"]), "dev");
}
