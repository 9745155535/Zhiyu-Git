use crate::GixBackend;
mod clean_head;
mod nested_location;
mod remote_tests;
mod source_diagnostic;
use gitcomet_core::services::{CancellationToken, GitBackend, WorktreeCheckout};
use std::{
    path::{Path, PathBuf},
    process::Output,
};

fn command(root: &Path, args: &[&str]) -> Output {
    crate::util::git_workdir_cmd_for(root)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .unwrap()
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = command(root, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn source(root: &Path) -> PathBuf {
    let path = root.join("原始 项目");
    std::fs::create_dir(&path).unwrap();
    git(&path, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&path, &["config", key, value]);
    }
    std::fs::write(path.join("文件.txt"), "base\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-qm", "base"]);
    git(&path, &["branch", "功能/审批"]);
    for remote in ["origin", "upstream", "backup"] {
        git(
            &path,
            &[
                "remote",
                "add",
                remote,
                &format!("https://example.invalid/{remote}.git"),
            ],
        );
        git(
            &path,
            &[
                "config",
                &format!("remote.{remote}.pushurl"),
                &format!("ssh://example.invalid/{remote}-push.git"),
            ],
        );
    }
    git(&path, &["update-ref", "refs/remotes/origin/dev", "HEAD"]);
    git(&path, &["config", "branch.dev.remote", "origin"]);
    git(&path, &["config", "branch.dev.merge", "refs/heads/dev"]);
    git(&path, &["config", "branch.dev.pushRemote", "backup"]);
    path
}

fn copy(source: &Path, destination: &Path, checkout: WorktreeCheckout) {
    GixBackend
        .open(source)
        .unwrap()
        .clone_workspace_repository(destination, &checkout, &CancellationToken::new())
        .unwrap();
}

#[test]
fn current_checkout_copy_preserves_partial_index_untracked_deletions_and_entire_stash_stack() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    for message in ["first stash", "second stash"] {
        std::fs::write(source.join("文件.txt"), message).unwrap();
        git(&source, &["stash", "push", "-m", message]);
    }
    std::fs::write(source.join("删除.txt"), "delete later\n").unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-qm", "deletion fixture"]);
    std::fs::remove_file(source.join("删除.txt")).unwrap();
    std::fs::write(source.join("文件.txt"), "staged\n").unwrap();
    git(&source, &["add", "文件.txt"]);
    std::fs::write(source.join("文件.txt"), "unstaged\n").unwrap();
    std::fs::write(source.join("未跟踪.txt"), "untracked\n").unwrap();
    git(&source, &["update-index", "--split-index"]);
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let status = git(&source, &["status", "--porcelain=v2"]);
    let stash = git(&source, &["stash", "list"]);
    let target = temp.path().join("独立 副本");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&target, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&target, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&target, &["status", "--porcelain=v2"]), status);
    assert_eq!(git(&target, &["show", ":文件.txt"]), "staged");
    assert_eq!(
        std::fs::read_to_string(target.join("文件.txt")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(
        std::fs::read_to_string(target.join("未跟踪.txt")).unwrap(),
        "untracked\n"
    );
    assert!(!target.join("删除.txt").exists());
    assert_eq!(git(&target, &["stash", "list"]), stash);
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(git(&source, &["status", "--porcelain=v2"]), status);
    git(&target, &["stash", "drop", "stash@{1}"]);
    assert_eq!(git(&source, &["stash", "list"]), stash);
    git(&target, &["add", "."]);
    git(&target, &["commit", "-qm", "private changes"]);
    assert_ne!(
        git(&target, &["rev-parse", "dev"]),
        git(&source, &["rev-parse", "dev"])
    );
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
}

#[test]
fn current_checkout_copy_supports_unborn_and_detached_heads() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("unborn");
    std::fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q", "-b", "dev"]);
    git(&source, &["config", "user.name", "Test"]);
    git(&source, &["config", "user.email", "test@example.invalid"]);
    std::fs::write(source.join("new.txt"), "staged\n").unwrap();
    git(&source, &["add", "."]);
    let unborn = temp.path().join("unborn-copy");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&unborn, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&unborn, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&unborn, &["show", ":new.txt"]), "staged");
    git(
        &source,
        &["-c", "commit.gpgsign=false", "commit", "-qm", "base"],
    );
    git(&source, &["checkout", "--detach", "HEAD"]);
    let detached = temp.path().join("detached-copy");
    GixBackend
        .open(&source)
        .unwrap()
        .copy_workspace_repository(&detached, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&detached, &["branch", "--show-current"]), "");
    assert_eq!(
        git(&detached, &["rev-parse", "HEAD"]),
        git(&source, &["rev-parse", "HEAD"])
    );
}

