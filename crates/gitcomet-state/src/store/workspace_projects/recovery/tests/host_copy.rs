use super::git;
use crate::{
    session::{Workspace, WorkspaceCopyLocation, workspace_recovery::canonical_path},
    store::{AppStore, workspace_projects::WorkspaceProjectRequest},
};
use gitcomet_core::services::CancellationToken;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

fn repository(path: &Path) -> PathBuf {
    fs::create_dir_all(path).unwrap();
    let path = canonical_path(path).unwrap();
    git(&path, &["init", "-q", "-b", "dev"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&path, &["config", key, value]);
    }
    fs::write(path.join("tracked.txt"), "committed\n").unwrap();
    git(&path, &["add", "--", "tracked.txt"]);
    git(&path, &["commit", "-qm", "base"]);
    fs::write(path.join("tracked.txt"), "staged\n").unwrap();
    git(&path, &["add", "--", "tracked.txt"]);
    fs::write(path.join("tracked.txt"), "unstaged\n").unwrap();
    fs::write(path.join("untracked.txt"), "keep untracked\n").unwrap();
    path
}

struct Snapshot {
    index: Vec<u8>,
    head: String,
    status: String,
}

fn snapshot(path: &Path) -> Snapshot {
    let status = git(path, &["--no-optional-locks", "status", "--porcelain"]);
    Snapshot {
        index: fs::read(path.join(".git/index")).unwrap(),
        head: git(path, &["rev-parse", "HEAD"]),
        status,
    }
}

fn unchanged(path: &Path, original: &Snapshot) {
    assert_eq!(
        fs::read(path.join(".git/index")).unwrap(),
        original.index,
        "index at {path:?}"
    );
    assert_eq!(git(path, &["rev-parse", "HEAD"]), original.head);
    assert_eq!(
        fs::read_to_string(path.join("tracked.txt")).unwrap(),
        "unstaged\n"
    );
    assert_eq!(
        fs::read_to_string(path.join("untracked.txt")).unwrap(),
        "keep untracked\n"
    );
    assert_eq!(
        git(path, &["--no-optional-locks", "status", "--porcelain"]),
        original.status
    );
}

fn request(source: &Path, name: &str) -> WorkspaceProjectRequest {
    WorkspaceProjectRequest {
        source: source.to_path_buf(),
        name: name.into(),
        branch: None,
        create_branch: false,
    }
}

#[test]
fn parent_git_host_and_child_git_host_support_clean_copies_and_real_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let host = repository(&temp.path().join("父 Git 目录"));
    let first_source = repository(&host.join("后端"));
    let second_source = repository(&host.join("前端"));
    let before = [&host, &first_source, &second_source].map(|path| snapshot(path));
    let receipts = temp.path().join("AppData/workspaces");
    let space = Workspace::native("共享父宿主");
    let child_space = Workspace::native("单项目子宿主");
    let parent_location = WorkspaceCopyLocation {
        root: host.join(".zhiyu/workspaces"),
        workspace_name: space.display_name(),
    };
    let child_location = WorkspaceCopyLocation {
        root: first_source.join(".zhiyu/workspaces"),
        workspace_name: child_space.display_name(),
    };
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let first = store
        .prepare_workspace_project_at(
            space.id,
            &request(&first_source, "后端"),
            &receipts,
            Some(&parent_location),
            &CancellationToken::new(),
        )
        .unwrap();
    let second = store
        .prepare_workspace_project_at(
            space.id,
            &request(&second_source, "前端"),
            &receipts,
            Some(&parent_location),
            &CancellationToken::new(),
        )
        .unwrap();
    let child = store
        .prepare_workspace_project_at(
            child_space.id,
            &request(&first_source, "子项目副本"),
            &receipts,
            Some(&child_location),
            &CancellationToken::new(),
        )
        .unwrap();
    assert_ne!(first.workdir, second.workdir);
    assert_ne!(first.workdir, child.workdir);
    for (copy, source_head, target) in [
        (&first, &before[1].head, &parent_location.root),
        (&second, &before[2].head, &parent_location.root),
        (&child, &before[1].head, &child_location.root),
    ] {
        assert!(copy.workdir.starts_with(target));
        assert_eq!(git(&copy.workdir, &["rev-parse", "HEAD"]), *source_head);
        assert_eq!(git(&copy.workdir, &["branch", "--show-current"]), "dev");
        assert_eq!(
            fs::read_to_string(copy.workdir.join("tracked.txt")).unwrap(),
            "committed\n"
        );
        assert!(!copy.workdir.join("untracked.txt").exists());
        assert!(copy.workdir.join(".git").is_dir());
    }
    let spaces = [space.clone(), child_space.clone()];
    for (workspace, expected) in [(&space, 2), (&child_space, 1)] {
        let scan = store
            .scan_workspace_recovery(
                &spaces,
                workspace.id,
                &receipts,
                &BTreeSet::new(),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        assert_eq!(scan.candidates.len(), expected);
        for candidate in &scan.candidates {
            store
                .validate_workspace_recovery(
                    candidate,
                    &spaces,
                    &receipts,
                    &BTreeSet::new(),
                    &CancellationToken::new(),
                )
                .unwrap();
        }
    }
    for (path, original) in [&host, &first_source, &second_source]
        .into_iter()
        .zip(&before)
    {
        unchanged(path, original);
    }
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn unrelated_host_nested_metadata_bare_gitfile_and_junction_targets_stay_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let host = repository(&temp.path().join("宿主"));
    let source = repository(&temp.path().join("独立来源"));
    let inside_source = repository(&source.join("不应豁免的子仓库"));
    let linked = temp.path().join("gitfile宿主");
    git(
        &host,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked-host",
            linked.to_str().unwrap(),
        ],
    );
    let bare = temp.path().join("bare.git");
    fs::create_dir(&bare).unwrap();
    git(&bare, &["init", "--bare", "-q"]);
    let alias = temp.path().join("宿主链接");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&host, &alias).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&alias)
            .arg(&host)
            .output()
            .unwrap()
            .status
            .success()
    );
    let before = snapshot(&source);
    let host_before = snapshot(&host);
    let receipts = temp.path().join("receipts");
    let space = Workspace::native("拒绝错误宿主目标");
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    for root in [
        host.join("ordinary/nested"),
        host.join(".zhiyu/workspaces/extra"),
        host.join(".git/.zhiyu/workspaces"),
        bare.join(".zhiyu/workspaces"),
        linked.join(".zhiyu/workspaces"),
        alias.join(".zhiyu/workspaces"),
        inside_source.join(".zhiyu/workspaces"),
    ] {
        let location = WorkspaceCopyLocation {
            root: root.clone(),
            workspace_name: space.display_name(),
        };
        assert!(
            store
                .prepare_workspace_project_at(
                    space.id,
                    &request(&source, "来源"),
                    &receipts,
                    Some(&location),
                    &CancellationToken::new()
                )
                .is_err(),
            "accepted {root:?}"
        );
        assert!(!root.exists());
    }
    assert!(!receipts.exists());
    unchanged(&source, &before);
    unchanged(&host, &host_before);
    store.shutdown_for_test().recv().unwrap();
}

