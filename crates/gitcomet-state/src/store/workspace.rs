//! Short-lived workspace reads also work on parked tabs; no history is loaded.

use super::AppStore;
use crate::{
    model::RepoId,
    msg::{Msg, RepoExternalChange},
};
use gitcomet_core::{
    domain::{CommitId, FileStatusKind},
    error::{Error, ErrorKind},
    services::{CancellationToken, CommitOperationOutcome, GitHooks, Result, SelectedCommit},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

mod diff;
mod index;
mod revert;
pub use diff::{WorkspaceDiffChange, WorkspaceDiffPatch};
pub use revert::{
    WorkspaceRevertAction, WorkspaceRevertOutcome, WorkspaceRevertPath, WorkspaceRevertPreview,
};
#[cfg(test)]
mod queued_tests;
#[cfg(test)]
mod staged_tests;
pub use index::WorkspaceIndexOperation;

#[derive(Clone, Debug)]
pub struct WorkspaceFile {
    pub path: PathBuf,
    pub old_path: Option<PathBuf>,
    pub staged: bool,
    pub unstaged: bool,
    pub staged_kind: Option<FileStatusKind>,
    pub unstaged_kind: Option<FileStatusKind>,
    pub kind: FileStatusKind,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, sync::Arc};

    pub(super) fn git(dir: &Path, args: &[&str]) -> String {
        let output = gitcomet_core::test_support::git_fixture::git_command()
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn wait_until(ready: impl Fn() -> bool) {
        crate::store::tests::worktree_redirect::wait_until(
            "workspace repositories to settle",
            ready,
        );
    }

    pub(super) fn init_fixture(path: &Path) {
        std::fs::create_dir_all(path).unwrap();
        git(path, &["init", "-q", "-b", "main"]);
        git(path, &["config", "user.name", "Test"]);
        git(path, &["config", "user.email", "test@example.invalid"]);
        git(path, &["config", "commit.gpgsign", "false"]);
        git(path, &["commit", "--allow-empty", "-m", "base"]);
    }

    pub(super) fn restore_fixture(
        paths: &[PathBuf],
    ) -> (AppStore, smol::channel::Receiver<crate::msg::StoreEvent>) {
        let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        store.dispatch(Msg::RestoreSession {
            open_repos: paths.to_vec(),
            active_repo: Some(paths[0].clone()),
        });
        wait_until(|| {
            store.snapshot().repos.iter().any(|repo| {
                repo.spec.workdir == paths[0]
                    && matches!(repo.open, crate::model::Loadable::Ready(()))
            })
        });
        (store, events)
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn mapped_directory_links_are_not_parent_files_and_children_keep_their_own_changes() {
        let temp = tempfile::tempdir().unwrap();
        let parent =
            gitcomet_core::path_utils::canonicalize_or_original(temp.path().join("parent"));
        let child = gitcomet_core::path_utils::canonicalize_or_original(temp.path().join("child"));
        init_fixture(&parent);
        init_fixture(&child);
        std::fs::write(parent.join("keep.txt"), "staged\n").unwrap();
        git(&parent, &["add", "keep.txt"]);
        std::fs::write(parent.join("normal.txt"), "untracked parent\n").unwrap();
        std::fs::write(child.join("中文子文件.txt"), "untracked child\n").unwrap();
        let alias = parent.join("中文映射");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&child, &alias).unwrap();
        #[cfg(windows)]
        {
            let output = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&alias)
                .arg(&child)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        let paths: Vec<_> = [&parent, &child]
            .into_iter()
            .map(|p| gitcomet_core::path_utils::canonicalize_or_original(p.clone()))
            .collect();
        let (store, _events) = restore_fixture(&paths);
        let snapshot = store.snapshot();
        let parent_state = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == paths[0])
            .unwrap();
        let raw = store
            .workspace_repository(
                parent_state.id,
                parent_state.lifetime(),
                &CancellationToken::new(),
            )
            .unwrap()
            .status(&CancellationToken::new())
            .unwrap();
        assert!(
            raw.unstaged
                .iter()
                .any(|file| file.path.starts_with("中文映射")),
            "fixture must reproduce the parent entry"
        );
        let scan = store.workspace_status(&CancellationToken::new());
        let parent_files = &scan
            .iter()
            .find(|repo| repo.workdir == paths[0])
            .unwrap()
            .changes
            .as_ref()
            .unwrap()
            .files;
        assert_eq!(
            parent_files
                .iter()
                .map(|file| file.path.clone())
                .collect::<Vec<_>>(),
            vec![PathBuf::from("keep.txt"), PathBuf::from("normal.txt")]
        );
        let child_files = &scan
            .iter()
            .find(|repo| repo.workdir == paths[1])
            .unwrap()
            .changes
            .as_ref()
            .unwrap()
            .files;
        assert_eq!(child_files.len(), 1);
        assert_eq!(child_files[0].path, Path::new("中文子文件.txt"));
        assert_eq!(
            git(&parent, &["diff", "--cached", "--name-only"]),
            "keep.txt"
        );
        assert_eq!(git(&child, &["diff", "--cached", "--name-only"]), "");
        store.shutdown_for_test().recv().unwrap();
    }

    #[test]
    fn mapped_tracked_gitlinks_stay_selectable_and_commit_only_the_pointer() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("parent");
        let child = parent.join("nested");
        init_fixture(&parent);
        init_fixture(&child);
        git(&parent, &["add", "nested"]);
        git(&parent, &["commit", "-m", "track gitlink"]);
        std::fs::write(child.join("tracked.txt"), "new commit\n").unwrap();
        git(&child, &["add", "tracked.txt"]);
        git(&child, &["commit", "-m", "child"]);
        let child_head = git(&child, &["rev-parse", "HEAD"]);
        std::fs::write(child.join("untracked.txt"), "keep child file\n").unwrap();
        std::fs::write(parent.join("keep.txt"), "keep staging\n").unwrap();
        git(&parent, &["add", "keep.txt"]);
        let paths: Vec<_> = [&parent, &child]
            .into_iter()
            .map(|p| gitcomet_core::path_utils::canonicalize_or_original(p.clone()))
            .collect();
        let (store, _events) = restore_fixture(&paths);
        let scan = store.workspace_status(&CancellationToken::new());
        let parent_status = scan.iter().find(|repo| repo.workdir == paths[0]).unwrap();
        let changes = parent_status.changes.as_ref().unwrap();
        assert!(
            changes
                .files
                .iter()
                .any(|file| file.path == Path::new("nested")
                    && file.kind != FileStatusKind::Untracked)
        );
        store
            .commit_workspace_files(
                parent_status.repo_id,
                parent_status.lifetime,
                "update pointer",
                &SelectedCommit {
                    paths: vec!["nested".into()],
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                GitHooks::Run,
            )
            .unwrap();
        assert_eq!(git(&parent, &["rev-parse", "HEAD:nested"]), child_head);
        assert_eq!(
            git(&parent, &["diff", "--cached", "--name-only"]),
            "keep.txt"
        );
        assert_eq!(git(&child, &["rev-parse", "HEAD"]), child_head);
        assert_eq!(
            std::fs::read_to_string(child.join("untracked.txt")).unwrap(),
            "keep child file\n"
        );
        assert_eq!(git(&child, &["diff", "--cached", "--name-only"]), "");
        store.shutdown_for_test().recv().unwrap();
    }

    fn assert_preview_keeps_history_unloaded(
        store: &AppStore,
        repo_id: RepoId,
        lifetime: u64,
        path: &str,
    ) {
        use crate::diff_session::{DiffSessionMsg, DiffViewId};
        use crate::model::Loadable;
        use gitcomet_core::domain::{DiffArea, DiffTarget};
        let active = store.snapshot().active_repo;
        let view = DiffViewId::next();
        store.dispatch(Msg::DiffSession(DiffSessionMsg::Open {
            repo_id,
            lifetime,
            view,
            target: DiffTarget::working_tree(path.into(), DiffArea::Staged),
            request: None,
        }));
        wait_until(|| {
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == repo_id)
                .and_then(|repo| repo.diff_sessions.get(&view))
                .is_some_and(|session| matches!(session.diff, Loadable::Ready(_)))
        });
        let snapshot = store.snapshot();
        let repo = snapshot
            .repos
            .iter()
            .find(|repo| repo.id == repo_id)
            .unwrap();
        assert_eq!(snapshot.active_repo, active);
        assert!(matches!(repo.history_state.log, Loadable::NotLoaded));
        assert!(matches!(
            repo.history_state.commit_details,
            Loadable::NotLoaded
        ));
    }

    fn assert_commit_after_preview_keeps_history_unloaded(
        store: &AppStore,
        id: RepoId,
        lifetime: u64,
        workdir: &Path,
    ) {
        let active = store.snapshot().active_repo;
        assert!(matches!(
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .unwrap()
                .open,
            crate::model::Loadable::Ready(())
        ));
        std::fs::write(workdir.join("预览后.txt"), "second commit\n").unwrap();
        let scan = store.workspace_status(&CancellationToken::new());
        let changes = scan
            .iter()
            .find(|repo| repo.repo_id == id)
            .unwrap()
            .changes
            .as_ref()
            .unwrap();
        store
            .commit_workspace_files(
                id,
                lifetime,
                "预览后提交",
                &SelectedCommit {
                    paths: vec!["预览后.txt".into()],
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                GitHooks::Run,
            )
            .unwrap();
        store.barrier_for_test().recv().unwrap();
        let snapshot = store.snapshot();
        let inactive = snapshot.repos.iter().find(|repo| repo.id == id).unwrap();
        assert_eq!(snapshot.active_repo, active);
        assert!(!inactive.loads_in_flight.log_in_flight());
        assert!(matches!(
            inactive.history_state.log,
            crate::model::Loadable::NotLoaded
        ));
        assert_eq!(git(workdir, &["show", "-s", "--format=%s"]), "预览后提交");
        assert_eq!(
            git(workdir, &["diff", "--cached", "--name-only"]),
            "keep.txt"
        );
    }

    #[test]
    fn workspace_scan_and_commit_read_inactive_session_placeholders_without_activating_them() {
        let root = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for name in ["inactive", "active"] {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            git(&dir, &["init", "-q", "-b", "main"]);
            git(&dir, &["config", "user.name", "Test"]);
            git(&dir, &["config", "user.email", "test@example.invalid"]);
            git(&dir, &["config", "commit.gpgsign", "false"]);
            paths.push(gitcomet_core::path_utils::canonicalize_or_original(dir));
        }
        std::fs::write(paths[0].join("选中.txt"), "selected\n").unwrap();
        std::fs::write(paths[0].join("keep.txt"), "unrelated\n").unwrap();
        git(&paths[0], &["add", "keep.txt"]);
        let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        store.disable_repo_monitors_for_test();
        store.dispatch(Msg::RestoreSession {
            open_repos: paths.clone(),
            active_repo: Some(paths[1].clone()),
        });
        wait_until(|| {
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.spec.workdir == paths[1])
                .is_some_and(|repo| matches!(repo.open, crate::model::Loadable::Ready(())))
        });
        let snapshot = store.snapshot();
        let inactive = snapshot
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == paths[0])
            .unwrap();
        let id = inactive.id;
        let lifetime = inactive.lifetime();
        assert!(matches!(inactive.open, crate::model::Loadable::NotLoaded));
        let scan = store.workspace_status(&CancellationToken::new());
        let changes = scan
            .iter()
            .find(|repo| repo.repo_id == id)
            .unwrap()
            .changes
            .as_ref()
            .unwrap();
        assert_eq!(changes.files.len(), 2);
        store
            .commit_workspace_files(
                id,
                lifetime,
                "selected",
                &SelectedCommit {
                    paths: vec!["选中.txt".into()],
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                GitHooks::Run,
            )
            .unwrap();
        assert_eq!(
            git(&paths[0], &["diff", "--cached", "--name-only"]),
            "keep.txt"
        );
        assert!(store.attached_repository(id, lifetime).is_none());
        let snapshot = store.snapshot();
        let inactive = snapshot.repos.iter().find(|repo| repo.id == id).unwrap();
        assert!(matches!(inactive.open, crate::model::Loadable::NotLoaded));
        assert!(matches!(
            inactive.history_state.log,
            crate::model::Loadable::NotLoaded
        ));
        assert_preview_keeps_history_unloaded(&store, id, lifetime, "keep.txt");
        assert_commit_after_preview_keeps_history_unloaded(&store, id, lifetime, &paths[0]);
        store.shutdown_for_test().recv().unwrap();
    }

    #[test]
    fn workspace_scan_keeps_rename_sources_after_an_unstaged_edit() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.invalid"]);
        git(dir, &["config", "commit.gpgsign", "false"]);
        let content: String = (0..40).map(|n| format!("line {n}\n")).collect();
        std::fs::write(dir.join("before.txt"), &content).unwrap();
        std::fs::write(dir.join("other.txt"), "base\n").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-m", "base"]);
        git(dir, &["mv", "before.txt", "中文重命名.txt"]);
        std::fs::write(dir.join("中文重命名.txt"), format!("{content}more\n")).unwrap();
        std::fs::write(dir.join("other.txt"), "staged separately\n").unwrap();
        git(dir, &["add", "other.txt"]);
        std::fs::create_dir(dir.join("nested")).unwrap();
        std::fs::write(dir.join("nested/new.txt"), "untracked\n").unwrap();
        let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        store.dispatch(Msg::OpenRepo(dir.to_path_buf()));
        wait_until(|| {
            store
                .snapshot()
                .repos
                .first()
                .is_some_and(|repo| matches!(repo.open, crate::model::Loadable::Ready(())))
        });
        let scan = store.workspace_status(&CancellationToken::new());
        let status = &scan[0];
        let changes = status.changes.as_ref().unwrap();
        let rename = changes
            .files
            .iter()
            .find(|file| file.path == Path::new("中文重命名.txt"))
            .unwrap();
        assert!(rename.staged && rename.unstaged);
        assert_eq!(rename.old_path.as_deref(), Some(Path::new("before.txt")));
        assert!(
            changes
                .files
                .iter()
                .any(|file| file.path == Path::new("nested/new.txt")),
            "new directories must expose individual files"
        );
        store
            .commit_workspace_files(
                status.repo_id,
                status.lifetime,
                "rename",
                &SelectedCommit {
                    paths: vec![rename.path.clone(), rename.old_path.clone().unwrap()],
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                GitHooks::Run,
            )
            .unwrap();
        assert_eq!(git(dir, &["diff", "--cached", "--name-only"]), "other.txt");
        assert_eq!(
            git(dir, &["show", "HEAD:中文重命名.txt"]),
            format!("{content}more").trim()
        );
        store.shutdown_for_test().recv().unwrap();
    }

    #[test]
    fn workspace_scan_and_commit_keep_parked_backends_asleep_and_preserve_other_staging() {
        let root = tempfile::tempdir().unwrap();
        let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        let mut first = None;
        for name in ["parked", "b", "c", "d"] {
            let path = root.path().join(name);
            std::fs::create_dir(&path).unwrap();
            git(&path, &["init", "-q", "-b", "main"]);
            git(&path, &["config", "user.name", "Test"]);
            git(&path, &["config", "user.email", "test@example.invalid"]);
            git(&path, &["config", "commit.gpgsign", "false"]);
            let expected = gitcomet_core::path_utils::canonicalize_or_original(path.clone());
            store.dispatch(Msg::OpenRepo(path));
            wait_until(|| {
                store.snapshot().repos.iter().any(|repo| {
                    repo.spec.workdir == expected
                        && matches!(repo.open, crate::model::Loadable::Ready(()))
                })
            });
            if first.is_none() {
                let state = store.snapshot();
                let repo = state
                    .repos
                    .iter()
                    .find(|repo| repo.spec.workdir == expected)
                    .unwrap();
                first = Some((repo.id, repo.lifetime(), expected));
            }
        }
        let (id, lifetime, workdir) = first.unwrap();
        wait_until(|| {
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == id)
                .unwrap()
                .is_backend_parked()
        });
        std::fs::write(workdir.join("中文.txt"), "selected\n").unwrap();
        std::fs::write(workdir.join("other.txt"), "staged\n").unwrap();
        git(&workdir, &["add", "other.txt"]);
        let status = store.workspace_status(&CancellationToken::new());
        assert_eq!(status.len(), 4);
        let changes = status
            .iter()
            .find(|repo| repo.repo_id == id)
            .unwrap()
            .changes
            .as_ref()
            .unwrap();
        assert_eq!(changes.files.len(), 2);
        assert!(
            store.attached_repository(id, lifetime).is_none(),
            "scanning must not resume a parked backend"
        );
        store.set_commit_identity_resolver(Some(Arc::new(|_| {
            Some(gitcomet_core::commit_identity::CommitIdentity {
                name: "Workspace Identity".into(),
                email: "workspace@example.invalid".into(),
            })
        })));
        store
            .commit_workspace_files(
                id,
                lifetime,
                "中文提交",
                &SelectedCommit {
                    paths: vec!["中文.txt".into()],
                    expected_head: changes.head.clone(),
                    expected_branch: changes.branch.clone(),
                },
                GitHooks::Run,
            )
            .unwrap();
        assert_eq!(
            git(&workdir, &["diff", "--cached", "--name-only"]),
            "other.txt"
        );
        assert_eq!(
            git(&workdir, &["ls-tree", "--name-only", "HEAD"])
                .lines()
                .count(),
            1
        );
        assert_eq!(
            git(&workdir, &["show", "-s", "--format=%an"]),
            "Workspace Identity"
        );
        assert!(
            store.attached_repository(id, lifetime).is_none(),
            "committing must not load history into a parked backend"
        );
        assert_preview_keeps_history_unloaded(&store, id, lifetime, "other.txt");
        store.shutdown_for_test().recv().unwrap();
    }
}

