//! Portable project membership, separate from private session and recovery data.
use super::Workspace;
use gitcomet_core::services::{CancellationToken, Result};
use std::path::{Path, PathBuf};

mod codec;
mod discovery;
mod paths;
#[cfg(test)]
mod tests;
mod validation;

pub const WORKSPACE_MANIFEST_FILE: &str = "zhiyu-workspaces.json";
const FORMAT: &str = "zhiyu-git-workspaces";
const FORMAT_VERSION: u32 = 1;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_WORKSPACES: usize = 256;
const MAX_PROJECTS: usize = 2048;

#[derive(Clone, Debug)]
pub struct WorkspaceImportCandidate {
    pub workspace: Workspace,
    pub source_file: PathBuf,
    pub missing_workdirs: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub blocking_errors: Vec<String>,
}

#[derive(Default, Debug)]
pub struct WorkspaceManifestScan {
    pub candidates: Vec<WorkspaceImportCandidate>,
    pub issues: Vec<String>,
    pub incomplete: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct WorkspaceManifestLimits {
    pub depth: usize,
    pub directories: usize,
    pub manifests: usize,
    pub workspaces: usize,
    pub file_bytes: u64,
}

impl Default for WorkspaceManifestLimits {
    fn default() -> Self {
        Self {
            depth: 6,
            directories: 10_000,
            manifests: 512,
            workspaces: 2048,
            file_bytes: MAX_MANIFEST_BYTES,
        }
    }
}

/// Read-only, bounded traversal. No Git command or project mutation is performed.
pub fn scan_parent(
    parent: &Path,
    limits: WorkspaceManifestLimits,
    cancel: &CancellationToken,
) -> Result<WorkspaceManifestScan> {
    discovery::scan_parent(parent, limits, cancel)
}

/// Worker-only probe for explicit folder opens. A Git repository retains its
/// ordinary open behavior; a saved group beneath a plain parent opens import.
pub fn parent_has_workspaces(path: &Path, cancel: &CancellationToken) -> Result<bool> {
    cancel.check_cancelled()?;
    if !path.is_dir()
        || path.join(".git").exists()
        || (path.join("HEAD").is_file() && path.join("objects").is_dir())
    {
        return Ok(false);
    }
    Ok(
        !scan_parent(path, WorkspaceManifestLimits::default(), cancel)?
            .candidates
            .is_empty(),
    )
}

/// Serializes only membership and usage intent. `base` is the output directory.
pub fn encode_workspaces(workspaces: &[Workspace], base: &Path) -> Result<Vec<u8>> {
    codec::encode_workspaces(workspaces, base)
}

/// `manifest_file` supplies the base for relative paths. This does not adopt files.
pub fn decode_manifest(
    bytes: &[u8],
    manifest_file: &Path,
) -> Result<Vec<WorkspaceImportCandidate>> {
    codec::decode_manifest(bytes, manifest_file)
}

/// Recheck immediately before registration, including earlier successful imports.
pub fn validate_import_candidate(
    candidate: &WorkspaceImportCandidate,
    existing: &[Workspace],
) -> Result<()> {
    validation::validate_import_candidate(candidate, existing)
}

/// Worker-only: refresh directory observations before importing a reviewed row.
pub fn inspect_candidate(candidate: &WorkspaceImportCandidate) -> Result<WorkspaceImportCandidate> {
    refresh_candidate(candidate, &CancellationToken::new())
}

/// Worker-only recheck of the reviewed paths; admission still needs the latest catalog.
pub fn refresh_candidate(
    candidate: &WorkspaceImportCandidate,
    cancel: &CancellationToken,
) -> Result<WorkspaceImportCandidate> {
    if let Some(error) = candidate.blocking_errors.first() {
        return Err(invalid(format!(
            "Rescan this incompatible workspace before importing: {error}"
        )));
    }
    validation::inspect_with_cancel(candidate, cancel)
}

fn invalid(message: impl Into<String>) -> gitcomet_core::error::Error {
    gitcomet_core::error::Error::new(gitcomet_core::error::ErrorKind::Backend(message.into()))
}