fn tree(root: &Path) -> std::collections::BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut result = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if entry.file_type().unwrap().is_dir() {
                result.insert(relative, None);
                pending.push(path);
            } else {
                result.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    result
}

#[test]
fn hooks_only_parent_keeps_all_hook_bytes_while_child_projects_prepare_and_recover() {
    let temp = tempfile::tempdir().unwrap();
    let host = temp.path().join("共享hooks父目录");
    fs::create_dir_all(host.join(".git/hooks/团队工具")).unwrap();
    fs::write(
        host.join(".git/hooks/pre-commit"),
        b"#!/bin/sh\nexisting hook\n",
    )
    .unwrap();
    fs::write(
        host.join(".git/hooks/团队工具/check.ps1"),
        b"existing shared script\n",
    )
    .unwrap();
    let host = canonical_path(&host).unwrap();
    let first_source = repository(&host.join("后端"));
    let second_source = repository(&host.join("前端"));
    let hooks = tree(&host.join(".git"));
    let before = [&first_source, &second_source].map(|path| snapshot(path));
    let receipts = temp.path().join("AppData/workspaces");
    let space = Workspace::native("hooks容器内的项目副本");
    let target = WorkspaceCopyLocation {
        root: host.join(".zhiyu/workspaces"),
        workspace_name: space.display_name(),
    };
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    for (source, original) in [&first_source, &second_source].into_iter().zip(&before) {
        let copy = store
            .prepare_workspace_project_at(
                space.id,
                &request(source, "业务项目"),
                &receipts,
                Some(&target),
                &CancellationToken::new(),
            )
            .unwrap();
        assert!(copy.workdir.starts_with(&target.root));
        assert_eq!(git(&copy.workdir, &["rev-parse", "HEAD"]), original.head);
        assert_eq!(
            fs::read_to_string(copy.workdir.join("tracked.txt")).unwrap(),
            "committed\n"
        );
        assert!(!copy.workdir.join("untracked.txt").exists());
        unchanged(source, original);
    }
    let scan = store
        .scan_workspace_recovery(
            &[space.clone()],
            space.id,
            &receipts,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.candidates.len(), 2);
    for candidate in &scan.candidates {
        store
            .validate_workspace_recovery(
                candidate,
                &[space.clone()],
                &receipts,
                &BTreeSet::new(),
                &CancellationToken::new(),
            )
            .unwrap();
    }
    assert_eq!(
        tree(&host.join(".git")),
        hooks,
        "shared hooks container must never be initialized or changed"
    );
    assert_eq!(fs::read_dir(host.join(".git")).unwrap().count(), 1);
    for (source, original) in [&first_source, &second_source].into_iter().zip(&before) {
        unchanged(source, original);
    }
    store.shutdown_for_test().recv().unwrap();
}