#[derive(Clone, Debug)]
pub struct WorkspaceRepositoryChanges {
    pub head: Option<CommitId>,
    pub branch: Option<String>,
    pub files: Vec<WorkspaceFile>,
    pub staged_fingerprint: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceRepositoryStatus {
    pub repo_id: RepoId,
    pub lifetime: u64,
    pub workdir: PathBuf,
    pub changes: std::result::Result<WorkspaceRepositoryChanges, String>,
}

fn unavailable(message: &str) -> Error {
    Error::new(ErrorKind::Backend(message.to_owned()))
}

/// A parent may expose a mapped nested repository (including a junction) as
/// an untracked directory. Its files belong to that repository's own group.
/// Tracked parent files and gitlinks remain visible in the parent's status.
fn is_untracked_mapped_repository_path(
    workdir: &Path,
    path: &Path,
    workdir_root: &Path,
    mapped_roots: &[PathBuf],
    directories: &mut BTreeMap<PathBuf, bool>,
) -> bool {
    if !mapped_roots.iter().any(|root| root != workdir_root) {
        return false;
    }
    let absolute = workdir.join(path);
    let directory = if absolute.is_dir() {
        absolute.as_path()
    } else if let Some(parent) = absolute.parent() {
        parent
    } else {
        return false;
    };
    *directories
        .entry(directory.to_path_buf())
        .or_insert_with(|| {
            std::fs::canonicalize(directory).is_ok_and(|directory| {
                mapped_roots
                    .iter()
                    .any(|root| root != workdir_root && directory.starts_with(root))
            })
        })
}

impl AppStore {
    fn workspace_repository(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        cancellation: &CancellationToken,
    ) -> Result<std::sync::Arc<dyn gitcomet_core::services::GitRepository>> {
        cancellation.check_cancelled()?;
        let path = self
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == repo_id && repo.lifetime() == lifetime)
            .map(|repo| repo.spec.workdir.clone())
            .ok_or_else(|| unavailable("Repository was closed or is unavailable"))?;
        if let Some(repo) = self.attached_repository(repo_id, lifetime) {
            return Ok(repo);
        }
        // Session placeholders and newly imported inactive tabs may never have
        // attached a backend. Read them without starting their history loads.
        self.backend.open_cancellable(&path, cancellation)
    }

