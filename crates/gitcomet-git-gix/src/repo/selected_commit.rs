//! Isolate selected-file commits from the user's unrelated staged changes.

use super::{GixRepo, patch::write_pathspec_file};
use crate::util::{push_literal_pathspec_file, run_git_simple};
use gitcomet_core::{
    commit_identity::CommitIdentity,
    error::{Error, ErrorKind},
    path_utils::validated_repo_relative_path,
    services::{CommitOperationOutcome, GitHooks, Result, SelectedCommit},
};
use std::{fs, path::PathBuf};

fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Backend(message.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{git_stdout, git_success, init_test_repo, open_repo, write_file};
    use gitcomet_core::services::GitRepository;
    use std::path::Path;

    fn selection(repo: &GixRepo, paths: &[&str]) -> SelectedCommit {
        let branch = repo.current_branch_impl().unwrap();
        SelectedCommit {
            paths: paths.iter().map(PathBuf::from).collect(),
            expected_head: repo.head_commit_id_impl().unwrap(),
            expected_branch: (!branch.is_empty() && branch != "HEAD").then_some(branch),
        }
    }

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        init_test_repo(root.path());
        write_file(root.path(), "selected.txt", "base\n");
        write_file(root.path(), "unrelated.txt", "base\n");
        git_success(root.path(), &["add", "."]);
        git_success(root.path(), &["commit", "-m", "base"]);
        root
    }

    #[test]
    fn selected_commit_keeps_unrelated_partial_index_and_handles_literal_chinese_paths() {
        let root = fixture();
        let dir = root.path();
        write_file(dir, "unrelated.txt", "already staged\n");
        git_success(dir, &["add", "unrelated.txt"]);
        write_file(dir, "unrelated.txt", "unstaged later\n");
        write_file(dir, "selected.txt", "selected staged\n");
        git_success(dir, &["add", "selected.txt"]);
        write_file(dir, "selected.txt", "whole selected file\n");
        write_file(dir, "[中文].txt", "新文件\n");
        write_file(dir, "中.txt", "must not be globbed\n");
        let repo = open_repo(dir);
        let plan = selection(&repo, &["selected.txt", "[中文].txt"]);
        let outcome = repo
            .commit_selected_with_hooks("中文提交\n\n说明", &plan, None, GitHooks::Run)
            .unwrap();
        assert_ne!(outcome.pre_head, outcome.post_head);
        assert_eq!(
            git_stdout(dir, &["show", "HEAD:selected.txt"]),
            "whole selected file"
        );
        assert_eq!(git_stdout(dir, &["show", "HEAD:[中文].txt"]), "新文件");
        assert_eq!(git_stdout(dir, &["show", "HEAD:unrelated.txt"]), "base");
        assert_eq!(
            git_stdout(dir, &["show", ":unrelated.txt"]),
            "already staged"
        );
        assert_eq!(
            fs::read_to_string(dir.join("unrelated.txt")).unwrap(),
            "unstaged later\n"
        );
        assert_eq!(
            git_stdout(dir, &["diff", "--cached", "--name-only"]),
            "unrelated.txt"
        );
        assert!(
            git_stdout(
                dir,
                &[
                    "-c",
                    "core.quotepath=false",
                    "ls-files",
                    "--others",
                    "--exclude-standard"
                ]
            )
            .contains("中.txt")
        );
        assert!(!dir.join(".git/index.lock").exists());
    }

    #[test]
    fn selected_commit_failure_leaves_index_bytes_and_head_intact() {
        let root = fixture();
        let dir = root.path();
        write_file(dir, "unrelated.txt", "staged\n");
        git_success(dir, &["add", "unrelated.txt"]);
        write_file(dir, "new.txt", "new\n");
        let hook = dir.join(".git/hooks/pre-commit");
        fs::write(&hook, "#!/bin/sh\necho rejected >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let repo = open_repo(dir);
        let plan = selection(&repo, &["new.txt"]);
        let index = fs::read(dir.join(".git/index")).unwrap();
        assert!(
            repo.commit_selected_with_hooks("blocked", &plan, None, GitHooks::Run)
                .is_err()
        );
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
        assert_eq!(repo.head_commit_id_impl().unwrap(), plan.expected_head);
        assert!(!dir.join(".git/index.lock").exists());
        repo.commit_selected_with_hooks("explicit skip", &plan, None, GitHooks::Skip)
            .unwrap();
        assert_eq!(git_stdout(dir, &["show", "HEAD:unrelated.txt"]), "base");
    }

    #[test]
    fn selected_commit_initial_commit_does_not_take_other_staged_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        init_test_repo(dir);
        write_file(dir, "unrelated.txt", "staged\n");
        write_file(dir, "新建.txt", "first\n");
        git_success(dir, &["add", "unrelated.txt"]);
        let repo = open_repo(dir);
        let plan = selection(&repo, &["新建.txt"]);
        repo.commit_selected_with_hooks("first", &plan, None, GitHooks::Run)
            .unwrap();
        assert_eq!(
            git_stdout(dir, &["ls-tree", "--name-only", "HEAD"])
                .lines()
                .count(),
            1
        );
        assert_eq!(
            git_stdout(dir, &["diff", "--cached", "--name-only"]),
            "unrelated.txt"
        );
    }

    #[test]
    fn selected_commit_can_start_without_an_index_file() {
        let root = tempfile::tempdir().unwrap();
        init_test_repo(root.path());
        write_file(root.path(), "first.txt", "first\n");
        let repo = open_repo(root.path());
        let plan = selection(&repo, &["first.txt"]);
        repo.commit_selected_with_hooks("first", &plan, None, GitHooks::Run)
            .unwrap();
        assert_eq!(
            git_stdout(root.path(), &["show", "HEAD:first.txt"]),
            "first"
        );
    }

    #[test]
    fn selected_commit_rename_and_deletion_are_file_selections() {
        let root = fixture();
        let dir = root.path();
        fs::rename(dir.join("selected.txt"), dir.join("重命名.txt")).unwrap();
        fs::remove_file(dir.join("unrelated.txt")).unwrap();
        git_success(dir, &["add", "--all"]);
        let repo = open_repo(dir);
        let plan = selection(&repo, &["selected.txt", "重命名.txt", "unrelated.txt"]);
        repo.commit_selected_with_hooks("rename and delete", &plan, None, GitHooks::Run)
            .unwrap();
        assert_eq!(
            git_stdout(dir, &["ls-tree", "--name-only", "HEAD"])
                .lines()
                .count(),
            1
        );
        assert_eq!(git_stdout(dir, &["status", "--porcelain"]), "");
    }

    #[test]
    fn selected_commit_refuses_stale_checkout_invalid_paths_and_existing_lock() {
        let root = fixture();
        let dir = root.path();
        let repo = open_repo(dir);
        write_file(dir, "selected.txt", "changed\n");
        let mut plan = selection(&repo, &["selected.txt"]);
        let index = fs::read(dir.join(".git/index")).unwrap();
        plan.expected_branch = Some("wrong-branch".into());
        assert!(
            repo.commit_selected_with_hooks("stale", &plan, None, GitHooks::Run)
                .is_err()
        );
        for path in ["../outside", ".git/config", "."] {
            let plan = selection(&repo, &[path]);
            assert!(
                repo.commit_selected_with_hooks("invalid", &plan, None, GitHooks::Run)
                    .is_err()
            );
        }
        fs::create_dir(dir.join("folder")).unwrap();
        write_file(dir, "folder/unselected.txt", "must not include\n");
        assert!(
            repo.commit_selected_with_hooks(
                "directory",
                &selection(&repo, &["folder"]),
                None,
                GitHooks::Run
            )
            .is_err()
        );
        fs::write(dir.join(".git/index.lock"), "another writer").unwrap();
        assert!(
            repo.commit_selected_with_hooks(
                "locked",
                &selection(&repo, &["selected.txt"]),
                None,
                GitHooks::Run
            )
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(dir.join(".git/index.lock")).unwrap(),
            "another writer"
        );
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    }

    #[test]
    fn selected_commit_in_linked_worktree_uses_its_own_index() {
        let root = fixture();
        let linked = root.path().join("linked");
        git_success(
            root.path(),
            &["worktree", "add", "-b", "linked", linked.to_str().unwrap()],
        );
        let main_index = fs::read(root.path().join(".git/index")).unwrap();
        write_file(&linked, "新文件.txt", "worktree\n");
        let repo = open_repo(&linked);
        let plan = selection(&repo, &["新文件.txt"]);
        repo.commit_selected_with_hooks("linked", &plan, None, GitHooks::Run)
            .unwrap();
        assert_eq!(
            fs::read(root.path().join(".git/index")).unwrap(),
            main_index
        );
        assert_eq!(
            git_stdout(&linked, &["show", "HEAD:新文件.txt"]),
            "worktree"
        );
        assert!(Path::new(&linked.join(".git")).is_file());
    }

    #[test]
    fn selected_commit_accepts_newly_staged_gitlinks_including_an_initial_commit() {
        for initial_commit in [false, true] {
            let root = if initial_commit {
                let root = tempfile::tempdir().unwrap();
                init_test_repo(root.path());
                root
            } else {
                fixture()
            };
            let dir = root.path();
            let child = dir.join("中文模块");
            fs::create_dir(&child).unwrap();
            init_test_repo(&child);
            write_file(&child, "tracked.txt", "child base\n");
            git_success(&child, &["add", "."]);
            git_success(&child, &["commit", "-m", "child base"]);
            let child_head = git_stdout(&child, &["rev-parse", "HEAD"]);
            write_file(&child, "tracked.txt", "keep child edit\n");
            write_file(&child, "未跟踪.txt", "keep child untracked\n");
            let child_status = git_stdout(&child, &["status", "--porcelain"]);
            let child_index = fs::read(child.join(".git/index")).unwrap();
            git_success(dir, &["add", "中文模块"]);
            write_file(dir, "unrelated.txt", "keep staged\n");
            git_success(dir, &["add", "unrelated.txt"]);
            let repo = open_repo(dir);
            repo.commit_selected_with_hooks(
                "only new pointer",
                &selection(&repo, &["中文模块"]),
                None,
                GitHooks::Run,
            )
            .unwrap();
            assert_eq!(git_stdout(dir, &["rev-parse", "HEAD:中文模块"]), child_head);
            assert_eq!(
                git_stdout(dir, &["diff", "--cached", "--name-only"]),
                "unrelated.txt"
            );
            assert_eq!(git_stdout(&child, &["status", "--porcelain"]), child_status);
            assert_eq!(fs::read(child.join(".git/index")).unwrap(), child_index);
            if initial_commit {
                assert_eq!(
                    git_stdout(dir, &["ls-tree", "--name-only", "HEAD"])
                        .lines()
                        .count(),
                    1
                );
            }
        }
    }

    #[test]
    fn selected_commit_refuses_a_gitlink_replaced_by_an_ordinary_directory() {
        let root = fixture();
        let dir = root.path();
        let child = dir.join("nested");
        fs::create_dir(&child).unwrap();
        init_test_repo(&child);
        write_file(&child, "tracked.txt", "child\n");
        git_success(&child, &["add", "."]);
        git_success(&child, &["commit", "-m", "child"]);
        git_success(dir, &["add", "nested"]);
        git_success(dir, &["commit", "-m", "pointer"]);
        fs::rename(child.join(".git"), child.join("hidden-git-data")).unwrap();
        write_file(&child, "unselected.txt", "must not include\n");
        let index = fs::read(dir.join(".git/index")).unwrap();
        let repo = open_repo(dir);
        let plan = selection(&repo, &["nested"]);
        assert!(
            repo.commit_selected_with_hooks("directory", &plan, None, GitHooks::Run)
                .is_err()
        );
        assert_eq!(repo.head_commit_id_impl().unwrap(), plan.expected_head);
        assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
        assert_eq!(
            fs::read_to_string(child.join("unselected.txt")).unwrap(),
            "must not include\n"
        );
    }
}

