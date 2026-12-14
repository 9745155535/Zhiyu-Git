//! The commit mode determines content; navigation and checkboxes stay distinct.
use super::{Submission, WorkspaceChangesView};
use gitcomet_core::domain::FileStatusKind;
use gitcomet_core::services::SelectedCommit;
use gpui::AppContext as _;
use std::sync::Arc;

impl WorkspaceChangesView {
    pub(super) fn submissions(&self) -> Vec<Submission> {
        self.repositories
            .iter()
            .filter_map(|repo| {
                let changes = repo.changes.as_ref().ok()?;
                let mut paths = Vec::new();
                for file in &changes.files {
                    if file.kind != FileStatusKind::Conflicted
                        && if self.ui_state.commit_staged {
                            file.staged
                        } else {
                            self.selected.contains(&Self::key(repo, file))
                        }
                    {
                        paths.push(file.path.clone());
                        paths.extend(file.old_path.clone());
                    }
                }
                paths.sort();
                paths.dedup();
                (!paths.is_empty()
                    && (!self.ui_state.commit_staged || changes.staged_fingerprint.is_some()))
                .then(|| Submission {
                    repo_id: repo.repo_id,
                    lifetime: repo.lifetime,
                    workdir: repo.workdir.clone(),
                    selection: SelectedCommit {
                        paths,
                        expected_head: changes.head.clone(),
                        expected_branch: changes.branch.clone(),
                    },
                    staged_fingerprint: self
                        .ui_state
                        .commit_staged
                        .then(|| changes.staged_fingerprint.clone())
                        .flatten(),
                    project: None,
                })
            })
            .collect()
    }

