use super::*;

fn host(root: &Path) -> PathBuf {
    let host = root.join("父级 Git 目录");
    std::fs::create_dir(&host).unwrap();
    git(&host, &["init", "-q", "-b", "host-main"]);
    for (key, value) in [
        ("user.name", "Host"),
        ("user.email", "host@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&host, &["config", key, value]);
    }
    std::fs::write(host.join("宿主.txt"), "host committed\n").unwrap();
    std::fs::write(host.join(".gitignore"), "/hub-oa/\n/hub-oa-h5/\n").unwrap();
    git(&host, &["add", "."]);
    git(&host, &["commit", "-qm", "host only"]);
    host
}

fn child_source(root: &Path, host: &Path, name: &str) -> PathBuf {
    let original = source(root);
    let child = host.join(name);
    std::fs::rename(original, &child).unwrap();
    child
}

fn fingerprint(repo: &Path) -> (String, Vec<u8>, Vec<u8>, String) {
    (
        git(repo, &["rev-parse", "HEAD"]),
        std::fs::read(repo.join(".git/index")).unwrap(),
        std::fs::read(repo.join(".git/config")).unwrap(),
        git(repo, &["status", "--porcelain=v2", "--untracked-files=all"]),
    )
}

fn dirty(repo: &Path, file: &str) {
    std::fs::write(repo.join(file), "staged content\n").unwrap();
    git(repo, &["add", "--", file]);
    std::fs::write(repo.join(file), "working content\n").unwrap();
    std::fs::write(repo.join("保留未跟踪.txt"), "untracked content\n").unwrap();
}

#[test]
fn parent_git_host_prepares_two_child_projects_without_copying_host_refs_or_dirtying_either_repository()
 {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path());
    let first = child_source(temp.path(), &host, "hub-oa");
    let second = child_source(temp.path(), &host, "hub-oa-h5");
    git(
        &second,
        &[
            "config",
            "remote.origin.url",
            "https://example.invalid/frontend.git",
        ],
    );
    std::fs::write(first.join("文件.txt"), "first local commit\n").unwrap();
    git(&first, &["add", "--", "文件.txt"]);
    git(&first, &["commit", "-qm", "unpublished source commit"]);
    dirty(&first, "文件.txt");
    dirty(&second, "文件.txt");
    dirty(&host, "宿主.txt");
    // An unrelated host gitlink is not a submodule of either copied project.
    let host_head = git(&host, &["rev-parse", "HEAD"]);
    git(
        &host,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{host_head},unrelated-module"),
        ],
    );
    let host_before = fingerprint(&host);
    let sources_before = [fingerprint(&first), fingerprint(&second)];
    let source_excludes = [
        std::fs::read(first.join(".git/info/exclude")).unwrap(),
        std::fs::read(second.join(".git/info/exclude")).unwrap(),
    ];
    let host_exclude = host.join(".git/info/exclude");
    let original = b"# parent-only bytes \xff\r\n/cache/";
    std::fs::write(&host_exclude, original).unwrap();
    let one = destination(&host, "wf 后端");
    let two = destination(&host, "wf 前端");
    copy(
        &first,
        &one,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    clone_head(&second, &two).unwrap();
    assert_eq!(git(&one, &["rev-parse", "HEAD"]), sources_before[0].0);
    assert_eq!(git(&two, &["rev-parse", "HEAD"]), sources_before[1].0);
    assert!(
        !command(&one, &["show-ref", "--verify", "refs/heads/host-main"])
            .status
            .success()
    );
    assert_eq!(
        std::fs::read_to_string(one.join("文件.txt")).unwrap(),
        "first local commit\n"
    );
    assert_eq!(
        std::fs::read_to_string(two.join("文件.txt")).unwrap(),
        "base\n"
    );
    assert!(!one.join("保留未跟踪.txt").exists() && !two.join("保留未跟踪.txt").exists());
    assert!(git(&one, &["status", "--porcelain"]).is_empty());
    assert!(git(&two, &["status", "--porcelain"]).is_empty());
    assert_eq!(fingerprint(&host), host_before);
    for (index, repo) in [&first, &second].into_iter().enumerate() {
        assert_eq!(fingerprint(repo), sources_before[index]);
        assert_eq!(
            std::fs::read(repo.join(".git/info/exclude")).unwrap(),
            source_excludes[index]
        );
        let target = [&one, &two][index];
        assert_eq!(
            git(target, &["remote", "get-url", "origin"]),
            git(repo, &["remote", "get-url", "origin"])
        );
    }
    assert_eq!(
        std::fs::read(host_exclude).unwrap(),
        [original.as_slice(), b"\n/.zhiyu/workspaces/\n"].concat()
    );
    assert!(!host.join(".git/info/exclude.lock").exists());
}

