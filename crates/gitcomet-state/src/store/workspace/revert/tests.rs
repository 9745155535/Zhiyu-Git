use super::super::tests::{git, init_fixture};
use super::*;
use gitcomet_core::{
    filesystem::{Operation, OperationId, Request},
    services::SelectedCommit,
};

struct Fixture {
    temp: tempfile::TempDir,
    roots: [PathBuf; 2],
    store: AppStore,
    _events: smol::channel::Receiver<crate::msg::StoreEvent>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_active(0)
    }

    fn with_active(active: usize) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let roots = [
            temp.path().join("项目 中文"),
            temp.path().join("另一个项目"),
        ];
        for root in &roots {
            init_fixture(root);
            git(root, &["config", "core.autocrlf", "false"]);
            for name in ["说明.txt", "目录/已删除.txt", "保留.txt"] {
                let path = root.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, b"HEAD\r\n").unwrap();
            }
            git(root, &["add", "."]);
            git(root, &["commit", "-qm", "files"]);
            std::fs::write(root.join("说明.txt"), b"index\r\n").unwrap();
            std::fs::write(root.join("保留.txt"), b"keep staged\r\n").unwrap();
            std::fs::write(root.join("新增.txt"), b"staged new\r\n").unwrap();
            git(root, &["add", "."]);
            std::fs::write(root.join("说明.txt"), b"local\r\n").unwrap();
            std::fs::write(root.join("新增.txt"), b"new local\r\n").unwrap();
            std::fs::write(root.join("未跟踪.txt"), b"untracked\r\n").unwrap();
            std::fs::remove_file(root.join("目录/已删除.txt")).unwrap();
            std::fs::remove_dir(root.join("目录")).unwrap();
        }
        let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
        store.disable_repo_monitors_for_test();
        store.dispatch(crate::msg::Msg::RestoreSession {
            open_repos: roots.to_vec(),
            active_repo: Some(roots[active].clone()),
        });
        crate::store::tests::worktree_redirect::wait_until(
            "revert fixture's active repository to open",
            || {
                store.snapshot().repos.iter().any(|repo| {
                    repo.spec.workdir == roots[active]
                        && matches!(repo.open, crate::model::Loadable::Ready(()))
                })
            },
        );
        store
            .filesystem()
            .lock()
            .unwrap()
            .configure_journal_storage(&temp.path().join("journal"))
            .unwrap();
        Self {
            temp,
            roots,
            store,
            _events: events,
        }
    }

    fn preview(&self, mode: WorkspaceRevertMode) -> Arc<WorkspaceRevertPreview> {
        let status = self.store.workspace_status(&CancellationToken::new());
        let repo = status
            .iter()
            .find(|repo| repo.workdir == self.roots[0])
            .unwrap();
        let changes = repo.changes.as_ref().unwrap();
        self.store
            .prepare_workspace_revert(
                repo.repo_id,
                repo.lifetime,
                &StagedCommit {
                    checkout: SelectedCommit {
                        paths: ["说明.txt", "目录/已删除.txt", "新增.txt", "未跟踪.txt"]
                            .map(PathBuf::from)
                            .to_vec(),
                        expected_head: changes.head.clone(),
                        expected_branch: changes.branch.clone(),
                    },
                    index_fingerprint: changes.staged_fingerprint.clone().unwrap(),
                },
                mode,
                &CancellationToken::new(),
            )
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.store.shutdown_for_test().recv().unwrap();
    }
}

