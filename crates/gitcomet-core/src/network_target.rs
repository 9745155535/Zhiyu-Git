//! The checkout and transport configuration a user reviewed before syncing.
use crate::domain::{CommitId, HeadTracking, Upstream};
use crate::error::{Error, ErrorKind};
use crate::path_utils::canonicalize_or_original;
use crate::services::{CancellationToken, GitRepository, Result};
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetworkTarget {
    pub workdir: PathBuf,
    pub common_dir: PathBuf,
    pub branch: String,
    pub head: CommitId,
    pub upstream: Option<Upstream>,
    pub default_push: std::result::Result<Option<Upstream>, String>,
    pub remotes: Vec<String>,
    pub configuration_signature: u64,
}

impl NetworkTarget {
    /// Blocking local reads only: never fetches or changes Git configuration.
    /// An untracked branch remains reviewable for an explicit first push.
    pub fn read(repo: &dyn GitRepository, cancellation: &CancellationToken) -> Result<Self> {
        cancellation.check_cancelled()?;
        let (branch, upstream) = match repo.configured_head_tracking(cancellation)? {
            HeadTracking::Detached => {
                return Err(unavailable(
                    "Choose a local branch before synchronizing this project.",
                ));
            }
            HeadTracking::Untracked { branch } => (branch, None),
            HeadTracking::Tracking {
                branch, upstream, ..
            } => (branch, Some(upstream)),
        };
        let head = repo
            .head_commit_id()?
            .ok_or_else(|| unavailable("Create a commit before synchronizing this project."))?;
        let workdir = canonicalize_or_original(repo.spec().workdir.clone());
        let common_dir = repo
            .common_dir()
            .map(canonicalize_or_original)
            .ok_or_else(|| unavailable("Cannot verify this repository's Git directory."))?;
        let mut remotes: Vec<_> = repo
            .list_remotes(cancellation)?
            .into_iter()
            .map(|remote| remote.name)
            .collect();
        remotes.sort();
        remotes.dedup();
        let configuration_signature = repo.network_config_signature()?;
        let default_push = repo
            .configured_push_destination(cancellation)
            .map_err(|error| error.to_string());
        cancellation.check_cancelled()?;
        Ok(Self {
            workdir,
            common_dir,
            branch,
            head,
            upstream,
            default_push,
            remotes,
            configuration_signature,
        })
    }

    /// Call under the repository mutation gate, using a freshly opened handle.
    /// Remote tips may advance; the local checkout and reviewed destination may not.
    pub fn validate(
        &self,
        repo: &dyn GitRepository,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        if Self::read(repo, cancellation)? != *self {
            return Err(unavailable(
                "The project branch, HEAD, upstream, remote configuration or directory changed. Refresh the project review before continuing.",
            ));
        }
        Ok(())
    }
}

fn unavailable(message: &str) -> Error {
    Error::new(ErrorKind::Backend(message.to_owned()))
}