#[test]
fn child_source_can_host_its_own_namespace_below_a_separate_parent_git_repository() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path());
    let child = child_source(temp.path(), &host, "hub-oa");
    dirty(&child, "文件.txt");
    let parent_before = fingerprint(&host);
    let child_before = fingerprint(&child);
    let parent_exclude = std::fs::read(host.join(".git/info/exclude")).unwrap();
    let target = destination(&child, "单项目入口");
    clone_head(&child, &target).unwrap();
    assert_eq!(fingerprint(&host), parent_before);
    assert_eq!(fingerprint(&child), child_before);
    assert_eq!(
        std::fs::read(host.join(".git/info/exclude")).unwrap(),
        parent_exclude
    );
    assert!(
        command(
            &child,
            &["check-ignore", "--quiet", "--", ".zhiyu/workspaces/"]
        )
        .status
        .success()
    );
    assert_eq!(git(&target, &["rev-parse", "HEAD"]), child_before.0);
    assert_eq!(
        std::fs::read_to_string(target.join("文件.txt")).unwrap(),
        "base\n"
    );
}

#[test]
fn independent_parent_host_accepts_an_external_source_and_uses_only_that_sources_branch() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path());
    let source = source(temp.path());
    dirty(&source, "文件.txt");
    let before = fingerprint(&source);
    let source_exclude = std::fs::read(source.join(".git/info/exclude")).unwrap();
    let host_before = fingerprint(&host);
    let target = destination(&host, "外部来源");
    copy(
        &source,
        &target,
        WorktreeCheckout::Existing {
            reference: "功能/审批".into(),
        },
    );
    assert_eq!(git(&target, &["branch", "--show-current"]), "功能/审批");
    assert_eq!(
        git(&target, &["rev-parse", "HEAD"]),
        git(&source, &["rev-parse", "refs/heads/功能/审批"])
    );
    assert_eq!(fingerprint(&source), before);
    assert_eq!(fingerprint(&host), host_before);
    assert_eq!(
        std::fs::read(source.join(".git/info/exclude")).unwrap(),
        source_exclude
    );
    for remote in ["origin", "upstream", "backup"] {
        assert_eq!(
            git(&target, &["remote", "get-url", remote]),
            git(&source, &["remote", "get-url", remote])
        );
        assert_eq!(
            git(&target, &["remote", "get-url", "--push", remote]),
            git(&source, &["remote", "get-url", "--push", remote])
        );
    }
}

#[test]
fn parent_host_tracked_namespace_is_refused_before_exclusion_or_clone() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path());
    let source = source(temp.path());
    let target = destination(&host, "被跟踪目录");
    std::fs::write(host.join(".zhiyu/workspaces/tracked.txt"), "host tracked\n").unwrap();
    git(&host, &["add", "--", ".zhiyu/workspaces/tracked.txt"]);
    let exclude = std::fs::read(host.join(".git/info/exclude")).unwrap();
    let before = fingerprint(&host);
    let source_before = fingerprint(&source);
    let error = clone_head(&source, &target).unwrap_err().to_string();
    assert!(error.contains("contains tracked files"), "{error}");
    assert_eq!(fingerprint(&host), before);
    git(&host, &["commit", "-qm", "host tracked namespace"]);
    git(
        &host,
        &[
            "rm",
            "--cached",
            "-q",
            "--",
            ".zhiyu/workspaces/tracked.txt",
        ],
    );
    let before = fingerprint(&host);
    assert!(
        clone_head(&source, &target).is_err(),
        "staged removal does not remove HEAD ownership"
    );
    assert_eq!(fingerprint(&host), before);
    assert_eq!(fingerprint(&source), source_before);
    assert!(!target.exists());
    assert_eq!(
        std::fs::read(host.join(".git/info/exclude")).unwrap(),
        exclude
    );
    assert_eq!(
        std::fs::read_to_string(host.join(".zhiyu/workspaces/tracked.txt")).unwrap(),
        "host tracked\n"
    );
}