#[test]
fn workspace_revert_refuses_replaced_root_or_git_directory_even_with_the_same_index() {
    for replace_root in [true, false] {
        let fixture = Fixture::with_active(1);
        let root = &fixture.roots[0];
        let original = fixture.preview(WorkspaceRevertMode::KeepStaging);
        let mut selection = original.selection().clone();
        selection.checkout.paths = vec!["目录/已删除.txt".into()];
        let preview = fixture
            .store
            .prepare_workspace_revert(
                original.repo_id(),
                original.lifetime(),
                &selection,
                WorkspaceRevertMode::KeepStaging,
                &CancellationToken::new(),
            )
            .unwrap();
        let index = std::fs::read(root.join(".git/index")).unwrap();
        let saved = fixture.temp.path().join("保留原目录");
        assert!(
            fixture
                .store
                .attached_repository(preview.repo_id(), preview.lifetime())
                .is_none(),
            "the reviewed project stays unloaded so its directory can be replaced externally"
        );
        if replace_root {
            std::fs::rename(root, &saved).unwrap();
            std::fs::create_dir(root).unwrap();
            std::fs::rename(saved.join(".git"), root.join(".git")).unwrap();
        } else {
            std::fs::rename(root.join(".git"), &saved).unwrap();
            std::fs::create_dir(root.join(".git")).unwrap();
            for entry in std::fs::read_dir(&saved).unwrap() {
                let entry = entry.unwrap();
                std::fs::rename(entry.path(), root.join(".git").join(entry.file_name())).unwrap();
            }
        }
        assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
        let outcome = fixture.store.apply_workspace_revert(
            &preview,
            false,
            OperationId::allocate(),
            &CancellationToken::new(),
        );
        let error = outcome.result.unwrap_err().to_string();
        assert!(
            error.contains(if replace_root {
                "project directory changed"
            } else {
                "repository directory changed"
            }),
            "{error}"
        );
        assert!(outcome.filesystem.changes.is_empty());
        assert!(!root.join("目录").exists());
        assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    }
}

#[test]
fn workspace_revert_preserves_staging_or_restores_head_only_in_the_reviewed_project() {
    for mode in [
        WorkspaceRevertMode::KeepStaging,
        WorkspaceRevertMode::IncludeStaging,
    ] {
        let fixture = Fixture::new();
        let root = &fixture.roots[0];
        let other = &fixture.roots[1];
        let index = std::fs::read(root.join(".git/index")).unwrap();
        let other_index = std::fs::read(other.join(".git/index")).unwrap();
        let head = git(root, &["rev-parse", "HEAD"]);
        let preview = fixture.preview(mode);
        assert_eq!(std::fs::read(root.join("说明.txt")).unwrap(), b"local\r\n");
        assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
        if mode == WorkspaceRevertMode::IncludeStaging {
            assert!(
                fixture
                    .store
                    .apply_workspace_revert(
                        &preview,
                        false,
                        OperationId::allocate(),
                        &CancellationToken::new()
                    )
                    .result
                    .is_err()
            );
            assert!(
                preview
                    .paths()
                    .iter()
                    .any(|path| path.path == Path::new("新增.txt")
                        && path.action == WorkspaceRevertAction::TrashRequired
                        && path.index_changed)
            );
        }
        let outcome = fixture.store.apply_workspace_revert(
            &preview,
            mode == WorkspaceRevertMode::IncludeStaging,
            OperationId::allocate(),
            &CancellationToken::new(),
        );
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);
        assert!(!outcome.rolled_back);
        assert_eq!(git(root, &["rev-parse", "HEAD"]), head);
        assert_eq!(
            std::fs::read(root.join("目录/已删除.txt")).unwrap(),
            b"HEAD\r\n"
        );
        assert_eq!(git(root, &["show", ":保留.txt"]), "keep staged");
        match mode {
            WorkspaceRevertMode::KeepStaging => {
                assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
                assert_eq!(std::fs::read(root.join("说明.txt")).unwrap(), b"index\r\n");
                assert_eq!(
                    std::fs::read(root.join("新增.txt")).unwrap(),
                    b"staged new\r\n"
                );
                assert!(root.join("未跟踪.txt").exists());
            }
            WorkspaceRevertMode::IncludeStaging => {
                assert_eq!(std::fs::read(root.join("说明.txt")).unwrap(), b"HEAD\r\n");
                assert!(!root.join("新增.txt").exists());
                assert!(!root.join("未跟踪.txt").exists());
                assert_eq!(
                    git(root, &["diff", "--cached", "--name-only", "-z"]),
                    "保留.txt\0"
                );
            }
        }
        assert_eq!(
            std::fs::read(other.join(".git/index")).unwrap(),
            other_index
        );
        assert_eq!(std::fs::read(other.join("说明.txt")).unwrap(), b"local\r\n");
        let undone = fixture
            .store
            .filesystem()
            .lock()
            .unwrap()
            .execute(Request::new(Operation::Undo), |_| {});
        assert!(undone.succeeded(), "{undone:?}");
        assert_eq!(std::fs::read(root.join("说明.txt")).unwrap(), b"local\r\n");
        assert_eq!(
            std::fs::read(root.join("新增.txt")).unwrap(),
            b"new local\r\n"
        );
        assert_eq!(
            std::fs::read(root.join("未跟踪.txt")).unwrap(),
            b"untracked\r\n"
        );
        assert!(!root.join("目录").exists());
        // File recovery does not pretend to recover the Git index.
        assert_eq!(
            git(root, &["show", ":说明.txt"]),
            if mode == WorkspaceRevertMode::KeepStaging {
                "index"
            } else {
                "HEAD"
            }
        );
    }
}

