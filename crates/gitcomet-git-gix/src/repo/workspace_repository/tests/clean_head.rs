use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[test]
fn clean_head_clone_keeps_local_commits_but_ignores_live_work_files_index_and_stash() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    std::fs::write(source.join("文件.txt"), "stash content\n").unwrap();
    git(&source, &["stash", "push", "-m", "source only stash"]);
    std::fs::write(source.join("文件.txt"), "local committed\n").unwrap();
    std::fs::write(source.join("待删除.txt"), "committed file\n").unwrap();
    git(&source, &["add", "."]);
    git(&source, &["commit", "-qm", "not pushed"]);
    let head = git(&source, &["rev-parse", "HEAD"]);
    assert_ne!(head, git(&source, &["rev-parse", "origin/dev"]));
    std::fs::write(source.join("文件.txt"), "staged only\n").unwrap();
    git(&source, &["add", "--", "文件.txt"]);
    std::fs::remove_file(source.join("待删除.txt")).unwrap();
    std::fs::write(source.join("未跟踪.txt"), "do not import\n").unwrap();
    let index = std::fs::read(source.join(".git/index")).unwrap();
    let stash = git(&source, &["stash", "list"]);
    let stop = Arc::new(AtomicBool::new(false));
    let writes = Arc::new(AtomicUsize::new(0));
    let writer = {
        let stop = stop.clone();
        let writes = writes.clone();
        let path = source.join("文件.txt");
        std::thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                std::fs::write(&path, "actively edited source\n").unwrap();
                writes.fetch_add(1, Ordering::Release);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        })
    };
    let destination = temp.path().join("干净副本");
    let result = GixBackend
        .open(&source)
        .unwrap()
        .clone_workspace_repository_head(&destination, &CancellationToken::new());
    stop.store(true, Ordering::Release);
    writer.join().unwrap();
    result.unwrap();
    assert!(writes.load(Ordering::Acquire) > 0);
    assert_eq!(git(&destination, &["branch", "--show-current"]), "dev");
    assert_eq!(git(&destination, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read_to_string(destination.join("文件.txt")).unwrap(),
        "local committed\n"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("待删除.txt")).unwrap(),
        "committed file\n"
    );
    assert!(!destination.join("未跟踪.txt").exists());
    assert!(git(&destination, &["status", "--porcelain"]).is_empty());
    assert!(git(&destination, &["stash", "list"]).is_empty());
    assert_eq!(
        git(&destination, &["config", "branch.dev.remote"]),
        "origin"
    );
    assert_eq!(
        git(&destination, &["remote", "get-url", "backup"]),
        "https://example.invalid/backup.git"
    );
    assert_eq!(std::fs::read(source.join(".git/index")).unwrap(), index);
    assert_eq!(git(&source, &["stash", "list"]), stash);
    assert_eq!(git(&source, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read_to_string(source.join("未跟踪.txt")).unwrap(),
        "do not import\n"
    );
    assert!(!source.join("待删除.txt").exists());
}

#[test]
fn clean_head_clone_supports_empty_and_detached_repositories_without_importing_files() {
    let temp = tempfile::tempdir().unwrap();
    let source = source(temp.path());
    let head = git(&source, &["rev-parse", "HEAD"]);
    git(&source, &["checkout", "--detach", "HEAD"]);
    std::fs::write(source.join("文件.txt"), "detached edits\n").unwrap();
    let detached = temp.path().join("detached");
    GixBackend
        .open(&source)
        .unwrap()
        .clone_workspace_repository_head(&detached, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&detached, &["rev-parse", "HEAD"]), head);
    assert!(
        !command(&detached, &["symbolic-ref", "-q", "HEAD"])
            .status
            .success()
    );
    assert_eq!(
        std::fs::read_to_string(detached.join("文件.txt")).unwrap(),
        "base\n"
    );
    assert!(git(&detached, &["status", "--porcelain"]).is_empty());
    let empty = temp.path().join("empty-source");
    std::fs::create_dir(&empty).unwrap();
    git(&empty, &["init", "-q", "-b", "未提交分支"]);
    std::fs::write(empty.join("未跟踪.txt"), "source only\n").unwrap();
    git(&empty, &["add", "."]);
    let index = std::fs::read(empty.join(".git/index")).unwrap();
    let clean = temp.path().join("empty-copy");
    GixBackend
        .open(&empty)
        .unwrap()
        .clone_workspace_repository_head(&clean, &CancellationToken::new())
        .unwrap();
    assert_eq!(git(&clean, &["branch", "--show-current"]), "未提交分支");
    assert!(git(&clean, &["status", "--porcelain"]).is_empty());
    assert!(!clean.join("未跟踪.txt").exists());
    assert_eq!(std::fs::read(empty.join(".git/index")).unwrap(), index);
}