#[test]
fn same_named_branches_and_remote_configuration_are_independent_between_spaces() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    std::fs::write(source.join("文件.txt"), "source staged\n").unwrap();
    git(&source, &["add", "."]);
    std::fs::write(source.join("文件.txt"), "source unstaged\n").unwrap();
    let source_index = std::fs::read(source.join(".git/index")).unwrap();
    let source_head = git(&source, &["rev-parse", "HEAD"]);
    let a = temp.path().join("日常 开发");
    let b = temp.path().join("功能 开发");
    for destination in [&a, &b] {
        copy(
            &source,
            destination,
            WorktreeCheckout::Existing {
                reference: "dev".into(),
            },
        );
        assert_eq!(git(destination, &["branch", "--show-current"]), "dev");
        assert_eq!(git(destination, &["remote"]), "backup\norigin\nupstream");
        for remote in ["origin", "upstream", "backup"] {
            assert_eq!(
                git(destination, &["config", &format!("remote.{remote}.url")]),
                format!("https://example.invalid/{remote}.git")
            );
            assert_eq!(
                git(
                    destination,
                    &["config", &format!("remote.{remote}.pushurl")]
                ),
                format!("ssh://example.invalid/{remote}-push.git")
            );
        }
        assert_eq!(git(destination, &["config", "branch.dev.remote"]), "origin");
        assert_eq!(
            git(destination, &["config", "branch.dev.merge"]),
            "refs/heads/dev"
        );
        assert_eq!(
            git(destination, &["config", "branch.dev.pushRemote"]),
            "backup"
        );
        assert!(destination.join(".git").is_dir());
        assert!(!destination.join(".git/objects/info/alternates").exists());
    }
    assert_ne!(
        GixBackend.open(&a).unwrap().common_dir(),
        GixBackend.open(&b).unwrap().common_dir()
    );
    std::fs::write(b.join("文件.txt"), "B unstaged\n").unwrap();
    std::fs::write(b.join("B新增.txt"), "B untracked\n").unwrap();
    let b_index = std::fs::read(b.join(".git/index")).unwrap();
    let b_head = git(&b, &["rev-parse", "HEAD"]);
    std::fs::write(a.join("文件.txt"), "A commit\n").unwrap();
    git(&a, &["add", "."]);
    git(&a, &["commit", "-qm", "A only"]);
    std::fs::write(a.join("文件.txt"), "A stash\n").unwrap();
    git(&a, &["stash", "push", "-qm", "A private stash"]);
    git(&a, &["checkout", "功能/审批"]);
    git(
        &a,
        &[
            "remote",
            "set-url",
            "origin",
            "https://example.invalid/A-only.git",
        ],
    );
    assert_eq!(git(&b, &["rev-parse", "HEAD"]), b_head);
    assert_eq!(git(&b, &["branch", "--show-current"]), "dev");
    assert_eq!(std::fs::read(b.join(".git/index")).unwrap(), b_index);
    assert_eq!(
        std::fs::read_to_string(b.join("文件.txt")).unwrap(),
        "B unstaged\n"
    );
    assert_eq!(
        std::fs::read_to_string(b.join("B新增.txt")).unwrap(),
        "B untracked\n"
    );
    assert!(git(&b, &["stash", "list"]).is_empty());
    assert_eq!(
        git(&b, &["remote", "get-url", "origin"]),
        "https://example.invalid/origin.git"
    );
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), source_head);
    assert_eq!(
        std::fs::read(source.join(".git/index")).unwrap(),
        source_index
    );
    assert_eq!(
        std::fs::read_to_string(source.join("文件.txt")).unwrap(),
        "source unstaged\n"
    );
}