    /// Blocking: call from a background task. Handles are dropped after each
    /// repository, including the temporary handles of parked tabs.
    pub fn workspace_status(
        &self,
        cancellation: &CancellationToken,
    ) -> Vec<WorkspaceRepositoryStatus> {
        let state = self.snapshot();
        let mapped_roots: Vec<_> = state
            .repos
            .iter()
            .filter_map(|repo| std::fs::canonicalize(&repo.spec.workdir).ok())
            .collect();
        state
            .repos
            .iter()
            .map(|state| {
                let changes = (|| -> Result<WorkspaceRepositoryChanges> {
                    cancellation.check_cancelled()?;
                    let repo =
                        self.workspace_repository(state.id, state.lifetime(), cancellation)?;
                    let head = repo.head_commit_id()?;
                    let branch = repo.current_branch(cancellation)?;
                    let staged_fingerprint = repo.staged_commit_fingerprint()?;
                    let status = repo.status(cancellation)?;
                    if head != repo.head_commit_id()?
                        || branch != repo.current_branch(cancellation)?
                        || staged_fingerprint != repo.staged_commit_fingerprint()?
                    {
                        return Err(unavailable(
                            "Checkout changed during the scan; refresh again",
                        ));
                    }
                    let mut files = BTreeMap::<PathBuf, WorkspaceFile>::new();
                    let workdir_root = std::fs::canonicalize(&state.spec.workdir)?;
                    let mut directories = BTreeMap::new();
                    for (entries, staged) in [(&status.staged, true), (&status.unstaged, false)] {
                        for file in entries.iter() {
                            if !staged
                                && file.kind == FileStatusKind::Untracked
                                && is_untracked_mapped_repository_path(
                                    &state.spec.workdir,
                                    &file.path,
                                    &workdir_root,
                                    &mapped_roots,
                                    &mut directories,
                                )
                            {
                                continue;
                            }
                            let entry =
                                files
                                    .entry(file.path.clone())
                                    .or_insert_with(|| WorkspaceFile {
                                        path: file.path.clone(),
                                        old_path: None,
                                        staged: false,
                                        unstaged: false,
                                        staged_kind: None,
                                        unstaged_kind: None,
                                        kind: file.kind,
                                    });
                            entry.staged |= staged;
                            entry.unstaged |= !staged;
                            if staged {
                                entry.staged_kind = Some(file.kind);
                            } else {
                                entry.unstaged_kind = Some(file.kind);
                            }
                            if file.kind == FileStatusKind::Conflicted
                                || (!staged && entry.kind != FileStatusKind::Conflicted)
                            {
                                entry.kind = file.kind;
                            }
                        }
                    }
                    if status
                        .staged
                        .iter()
                        .chain(status.unstaged.iter())
                        .any(|file| file.kind == FileStatusKind::Renamed)
                    {
                        if let Some(head) = &head {
                            let comparison = repo.compare_files(
                                head,
                                None,
                                &gitcomet_core::services::ComparisonOptions::direct()
                                    .with_untracked(true),
                                cancellation,
                            )?;
                            for change in comparison.files {
                                if let Some(file) = files.get_mut(&change.path) {
                                    if change.kind == FileStatusKind::Renamed {
                                        file.old_path = change.old_path;
                                        if file.kind != FileStatusKind::Conflicted {
                                            file.kind = FileStatusKind::Renamed;
                                        }
                                    } else if file.kind == FileStatusKind::Renamed {
                                        // A source recreated after a staged rename makes the
                                        // whole-file operation a copy/addition instead.
                                        file.kind = change.kind;
                                    }
                                }
                            }
                        }
                        if files.values().any(|file| {
                            file.kind == FileStatusKind::Renamed && file.old_path.is_none()
                        }) {
                            return Err(unavailable(
                                "A rename changed during the scan. Refresh before selecting it",
                            ));
                        }
                    }
                    Ok(WorkspaceRepositoryChanges {
                        head,
                        branch: (!branch.trim().is_empty() && branch.trim() != "HEAD")
                            .then(|| branch.trim().to_owned()),
                        files: files.into_values().collect(),
                        staged_fingerprint,
                    })
                })()
                .map_err(|error| error.to_string());
                WorkspaceRepositoryStatus {
                    repo_id: state.id,
                    lifetime: state.lifetime(),
                    workdir: state.spec.workdir.clone(),
                    changes,
                }
            })
            .collect()
    }

