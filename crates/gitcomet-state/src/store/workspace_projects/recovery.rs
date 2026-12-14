//! Bounded background discovery and validation of interrupted checkout creation.
use super::{AppStore, refused};
use crate::session::{
    Workspace, WorkspaceId, WorkspaceProject,
    workspace_recovery::{
        ReceiptDocument, WorkspaceProjectReceipt, WorkspaceReceiptState, canonical_path,
        read_receipt, verified_v1_receipt_workdir,
    },
};
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct WorkspaceRecoveryCandidate {
    pub workspace: WorkspaceId,
    pub project: WorkspaceProject,
    pub replaces: Option<WorkspaceProject>,
    pub branch_changed: bool,
    pub original_changed: bool,
    pub creation_interrupted: bool,
    receipt_path: PathBuf,
    expected_receipt: WorkspaceProjectReceipt,
}

#[derive(Default)]
pub struct WorkspaceRecoveryScan {
    pub candidates: Vec<WorkspaceRecoveryCandidate>,
    pub issues: Vec<String>,
    pub unavailable_workdirs: Vec<PathBuf>,
    pub incomplete: bool,
    pub failed_preparations: Vec<WorkspaceFailedPreparation>,
}

#[derive(Clone, Debug)]
pub struct WorkspaceFailedPreparation {
    pub project: WorkspaceProject,
    pub replaces: Option<WorkspaceProject>,
    pub seed: PathBuf,
    pub has_workdir: bool,
    pub failure: Option<crate::session::workspace_recovery::WorkspaceCopyFailure>,
}