/// All cooperating Git writers honor this lock. Only our own lock is removed.
pub(super) struct IndexLock {
    path: PathBuf,
    file: Option<fs::File>,
}

impl IndexLock {
    pub(super) fn acquire(index: &std::path::Path) -> Result<Self> {
        let mut name = index.as_os_str().to_os_string();
        name.push(".lock");
        let path = PathBuf::from(name);
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        Ok(Self {
            path,
            file: Some(file),
        })
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        self.file.take();
        let _ = fs::remove_file(&self.path);
    }
}

impl GixRepo {
    pub(super) fn commit_selected_impl(
        &self,
        message: &str,
        selection: &SelectedCommit,
        identity: Option<&CommitIdentity>,
        hooks: GitHooks,
    ) -> Result<CommitOperationOutcome> {
        if selection.paths.is_empty() || message.trim().is_empty() {
            return Err(refused("Select files and enter a commit message first"));
        }
        let repo = self.repo();
        let index = repo.index_path();
        let _lock = IndexLock::acquire(&index)?;
        if crate::refs::operation_state(&repo)?.is_some() {
            return Err(refused(
                "Finish the merge, rebase or other Git operation before a selected-file commit",
            ));
        }
        let pre_head = self.head_commit_id_impl()?;
        let branch = self.current_branch_impl()?;
        let local_branch = (!branch.trim().is_empty() && branch.trim() != "HEAD")
            .then(|| branch.trim().to_owned());
        if pre_head != selection.expected_head || local_branch != selection.expected_branch {
            return Err(refused(
                "The checkout changed since the workspace scan. Refresh and review the selected files again",
            ));
        }
        let paths = selection
            .paths
            .iter()
            .map(|path| validated_repo_relative_path(path).map_err(Error::from))
            .collect::<Result<Vec<_>>>()?;
        let mut bytes = Vec::with_capacity(paths.len());
        let mut existing = Vec::new();
        for path in &paths {
            let raw = gix::path::into_bstr(path.as_path())
                .map_err(|error| refused(format!("Cannot encode selected Git path: {error}")))?;
            let raw = gix::path::to_unix_separators_on_windows(raw);
            let metadata = match fs::symlink_metadata(self.spec.workdir.join(path)) {
                Ok(metadata) => Some(metadata),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error.into()),
            };
            if metadata.as_ref().is_some_and(|metadata| metadata.is_dir())
                && !self.head_path_is_gitlink_impl(path)?
            {
                let current_index =
                    crate::refs::index_or_load_from_head_or_empty(&repo).map_err(|error| {
                        refused(format!("Cannot read selected commit index: {error}"))
                    })?;
                let staged_gitlink = current_index
                    .entry_by_path_and_stage(raw.as_ref(), gix::index::entry::Stage::Unconflicted)
                    .is_some_and(|entry| entry.mode == gix::index::entry::Mode::COMMIT);
                if !staged_gitlink {
                    return Err(refused(format!(
                        "Select individual files inside the directory: {}",
                        path.display()
                    )));
                }
            }
            if metadata.as_ref().is_some_and(|metadata| metadata.is_dir()) {
                crate::open::open_worktree_repo(&self.spec.workdir.join(path)).map_err(
                    |error| {
                        refused(format!(
                            "Selected submodule is not an available Git worktree: {}: {error}",
                            path.display()
                        ))
                    },
                )?;
            }
            bytes.push(raw.to_vec());
            if metadata.as_ref().is_some_and(|metadata| !metadata.is_dir()) {
                existing.push(bytes.last().unwrap().clone());
            }
        }
        let pathspec = write_pathspec_file(bytes.iter().map(Vec::as_slice))?;
        let candidate = tempfile::Builder::new()
            .prefix(&format!(
                "{}-selected-index-",
                gitcomet_core::identity::current().directory_name()
            ))
            .tempfile_in(repo.git_dir())?
            .into_temp_path();
        match fs::copy(&index, &candidate) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut command = self.git_workdir_cmd();
                command
                    .env("GIT_INDEX_FILE", &candidate)
                    .args(["read-tree", "--empty"]);
                run_git_simple(command, "git read-tree --empty (selected commit)")?;
            }
            Err(error) => return Err(error.into()),
        }
        // Adding only to the private copy makes new files eligible for --only,
        // without exposing intent-to-add entries if a hook or signing fails.
        // Already-staged deletions are absent from both the index and disk;
        // `git add` would reject them, whereas `commit --only` knows them from HEAD.
        if !existing.is_empty() {
            let seed_paths = write_pathspec_file(existing.iter().map(Vec::as_slice))?;
            let mut add = self.git_workdir_cmd();
            add.env("GIT_INDEX_FILE", &candidate)
                .args(["add", "--intent-to-add"]);
            push_literal_pathspec_file(&mut add, seed_paths.path());
            run_git_simple(add, "git add --intent-to-add (selected commit index)")?;
        }
        let mut command = self.git_workdir_cmd();
        command
            .env("GIT_INDEX_FILE", &candidate)
            .args(["commit", "--only", "-m"])
            .arg(message);
        if let Some(identity) = identity {
            identity.apply(&mut command)?;
        }
        if hooks.skipped() {
            command.arg("--no-verify");
        }
        push_literal_pathspec_file(&mut command, pathspec.path());
        run_git_simple(command, "git commit --only (selected files)")?;
        let post_head = self.head_commit_id_impl()?;
        // Git updated the selected entries of this copy while leaving all the
        // others as they were. Publish it atomically while the real lock is held.
        if let Err(error) = candidate.persist(&index) {
            let detail = error.error.to_string();
            let mut recovery = error.path;
            recovery.disable_cleanup(true);
            return Err(refused(format!(
                "Commit {} was created, but its index could not be published: {detail}. The prepared index is retained at {}. Refresh before retrying",
                post_head.as_ref().map_or("(unknown)", AsRef::as_ref),
                recovery.display()
            )));
        }
        Ok(CommitOperationOutcome {
            local_branch,
            pre_head,
            post_head,
        })
    }
}
