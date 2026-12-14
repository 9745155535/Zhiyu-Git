//! The reviewed request and its revocable write authority travel together.
use super::{Submission, WorkspaceChangesView};
use gitcomet_core::{
    error::{Error, ErrorKind},
    services::{CancellationToken, CommitOperationOutcome, GitHooks, Result, StagedCommit},
};
use gitcomet_state::store::{AppStore, WorkspaceIndexOperation};
use std::sync::Arc;

struct WriteLease(CancellationToken);

impl Drop for WriteLease {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) struct WorkspaceWrite {
    pub(super) plan: Submission,
    lease: Option<WriteLease>,
    authorization: Option<CancellationToken>,
}

impl WorkspaceWrite {
    pub(super) fn prepare_revert(
        &self,
        store: &AppStore,
        mode: gitcomet_core::workspace_revert::WorkspaceRevertMode,
        review: &CancellationToken,
    ) -> Result<Arc<gitcomet_state::store::WorkspaceRevertPreview>> {
        let fingerprint = self
            .plan
            .staged_fingerprint
            .clone()
            .ok_or_else(|| Error::new(ErrorKind::Cancelled))?;
        let cancellation = review.clone().with_parent(self.cancellation()?.clone());
        store.prepare_workspace_revert(
            self.plan.repo_id,
            self.plan.lifetime,
            &StagedCommit {
                checkout: self.plan.selection.clone(),
                index_fingerprint: fingerprint,
            },
            mode,
            &cancellation,
        )
    }

    pub(super) fn apply_revert(
        &self,
        store: &AppStore,
        preview: &gitcomet_state::store::WorkspaceRevertPreview,
        trash_files: bool,
        job: gitcomet_core::filesystem::OperationId,
        review: &CancellationToken,
    ) -> Result<gitcomet_state::store::WorkspaceRevertOutcome> {
        let cancellation = review.clone().with_parent(self.cancellation()?.clone());
        if preview.repo_id() != self.plan.repo_id
            || preview.lifetime() != self.plan.lifetime
            || preview.workdir() != self.plan.workdir
            || preview.selection().checkout != self.plan.selection
            || self.plan.staged_fingerprint.as_ref() != Some(&preview.selection().index_fingerprint)
        {
            return Err(Error::new(ErrorKind::Cancelled));
        }
        Ok(store.apply_workspace_revert(preview, trash_files, job, &cancellation))
    }
    pub(super) fn is_live(&self) -> bool {
        self.authorization
            .as_ref()
            .is_some_and(|token| !token.is_cancelled())
    }

    pub(super) fn identity_is_live(&self) -> bool {
        self.lease
            .as_ref()
            .is_some_and(|lease| !lease.0.is_cancelled())
    }

    fn cancellation(&self) -> Result<&CancellationToken> {
        let token = self
            .authorization
            .as_ref()
            .ok_or_else(|| Error::new(ErrorKind::Cancelled))?;
        token.check_cancelled()?;
        Ok(token)
    }

    pub(super) fn update_index(
        &self,
        store: &AppStore,
        operation: WorkspaceIndexOperation,
    ) -> Result<()> {
        store.update_workspace_index(
            self.plan.repo_id,
            self.plan.lifetime,
            &self.plan.selection,
            operation,
            self.cancellation()?,
        )
    }

    pub(super) fn commit(&self, store: &AppStore, message: &str) -> Result<CommitOperationOutcome> {
        let cancellation = self.cancellation()?;
        if let Some(fingerprint) = &self.plan.staged_fingerprint {
            store.commit_workspace_staged_cancellable(
                self.plan.repo_id,
                self.plan.lifetime,
                message,
                &StagedCommit {
                    checkout: self.plan.selection.clone(),
                    index_fingerprint: fingerprint.clone(),
                },
                GitHooks::Run,
                cancellation,
            )
        } else {
            store.commit_workspace_files_cancellable(
                self.plan.repo_id,
                self.plan.lifetime,
                message,
                &self.plan.selection,
                GitHooks::Run,
                cancellation,
            )
        }
    }
}

impl WorkspaceChangesView {
    pub(super) fn capture_writes(
        &self,
        plans: Vec<Submission>,
        cx: &gpui::App,
    ) -> Vec<Arc<WorkspaceWrite>> {
        plans
            .into_iter()
            .map(|plan| {
                let lease = self.plan_identity_lease(&plan, cx).map(WriteLease);
                let authorization = lease.as_ref().and_then(|lease| {
                    self.scan_write_authority(&plan).map(|scan| {
                        CancellationToken::new().with_parent(scan.with_parent(lease.0.clone()))
                    })
                });
                Arc::new(WorkspaceWrite {
                    plan,
                    lease,
                    authorization,
                })
            })
            .collect()
    }

    pub(super) fn plan_write_lease(
        &self,
        plan: &Submission,
        cx: &gpui::App,
    ) -> Option<CancellationToken> {
        let scope = self
            .scan_write_authority(plan)?
            .with_parent(self.plan_identity_lease(plan, cx)?);
        Some(CancellationToken::new().with_parent(scope))
    }

    fn plan_identity_lease(&self, plan: &Submission, cx: &gpui::App) -> Option<CancellationToken> {
        if !self.plan_is_owned(plan, cx) {
            return None;
        }
        let lease = match crate::workspaces::workspace_for_window(cx, self.window_id) {
            Some(space) if space.projects.is_some() => crate::workspaces::lease_project_changes(
                cx,
                self.window_id,
                space.id,
                plan.project.as_ref()?,
            )?,
            _ => CancellationToken::new(),
        };
        Some(lease.with_parent(self.cancellation.clone()))
    }
}