    /// Hold the real serialization gate while exercising queued workspace writes.
    #[cfg(any(test, feature = "test-support"))]
    pub fn workspace_mutation_gate_for_test(
        &self,
        repo_id: RepoId,
        lifetime: u64,
    ) -> Result<std::sync::Arc<std::sync::RwLock<()>>> {
        let repo = self.workspace_repository(repo_id, lifetime, &CancellationToken::new())?;
        Ok(super::mutation_gate::for_repo(repo.as_ref()))
    }

    /// Blocking, serialized with other mutations of this repository. The
    /// caller retains a separate result for each repository and retries failures.
    pub fn commit_workspace_files(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        message: &str,
        selection: &SelectedCommit,
        hooks: GitHooks,
    ) -> Result<CommitOperationOutcome> {
        self.commit_workspace_files_cancellable(
            repo_id,
            lifetime,
            message,
            selection,
            hooks,
            &CancellationToken::new(),
        )
    }

    /// A revoked project must not begin a commit after waiting for another write.
    pub fn commit_workspace_files_cancellable(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        message: &str,
        selection: &SelectedCommit,
        hooks: GitHooks,
        cancellation: &CancellationToken,
    ) -> Result<CommitOperationOutcome> {
        self.commit_workspace_with(repo_id, lifetime, cancellation, |repo, identity| {
            repo.commit_selected_with_hooks(message, selection, identity, hooks)
        })
    }

