//! One reviewed network request, retained through queueing and credential retries.
use gitcomet_core::domain::Upstream;
use gitcomet_core::error::{Error, ErrorKind};
use gitcomet_core::git_operation::{self, GitOperationId};
use gitcomet_core::network_target::NetworkTarget;
use gitcomet_core::services::{CancellationToken, PullMode, Result};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkAction {
    Pull(PullMode),
    Push,
}

#[derive(Debug)]
pub struct CheckedNetworkCommand {
    id: u64,
    lifetime: u64,
    target: NetworkTarget,
    destination: Upstream,
    action: NetworkAction,
    publish_upstream: bool,
    cancelled: AtomicBool,
    operation: Mutex<Option<GitOperationId>>,
}

// Retries keep request identity while cancellation and activity change.
impl PartialEq for CheckedNetworkCommand {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for CheckedNetworkCommand {}

impl CheckedNetworkCommand {
    pub fn pull(lifetime: u64, target: NetworkTarget, mode: PullMode) -> Result<Arc<Self>> {
        let destination = target
            .upstream
            .clone()
            .ok_or_else(|| invalid("Configure an upstream branch before updating this project."))?;
        Self::new(
            lifetime,
            target,
            destination,
            NetworkAction::Pull(mode),
            false,
            false,
        )
    }

    pub fn push(lifetime: u64, target: NetworkTarget, destination: Upstream) -> Result<Arc<Self>> {
        let publish = target.upstream.is_none();
        Self::new(
            lifetime,
            target,
            destination,
            NetworkAction::Push,
            publish,
            false,
        )
    }

    pub fn pull_from(
        lifetime: u64,
        target: NetworkTarget,
        destination: Upstream,
        mode: PullMode,
        save_tracking: bool,
    ) -> Result<Arc<Self>> {
        Self::new(
            lifetime,
            target,
            destination,
            NetworkAction::Pull(mode),
            save_tracking,
            true,
        )
    }

    pub fn push_to(
        lifetime: u64,
        target: NetworkTarget,
        destination: Upstream,
        save_tracking: bool,
    ) -> Result<Arc<Self>> {
        Self::new(
            lifetime,
            target,
            destination,
            NetworkAction::Push,
            save_tracking,
            true,
        )
    }

    fn new(
        lifetime: u64,
        target: NetworkTarget,
        destination: Upstream,
        action: NetworkAction,
        publish_upstream: bool,
        explicit: bool,
    ) -> Result<Arc<Self>> {
        if !target.remotes.contains(&destination.remote)
            || !gitcomet_core::branch_name::is_valid_branch_name(&destination.branch)
        {
            return Err(invalid(
                "Choose a configured remote and a destination branch.",
            ));
        }
        if !explicit
            && (target
                .upstream
                .as_ref()
                .is_some_and(|upstream| upstream != &destination)
                || (target.upstream.is_none() && destination.branch != target.branch))
        {
            return Err(invalid(
                "The push destination does not match the reviewed project.",
            ));
        }
        static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
        Ok(Arc::new(Self {
            id: NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            lifetime,
            target,
            destination,
            action,
            publish_upstream,
            cancelled: AtomicBool::new(false),
            operation: Mutex::new(None),
        }))
    }

    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn lifetime(&self) -> u64 {
        self.lifetime
    }
    pub fn target(&self) -> &NetworkTarget {
        &self.target
    }
    pub fn destination(&self) -> &Upstream {
        &self.destination
    }
    pub fn action(&self) -> NetworkAction {
        self.action
    }
    pub fn publish_upstream(&self) -> bool {
        self.publish_upstream
    }
    pub fn operation_id(&self) -> Option<GitOperationId> {
        *self
            .operation
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(id) = self.operation_id() {
            git_operation::cancel(id);
        }
    }
    pub(crate) fn started(&self, id: GitOperationId) {
        *self
            .operation
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(id);
        if self.is_cancelled() {
            git_operation::cancel(id);
        }
    }
    pub(crate) fn check_cancelled(&self, cancellation: &CancellationToken) -> Result<()> {
        cancellation.check_cancelled()?;
        if self.is_cancelled() {
            return Err(Error::new(ErrorKind::Cancelled));
        }
        Ok(())
    }
}

fn invalid(message: &str) -> Error {
    Error::new(ErrorKind::Backend(message.to_owned()))
}
