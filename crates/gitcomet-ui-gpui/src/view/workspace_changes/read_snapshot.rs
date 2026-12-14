//! Last-good rows are presentation data, never renewed write authority.
use super::{Submission, WorkspaceChangesView};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    model::{AppState, RepoId, RepoState},
    session::{WorkspaceId, WorkspaceProject},
    store::{WorkspaceRepositoryChanges, WorkspaceRepositoryStatus},
};
use rustc_hash::{FxHashMap, FxHashSet};
use std::path::PathBuf;

#[derive(Clone)]
struct Identity {
    workspace: Option<WorkspaceId>,
    project: Option<WorkspaceProject>,
    lifetime: u64,
    workdir: PathBuf,
}

impl Identity {
    fn matches(&self, other: &Self) -> bool {
        self.workspace == other.workspace
            && self.lifetime == other.lifetime
            && self.workdir == other.workdir
            && same_project(self.project.as_ref(), other.project.as_ref())
    }
}

pub(super) fn same_project(
    first: Option<&WorkspaceProject>,
    second: Option<&WorkspaceProject>,
) -> bool {
    match (first, second) {
        (Some(a), Some(b)) => {
            a.id == b.id && a.source == b.source && a.workdir == b.workdir && a.usage() == b.usage()
        }
        (None, None) => true,
        _ => false,
    }
}

#[derive(Clone)]
struct RuntimeObservation {
    branch: Option<String>,
    head: Option<gitcomet_core::domain::CommitId>,
}

impl RuntimeObservation {
    fn of(repo: &RepoState) -> Self {
        Self {
            branch: repo.head_branch.ready().cloned(),
            head: repo.head_commit_id(),
        }
    }

    fn changed_from_good(&self, repo: &RepoState, good: &WorkspaceRepositoryChanges) -> bool {
        let next = Self::of(repo);
        let branch_changed = next.branch != self.branch
            && next.branch.as_ref().is_some_and(|branch| {
                let branch = (branch != "HEAD").then_some(branch.as_str());
                branch != good.branch.as_deref()
            });
        branch_changed
            || (next.head != self.head
                && next
                    .head
                    .as_ref()
                    .is_some_and(|head| good.head.as_ref() != Some(head)))
    }
}

struct Snapshot {
    identity: Identity,
    good: Option<WorkspaceRepositoryChanges>,
    observed: Option<RuntimeObservation>,
    fresh: bool,
    write_authority: CancellationToken,
}

impl Snapshot {
    fn cancel(&self) {
        self.write_authority.cancel();
    }

    fn runtime_replaced(&self, id: RepoId, state: &AppState) -> bool {
        if self.observed.is_none() {
            return false;
        }
        match state
            .repos
            .iter()
            .find(|repo| repo.spec.workdir == self.identity.workdir)
        {
            Some(repo) => repo.id != id || repo.lifetime() != self.identity.lifetime,
            None => self.observed.is_some(),
        }
    }

    fn cached_context_changed(&self, id: RepoId, state: &AppState) -> bool {
        self.good.as_ref().is_some_and(|good| {
            self.observed.as_ref().is_some_and(|observed| {
                state
                    .repos
                    .iter()
                    .find(|repo| repo.id == id && repo.lifetime() == self.identity.lifetime)
                    .is_some_and(|repo| observed.changed_from_good(repo, good))
            })
        })
    }
}

#[derive(Default)]
pub(super) struct ReadSnapshots(FxHashMap<RepoId, Snapshot>);

impl Drop for ReadSnapshots {
    fn drop(&mut self) {
        for snapshot in self.0.values() {
            snapshot.cancel();
        }
    }
}

impl WorkspaceChangesView {
    pub(super) fn status_instance_matches(
        &self,
        repo: &WorkspaceRepositoryStatus,
        state: &AppState,
    ) -> bool {
        match state
            .repos
            .iter()
            .find(|current| current.spec.workdir == repo.workdir)
        {
            Some(current) => current.id == repo.repo_id && current.lifetime() == repo.lifetime,
            None => self
                .read_snapshots
                .0
                .get(&repo.repo_id)
                .is_none_or(|snapshot| snapshot.observed.is_none()),
        }
    }

