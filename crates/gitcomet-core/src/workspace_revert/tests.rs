use super::*;
use crate::filesystem::{
    Cancellation, ConflictChoice, ConflictResolution, Filesystem, ItemOutcome, Operation, Request,
    TransferIntent,
};
use crate::services::SelectedCommit;

fn preparation() -> PreparedWorkspaceRevert {
    let storage = tempfile::tempdir().unwrap();
    let candidate = storage.path().join("index");
    std::fs::write(&candidate, "private candidate").unwrap();
    let files = storage.path().join("files");
    std::fs::create_dir(&files).unwrap();
    let source = files.join("审批.txt");
    std::fs::write(&source, "exported").unwrap();
    let snapshot = WorkspaceRevertSnapshot {
        workdir: storage.path().join("repo"),
        selection: StagedCommit {
            checkout: SelectedCommit {
                paths: vec!["审批.txt".into()],
                expected_head: None,
                expected_branch: Some("dev".into()),
            },
            index_fingerprint: "reviewed index".into(),
        },
        mode: WorkspaceRevertMode::KeepStaging,
    };
    PreparedWorkspaceRevert::new(
        snapshot,
        vec![WorkspaceRevertFile::new("审批.txt".into(), Some(source), true, false).unwrap()],
        storage,
        candidate,
        (),
    )
    .unwrap()
}

#[test]
fn revert_preparation_detects_changed_exports_and_candidate_contents() {
    let prepared = preparation();
    prepared
        .validate_artifacts(&CancellationToken::new())
        .unwrap();
    std::fs::write(prepared.files()[0].export().unwrap(), "other content").unwrap();
    assert!(
        prepared
            .validate_artifacts(&CancellationToken::new())
            .is_err()
    );
    let prepared = preparation();
    std::fs::write(prepared.candidate(), "changed index").unwrap();
    assert!(
        prepared
            .validate_artifacts(&CancellationToken::new())
            .is_err()
    );
}

#[test]
fn project_revocation_cancels_file_copy_without_cancelling_a_fresh_request() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    let work = root.path().join("work");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&work).unwrap();
    let path = source.join("审批.txt");
    std::fs::write(&path, "reviewed").unwrap();
    let parent = CancellationToken::new();
    let mut request = Request::new(Operation::Transfer {
        sources: vec![path.clone()],
        destination: work.clone(),
        intent: TransferIntent::Copy,
    });
    request.cancellation = Cancellation::default().with_parent(parent.clone());
    let mut filesystem = Filesystem::default();
    filesystem
        .configure_journal_storage(&root.path().join("journal"))
        .unwrap();
    let result = filesystem.execute(request, |_| parent.cancel());
    assert!(
        result
            .items
            .iter()
            .all(|item| matches!(item.outcome, ItemOutcome::Cancelled))
    );
    assert!(!work.join("审批.txt").exists());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "reviewed");
    let request = Request::new(Operation::Transfer {
        sources: vec![path],
        destination: work.clone(),
        intent: TransferIntent::Copy,
    });
    assert!(filesystem.execute(request, |_| {}).succeeded());
    assert_eq!(
        std::fs::read_to_string(work.join("审批.txt")).unwrap(),
        "reviewed"
    );
}

#[test]
fn journaled_revert_copy_restores_original_after_export_is_gone_and_protects_later_edits() {
    let root = tempfile::tempdir().unwrap();
    let exports = tempfile::tempdir().unwrap();
    let work = root.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let destination = work.join("审批.txt");
    std::fs::write(&destination, "original local edits").unwrap();
    let source = exports.path().join("审批.txt");
    std::fs::write(&source, "reviewed index").unwrap();
    let mut request = Request::new(Operation::Transfer {
        sources: vec![source],
        destination: work,
        intent: TransferIntent::Copy,
    });
    request.resolutions.insert(
        destination.clone(),
        ConflictResolution {
            expected: DiskVersion::read(&destination).unwrap(),
            choice: ConflictChoice::Replace,
        },
    );
    let mut filesystem = Filesystem::default();
    filesystem
        .configure_journal_storage(&root.path().join("journal"))
        .unwrap();
    assert!(filesystem.execute(request, |_| {}).succeeded());
    drop(exports);
    assert_eq!(
        std::fs::read_to_string(&destination).unwrap(),
        "reviewed index"
    );
    let undone = filesystem.execute(Request::new(Operation::Undo), |_| {});
    assert!(undone.succeeded());
    assert!(
        undone
            .changes
            .iter()
            .any(|change| change.old.as_ref() == Some(&destination)
                && change.new.as_ref() == Some(&destination))
    );
    assert!(undone.moved_versions.contains_key(&destination));
    assert_eq!(
        std::fs::read_to_string(&destination).unwrap(),
        "original local edits"
    );
    assert!(
        filesystem
            .execute(Request::new(Operation::Redo), |_| {})
            .succeeded()
    );
    assert_eq!(
        std::fs::read_to_string(&destination).unwrap(),
        "reviewed index"
    );
    std::fs::write(&destination, "new external edit").unwrap();
    assert!(
        !filesystem
            .execute(Request::new(Operation::Undo), |_| {})
            .succeeded()
    );
    assert_eq!(
        std::fs::read_to_string(destination).unwrap(),
        "new external edit"
    );
}
