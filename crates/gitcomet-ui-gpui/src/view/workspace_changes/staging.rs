use super::{FileKey, Submission, WorkspaceChangesView};
use crate::theme::AppTheme;
use gitcomet_core::{domain::FileStatusKind, services::SelectedCommit};
use gitcomet_state::store::WorkspaceIndexOperation;
use gpui::AppContext as _;
use std::sync::Arc;

pub(super) fn state_label(file: &gitcomet_state::store::WorkspaceFile) -> String {
    fn code(kind: FileStatusKind) -> &'static str {
        match kind {
            FileStatusKind::Untracked => "?",
            FileStatusKind::Modified => "M",
            FileStatusKind::Added => "A",
            FileStatusKind::Deleted => "D",
            FileStatusKind::Renamed => "R",
            FileStatusKind::Conflicted => "U",
        }
    }
    match (file.staged_kind, file.unstaged_kind) {
        (Some(staged), Some(unstaged)) => format!(
            "{}/{} · {}",
            code(staged),
            code(unstaged),
            crate::i18n::tr("Staged + unstaged")
        ),
        (Some(kind), None) => format!("{} · {}", code(kind), crate::i18n::tr("Staged")),
        (None, Some(kind)) => format!(
            "{} · {}",
            code(kind),
            crate::i18n::tr(match kind {
                FileStatusKind::Untracked => "Untracked",
                FileStatusKind::Conflicted => "Conflicts",
                _ => "Unstaged",
            })
        ),
        (None, None) => code(file.kind).to_owned(),
    }
}

pub(super) fn filename_color(kind: FileStatusKind, theme: &AppTheme) -> gpui::Rgba {
    let colour = match kind {
        FileStatusKind::Added | FileStatusKind::Untracked => theme.colors.status.success.foreground,
        FileStatusKind::Modified => theme.colors.accent.foreground,
        FileStatusKind::Deleted | FileStatusKind::Conflicted => {
            theme.colors.status.danger.foreground
        }
        FileStatusKind::Renamed => theme.colors.status.warning.foreground,
    };
    let backgrounds = [
        theme.colors.surface.canvas,
        crate::theme::composite_over(
            theme.colors.surface.canvas,
            theme.colors.accent.subtle_background,
        ),
    ];
    for step in 0..=20 {
        let candidate =
            crate::theme::mix_rgba(colour, theme.colors.foreground.primary, step as f32 * 0.05);
        if backgrounds
            .iter()
            .all(|background| contrast(candidate, *background) >= 4.5)
        {
            return candidate;
        }
    }
    theme.colors.foreground.primary
}

fn contrast(left: gpui::Rgba, right: gpui::Rgba) -> f32 {
    fn luminance(colour: gpui::Rgba) -> f32 {
        fn linear(channel: f32) -> f32 {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(colour.red) + 0.7152 * linear(colour.green) + 0.0722 * linear(colour.blue)
    }
    let left = luminance(left);
    let right = luminance(right);
    (left.max(right) + 0.05) / (left.min(right) + 0.05)
}

impl WorkspaceChangesView {
    pub(super) fn index_plans(
        &self,
        scope: &[FileKey],
        operation: WorkspaceIndexOperation,
    ) -> Vec<Submission> {
        self.repositories
            .iter()
            .filter_map(|repo| {
                let changes = repo.changes.as_ref().ok()?;
                let mut paths = Vec::new();
                for file in &changes.files {
                    let eligible = match operation {
                        WorkspaceIndexOperation::Stage => file.unstaged,
                        WorkspaceIndexOperation::Unstage => file.staged,
                    };
                    if eligible
                        && file.kind != FileStatusKind::Conflicted
                        && scope.contains(&Self::key(repo, file))
                    {
                        let area = match operation {
                            WorkspaceIndexOperation::Stage => {
                                gitcomet_core::domain::DiffArea::Unstaged
                            }
                            WorkspaceIndexOperation::Unstage => {
                                gitcomet_core::domain::DiffArea::Staged
                            }
                        };
                        let projected = super::areas::project_file(file, area);
                        paths.push(projected.path);
                        if let Some(old) = projected.old_path {
                            paths.push(old);
                        }
                    }
                }
                paths.sort();
                paths.dedup();
                (!paths.is_empty()).then(|| Submission {
                    repo_id: repo.repo_id,
                    lifetime: repo.lifetime,
                    workdir: repo.workdir.clone(),
                    selection: SelectedCommit {
                        paths,
                        expected_head: changes.head.clone(),
                        expected_branch: changes.branch.clone(),
                    },
                    staged_fingerprint: None,
                    project: None,
                })
            })
            .collect()
    }

    pub(super) fn update_index(
        &mut self,
        plans: Vec<Submission>,
        operation: WorkspaceIndexOperation,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.scanning
            || self.committing
            || !self.active
            || !self.owns_workspace(cx)
            || plans.is_empty()
            || plans.iter().any(|plan| !self.plan_is_writable(plan, cx))
        {
            return;
        }
        if !self
            .root
            .update(cx, |root, cx| root.workspace_files_saved(&plans, cx))
            .unwrap_or(false)
        {
            return;
        }
        self.committing = true;
        self.in_flight = plans.iter().map(|plan| plan.workdir.clone()).collect();
        let requests = self.capture_writes(plans, cx);
        let store = Arc::clone(&self.store);
        let cancellation = self.cancellation.clone();
        cx.spawn(async move |view, cx| {
            for request in requests {
                let plan = &request.plan;
                if cancellation.is_cancelled() {
                    break;
                }
                let allowed = request.is_live()
                    && view
                        .read_with(cx, |this, cx| this.plan_is_owned(plan, cx))
                        .unwrap_or(false);
                let result = if allowed {
                    let store = Arc::clone(&store);
                    let request = Arc::clone(&request);
                    cx.background_spawn(async move { request.update_index(&store, operation) })
                        .await
                        .map(|()| {
                            crate::i18n::tr(match operation {
                                WorkspaceIndexOperation::Stage => "Staged selected files",
                                WorkspaceIndexOperation::Unstage => {
                                    "Unstaged selected files; working files kept"
                                }
                            })
                            .to_owned()
                        })
                        .unwrap_or_else(|error| {
                            let message = match error.kind() {
                                gitcomet_core::error::ErrorKind::Backend(message)
                                    if error.context().is_none() =>
                                {
                                    crate::i18n::shared(message.clone().into())
                                }
                                _ => error.to_string().into(),
                            };
                            format!("{}: {}", crate::i18n::tr("Failed"), message)
                        })
                } else {
                    crate::i18n::tr("Project left this workspace; staging operation skipped.")
                        .to_owned()
                };
                let _ = view.update(cx, |this, cx| {
                    this.in_flight.remove(&plan.workdir);
                    if this.plan_is_owned(plan, cx) && request.is_live() {
                        this.outcomes.insert(plan.repo_id, result);
                    } else {
                        this.outcomes.remove(&plan.repo_id);
                    }
                    this.rebuild_rows();
                    cx.notify();
                });
            }
            let _ = view.update(cx, |this, cx| {
                this.committing = false;
                this.in_flight.clear();
                this.refresh(cx);
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
