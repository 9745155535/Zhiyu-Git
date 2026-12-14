use super::*;

#[path = "host_location.rs"]
mod host_location;

fn destination(source: &Path, space: &str) -> PathBuf {
    let parent = source.join(".zhiyu/workspaces").join(space);
    std::fs::create_dir_all(&parent).unwrap();
    parent.join("中文 项目")
}

fn clone_head(
    source: &Path,
    destination: &Path,
) -> gitcomet_core::services::Result<gitcomet_core::services::CommandOutput> {
    GixBackend
        .open(source)
        .unwrap()
        .clone_workspace_repository_head(destination, &CancellationToken::new())
}

#[test]
fn nested_committed_clone_preserves_source_edits_index_stash_and_exclude_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    std::fs::write(source.join("文件.txt"), "source stash\n").unwrap();
    git(&source, &["stash", "push", "-m", "kept source stash"]);
    std::fs::write(source.join("文件.txt"), "local commit\n").unwrap();
    git(&source, &["add", "--", "文件.txt"]);
    git(&source, &["commit", "-qm", "unpublished"]);
    let head = git(&source, &["rev-parse", "HEAD"]);
    std::fs::write(source.join("文件.txt"), "partial staged\n").unwrap();
    git(&source, &["add", "--", "文件.txt"]);
    std::fs::write(source.join("文件.txt"), "partial working\n").unwrap();
    std::fs::write(source.join("新文件.txt"), "untracked only\n").unwrap();
    let status = git(
        &source,
        &["status", "--porcelain=v2", "--untracked-files=all"],
    );
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let config = std::fs::read(source.join(".git/config")).unwrap();
    let stash = git(&source, &["stash", "list"]);
    let exclude = source.join(".git/info/exclude");
    let original = b"# existing bytes \xff\r\n/user-cache/";
    std::fs::write(&exclude, original).unwrap();
    let first = destination(&source, "日常 开发");
    clone_head(&source, &first).unwrap();
    assert_eq!(git(&first, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&first, &["branch", "--show-current"]), "dev");
    assert_eq!(
        std::fs::read_to_string(first.join("文件.txt")).unwrap(),
        "local commit\n"
    );
    assert!(!first.join("新文件.txt").exists());
    assert!(git(&first, &["status", "--porcelain"]).is_empty());
    assert!(git(&first, &["stash", "list"]).is_empty());
    assert!(!first.join(".zhiyu").exists());
    let rule = std::fs::read(&exclude).unwrap();
    assert!(
        rule.starts_with(original),
        "existing non-UTF8 comments and rules must remain byte-for-byte"
    );
    assert_eq!(
        rule,
        [original.as_slice(), b"\n/.zhiyu/workspaces/\n"].concat()
    );
    let second = destination(&source, "功能 开发");
    copy(
        &source,
        &second,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    assert_eq!(
        std::fs::read(&exclude).unwrap(),
        rule,
        "reuse the effective directory rule"
    );
    git(&first, &["checkout", "-q", "功能/审批"]);
    assert_eq!(git(&second, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&source, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), head);
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(std::fs::read(source.join(".git/config")).unwrap(), config);
    assert_eq!(
        std::fs::read_to_string(source.join("文件.txt")).unwrap(),
        "partial working\n"
    );
    assert_eq!(
        std::fs::read_to_string(source.join("新文件.txt")).unwrap(),
        "untracked only\n"
    );
    assert_eq!(git(&source, &["stash", "list"]), stash);
    assert_eq!(
        git(
            &source,
            &["status", "--porcelain=v2", "--untracked-files=all"]
        ),
        status
    );
    assert!(!source.join(".git/info/exclude.lock").exists());
}

#[test]
fn nested_clone_keeps_a_clean_source_clean_and_reuses_existing_ignore_rules() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let exclude = source.join(".git/info/exclude");
    let bytes = b"# user rule\r\n/.zhiyu/\r\n";
    std::fs::write(&exclude, bytes).unwrap();
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let target = destination(&source, "已有排除规则");
    clone_head(&source, &target).unwrap();
    assert!(git(&source, &["status", "--porcelain", "--untracked-files=all"]).is_empty());
    assert!(
        command(
            &source,
            &["check-ignore", "--quiet", "--", ".zhiyu/workspaces/"]
        )
        .status
        .success()
    );
    assert_eq!(std::fs::read(&exclude).unwrap(), bytes);
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
}

#[test]
fn nested_clone_rejects_local_file_copy_generic_nested_git_metadata_and_existing_targets() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let repo = GixBackend.open(&source).unwrap();
    let exclude = std::fs::read(source.join(".git/info/exclude")).unwrap();
    let nested = destination(&source, "禁止本地文件复制");
    assert!(
        repo.copy_workspace_repository(&nested, &CancellationToken::new())
            .is_err()
    );
    for target in [
        source.join("ordinary"),
        source.join(".git/info/new-copy"),
        source.join(".zhiyu/workspaces"),
        nested.parent().unwrap().join("../escape"),
    ] {
        assert!(
            clone_head(&source, &target).is_err(),
            "refuse {}",
            target.display()
        );
    }
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("keep"), "existing").unwrap();
    assert!(clone_head(&source, &nested).is_err());
    assert_eq!(
        std::fs::read_to_string(nested.join("keep")).unwrap(),
        "existing"
    );
    assert_eq!(
        std::fs::read(source.join(".git/info/exclude")).unwrap(),
        exclude
    );
}