    pub fn commit_workspace_staged(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        message: &str,
        selection: &gitcomet_core::services::StagedCommit,
        hooks: GitHooks,
    ) -> Result<CommitOperationOutcome> {
        self.commit_workspace_staged_cancellable(
            repo_id,
            lifetime,
            message,
            selection,
            hooks,
            &CancellationToken::new(),
        )
    }

    pub fn commit_workspace_staged_cancellable(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        message: &str,
        selection: &gitcomet_core::services::StagedCommit,
        hooks: GitHooks,
        cancellation: &CancellationToken,
    ) -> Result<CommitOperationOutcome> {
        self.commit_workspace_with(repo_id, lifetime, cancellation, |repo, identity| {
            repo.commit_staged_with_hooks(message, selection, identity, hooks)
        })
    }

    fn commit_workspace_with(
        &self,
        repo_id: RepoId,
        lifetime: u64,
        cancellation: &CancellationToken,
        commit: impl FnOnce(
            &dyn gitcomet_core::services::GitRepository,
            Option<&gitcomet_core::commit_identity::CommitIdentity>,
        ) -> Result<CommitOperationOutcome>,
    ) -> Result<CommitOperationOutcome> {
        let repo = self.workspace_repository(repo_id, lifetime, cancellation)?;
        let gate = super::mutation_gate::for_repo(repo.as_ref());
        let _mutation = gate.write().unwrap_or_else(|error| error.into_inner());
        cancellation.check_cancelled()?;
        if !self
            .snapshot()
            .repos
            .iter()
            .any(|state| state.id == repo_id && state.lifetime() == lifetime)
        {
            return Err(unavailable(
                "Repository was closed before the commit started",
            ));
        }
        let resolver = self
            .commit_identity
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let identity = resolver.and_then(|resolve| resolve(&repo.spec().workdir));
        cancellation.check_cancelled()?;
        let result = commit(repo.as_ref(), identity.as_ref());
        if self.snapshot().repos.iter().any(|state| {
            state.id == repo_id
                && state.lifetime() == lifetime
                && !state.is_backend_parked()
                && matches!(state.open, crate::model::Loadable::Ready(()))
        }) {
            self.dispatch(Msg::RepoExternallyChanged {
                repo_id,
                change: RepoExternalChange::all(),
            });
        }
        result
    }
}