#[test]
fn workspace_revert_rejects_stale_file_index_lifetime_and_revoked_request() {
    let fixture = Fixture::new();
    let root = &fixture.roots[0];
    let preview = fixture.preview(WorkspaceRevertMode::KeepStaging);
    std::fs::write(root.join("说明.txt"), "外部新修改").unwrap();
    let index = std::fs::read(root.join(".git/index")).unwrap();
    let result = fixture.store.apply_workspace_revert(
        &preview,
        false,
        OperationId::allocate(),
        &CancellationToken::new(),
    );
    assert!(result.result.is_err());
    assert!(result.filesystem.changes.is_empty());
    assert_eq!(
        std::fs::read_to_string(root.join("说明.txt")).unwrap(),
        "外部新修改"
    );
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    assert!(!root.join("目录").exists());
    let mut preview = fixture.preview(WorkspaceRevertMode::KeepStaging);
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert!(
        fixture
            .store
            .apply_workspace_revert(&preview, false, OperationId::allocate(), &cancellation)
            .result
            .is_err()
    );
    Arc::get_mut(&mut preview).unwrap().lifetime += 1;
    assert!(
        fixture
            .store
            .apply_workspace_revert(
                &preview,
                false,
                OperationId::allocate(),
                &CancellationToken::new()
            )
            .result
            .is_err()
    );
    let preview = fixture.preview(WorkspaceRevertMode::KeepStaging);
    git(root, &["add", "保留.txt", "说明.txt"]);
    assert!(
        fixture
            .store
            .apply_workspace_revert(
                &preview,
                false,
                OperationId::allocate(),
                &CancellationToken::new()
            )
            .result
            .is_err()
    );
    assert!(!root.join("目录").exists());
}

#[test]
fn workspace_revert_recovers_files_if_index_publication_detects_changed_head() {
    let fixture = Fixture::new();
    let root = &fixture.roots[0];
    let preview = fixture.preview(WorkspaceRevertMode::IncludeStaging);
    let cancellation = CancellationToken::new();
    let repo = fixture
        .store
        .workspace_repository(preview.repo_id, preview.lifetime, &cancellation)
        .unwrap();
    let index = std::fs::read(root.join(".git/index")).unwrap();
    let mut transaction = repo
        .begin_workspace_revert(preview.prepared.clone(), &cancellation)
        .unwrap();
    let mut filesystem = fixture.store.filesystem().lock().unwrap();
    let job = OperationId::allocate();
    requests::execute(&mut filesystem, &preview, true, job, &cancellation).unwrap();
    git(root, &["update-ref", "HEAD", "HEAD^"]);
    let result = transaction.publish(&cancellation);
    assert!(result.is_err());
    let mut outcome = WorkspaceRevertOutcome {
        result: Ok(()),
        filesystem: OperationResult {
            id: job,
            saved_version: None,
            moved_versions: Default::default(),
            items: vec![],
            changes: vec![],
            undo_available: false,
            redo_available: false,
        },
        rolled_back: false,
    };
    assert!(execution::rollback_if_needed(&mut filesystem, job, result, &mut outcome).is_err());
    assert!(outcome.rolled_back);
    assert!(!filesystem.journal_status().1);
    assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(std::fs::read(root.join("说明.txt")).unwrap(), b"local\r\n");
    assert_eq!(
        std::fs::read(root.join("新增.txt")).unwrap(),
        b"new local\r\n"
    );
    assert!(root.join("未跟踪.txt").exists());
    assert!(!root.join("目录").exists());
    assert!(fixture.temp.path().exists());
}
