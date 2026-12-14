//! One captured execution batch; candidate selection is deliberately separate.
use gitcomet_state::session::{WorkspaceId, WorkspaceProject};
use std::{collections::HashSet, hash::Hash};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct BatchId(u64);

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Status {
    Queued,
    Running,
    Succeeded(Box<WorkspaceProject>),
    Failed(String),
    Cancelled,
}

#[derive(Debug)]
pub(super) struct Task<K = gpui::EntityId> {
    pub(super) key: K,
    pub(super) name: String,
    pub(super) status: Status,
}

#[derive(Debug)]
pub(super) struct Batch<K = gpui::EntityId> {
    pub(super) id: BatchId,
    pub(super) workspace: WorkspaceId,
    pub(super) tasks: Vec<Task<K>>,
    pub(super) expanded: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Counts {
    pub(super) total: usize,
    pub(super) queued: usize,
    pub(super) running: usize,
    pub(super) succeeded: usize,
    pub(super) failed: usize,
    pub(super) cancelled: usize,
}

impl Counts {
    /// Non-cancelled executions that returned a result; cancellations are separate.
    pub(super) fn completed(self) -> usize {
        self.succeeded + self.failed
    }
    pub(super) fn settled(self) -> usize {
        self.completed() + self.cancelled
    }
    pub(super) fn finished(self) -> bool {
        self.total > 0 && self.queued == 0 && self.running == 0
    }
}

pub(super) struct State<K = gpui::EntityId> {
    next: u64,
    batch: Option<Batch<K>>,
}

impl<K> Default for State<K> {
    fn default() -> Self {
        Self {
            next: 0,
            batch: None,
        }
    }
}

impl<K: Copy + Eq + Hash> State<K> {
    /// Keys identify the captured candidates, not their mutable list positions.
    pub(super) fn begin(
        &mut self,
        workspace: WorkspaceId,
        tasks: Vec<(K, String)>,
    ) -> Option<BatchId> {
        let counts = self.counts();
        let mut keys = HashSet::with_capacity(tasks.len());
        if counts.queued + counts.running > 0 || tasks.iter().any(|(key, _)| !keys.insert(*key)) {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        let id = BatchId(self.next);
        self.batch = Some(Batch {
            id,
            workspace,
            expanded: true,
            tasks: tasks
                .into_iter()
                .map(|(key, name)| Task {
                    key,
                    name,
                    status: Status::Queued,
                })
                .collect(),
        });
        Some(id)
    }

    pub(super) fn batch(&self) -> Option<&Batch<K>> {
        self.batch.as_ref()
    }

    pub(super) fn counts(&self) -> Counts {
        let Some(batch) = &self.batch else {
            return Counts::default();
        };
        batch.tasks.iter().fold(
            Counts {
                total: batch.tasks.len(),
                ..Default::default()
            },
            |mut counts, task| {
                match task.status {
                    Status::Queued => counts.queued += 1,
                    Status::Running => counts.running += 1,
                    Status::Succeeded(_) => counts.succeeded += 1,
                    Status::Failed(_) => counts.failed += 1,
                    Status::Cancelled => counts.cancelled += 1,
                }
                counts
            },
        )
    }

    fn matching(&mut self, id: BatchId, workspace: WorkspaceId) -> Option<&mut Batch<K>> {
        self.batch
            .as_mut()
            .filter(|batch| batch.id == id && batch.workspace == workspace)
    }

    pub(super) fn start(&mut self, id: BatchId, workspace: WorkspaceId, key: K) -> bool {
        let Some(batch) = self.matching(id, workspace) else {
            return false;
        };
        let Some(task) = batch.tasks.iter_mut().find(|task| task.key == key) else {
            return false;
        };
        if task.status != Status::Queued {
            return false;
        }
        task.status = Status::Running;
        true
    }

    /// Only a running task's real result can finish it, even after cancellation.
    pub(super) fn finish(
        &mut self,
        id: BatchId,
        workspace: WorkspaceId,
        key: K,
        result: Result<WorkspaceProject, String>,
    ) -> bool {
        let Some(batch) = self.matching(id, workspace) else {
            return false;
        };
        let Some(task) = batch.tasks.iter_mut().find(|task| task.key == key) else {
            return false;
        };
        if task.status != Status::Running {
            return false;
        }
        task.status = match result {
            Ok(project) => Status::Succeeded(Box::new(project)),
            Err(message) => Status::Failed(message),
        };
        if matches!(task.status, Status::Failed(_)) {
            batch.expanded = true;
        } else if batch
            .tasks
            .iter()
            .all(|task| matches!(task.status, Status::Succeeded(_)))
        {
            batch.expanded = false;
        }
        true
    }

    /// The caller has received a typed cancellation from the running operation.
    /// A token request alone must never call this or settle the task early.
    pub(super) fn confirm_cancelled(
        &mut self,
        id: BatchId,
        workspace: WorkspaceId,
        key: K,
    ) -> bool {
        let Some(batch) = self.matching(id, workspace) else {
            return false;
        };
        let Some(task) = batch.tasks.iter_mut().find(|task| task.key == key) else {
            return false;
        };
        if task.status != Status::Running {
            return false;
        }
        task.status = Status::Cancelled;
        true
    }

    /// Queued work never ran. Running work retains its place until it returns.
    pub(super) fn cancel_remaining(&mut self, id: BatchId, workspace: WorkspaceId) -> usize {
        let Some(batch) = self.matching(id, workspace) else {
            return 0;
        };
        let mut cancelled = 0;
        for task in &mut batch.tasks {
            if task.status == Status::Queued {
                task.status = Status::Cancelled;
                cancelled += 1;
            }
        }
        cancelled
    }

    pub(super) fn set_expanded(
        &mut self,
        id: BatchId,
        workspace: WorkspaceId,
        expanded: bool,
    ) -> bool {
        let Some(batch) = self.matching(id, workspace) else {
            return false;
        };
        batch.expanded = expanded;
        true
    }

    /// An explicit dismissal cannot erase in-flight tracking.
    pub(super) fn dismiss(&mut self, id: BatchId, workspace: WorkspaceId) -> bool {
        if self.matching(id, workspace).is_none()
            || self.counts().queued + self.counts().running > 0
        {
            return false;
        }
        self.batch = None;
        true
    }
}