#[test]
fn parent_host_rejects_existing_ordinary_nested_and_linked_namespace_targets() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path());
    let source = source(temp.path());
    let before = fingerprint(&source);
    let exclude = std::fs::read(host.join(".git/info/exclude")).unwrap();
    let ordinary = host.join("ordinary");
    std::fs::create_dir(&ordinary).unwrap();
    assert!(clone_head(&source, &ordinary.join("new-copy")).is_err());
    let target = destination(&host, "已有副本");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("keep.txt"), "original checkout").unwrap();
    assert!(clone_head(&source, &target).is_err());
    assert_eq!(
        std::fs::read_to_string(target.join("keep.txt")).unwrap(),
        "original checkout"
    );
    let outside = temp.path().join("外部链接目标");
    std::fs::create_dir(&outside).unwrap();
    std::fs::create_dir_all(outside.join("space")).unwrap();
    directory_link(&outside, &host.join(".zhiyu/workspaces/linked"));
    assert!(
        clone_head(
            &source,
            &host.join(".zhiyu/workspaces/linked/space/new-copy")
        )
        .is_err()
    );
    assert!(!outside.join("space/new-copy").exists());
    assert_eq!(
        std::fs::read(host.join(".git/info/exclude")).unwrap(),
        exclude
    );
    assert_eq!(fingerprint(&source), before);
}

#[test]
fn exact_hooks_only_container_remains_untouched_while_child_projects_clone_into_its_namespace() {
    let temp = tempfile::tempdir().unwrap();
    let container = temp.path().join("共享hooks 父目录");
    let hooks = container.join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook_bytes = b"#!/bin/sh\n# user hooks \xff\r\nexit 0\n";
    std::fs::write(hooks.join("pre-commit"), hook_bytes).unwrap();
    let first = child_source(temp.path(), &container, "hub-oa");
    let second = child_source(temp.path(), &container, "hub-oa-h5");
    dirty(&first, "文件.txt");
    dirty(&second, "文件.txt");
    let first_before = fingerprint(&first);
    let second_before = fingerprint(&second);
    let source_exclude = std::fs::read(first.join(".git/info/exclude")).unwrap();
    let refs_before = [git(&first, &["show-ref"]), git(&second, &["show-ref"])];
    let one = destination(&container, "wf-one");
    let two = destination(&container, "wf-two");
    clone_head(&first, &one).unwrap();
    copy(
        &second,
        &two,
        WorktreeCheckout::Existing {
            reference: "功能/审批".into(),
        },
    );
    assert_eq!(fingerprint(&first), first_before);
    assert_eq!(fingerprint(&second), second_before);
    assert_eq!(git(&first, &["show-ref"]), refs_before[0]);
    assert_eq!(git(&second, &["show-ref"]), refs_before[1]);
    assert_eq!(
        std::fs::read(first.join(".git/info/exclude")).unwrap(),
        source_exclude
    );
    assert_eq!(std::fs::read(hooks.join("pre-commit")).unwrap(), hook_bytes);
    let git_entries: Vec<_> = std::fs::read_dir(container.join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    let hook_entries: Vec<_> = std::fs::read_dir(hooks)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(git_entries, vec![std::ffi::OsString::from("hooks")]);
    assert_eq!(hook_entries, vec![std::ffi::OsString::from("pre-commit")]);
    assert_eq!(
        std::fs::read_to_string(one.join("文件.txt")).unwrap(),
        "base\n"
    );
    assert_eq!(git(&two, &["branch", "--show-current"]), "功能/审批");
    assert!(git(&one, &["status", "--porcelain"]).is_empty());
    assert!(git(&two, &["status", "--porcelain"]).is_empty());
}

#[test]
fn empty_unknown_and_partial_git_markers_are_not_hooks_only_exemptions() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let source_before = fingerprint(&source);
    for marker in ["empty", "unknown", "partial"] {
        let container = temp.path().join(marker);
        let git_dir = container.join(".git");
        std::fs::create_dir_all(&git_dir).unwrap();
        if marker == "unknown" {
            std::fs::create_dir(git_dir.join("hooks")).unwrap();
            std::fs::write(git_dir.join("keep.txt"), "unknown metadata").unwrap();
        } else if marker == "partial" {
            std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        let before: Vec<_> = std::fs::read_dir(&git_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        let target = destination(&container, "no-exemption");
        assert!(
            clone_head(&source, &target).is_err(),
            "marker {marker} must not be mistaken for a normal container"
        );
        assert!(!target.exists());
        let after: Vec<_> = std::fs::read_dir(&git_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(before, after);
        assert!(!git_dir.join("info").exists());
        assert_eq!(fingerprint(&source), source_before);
    }
}