impl AppStore {
    /// Bounded worker scan of the original receipt namespace, not copy roots.
    pub fn scan_workspace_recovery(
        &self,
        workspaces: &[Workspace],
        workspace_id: WorkspaceId,
        receipt_root: &Path,
        retired: &BTreeSet<PathBuf>,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceRecoveryScan> {
        cancellation.check_cancelled()?;
        if !workspaces
            .iter()
            .any(|workspace| workspace.id == workspace_id)
        {
            return Ok(WorkspaceRecoveryScan::default());
        }
        let root = match canonical_path(receipt_root) {
            Ok(root) => root,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(WorkspaceRecoveryScan::default());
            }
            Err(error) => return Err(error.into()),
        };
        let container = root.join(workspace_id.to_string());
        let metadata = match fs::symlink_metadata(&container) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(WorkspaceRecoveryScan::default());
            }
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || canonical_path(&container)? != container
        {
            return Err(refused("Recovery directory resolves outside its workspace"));
        }
        let mut scan = WorkspaceRecoveryScan::default();
        for (index, entry) in fs::read_dir(&container)?.enumerate() {
            cancellation.check_cancelled()?;
            if index >= 4096 {
                scan.incomplete = true;
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    record_issue(&mut scan, error.to_string());
                    continue;
                }
            };
            if !entry
                .file_name()
                .to_string_lossy()
                .ends_with(".project.json")
            {
                continue;
            }
            let path = entry.path();
            let document = match read_receipt(&root, &path) {
                Ok(document) => document,
                Err(error) => {
                    if let Some(workdir) = verified_v1_receipt_workdir(&root, &path) {
                        if retired.contains(&workdir)
                            || workspaces
                                .iter()
                                .any(|workspace| workspace.repositories.contains(&workdir))
                        {
                            continue;
                        }
                        if scan.unavailable_workdirs.len() < 32 {
                            scan.unavailable_workdirs.push(workdir);
                        } else {
                            scan.incomplete = true;
                        }
                    }
                    record_issue(&mut scan, format!("{}: {error}", path.display()));
                    continue;
                }
            };
            let workdir = document.receipt.project.workdir.clone();
            if retired.contains(&workdir)
                || workspaces
                    .iter()
                    .any(|workspace| workspace.repositories.contains(&workdir))
            {
                continue;
            }
            let result = (|| {
                if pending_preparation(&document.receipt, &mut scan)? {
                    return Ok(None);
                }
                self.recovery_candidate(document, &path, &root, workspaces, retired, cancellation)
            })();
            match result {
                Ok(Some(candidate)) => scan.candidates.push(candidate),
                Ok(None) => {}
                Err(error) => {
                    if scan.unavailable_workdirs.len() < 32 {
                        scan.unavailable_workdirs.push(workdir.clone());
                    }
                    record_issue(
                        &mut scan,
                        format!("{} ({}): {error}", path.display(), workdir.display()),
                    );
                }
            }
        }
        scan.candidates
            .sort_by(|left, right| left.project.workdir.cmp(&right.project.workdir));
        Ok(scan)
    }

    /// Re-read the receipt and actual Git identity immediately before admission.
    pub fn validate_workspace_recovery(
        &self,
        candidate: &WorkspaceRecoveryCandidate,
        workspaces: &[Workspace],
        receipt_root: &Path,
        retired: &BTreeSet<PathBuf>,
        cancellation: &CancellationToken,
    ) -> Result<WorkspaceRecoveryCandidate> {
        cancellation.check_cancelled()?;
        let root = canonical_path(receipt_root)?;
        let document = read_receipt(&root, &candidate.receipt_path)?;
        if document.receipt != candidate.expected_receipt {
            return Err(refused(
                "Recovery record changed. Refresh the list before restoring it",
            ));
        }
        let validated = self
            .recovery_candidate(
                document,
                &candidate.receipt_path,
                &root,
                workspaces,
                retired,
                cancellation,
            )?
            .ok_or_else(|| refused("This recovery record is no longer pending"))?;
        if validated.project.branch != candidate.project.branch
            || validated.replaces != candidate.replaces
        {
            return Err(refused(
                "Project branch or configuration changed. Refresh the recovery list before restoring it",
            ));
        }
        Ok(validated)
    }

    fn recovery_candidate(
        &self,
        document: ReceiptDocument,
        path: &Path,
        receipt_root: &Path,
        workspaces: &[Workspace],
        retired: &BTreeSet<PathBuf>,
        cancellation: &CancellationToken,
    ) -> Result<Option<WorkspaceRecoveryCandidate>> {
        let receipt = document.receipt;
        if matches!(
            receipt.state,
            WorkspaceReceiptState::Accepted | WorkspaceReceiptState::Retired
        ) || retired.contains(&receipt.project.workdir)
            || workspaces
                .iter()
                .any(|workspace| workspace.repositories.contains(&receipt.project.workdir))
        {
            return Ok(None);
        }
        let Some(workspace) = workspaces
            .iter()
            .find(|workspace| workspace.id == receipt.workspace)
        else {
            return Ok(None);
        };
        let replaces = recovery_replacement(&receipt, workspace, document.legacy)?;
        let (branch, head) =
            self.recovery_repository_state(receipt_root, &receipt, cancellation)?;
        let mut project = receipt.project.clone();
        let branch_changed = project.branch != branch;
        project.branch = branch;
        project.head = head;
        if let Some(original) = &replaces {
            project.id = original.id;
            project.name.clone_from(&original.name);
        }
        let original_changed = receipt.replaces != replaces;
        let creation_interrupted =
            document.legacy || receipt.state == WorkspaceReceiptState::Preparing;
        Ok(Some(WorkspaceRecoveryCandidate {
            workspace: workspace.id,
            project,
            replaces,
            branch_changed,
            original_changed,
            creation_interrupted,
            receipt_path: path.to_path_buf(),
            expected_receipt: receipt,
        }))
    }

    fn recovery_repository_state(
        &self,
        receipt_root: &Path,
        receipt: &WorkspaceProjectReceipt,
        cancellation: &CancellationToken,
    ) -> Result<(Option<String>, Option<String>)> {
        cancellation.check_cancelled()?;
        let workdir = canonical_path(&receipt.project.workdir)?;
        if workdir != receipt.project.workdir {
            return Err(refused("Recovery checkout resolves to another directory"));
        }
        let prepared = self.backend.open_cancellable(&workdir, cancellation)?;
        let gate = super::super::mutation_gate::for_repo(prepared.as_ref());
        let _read = gate.read().unwrap_or_else(|error| error.into_inner());
        cancellation.check_cancelled()?;
        if canonical_path(&prepared.spec().workdir)? != workdir
            || prepared.repository_mode()? != gitcomet_core::domain::RepositoryMode::WorkingTree
        {
            return Err(refused(
                "Recovery directory is not the expected working repository",
            ));
        }
        let common = prepared
            .common_dir()
            .ok_or_else(|| refused("Recovery repository identity is unavailable"))?;
        if receipt.project.independent {
            if receipt.state == WorkspaceReceiptState::Preparing {
                return Err(refused(
                    "The independent copy was interrupted before verification. Its files have been kept; prepare a new copy from the original project",
                ));
            }
            crate::session::workspace_recovery::validate_independent_identity(
                receipt_root,
                receipt,
            )?;
            if canonical_path(&common)? != workdir.join(".git")
                || receipt.project.source == workdir
                || workdir.join(".git/objects/info/alternates").try_exists()?
            {
                return Err(refused(
                    "The prepared project still shares Git storage with another repository",
                ));
            }
        } else {
            let source = self
                .backend
                .open_cancellable(&receipt.project.source, cancellation)?;
            let source_common = source
                .common_dir()
                .ok_or_else(|| refused("Source repository identity is unavailable"))?;
            if canonical_path(&source_common)? != canonical_path(&common)? {
                return Err(refused(
                    "Recovery checkout belongs to a different Git repository",
                ));
            }
        }
        let branch = prepared.current_branch(cancellation)?;
        Ok((
            (!branch.is_empty() && branch != "HEAD").then_some(branch),
            prepared.head_commit_id()?.map(|head| head.to_string()),
        ))
    }
}

