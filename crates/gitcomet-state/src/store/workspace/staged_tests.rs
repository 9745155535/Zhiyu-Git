use super::{
    tests::{git, init_fixture, restore_fixture},
    *,
};
use gitcomet_core::services::StagedCommit;

#[test]
fn workspace_staged_commit_reads_parked_index_preserves_worktree_and_rejects_stale_lifetime() {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("活动项目"), temp.path().join("休眠项目")];
    for root in &roots {
        init_fixture(root);
        std::fs::write(root.join("说明.txt"), "已暂存\n").unwrap();
        git(root, &["add", "--", "说明.txt"]);
        std::fs::write(root.join("说明.txt"), "后续工作文件\n").unwrap();
    }
    let (store, _events) = restore_fixture(&roots);
    let first_index = std::fs::read(roots[0].join(".git/index")).unwrap();
    let second_index = std::fs::read(roots[1].join(".git/index")).unwrap();
    let first_head = git(&roots[0], &["rev-parse", "HEAD"]);
    let scan = store.workspace_status(&CancellationToken::new());
    assert_eq!(
        std::fs::read(roots[0].join(".git/index")).unwrap(),
        first_index
    );
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        second_index,
        "scanning must not rewrite the real index"
    );
    let repo = scan
        .iter()
        .find(|repo| repo.workdir.ends_with("休眠项目"))
        .unwrap();
    let changes = repo.changes.as_ref().unwrap();
    let plan = StagedCommit {
        checkout: SelectedCommit {
            paths: vec!["说明.txt".into()],
            expected_head: changes.head.clone(),
            expected_branch: changes.branch.clone(),
        },
        index_fingerprint: changes.staged_fingerprint.clone().unwrap(),
    };
    assert!(
        store
            .commit_workspace_staged(
                repo.repo_id,
                repo.lifetime + 1,
                "错误实例",
                &plan,
                GitHooks::Run
            )
            .is_err()
    );
    store
        .commit_workspace_staged(
            repo.repo_id,
            repo.lifetime,
            "提交休眠项目",
            &plan,
            GitHooks::Run,
        )
        .unwrap();
    assert_eq!(git(&roots[1], &["show", "HEAD:说明.txt"]), "已暂存");
    assert_eq!(
        std::fs::read_to_string(roots[1].join("说明.txt")).unwrap(),
        "后续工作文件\n"
    );
    assert_eq!(
        std::fs::read(roots[0].join(".git/index")).unwrap(),
        first_index
    );
    assert_eq!(git(&roots[0], &["rev-parse", "HEAD"]), first_head);
    assert!(
        matches!(
            store
                .snapshot()
                .repos
                .iter()
                .find(|state| state.id == repo.repo_id)
                .unwrap()
                .history_state
                .log,
            crate::model::Loadable::NotLoaded
        ),
        "staged commits must not load parked history"
    );
    store.shutdown_for_test().recv().unwrap();
}
