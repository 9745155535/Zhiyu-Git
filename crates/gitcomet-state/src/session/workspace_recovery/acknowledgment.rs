use super::{
    ReceiptDocument, WorkspaceReceiptState, canonical_path, invalid, read_receipt, write_receipt,
};
use crate::session::Workspace;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Called only after the matching session snapshot was durably written. The
/// index comes from receipts, not workdir basenames, even when a disk is absent.
pub fn acknowledge_workspace_receipts(
    root: &Path,
    workspaces: &[Workspace],
    retired: &BTreeSet<PathBuf>,
) -> Vec<String> {
    let root = match canonical_path(root) {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return vec![],
        Err(error) => return vec![error.to_string()],
    };
    let mut failures = Vec::new();
    let result = visit_receipts(&root, |document| {
        let result = document
            .and_then(|document| acknowledge_document(&root, document, workspaces, retired));
        if let Err(error) = result
            && failures.len() < 32
        {
            failures.push(error.to_string());
        }
    });
    if let Err(error) = result {
        failures.push(error.to_string());
    }
    failures
}

fn acknowledge_document(
    root: &Path,
    document: ReceiptDocument,
    workspaces: &[Workspace],
    retired: &BTreeSet<PathBuf>,
) -> io::Result<()> {
    let mut receipt = document.receipt;
    let workdir = &receipt.project.workdir;
    let live = workspaces
        .iter()
        .any(|workspace| workspace.repositories.contains(workdir));
    let project = workspaces
        .iter()
        .filter(|workspace| workspace.id == receipt.workspace)
        .filter_map(|workspace| workspace.projects.as_ref())
        .flatten()
        .find(|project| project.managed && project.workdir == *workdir);
    let state = if let Some(project) = project {
        if project.source != receipt.project.source
            || (!document.legacy && project.id != receipt.project.id)
        {
            return Err(invalid(&format!(
                "{}: Saved project does not match its recovery record",
                workdir.display()
            )));
        }
        WorkspaceReceiptState::Accepted
    } else if !live && retired.contains(workdir) {
        WorkspaceReceiptState::Retired
    } else {
        return Ok(());
    };
    if receipt.state != state || document.legacy {
        receipt.state = state;
        if let Some(project) = project {
            receipt.project = project.clone();
        }
        write_receipt(root, &receipt)?;
    }
    Ok(())
}

/// Bound work independently of data directory size. Invalid receipts are not
/// rewritten and remain available for diagnosis and subsequent recovery.
fn visit_receipts(
    root: &Path,
    mut visit: impl FnMut(io::Result<ReceiptDocument>),
) -> io::Result<()> {
    let mut records = 0;
    for (index, entry) in fs::read_dir(root)?.enumerate() {
        if index >= 4096 {
            return Err(invalid(
                "Receipt acknowledgement directory limit reached; retry after reviewing recovery records",
            ));
        }
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if Uuid::parse_str(&name).is_err() {
            continue;
        }
        let container = entry.path();
        let metadata = fs::symlink_metadata(&container)?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || canonical_path(&container)? != container
        {
            continue;
        }
        for entry in fs::read_dir(container)? {
            records += 1;
            if records > 16384 {
                return Err(invalid(
                    "Receipt acknowledgement record limit reached; pending records have been kept",
                ));
            }
            let path = entry?.path();
            if !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".project.json"))
            {
                continue;
            }
            visit(read_receipt(root, &path).map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            }));
        }
    }
    Ok(())
}