fn pending_preparation(
    receipt: &WorkspaceProjectReceipt,
    scan: &mut WorkspaceRecoveryScan,
) -> Result<bool> {
    if receipt.state != WorkspaceReceiptState::Preparing {
        return Ok(false);
    }
    let has_workdir = receipt.project.workdir.try_exists()?;
    if !receipt.project.independent && has_workdir {
        return Ok(false);
    }
    scan.failed_preparations.push(WorkspaceFailedPreparation {
        project: receipt.project.clone(),
        replaces: receipt.replaces.clone(),
        seed: receipt.seed.clone().unwrap_or_else(|| {
            receipt.replaces.as_ref().map_or_else(
                || receipt.project.source.clone(),
                |original| original.workdir.clone(),
            )
        }),
        has_workdir,
        failure: receipt.failure.clone(),
    });
    Ok(true)
}

fn recovery_replacement(
    receipt: &WorkspaceProjectReceipt,
    workspace: &Workspace,
    legacy: bool,
) -> Result<Option<WorkspaceProject>> {
    if let Some(original) = &receipt.replaces {
        return workspace.projects.as_ref().and_then(|projects| projects.iter().find(|project| project.id == original.id && project.source == original.source && project.workdir == original.workdir))
            .cloned().map(Some).ok_or_else(|| refused("The original project was removed or replaced. Its independent files have been kept"));
    }
    if workspace.projects.as_ref().is_some_and(|projects| {
        projects
            .iter()
            .any(|project| project.id == receipt.project.id)
    }) {
        return Err(refused(
            "This project identity is already registered in the workspace",
        ));
    }
    if legacy
        && workspace.projects.as_ref().is_some_and(|projects| {
            projects
                .iter()
                .any(|project| project.source == receipt.project.source)
        })
    {
        return Err(refused(
            "Legacy recovery is ambiguous because this project is already in the workspace. Its files have been kept",
        ));
    }
    Ok(None)
}

fn record_issue(scan: &mut WorkspaceRecoveryScan, message: String) {
    if scan.issues.len() < 32 {
        scan.issues.push(message);
    } else {
        scan.incomplete = true;
    }
}
#[cfg(test)]
mod tests;
