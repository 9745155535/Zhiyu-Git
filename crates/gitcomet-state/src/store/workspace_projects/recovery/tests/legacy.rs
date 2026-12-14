use super::*;

#[test]
fn workspace_recovery_legacy_records_require_review_and_never_guess_a_replacement() {
    let (_temp, source, root) = fixture();
    let (store, _events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    let mut workspace = Workspace::native("旧配置恢复");
    let checkout = uuid::Uuid::new_v4();
    let directory = root
        .join(workspace.id.to_string())
        .join(checkout.to_string());
    fs::create_dir_all(directory.parent().unwrap()).unwrap();
    git(
        &source,
        &[
            "worktree",
            "add",
            "-b",
            "feature/旧记录",
            directory.to_str().unwrap(),
        ],
    );
    let mut project = WorkspaceProject::existing(canonical_path(&directory).unwrap());
    project.source = source.clone();
    project.id = checkout;
    project.managed = true;
    project.branch = Some("feature/旧记录".into());
    let root = canonical_path(&root).unwrap();
    let path = receipt_path(&root, &project.workdir).unwrap();
    let mut legacy = project.clone();
    legacy.id = checkout;
    fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates[0].creation_interrupted);
    assert_eq!(scan.candidates[0].project.id, legacy.id);
    assert!(
        store
            .validate_workspace_recovery(
                &scan.candidates[0],
                &[workspace.clone()],
                &root,
                &BTreeSet::new(),
                &CancellationToken::new()
            )
            .is_ok()
    );
    workspace.repositories = vec![source.clone()];
    workspace.projects = Some(vec![WorkspaceProject::existing(source)]);
    let scan = store
        .scan_workspace_recovery(
            &[workspace.clone()],
            workspace.id,
            &root,
            &BTreeSet::new(),
            &CancellationToken::new(),
        )
        .unwrap();
    assert!(scan.candidates.is_empty());
    assert_eq!(scan.unavailable_workdirs, vec![project.workdir]);
    assert!(scan.issues.iter().any(|issue| issue.contains("ambiguous")));
    store.shutdown_for_test().recv().unwrap();
}