#[test]
fn nested_clone_refuses_tracked_namespace_in_index_head_or_selected_branch() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let target = destination(&source, "待准备空间");
    let tracked = source.join(".zhiyu/workspaces/tracked.txt");
    std::fs::write(&tracked, "versioned\n").unwrap();
    git(&source, &["add", "--", ".zhiyu/workspaces/tracked.txt"]);
    let exclude = std::fs::read(source.join(".git/info/exclude")).unwrap();
    let index = std::fs::read(source.join(".git/index")).unwrap();
    assert!(clone_head(&source, &target).is_err());
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    git(&source, &["commit", "-qm", "tracked namespace"]);
    git(
        &source,
        &["rm", "-q", "--", ".zhiyu/workspaces/tracked.txt"],
    );
    assert!(
        clone_head(&source, &target).is_err(),
        "HEAD tracking must not be hidden by a staged deletion"
    );
    git(&source, &["reset", "--hard", "HEAD"]);
    git(&source, &["checkout", "-q", "功能/审批"]);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    assert!(
        GixBackend
            .open(&source)
            .unwrap()
            .clone_workspace_repository(
                &target,
                &WorktreeCheckout::Existing {
                    reference: "dev".into()
                },
                &CancellationToken::new()
            )
            .is_err()
    );
    assert!(!target.exists());
    assert_eq!(
        std::fs::read(source.join(".git/info/exclude")).unwrap(),
        exclude
    );
}

#[test]
fn nested_clone_refuses_gitlinks_and_exclude_lock_conflicts_without_touching_them() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let target = destination(&source, "锁测试");
    let exclude = std::fs::read(source.join(".git/info/exclude")).unwrap();
    let lock = source.join(".git/info/exclude.lock");
    std::fs::write(&lock, "another process owns this lock").unwrap();
    let error = clone_head(&source, &target).unwrap_err().to_string();
    assert!(error.contains("exclude"), "{error}");
    assert_eq!(
        std::fs::read_to_string(&lock).unwrap(),
        "another process owns this lock"
    );
    assert_eq!(
        std::fs::read(source.join(".git/info/exclude")).unwrap(),
        exclude
    );
    std::fs::remove_file(lock).unwrap();
    let head = git(&source, &["rev-parse", "HEAD"]);
    git(
        &source,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{head},submodule"),
        ],
    );
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let error = clone_head(&source, &target).unwrap_err().to_string();
    assert!(error.contains("submodules"), "{error}");
    assert!(!target.exists());
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(
        std::fs::read(source.join(".git/info/exclude")).unwrap(),
        exclude
    );
}

#[test]
fn nested_clone_refuses_ignore_rules_that_reinclude_the_namespace() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let target = destination(&source, "禁止重新包含");
    std::fs::write(source.join(".gitignore"), "!/.zhiyu/workspaces/\n").unwrap();
    let ignore = std::fs::read(source.join(".gitignore")).unwrap();
    let error = clone_head(&source, &target).unwrap_err().to_string();
    assert!(error.contains("ignore rules override"), "{error}");
    assert!(!target.exists());
    assert_eq!(std::fs::read(source.join(".gitignore")).unwrap(), ignore);
    assert!(!source.join(".git/info/exclude.lock").exists());
}

fn directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
}

#[test]
fn nested_clone_refuses_namespace_and_git_info_directory_links() {
    for namespace_link in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let source = source(temp.path());
        let outside = temp.path().join("不允许修改的 外部目录");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), "outside original").unwrap();
        let target = if namespace_link {
            directory_link(&outside, &source.join(".zhiyu"));
            std::fs::create_dir_all(outside.join("workspaces/开发")).unwrap();
            source.join(".zhiyu/workspaces/开发/不许克隆")
        } else {
            std::fs::rename(source.join(".git/info"), source.join(".git/original-info")).unwrap();
            directory_link(&outside, &source.join(".git/info"));
            destination(&source, "元数据链接")
        };
        let index = std::fs::read(source.join(".git/index")).unwrap();
        assert!(clone_head(&source, &target).is_err());
        assert!(!target.exists());
        assert!(!outside.join("exclude").exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("keep.txt")).unwrap(),
            "outside original"
        );
        assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    }
}

#[test]
fn nested_clone_refuses_an_exclude_file_symlink_without_overwriting_its_target() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let target = destination(&source, "排除文件链接");
    let outside = temp.path().join("other-repository-exclude");
    std::fs::write(&outside, "# keep another repository's exclusions\n").unwrap();
    std::fs::remove_file(source.join(".git/info/exclude")).unwrap();
    if !gitcomet_core::test_support::symlink::file(&outside, source.join(".git/info/exclude")) {
        return;
    }
    assert!(clone_head(&source, &target).is_err());
    assert!(!target.exists());
    assert_eq!(
        std::fs::read_to_string(outside).unwrap(),
        "# keep another repository's exclusions\n"
    );
}