    fn read_identity(&self, repo: &WorkspaceRepositoryStatus, cx: &gpui::App) -> Identity {
        let project = crate::workspaces::workspace_for_window(cx, self.window_id)
            .and_then(|space| space.projects)
            .and_then(|projects| {
                projects
                    .into_iter()
                    .find(|project| project.workdir == repo.workdir)
            });
        Identity {
            workspace: self.workspace_id,
            project,
            lifetime: repo.lifetime,
            workdir: repo.workdir.clone(),
        }
    }

    pub(super) fn displayed_changes<'a>(
        &'a self,
        repo: &'a WorkspaceRepositoryStatus,
    ) -> Option<&'a WorkspaceRepositoryChanges> {
        if let Ok(changes) = &repo.changes {
            return Some(changes);
        }
        self.read_snapshots
            .0
            .get(&repo.repo_id)
            .filter(|snapshot| {
                snapshot.identity.lifetime == repo.lifetime
                    && snapshot.identity.workdir == repo.workdir
                    && snapshot.identity.workspace == self.workspace_id
            })
            .and_then(|snapshot| snapshot.good.as_ref())
    }

    pub(super) fn scan_write_authority(&self, plan: &Submission) -> Option<CancellationToken> {
        let repo = self.repositories.iter().find(|repo| {
            repo.repo_id == plan.repo_id
                && repo.lifetime == plan.lifetime
                && repo.workdir == plan.workdir
                && repo.changes.as_ref().is_ok_and(|changes| {
                    changes.head == plan.selection.expected_head
                        && changes.branch == plan.selection.expected_branch
                })
        })?;
        self.read_snapshots
            .0
            .get(&repo.repo_id)
            .filter(|snapshot| {
                snapshot.fresh
                    && snapshot.identity.workspace == self.workspace_id
                    && snapshot.identity.lifetime == plan.lifetime
                    && snapshot.identity.workdir == plan.workdir
                    && same_project(snapshot.identity.project.as_ref(), plan.project.as_ref())
                    && !snapshot.write_authority.is_cancelled()
            })
            .map(|snapshot| snapshot.write_authority.clone())
    }

    pub(super) fn plan_is_writable(&self, plan: &Submission, cx: &gpui::App) -> bool {
        self.plan_is_owned(plan, cx) && self.scan_write_authority(plan).is_some()
    }

    pub(super) fn repository_instance_is_current(&self, plan: &Submission) -> bool {
        self.store.snapshot().repos.iter().any(|repo| {
            repo.id == plan.repo_id
                && repo.lifetime() == plan.lifetime
                && repo.spec.workdir == plan.workdir
        })
    }

    pub(super) fn cache_scan_results(
        &mut self,
        repositories: &[WorkspaceRepositoryStatus],
        cx: &gpui::App,
    ) -> FxHashSet<RepoId> {
        let state = self.store.snapshot();
        let mut changed = FxHashSet::default();
        let live: FxHashSet<_> = repositories.iter().map(|repo| repo.repo_id).collect();
        self.read_snapshots.0.retain(|id, snapshot| {
            if live.contains(id) {
                return true;
            }
            snapshot.cancel();
            changed.insert(*id);
            false
        });
        for repo in repositories {
            let identity = self.read_identity(repo, cx);
            if self
                .read_snapshots
                .0
                .get(&repo.repo_id)
                .is_some_and(|old| !old.identity.matches(&identity))
            {
                self.read_snapshots
                    .0
                    .remove(&repo.repo_id)
                    .unwrap()
                    .cancel();
                changed.insert(repo.repo_id);
            }
            let snapshot = self
                .read_snapshots
                .0
                .entry(repo.repo_id)
                .or_insert_with(|| Snapshot {
                    identity,
                    good: None,
                    observed: None,
                    fresh: false,
                    write_authority: CancellationToken::new(),
                });
            match &repo.changes {
                Ok(good) => {
                    if snapshot
                        .good
                        .as_ref()
                        .is_some_and(|old| old.branch != good.branch || old.head != good.head)
                    {
                        snapshot.cancel();
                        changed.insert(repo.repo_id);
                    }
                    if snapshot.write_authority.is_cancelled() {
                        snapshot.write_authority = CancellationToken::new();
                    }
                    snapshot.good = Some(good.clone());
                    snapshot.observed = state
                        .repos
                        .iter()
                        .find(|current| {
                            current.id == repo.repo_id
                                && current.lifetime() == repo.lifetime
                                && current.spec.workdir == repo.workdir
                        })
                        .map(RuntimeObservation::of);
                    snapshot.fresh = true;
                }
                Err(_) => {
                    snapshot.cancel();
                    snapshot.fresh = false;
                    if snapshot.runtime_replaced(repo.repo_id, &state)
                        || snapshot.cached_context_changed(repo.repo_id, &state)
                    {
                        snapshot.good = None;
                        changed.insert(repo.repo_id);
                    }
                }
            }
        }
        changed
    }

    pub(super) fn reconcile_read_context(
        &mut self,
        state: &AppState,
        cx: &mut gpui::Context<Self>,
    ) {
        let mut replaced = FxHashSet::default();
        let mut changed = FxHashSet::default();
        let identities: FxHashMap<_, _> = self
            .repositories
            .iter()
            .map(|repo| (repo.repo_id, self.read_identity(repo, cx)))
            .collect();
        let owned = self.owns_workspace(cx);
        self.read_snapshots.0.retain(|id, snapshot| {
            let valid = owned
                && identities
                    .get(id)
                    .is_some_and(|identity| snapshot.identity.matches(identity))
                && !snapshot.runtime_replaced(*id, state);
            if !valid {
                snapshot.cancel();
                replaced.insert(*id);
                return false;
            }
            if !snapshot.fresh && snapshot.cached_context_changed(*id, state) {
                snapshot.good = None;
                changed.insert(*id);
            }
            true
        });
        if replaced.is_empty() && changed.is_empty() {
            return;
        }
        self.repositories
            .retain(|repo| !replaced.contains(&repo.repo_id));
        changed.extend(replaced);
        self.selected.retain(|key| !changed.contains(&key.0));
        self.navigation
            .files
            .retain(|key| !changed.contains(&key.file.0));
        self.failed.retain(|id, _| !changed.contains(id));
        self.outcomes.retain(|id, _| !changed.contains(id));
        self.update_unavailable_projects(cx);
        self.rebuild_rows();
        cx.notify();
    }

    pub(super) fn scan_failure_message(&self, repo: &WorkspaceRepositoryStatus) -> Option<String> {
        let error = repo.changes.as_ref().err()?;
        Some(if self.displayed_changes(repo).is_some() {
            crate::i18n::format!(
                "Could not read this project; showing the last successful scan. Staging, reverting and committing require a successful refresh. {error}",
                "读取项目失败，正显示上次成功检查的结果。刷新成功后才能暂存、回退或提交。{error}"
            )
        } else {
            error.clone()
        })
    }

    pub(super) fn scope_is_fresh(&self, scope: &[super::FileKey]) -> bool {
        scope.iter().all(|key| {
            self.repositories
                .iter()
                .any(|repo| repo.repo_id == key.0 && repo.lifetime == key.1 && repo.changes.is_ok())
        })
    }

    pub(super) fn commit_scan_failures(&self) -> Vec<RepoId> {
        self.repositories
            .iter()
            .filter(|repo| {
                repo.changes.is_err()
                    && (self.ui_state.commit_staged
                        || self
                            .selected
                            .iter()
                            .any(|key| key.0 == repo.repo_id && key.1 == repo.lifetime))
            })
            .map(|repo| repo.repo_id)
            .collect()
    }

    pub(super) fn report_commit_scan_failures(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        let failed = self.commit_scan_failures();
        if failed.is_empty() {
            return false;
        }
        for repo in &self.repositories {
            if failed.contains(&repo.repo_id) {
                self.outcomes.insert(repo.repo_id, crate::i18n::format!(
                    "Selected changes were kept. Refresh the unreadable project before committing, or deselect it to commit the other projects.",
                    "已保留勾选。请刷新无法读取的项目后再提交，或取消勾选该项目后提交其他项目。"
                ));
            }
        }
        self.rebuild_rows();
        cx.notify();
        true
    }
}
