use super::{
    tests::{git, init_fixture, restore_fixture},
    *,
};
use crate::store::tests::worktree_redirect::wait_until;
use gitcomet_core::services::StagedCommit;
use std::cell::RefCell;
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug)]
enum Write {
    Stage,
    Selected,
    Staged,
}

fn write(
    store: &AppStore,
    status: &WorkspaceRepositoryStatus,
    kind: Write,
    cancellation: &CancellationToken,
) -> Result<()> {
    let changes = status.changes.as_ref().unwrap();
    let checkout = SelectedCommit {
        paths: vec!["说明.txt".into()],
        expected_head: changes.head.clone(),
        expected_branch: changes.branch.clone(),
    };
    match kind {
        Write::Stage => store.update_workspace_index(
            status.repo_id,
            status.lifetime,
            &checkout,
            WorkspaceIndexOperation::Stage,
            cancellation,
        ),
        Write::Selected => store
            .commit_workspace_files_cancellable(
                status.repo_id,
                status.lifetime,
                "所选提交",
                &checkout,
                GitHooks::Run,
                cancellation,
            )
            .map(|_| ()),
        Write::Staged => store
            .commit_workspace_staged_cancellable(
                status.repo_id,
                status.lifetime,
                "暂存提交",
                &StagedCommit {
                    checkout,
                    index_fingerprint: changes.staged_fingerprint.clone().unwrap(),
                },
                GitHooks::Run,
                cancellation,
            )
            .map(|_| ()),
    }
}

#[test]
fn queued_workspace_writes_recheck_revocation_after_the_repository_gate() {
    for kind in [Write::Stage, Write::Selected, Write::Staged] {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().join("项目 中文"), temp.path().join("其他项目")];
        for root in &roots {
            init_fixture(root);
            std::fs::write(root.join("说明.txt"), "原始\n").unwrap();
            git(root, &["add", "."]);
            git(root, &["commit", "-qm", "files"]);
            std::fs::write(root.join("说明.txt"), "已暂存\n").unwrap();
            git(root, &["add", "."]);
            std::fs::write(root.join("说明.txt"), "后续未暂存\n").unwrap();
        }
        let (store, _events) = restore_fixture(&roots);
        store.disable_repo_monitors_for_test();
        let statuses = store.workspace_status(&CancellationToken::new());
        let status = statuses
            .iter()
            .find(|status| status.workdir == roots[0])
            .unwrap();
        let indices = roots
            .each_ref()
            .map(|root| std::fs::read(root.join(".git/index")).unwrap());
        let heads = roots
            .each_ref()
            .map(|root| git(root, &["rev-parse", "HEAD"]));
        let gate = store
            .workspace_mutation_gate_for_test(status.repo_id, status.lifetime)
            .unwrap();
        let guard = gate.write().unwrap();
        let owners = Arc::strong_count(&gate);
        let cancellation = CancellationToken::new();
        let (finished, result) = mpsc::channel();
        std::thread::scope(|scope| {
            let cancel = &cancellation;
            let store = &store;
            scope.spawn(move || {
                finished.send(write(store, status, kind, cancel)).unwrap();
            });
            wait_until("the queued write to reach its held gate", || {
                assert!(
                    result.try_recv().is_err(),
                    "{kind:?} did not wait for the held gate"
                );
                Arc::strong_count(&gate) > owners
            });
            cancellation.cancel();
            drop(guard);
            let received = RefCell::new(None);
            wait_until("the revoked write to finish", || match result.try_recv() {
                Ok(value) => {
                    received.replace(Some(value));
                    true
                }
                Err(mpsc::TryRecvError::Empty) => false,
                Err(error) => panic!("{kind:?}: {error}"),
            });
            let error = received.into_inner().unwrap().unwrap_err();
            assert!(
                matches!(error.kind(), ErrorKind::Cancelled),
                "{kind:?}: {error}"
            );
        });
        for (index, root) in roots.iter().enumerate() {
            assert_eq!(
                std::fs::read(root.join(".git/index")).unwrap(),
                indices[index],
                "{kind:?}"
            );
            assert_eq!(git(root, &["rev-parse", "HEAD"]), heads[index]);
            assert_eq!(
                std::fs::read_to_string(root.join("说明.txt")).unwrap(),
                "后续未暂存\n"
            );
        }
        // The same reviewed request is actionable with fresh authorization.
        write(&store, status, kind, &CancellationToken::new()).unwrap();
        match kind {
            Write::Stage => assert_eq!(git(&roots[0], &["show", ":说明.txt"]), "后续未暂存"),
            Write::Selected => assert_eq!(git(&roots[0], &["show", "HEAD:说明.txt"]), "后续未暂存"),
            Write::Staged => assert_eq!(git(&roots[0], &["show", "HEAD:说明.txt"]), "已暂存"),
        }
        assert_eq!(
            std::fs::read(roots[1].join(".git/index")).unwrap(),
            indices[1]
        );
        assert_eq!(git(&roots[1], &["rev-parse", "HEAD"]), heads[1]);
        store.shutdown_for_test().recv().unwrap();
    }
}
