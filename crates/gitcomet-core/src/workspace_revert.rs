//! Reviewed exports for file reversion; preparation never changes the checkout.
use crate::{
    error::{Error, ErrorKind},
    filesystem::DiskVersion,
    path_utils::validated_repo_relative_path,
    services::{CancellationToken, Result, StagedCommit},
};
use std::path::{Path, PathBuf};

pub trait RevertBackendProof: std::any::Any + Send + Sync + std::fmt::Debug {
    fn as_any(&self) -> &dyn std::any::Any;
}

impl<T: std::any::Any + Send + Sync + std::fmt::Debug> RevertBackendProof for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceRevertMode {
    KeepStaging,
    IncludeStaging,
}

#[derive(Clone, Debug)]
pub struct WorkspaceRevertSnapshot {
    pub workdir: PathBuf,
    pub selection: StagedCommit,
    pub mode: WorkspaceRevertMode,
}

#[derive(Debug)]
pub struct WorkspaceRevertFile {
    path: PathBuf,
    export: Option<(PathBuf, DiskVersion)>,
    indexed_before: bool,
    index_changed: bool,
}

impl WorkspaceRevertFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn export(&self) -> Option<&Path> {
        self.export.as_ref().map(|(path, _)| path.as_path())
    }
    pub fn indexed_before(&self) -> bool {
        self.indexed_before
    }
    pub fn index_changed(&self) -> bool {
        self.index_changed
    }
    pub fn export_version(&self) -> Option<&DiskVersion> {
        self.export.as_ref().map(|(_, version)| version)
    }

    /// Backends supply only exact files exported inside their owned preparation tree.
    pub fn new(
        path: PathBuf,
        export: Option<PathBuf>,
        indexed_before: bool,
        index_changed: bool,
    ) -> Result<Self> {
        validated_repo_relative_path(&path)?;
        let export = export
            .map(|path| DiskVersion::read(&path).map(|version| (path, version)))
            .transpose()?;
        Ok(Self {
            path,
            export,
            indexed_before,
            index_changed,
        })
    }
}

/// The temp tree remains alive until every preview and applying worker releases it.
#[derive(Debug)]
pub struct PreparedWorkspaceRevert {
    snapshot: WorkspaceRevertSnapshot,
    files: Vec<WorkspaceRevertFile>,
    storage: tempfile::TempDir,
    candidate: PathBuf,
    candidate_version: DiskVersion,
    backend: Box<dyn RevertBackendProof>,
}

impl PreparedWorkspaceRevert {
    pub fn new(
        snapshot: WorkspaceRevertSnapshot,
        files: Vec<WorkspaceRevertFile>,
        storage: tempfile::TempDir,
        candidate: PathBuf,
        backend: impl RevertBackendProof,
    ) -> Result<Self> {
        let invalid = || {
            Error::new(ErrorKind::Backend(
                "Invalid file-revert preparation scope".into(),
            ))
        };
        if snapshot.selection.checkout.paths.is_empty()
            || candidate != storage.path().join("index")
            || !std::fs::symlink_metadata(&candidate)?.is_file()
        {
            return Err(invalid());
        }
        let mut paths = snapshot.selection.checkout.paths.clone();
        paths.sort();
        paths.dedup();
        let mut exported = Vec::new();
        for file in &files {
            validated_repo_relative_path(file.path())?;
            if let Some(path) = file.export()
                && path != storage.path().join("files").join(file.path())
            {
                return Err(invalid());
            }
            exported.push(file.path.clone());
        }
        exported.sort();
        if paths != exported {
            return Err(invalid());
        }
        let candidate_version = DiskVersion::read(&candidate)?;
        Ok(Self {
            snapshot,
            files,
            storage,
            candidate,
            candidate_version,
            backend: Box::new(backend),
        })
    }

    pub fn snapshot(&self) -> &WorkspaceRevertSnapshot {
        &self.snapshot
    }
    pub fn files(&self) -> &[WorkspaceRevertFile] {
        &self.files
    }
    pub fn candidate(&self) -> &Path {
        &self.candidate
    }
    pub fn storage_path(&self) -> &Path {
        self.storage.path()
    }

    /// A backend accepts only preparations bearing its own private marker type.
    pub fn backend<T: std::any::Any>(&self) -> Option<&T> {
        self.backend.as_ref().as_any().downcast_ref()
    }

    pub fn validate_artifacts(&self, cancellation: &CancellationToken) -> Result<()> {
        self.validate_candidate(cancellation)?;
        for file in &self.files {
            cancellation.check_cancelled()?;
            if let Some((path, version)) = &file.export
                && DiskVersion::read(path)? != *version
            {
                return Err(changed());
            }
        }
        cancellation.check_cancelled()
    }

    pub fn validate_candidate(&self, cancellation: &CancellationToken) -> Result<()> {
        cancellation.check_cancelled()?;
        if DiskVersion::read(&self.candidate)? != self.candidate_version {
            return Err(changed());
        }
        cancellation.check_cancelled()
    }
}

fn changed() -> Error {
    Error::new(ErrorKind::Backend(
        "Prepared revert content changed. Review the files again.".into(),
    ))
}

/// Holds the real index lock; publishing affects selected entries only.
pub trait WorkspaceRevertTransaction: Send {
    fn publish(&mut self, cancellation: &CancellationToken) -> Result<()>;
}

#[cfg(test)]
mod tests;
