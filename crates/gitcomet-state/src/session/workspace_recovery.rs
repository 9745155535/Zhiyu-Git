//! Durable receipts for checkouts prepared before their catalog is saved.
#[cfg(test)]
use super::Workspace;
use super::{WorkspaceId, WorkspaceProject};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

mod acknowledgment;
mod gate;
mod identity;
mod persistence;
mod records;
pub use acknowledgment::acknowledge_workspace_receipts;
pub use gate::{require_saved_workspace, workspace_configuration_file};
pub(crate) use identity::{
    independent_source, validate_independent_identity, verified_v1_receipt_workdir,
    write_independent_identity,
};
pub(super) use persistence::lenient_retirements;
pub use persistence::*;
pub(crate) use records::{
    dedicated_copy_owner, hooks_only_git_directory, read_receipt, receipt_file, receipt_path,
    validate_receipt, write_receipt,
};

const RECEIPT_VERSION: u32 = 1;
const MAX_RECEIPT_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceReceiptState {
    Preparing,
    Prepared,
    Accepted,
    Retired,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkspaceProjectReceipt {
    pub version: u32,
    pub workspace: WorkspaceId,
    pub checkout: Uuid,
    pub project: WorkspaceProject,
    pub replaces: Option<WorkspaceProject>,
    pub state: WorkspaceReceiptState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<WorkspaceCopyFailure>,
    /// Present only in v2: freezes external naming and destination identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_layout: Option<super::WorkspaceCopyLayout>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkspaceCopyFailure {
    pub phase: String,
    pub message: String,
}

impl WorkspaceProjectReceipt {
    pub fn new(
        workspace: WorkspaceId,
        checkout: Uuid,
        project: WorkspaceProject,
        replaces: Option<WorkspaceProject>,
    ) -> Self {
        Self {
            version: RECEIPT_VERSION,
            workspace,
            checkout,
            project,
            replaces,
            state: WorkspaceReceiptState::Preparing,
            seed: None,
            failure: None,
            copy_layout: None,
        }
    }
    pub fn at(mut self, layout: super::WorkspaceCopyLayout) -> Self {
        self.version = 2;
        self.copy_layout = Some(layout);
        self
    }
}

#[derive(Clone)]
pub(crate) struct ReceiptDocument {
    pub receipt: WorkspaceProjectReceipt,
    pub legacy: bool,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) fn canonical_path(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path).map(gitcomet_core::path_utils::strip_windows_verbatim_prefix)
}

#[cfg(test)]
mod tests;