#[test]
fn merge_and_rebase_conflicts_remain_inside_their_own_repository() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let a = temp.path().join("空间A");
    let b = temp.path().join("空间B");
    for destination in [&a, &b] {
        copy(
            &source,
            destination,
            WorktreeCheckout::Existing {
                reference: "dev".into(),
            },
        );
    }
    let head = git(&b, &["rev-parse", "HEAD"]);
    let index = std::fs::read(b.join(".git/index")).unwrap();
    git(&a, &["checkout", "-b", "topic"]);
    std::fs::write(a.join("文件.txt"), "topic\n").unwrap();
    git(&a, &["add", "."]);
    git(&a, &["commit", "-qm", "topic"]);
    git(&a, &["checkout", "dev"]);
    std::fs::write(a.join("文件.txt"), "dev\n").unwrap();
    git(&a, &["add", "."]);
    git(&a, &["commit", "-qm", "dev"]);
    assert!(!command(&a, &["merge", "topic"]).status.success());
    assert!(a.join(".git/MERGE_HEAD").exists());
    assert!(!b.join(".git/MERGE_HEAD").exists());
    git(&a, &["merge", "--abort"]);
    assert!(!command(&a, &["rebase", "topic"]).status.success());
    assert!(a.join(".git/rebase-merge").exists() || a.join(".git/rebase-apply").exists());
    assert!(!b.join(".git/rebase-merge").exists() && !b.join(".git/rebase-apply").exists());
    assert_eq!(git(&b, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&b, &["branch", "--show-current"]), "dev");
    assert_eq!(std::fs::read(b.join(".git/index")).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(b.join("文件.txt")).unwrap(),
        "base\n"
    );
    git(&a, &["rebase", "--abort"]);
}

#[test]
fn tracking_branch_uses_the_original_named_remote_without_a_seed_path() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    git(
        &source,
        &["update-ref", "refs/remotes/upstream/review/中文", "HEAD"],
    );
    let destination = temp.path().join("跟踪 空间");
    copy(
        &source,
        &destination,
        WorktreeCheckout::TrackRemote {
            name: "feature/审批".into(),
            upstream: gitcomet_core::domain::Upstream {
                remote: "upstream".into(),
                branch: "review/中文".into(),
            },
        },
    );
    assert_eq!(
        git(&destination, &["branch", "--show-current"]),
        "feature/审批"
    );
    assert_eq!(
        git(&destination, &["config", "branch.feature/审批.remote"]),
        "upstream"
    );
    assert_eq!(
        git(&destination, &["config", "branch.feature/审批.merge"]),
        "refs/heads/review/中文"
    );
    assert_eq!(
        git(&destination, &["remote", "get-url", "origin"]),
        "https://example.invalid/origin.git"
    );
}

#[test]
fn clone_refuses_existing_or_source_nested_destinations_and_honors_cancellation() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let repo = GixBackend.open(&source).unwrap();
    let checkout = WorktreeCheckout::Existing {
        reference: "dev".into(),
    };
    let existing = temp.path().join("existing");
    std::fs::create_dir(&existing).unwrap();
    std::fs::write(existing.join("keep.txt"), "keep").unwrap();
    assert!(
        repo.clone_workspace_repository(&existing, &checkout, &CancellationToken::new())
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(existing.join("keep.txt")).unwrap(),
        "keep"
    );
    assert!(
        repo.clone_workspace_repository(
            &source.join("nested"),
            &checkout,
            &CancellationToken::new()
        )
        .is_err()
    );
    assert!(!source.join("nested").exists());
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    let target = temp.path().join("cancelled");
    assert!(
        repo.clone_workspace_repository(&target, &checkout, &cancellation)
            .is_err()
    );
    assert!(!target.exists());
}