    pub(super) fn submit(&mut self, retry: bool, cx: &mut gpui::Context<Self>) {
        let Some((message, plans)) = self.prepare_submission(retry, cx) else {
            return;
        };
        self.committing = true;
        self.in_flight = plans.iter().map(|plan| plan.workdir.clone()).collect();
        for plan in &plans {
            self.outcomes.insert(
                plan.repo_id,
                crate::i18n::tr("Waiting to commit…").to_owned(),
            );
        }
        let requests = self.capture_writes(plans, cx);
        self.rebuild_rows();
        let store = Arc::clone(&self.store);
        let cancellation = self.cancellation.clone();
        cx.spawn(async move |view, cx| {
            for request in requests {
                let plan = request.plan.clone();
                if cancellation.is_cancelled() {
                    break;
                }
                let owned = view
                    .update(cx, |this, cx| {
                        if this.plan_is_owned(&plan, cx) && request.is_live() {
                            return true;
                        }
                        this.in_flight.remove(&plan.workdir);
                        this.failed.remove(&plan.repo_id);
                        this.selected.retain(|key| key.0 != plan.repo_id);
                        this.outcomes.remove(&plan.repo_id);
                        this.rebuild_rows();
                        cx.notify();
                        false
                    })
                    .unwrap_or(false);
                if !owned {
                    continue;
                }
                let operation_store = Arc::clone(&store);
                let operation = Arc::clone(&request);
                let operation_message = message.clone();
                let result = cx
                    .background_spawn(async move {
                        operation.commit(&operation_store, &operation_message)
                    })
                    .await;
                let _ = view.update(cx, |this, cx| {
                    this.in_flight.remove(&plan.workdir);
                    if !this.plan_is_owned(&plan, cx) || !request.is_live() {
                        this.failed.remove(&plan.repo_id);
                        this.outcomes.remove(&plan.repo_id);
                        this.rebuild_rows();
                        cx.notify();
                        return;
                    }
                    match result {
                        Ok(outcome) => {
                            let sha = outcome
                                .post_head
                                .as_ref()
                                .map_or(String::new(), |id| id.as_ref().chars().take(10).collect());
                            this.outcomes.insert(
                                plan.repo_id,
                                format!("{} {sha}", crate::i18n::tr("Committed")),
                            );
                            this.failed.remove(&plan.repo_id);
                            if plan.staged_fingerprint.is_none() {
                                this.selected.retain(|(id, lifetime, path)| {
                                    !(*id == plan.repo_id
                                        && *lifetime == plan.lifetime
                                        && plan.selection.paths.contains(path))
                                });
                            }
                        }
                        Err(error) => {
                            this.outcomes.insert(
                                plan.repo_id,
                                format!("{}: {}", crate::i18n::tr("Failed"), commit_error(&error)),
                            );
                            this.failed.insert(plan.repo_id, plan);
                        }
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

impl WorkspaceChangesView {
    fn prepare_submission(
        &mut self,
        retry: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Option<(String, Vec<Submission>)> {
        if !self.active || !self.owns_workspace(cx) {
            return None;
        }
        if self.scanning || self.committing {
            if let Some(reason) = self.commit_gate_reason(cx) {
                self.explain_commit_block(reason, cx);
            }
            return None;
        }
        self.reconcile_membership(cx);
        if self.report_commit_scan_failures(cx) {
            return None;
        }
        if let Some(reason) = self.commit_gate_reason(cx) {
            self.explain_commit_block(reason, cx);
            return None;
        }
        let message = self.message.read(cx).text().trim().to_owned();
        let mut plans = if retry {
            self.repositories
                .iter()
                .filter_map(|repo| self.failed.get(&repo.repo_id).cloned())
                .collect()
        } else {
            self.submissions()
        };
        if !retry {
            self.bind_submission_projects(&mut plans, cx);
        }
        if plans.is_empty() {
            let reason = if retry {
                crate::i18n::format!(
                    "No failed projects remain to retry. Review the current changes.",
                    "当前没有可重试的失败项目，请检查当前更改。"
                )
            } else {
                self.commit_action_hint(cx)
            };
            self.explain_commit_block(reason, cx);
            return None;
        }
        if plans.iter().any(|plan| !self.plan_is_writable(plan, cx)) {
            self.explain_commit_block(
                crate::i18n::format!(
                    "Project status changed. Refresh and review the files before committing.",
                    "项目状态已变化，请刷新并核对文件后再提交。"
                ),
                cx,
            );
            return None;
        }
        self.root
            .update(cx, |root, cx| root.workspace_files_saved(&plans, cx))
            .unwrap_or(false)
            .then_some((message, plans))
    }

    pub(super) fn invalidate_staged_retries(
        &mut self,
        repositories: &[gitcomet_state::store::WorkspaceRepositoryStatus],
    ) {
        for repo in repositories {
            let stale = self
                .failed
                .get(&repo.repo_id)
                .and_then(|plan| plan.staged_fingerprint.as_ref())
                .is_some_and(|fingerprint| {
                    repo.changes.as_ref().is_ok_and(|changes| {
                        changes.staged_fingerprint.as_ref() != Some(fingerprint)
                    })
                });
            if stale {
                self.failed.remove(&repo.repo_id);
                self.outcomes.insert(
                    repo.repo_id,
                    crate::i18n::tr(
                        "Staged content changed. Refresh and review it before committing",
                    )
                    .to_owned(),
                );
            }
        }
    }
}

fn commit_error(error: &gitcomet_core::error::Error) -> String {
    match error.kind() {
        gitcomet_core::error::ErrorKind::Backend(message) if error.context().is_none() => {
            crate::i18n::shared(message.clone().into()).to_string()
        }
        _ => error.to_string(),
    }
}

impl WorkspaceChangesView {
    pub(super) fn bind_submission_projects(&self, plans: &mut [Submission], cx: &gpui::App) {
        let projects = crate::workspaces::workspace_for_window(cx, self.window_id)
            .and_then(|space| space.projects)
            .unwrap_or_default();
        for plan in plans {
            plan.project = projects
                .iter()
                .find(|project| project.workdir == plan.workdir)
                .cloned();
        }
    }

    pub(super) fn commit_summary(&self) -> String {
        if self.ui_state.commit_staged {
            let (projects, files) = self.staged_counts();
            let summary = crate::i18n::format!(
                "Staged: {files} files in {} projects",
                "已暂存：{files} 个文件／{} 个项目",
                projects
            );
            if !self.unavailable_projects.is_empty()
                || self.repositories.iter().any(|repo| {
                    !repo
                        .changes
                        .as_ref()
                        .is_ok_and(|changes| changes.staged_fingerprint.is_some())
                })
            {
                format!(
                    "{summary} · {}",
                    crate::i18n::tr("Some projects are unavailable")
                )
            } else {
                summary
            }
        } else {
            format!(
                "{} · {}",
                crate::i18n::tr("Selected files"),
                self.selected.len()
            )
        }
    }

    fn staged_counts(&self) -> (usize, usize) {
        self.repositories
            .iter()
            .filter_map(|repo| repo.changes.as_ref().ok())
            .filter(|changes| changes.staged_fingerprint.is_some())
            .map(|changes| {
                changes
                    .files
                    .iter()
                    .filter(|file| file.staged && file.kind != FileStatusKind::Conflicted)
                    .count()
            })
            .filter(|count| *count != 0)
            .fold((0, 0), |(projects, files), count| {
                (projects + 1, files + count)
            })
    }

    pub(super) fn has_commit_content(&self) -> bool {
        if !self.ui_state.commit_staged && self.selected.is_empty() {
            return false;
        }
        self.repositories.iter().any(|repo| {
            repo.changes.as_ref().is_ok_and(|changes| {
                (!self.ui_state.commit_staged || changes.staged_fingerprint.is_some())
                    && changes.files.iter().any(|file| {
                        file.kind != FileStatusKind::Conflicted
                            && if self.ui_state.commit_staged {
                                file.staged
                            } else {
                                self.selected.contains(&Self::key(repo, file))
                            }
                    })
            })
        })
    }

    pub(super) fn set_commit_mode(&mut self, staged: bool, cx: &mut gpui::Context<Self>) {
        if self.committing || self.ui_state.commit_staged == staged {
            return;
        }
        self.ui_state.commit_staged = staged;
        self.failed.clear();
        self.save_ui_state(cx);
        cx.notify();
    }
}
