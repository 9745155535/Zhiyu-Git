use super::{IndexLock, refused};
use gitcomet_core::{domain::CommitId, filesystem::DiskVersion};
use gitcomet_core::{
    error::Error,
    services::{CancellationToken, Result},
    workspace_revert::{PreparedWorkspaceRevert, WorkspaceRevertMode, WorkspaceRevertTransaction},
};
use gix::bstr::ByteSlice as _;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) struct Transaction {
    prepared: Arc<PreparedWorkspaceRevert>,
    index: PathBuf,
    original: Option<DiskVersion>,
    _operation: super::super::bare_lifecycle::OperationLease,
    _lock: IndexLock,
    published: bool,
}

fn disk_index(path: &Path) -> Result<Option<DiskVersion>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
            Ok(Some(DiskVersion::read(path)?))
        }
        Ok(_) => Err(refused(
            "The Git index must be a regular file before reverting.",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

impl Transaction {
    pub(super) fn new(
        prepared: Arc<PreparedWorkspaceRevert>,
        index: PathBuf,
        operation: super::super::bare_lifecycle::OperationLease,
        lock: IndexLock,
    ) -> Result<Self> {
        let original = disk_index(&index)?;
        Ok(Self {
            prepared,
            index,
            original,
            _operation: operation,
            _lock: lock,
            published: false,
        })
    }
}

impl WorkspaceRevertTransaction for Transaction {
    fn publish(&mut self, cancellation: &CancellationToken) -> Result<()> {
        if self.published {
            return Err(refused("This revert was already published."));
        }
        cancellation.check_cancelled()?;
        self.prepared.validate_candidate(cancellation)?;
        let snapshot = self.prepared.snapshot();
        let repo = crate::open::open_worktree_repo(&snapshot.workdir)
            .map_err(|error| refused(format!("Cannot verify revert checkout: {error}")))?;
        let head =
            crate::refs::head_oid(&repo)?.map(|oid| CommitId(super::super::oid_to_arc_str(&oid)));
        let branch =
            crate::refs::head_name(&repo)?.map(|name| name.shorten().to_str_lossy().into_owned());
        if repo.index_path() != self.index
            || head != snapshot.selection.checkout.expected_head
            || branch != snapshot.selection.checkout.expected_branch
        {
            return Err(refused("Branch or HEAD changed. Review the revert again."));
        }
        if disk_index(&self.index)? != self.original {
            return Err(refused("Staged content changed. Review the revert again."));
        }
        if snapshot.mode == WorkspaceRevertMode::IncludeStaging {
            let staged = tempfile::Builder::new()
                .prefix("revert-publish-")
                .tempfile_in(self.index.parent().unwrap())?;
            fs::copy(self.prepared.candidate(), staged.path())?;
            if let Ok(metadata) = fs::metadata(&self.index) {
                staged.as_file().set_permissions(metadata.permissions())?;
            }
            staged.as_file().sync_all()?;
            cancellation.check_cancelled()?;
            staged
                .persist(&self.index)
                .map_err(|error| Error::from(error.error))?;
        }
        self.published = true;
        Ok(())
    }
}