#[test]
fn source_without_remotes_does_not_gain_a_local_seed_upstream() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    for remote in ["origin", "upstream", "backup"] {
        git(&source, &["remote", "remove", remote]);
    }
    let _ = command(&source, &["config", "--remove-section", "branch.dev"]);
    let destination = temp.path().join("无上游 空间");
    copy(
        &source,
        &destination,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    assert!(git(&destination, &["remote"]).is_empty());
    assert!(
        !command(&destination, &["config", "--get", "branch.dev.remote"])
            .status
            .success()
    );
    assert!(
        !command(&destination, &["config", "--get", "branch.dev.merge"])
            .status
            .success()
    );
}

#[test]
fn borrowed_object_storage_is_dissociated_before_the_workspace_is_ready() {
    let temp = tempfile::tempdir().unwrap();
    let seed = source(temp.path());
    let borrowed = temp.path().join("借用对象的原项目");
    git(
        temp.path(),
        &[
            "clone",
            "--shared",
            "--no-checkout",
            "--",
            seed.to_str().unwrap(),
            borrowed.to_str().unwrap(),
        ],
    );
    assert!(borrowed.join(".git/objects/info/alternates").exists());
    let destination = temp.path().join("独立对象 空间");
    copy(
        &borrowed,
        &destination,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    assert!(!destination.join(".git/objects/info/alternates").exists());
    let resolved_seed = seed.canonicalize().unwrap();
    let resolved_temp = temp.path().canonicalize().unwrap();
    assert!(resolved_seed.starts_with(&resolved_temp) && resolved_seed != resolved_temp);
    std::fs::remove_dir_all(&resolved_seed).unwrap();
    assert_eq!(git(&destination, &["show", "HEAD:文件.txt"]), "base");
}

#[test]
fn linked_source_can_seed_a_same_named_branch_without_sharing_its_common_directory() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let linked = temp.path().join("旧版关联 目录");
    git(
        &source,
        &["worktree", "add", linked.to_str().unwrap(), "功能/审批"],
    );
    std::fs::write(linked.join("文件.txt"), "legacy staged\n").unwrap();
    git(&linked, &["add", "文件.txt"]);
    std::fs::write(linked.join("文件.txt"), "legacy unstaged\n").unwrap();
    let before = git(&linked, &["status", "--porcelain=v1"]);
    let destination = temp.path().join("新独立 空间");
    copy(
        &linked,
        &destination,
        WorktreeCheckout::Existing {
            reference: "dev".into(),
        },
    );
    assert_eq!(git(&destination, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&linked, &["status", "--porcelain=v1"]), before);
    assert_eq!(git(&linked, &["show", ":文件.txt"]), "legacy staged");
    assert_eq!(
        std::fs::read_to_string(linked.join("文件.txt")).unwrap(),
        "legacy unstaged\n"
    );
    assert!(destination.join(".git").is_dir());
    assert_eq!(
        git(&destination, &["rev-parse", "--git-common-dir"]),
        ".git"
    );
    assert_eq!(
        git(&destination, &["config", "remote.origin.url"]),
        "https://example.invalid/origin.git"
    );
}

#[test]
fn creating_a_branch_changes_only_the_new_repository() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let destination = temp.path().join("新功能 空间");
    copy(
        &source,
        &destination,
        WorktreeCheckout::NewBranch {
            name: "功能/新审批".into(),
            start: Some("dev".into()),
        },
    );
    assert_eq!(
        git(&destination, &["branch", "--show-current"]),
        "功能/新审批"
    );
    assert_eq!(git(&source, &["branch", "--list", "功能/新审批"]), "");
    assert_eq!(git(&source, &["branch", "--show-current"]), "dev");
    assert!(
        !command(&destination, &["config", "branch.功能/新审批.remote"])
            .status
            .success()
    );
}
