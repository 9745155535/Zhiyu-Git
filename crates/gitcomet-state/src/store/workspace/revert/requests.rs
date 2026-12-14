use super::{
    WorkspaceRevertAction, WorkspaceRevertPath, WorkspaceRevertPreview, canonical_root,
    checked_target, file_version,
};
use crate::store::workspace::unavailable;
use gitcomet_core::filesystem::{
    Cancellation, ConflictChoice, ConflictResolution, DirectoryIdentity, Filesystem, ItemOutcome,
    Operation, OperationId, OperationResult, Request, TransferIntent,
};
use gitcomet_core::services::{CancellationToken, Result};
use std::path::Path;

pub(super) fn validate(preview: &WorkspaceRevertPreview) -> Result<()> {
    validate_root(preview)?;
    for path in &preview.paths {
        validate_path(preview, path)?;
    }
    Ok(())
}

pub(super) fn validate_root(preview: &WorkspaceRevertPreview) -> Result<()> {
    if canonical_root(preview.workdir())? != preview.root
        || DirectoryIdentity::read(&preview.root)? != preview.root_identity
    {
        return Err(unavailable(
            "The project directory changed. Review the revert again.",
        ));
    }
    if gitcomet_core::path_utils::resolved_git_dir(&preview.root).as_ref()
        != Some(&preview.git_directory.0)
        || DirectoryIdentity::read(&preview.git_directory.0)? != preview.git_directory.1
    {
        return Err(unavailable(
            "The project repository directory changed. Review the revert again.",
        ));
    }
    Ok(())
}

fn validate_path(preview: &WorkspaceRevertPreview, path: &WorkspaceRevertPath) -> Result<()> {
    validate_root(preview)?;
    if checked_target(&preview.root, &path.path)? != path.target
        || file_version(&path.target)? != path.expected
    {
        return Err(unavailable(
            "A selected file changed after review. Refresh before reverting.",
        ));
    }
    Ok(())
}

pub(super) fn execute(
    filesystem: &mut Filesystem,
    preview: &WorkspaceRevertPreview,
    trash_files: bool,
    job: OperationId,
    cancellation: &CancellationToken,
) -> Result<()> {
    for path in &preview.paths {
        cancellation.check_cancelled()?;
        validate_path(preview, path)?;
        let operation = match path.action {
            WorkspaceRevertAction::Keep => continue,
            WorkspaceRevertAction::TrashOptional if !trash_files => continue,
            WorkspaceRevertAction::TrashOptional | WorkspaceRevertAction::TrashRequired => {
                Operation::Trash {
                    sources: vec![path.target.clone()],
                }
            }
            WorkspaceRevertAction::Restore => {
                let export = preview
                    .prepared
                    .files()
                    .iter()
                    .find(|file| file.path() == path.path)
                    .and_then(|file| file.export())
                    .ok_or_else(|| unavailable("Prepared file is unavailable."))?;
                create_parents(
                    filesystem,
                    &preview.root,
                    path.target.parent().unwrap(),
                    job,
                    cancellation,
                )?;
                Operation::Transfer {
                    sources: vec![export.to_owned()],
                    destination: path.target.parent().unwrap().to_owned(),
                    intent: TransferIntent::Copy,
                }
            }
        };
        let mut request = request(operation, job, cancellation);
        if let Some(expected) = &path.expected {
            request.resolutions.insert(
                path.target.clone(),
                ConflictResolution {
                    expected: expected.clone(),
                    choice: ConflictChoice::Replace,
                },
            );
        }
        let result = filesystem.execute_checked(
            request,
            |_| validate_path(preview, path).map_err(std::io::Error::other),
            |_| {},
        );
        completed(result)?;
    }
    cancellation.check_cancelled()
}

fn create_parents(
    filesystem: &mut Filesystem,
    root: &Path,
    parent: &Path,
    job: OperationId,
    cancellation: &CancellationToken,
) -> Result<()> {
    let relative = parent
        .strip_prefix(root)
        .map_err(|_| unavailable("File is outside the project."))?;
    let mut path = root.to_owned();
    for component in relative.components() {
        path.push(component.as_os_str());
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err(unavailable("A file's parent directory changed.")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                completed(filesystem.execute(
                    request(
                        Operation::CreateDirectory { path: path.clone() },
                        job,
                        cancellation,
                    ),
                    |_| {},
                ))?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn request(operation: Operation, job: OperationId, cancellation: &CancellationToken) -> Request {
    let mut request = Request::new(operation);
    request.logical_id = job;
    request.cancellation = Cancellation::default().with_parent(cancellation.clone());
    request
}

fn completed(result: OperationResult) -> Result<()> {
    if result
        .items
        .iter()
        .all(|item| matches!(item.outcome, ItemOutcome::Completed))
    {
        return Ok(());
    }
    let detail = result
        .items
        .iter()
        .find_map(|item| match &item.outcome {
            ItemOutcome::Failed(error) => Some(error.clone()),
            ItemOutcome::Cancelled => Some("Revert cancelled.".into()),
            ItemOutcome::Conflict(_) => Some("A selected file changed after review.".into()),
            _ => None,
        })
        .unwrap_or_else(|| "A selected file was not reverted.".into());
    Err(unavailable(&detail))
}
