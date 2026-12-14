//! Offer interrupted additions without exposing a list of Git worktrees.
use super::{WorkspaceManagerView, components, tr};
use crate::{
    theme::AppTheme,
    ui_scale::UiScale,
    view::{GitCometTooltipExt, icons::svg_icon},
};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    session::{WorkspaceId, workspace_recovery},
    store::workspace_projects::{WorkspaceFailedPreparation, WorkspaceRecoveryCandidate},
};
use gpui::{AnyElement, UniformListScrollHandle, Window, div, prelude::*, uniform_list};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

pub(super) struct WorkspaceRecoveryState {
    workspace: Option<WorkspaceId>,
    candidates: Vec<WorkspaceRecoveryCandidate>,
    pub(super) failed: Vec<WorkspaceFailedPreparation>,
    selected: BTreeSet<PathBuf>,
    notes: Vec<String>,
    unavailable: Vec<PathBuf>,
    scanning: bool,
    generation: u64,
    pub(super) cancellation: CancellationToken,
    scroll: UniformListScrollHandle,
}

impl Default for WorkspaceRecoveryState {
    fn default() -> Self {
        Self {
            workspace: None,
            candidates: vec![],
            failed: vec![],
            selected: BTreeSet::new(),
            notes: vec![],
            unavailable: vec![],
            scanning: false,
            generation: 0,
            cancellation: CancellationToken::new(),
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl WorkspaceManagerView {
    pub(super) fn reconcile_recovery(&mut self, cx: &gpui::App) {
        let workspace = self.current(cx).map(|workspace| workspace.id);
        if workspace != self.recovery.workspace {
            self.recovery.cancellation.cancel();
            let generation = self.recovery.generation.wrapping_add(1);
            self.recovery = WorkspaceRecoveryState::default();
            self.recovery.workspace = workspace;
            self.recovery.generation = generation;
            return;
        }
        if self.recovery.candidates.is_empty() {
            return;
        }
        let retired = crate::workspaces::pending_checkout_retirements(cx);
        let spaces = crate::workspaces::workspaces(cx);
        self.recovery.candidates.retain(|candidate| {
            !retired.contains(&candidate.project.workdir)
                && !spaces
                    .iter()
                    .any(|workspace| workspace.repositories.contains(&candidate.project.workdir))
        });
        self.recovery.selected.retain(|path| {
            self.recovery
                .candidates
                .iter()
                .any(|candidate| &candidate.project.workdir == path)
        });
    }

    pub(super) fn refresh_recovery(&mut self, cx: &mut gpui::Context<Self>) {
        self.reconcile_recovery(cx);
        if self.busy || self.recovery.scanning {
            return;
        }
        let Some(workspace) = self.current(cx) else {
            return;
        };
        let Some(root) = self.managed_root.clone() else {
            return;
        };
        self.recovery.cancellation.cancel();
        self.recovery.cancellation = CancellationToken::new();
        self.recovery.scanning = true;
        self.recovery.generation = self.recovery.generation.wrapping_add(1);
        self.recovery.workspace = Some(workspace.id);
        let generation = self.recovery.generation;
        let id = workspace.id;
        let spaces = crate::workspaces::workspaces(cx);
        let retired = crate::workspaces::pending_checkout_retirements(cx);
        let store = Arc::clone(&self.store);
        let cancellation = self.recovery.cancellation.clone();
        let scan = cx.background_spawn(async move {
            let mut retired = retired;
            retired.extend(
                workspace_recovery::workspace_checkout_retirements()
                    .map_err(|error| error.to_string())?,
            );
            store
                .scan_workspace_recovery(&spaces, id, &root, &retired, &cancellation)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |view, cx| {
            let result = scan.await;
            let _ = view.update(cx, |this, cx| {
                if this.recovery.generation != generation || this.current(cx).map(|workspace| workspace.id) != Some(id) { return; }
                this.recovery.scanning = false;
                this.recovery.candidates.clear();
                this.recovery.selected.clear();
                this.recovery.notes.clear();
                this.recovery.unavailable.clear();
                this.recovery.failed.clear();
                match result {
                    Ok(scan) => {
                        for candidate in &scan.candidates {
                            if !needs_review(candidate) { this.recovery.selected.insert(candidate.project.workdir.clone()); }
                        }
                        this.recovery.candidates = scan.candidates;
                        for failed in &scan.failed_preparations {
                            this.recovery.notes.push(format!("{}: {}\n{}: {}\n{}: {}\n{}", failed.project.name,
                                tr(if failed.has_workdir { "Copy preparation failed. The partial directory is kept for inspection." } else { "Copy was not created. The original project can still be used." }),
                                tr("Source directory"), failed.seed.display(),
                                tr("Working directory"), failed.project.workdir.display(),
                                failed.failure.as_ref().map_or_else(|| tr("The earlier attempt did not record its cause. Retry with this version to get a detailed result.").to_owned(), |failure| format!("{}: {}", tr(match failure.phase.as_str() { "create_copy" => "Create project copy", "verify_copy" => "Verify project copy", _ => "Save project copy" }), crate::i18n::shared(failure.message.clone().into())))));
                        }
                        this.recovery.failed = scan.failed_preparations;
                        if !scan.issues.is_empty() { this.recovery.notes.push(tr("Some unfinished projects could not be validated. Their files are kept; refresh after checking the details.").to_owned()); }
                        this.recovery.notes.extend(scan.issues);
                        this.recovery.unavailable = scan.unavailable_workdirs;
                        if scan.incomplete { this.recovery.notes.push(tr("Recovery scan limit reached. Existing project files are kept.").to_owned()); }
                    }
                    Err(error) => this.recovery.notes = vec![format!("{}\n{error}", tr("Could not check unfinished projects. Check folder access and try again."))],
                }
                this.reconcile_recovery(cx);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn restore_recovery(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || self.recovery.scanning {
            return;
        }
        let Some(root) = self.managed_root.clone() else {
            return;
        };
        let plans: Vec<_> = self
            .recovery
            .candidates
            .iter()
            .filter(|candidate| self.recovery.selected.contains(&candidate.project.workdir))
            .cloned()
            .collect();
        if plans.is_empty() {
            return;
        }
        self.busy = true;
        self.messages.clear();
        self.cancellation.cancel();
        self.cancellation = CancellationToken::new();
        let cancellation = self.cancellation.clone();
        let store = self.store.clone();
        cx.spawn(async move |view, cx| {
            for plan in plans {
                if cancellation.is_cancelled() {
                    break;
                }
                let context = cx.update(|app| {
                    (
                        crate::workspaces::workspaces(app),
                        crate::workspaces::pending_checkout_retirements(app),
                    )
                });
                let candidate = plan.clone();
                let store = store.clone();
                let root = root.clone();
                let validation_cancellation = cancellation.clone();
                let result = cx
                    .background_spawn(async move {
                        let (spaces, mut retired) = context;
                        retired.extend(
                            workspace_recovery::workspace_checkout_retirements()
                                .map_err(|error| error.to_string())?,
                        );
                        store
                            .validate_workspace_recovery(
                                &candidate,
                                &spaces,
                                &root,
                                &retired,
                                &validation_cancellation,
                            )
                            .map_err(|error| error.to_string())
                    })
                    .await;
                if cancellation.is_cancelled() {
                    break;
                }
                let migration_ready = plan.replaces.as_ref().is_none_or(|original| view.update(cx, |this, cx| this.root.update(cx, |root, cx| root.workspace_migration_ready(&original.workdir, cx)).unwrap_or(false)).unwrap_or(false));
                let result = if !migration_ready {
                    Err(tr("Save project files and finish running tasks before migration. The original directory is kept.").to_owned())
                } else { match result {
                    Ok(candidate) => cx.update(|app| accept_candidate(app, candidate)),
                    Err(error) => Err(error),
                }};
                let _ = view.update(cx, |this, cx| {
                    match result {
                        Ok(candidate) => {
                            this.messages.push(format!(
                                "{}: {}",
                                tr("Restored project"),
                                candidate.project.name
                            ));
                            let _ = this.root.update(cx, |root, cx| {
                                if root.workspace_id != Some(candidate.workspace) {
                                    return;
                                }
                                if let Some(original) = &candidate.replaces {
                                    if let Some(repo_id) = root.repo_id_for_path(&original.workdir) {
                                        root.pending_repo_open_reservations.remove(&original.workdir);
                                        root.repositories.discarded_repo_ids.insert(repo_id);
                                        root.forget_workspace_project_preview(Some(repo_id), cx);
                                        root.request_close_repos(vec![repo_id], None, cx);
                                    }
                                    for path in &mut root.persisted_workspace_repo_paths {
                                        if *path == original.workdir {
                                            path.clone_from(&candidate.project.workdir);
                                        }
                                    }
                                    if root.persisted_workspace_active_repository.as_ref()
                                        == Some(&original.workdir)
                                    {
                                        root.persisted_workspace_active_repository =
                                            Some(candidate.project.workdir.clone());
                                    }
                                }
                            });
                        }
                        Err(error) => this.messages.push(format!(
                            "{}: {}\n{error}",
                            tr("Could not restore project"),
                            plan.project.name
                        )),
                    }
                    cx.notify();
                });
            }
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                let _ = this
                    .root
                    .update(cx, |root, cx| root.ensure_workspace_project_tabs(cx));
                this.refresh_recovery(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ignore_recovery(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || self.recovery.scanning {
            return;
        }
        let paths = self.recovery.selected.clone();
        for path in paths {
            if crate::workspaces::ignore_workspace_recovery(cx, &path) {
                self.recovery.selected.remove(&path);
            }
        }
        self.reconcile_recovery(cx);
        self.messages = vec![
            tr("Ignored recovery records. Project files and Git branches are kept.").to_owned(),
        ];
        cx.notify();
    }

    fn ignore_unavailable_recovery(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || self.recovery.scanning {
            return;
        }
        for path in self.recovery.unavailable.clone() {
            crate::workspaces::ignore_workspace_recovery(cx, &path);
        }
        self.messages = vec![
            tr("Ignored recovery records. Project files and Git branches are kept.").to_owned(),
        ];
        self.refresh_recovery(cx);
        cx.notify();
    }

    pub(super) fn recovery_visible(&self) -> bool {
        self.recovery.scanning
            || !self.recovery.candidates.is_empty()
            || !self.recovery.notes.is_empty()
    }

    fn retry_failed_copies(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy || self.recovery.scanning {
            return;
        }
        self.plan_failed_copy_retries(window, cx);
    }

    pub(super) fn recovery_section(
        &self,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = UiScale::current(cx);
        let count = self.recovery.candidates.len();
        div()
            .flex_none()
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .rounded(gpui::px(theme.radii.panel))
            .overflow_hidden()
            .child(
                div()
                    .p_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(tr(if self.recovery.scanning {
                        "Checking unfinished projects…"
                    } else {
                        "Restore unsaved projects"
                    }))
                    .child(div().flex_1())
                    .when(!self.recovery.failed.is_empty(), |d| {
                        d.child(
                            components::Button::new(
                                "workspace_retry_failed_copies",
                                tr("Retry failed copies…"),
                            )
                            .style(components::ButtonStyle::Outlined)
                            .disabled(self.busy || self.recovery.scanning)
                            .on_click(
                                theme,
                                cx,
                                |this, _, window, cx| this.retry_failed_copies(window, cx),
                            ),
                        )
                    })
                    .when(!self.recovery.unavailable.is_empty(), |d| {
                        d.child(
                            components::Button::new(
                                "workspace_recovery_ignore_unavailable",
                                tr("Ignore unavailable records"),
                            )
                            .style(components::ButtonStyle::Subtle)
                            .disabled(self.busy || self.recovery.scanning)
                            .on_click(theme, cx, |this, _, _, cx| {
                                this.ignore_unavailable_recovery(cx)
                            }),
                        )
                    })
                    .when(self.recovery.scanning, |d| {
                        d.child(
                            components::Button::new("workspace_recovery_cancel", tr("Cancel"))
                                .style(components::ButtonStyle::Subtle)
                                .on_click(theme, cx, |this, _, _, cx| {
                                    this.recovery.cancellation.cancel();
                                    this.recovery.scanning = false;
                                    this.recovery.generation =
                                        this.recovery.generation.wrapping_add(1);
                                    cx.notify();
                                }),
                        )
                    })
                    .child(
                        components::Button::new("workspace_recovery_refresh", tr("Refresh"))
                            .style(components::ButtonStyle::Subtle)
                            .disabled(self.busy || self.recovery.scanning)
                            .on_click(theme, cx, |this, _, _, cx| this.refresh_recovery(cx)),
                    ),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .h(recovery_row_height(scale) * count.min(3) as f32)
                        .child(
                            uniform_list(
                                "workspace_recovery_list",
                                count,
                                cx.processor(Self::recovery_rows),
                            )
                            .size_full()
                            .track_scroll(&self.recovery.scroll),
                        ),
                )
            })
            .when(count > 0, |d| {
                d.child(
                    div()
                        .p_3()
                        .border_t_1()
                        .border_color(theme.colors.stroke.subtle)
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            components::Button::new(
                                "workspace_recovery_restore",
                                tr("Restore selected projects"),
                            )
                            .style(components::ButtonStyle::Filled)
                            .disabled(
                                self.busy
                                    || self.recovery.scanning
                                    || self.recovery.selected.is_empty(),
                            )
                            .on_click(theme, cx, |this, _, _, cx| this.restore_recovery(cx)),
                        )
                        .child(
                            components::Button::new(
                                "workspace_recovery_ignore",
                                tr("Ignore selected records"),
                            )
                            .style(components::ButtonStyle::Subtle)
                            .disabled(
                                self.busy
                                    || self.recovery.scanning
                                    || self.recovery.selected.is_empty(),
                            )
                            .on_click(theme, cx, |this, _, _, cx| this.ignore_recovery(cx)),
                        ),
                )
            })
            .when(!self.recovery.notes.is_empty(), |d| {
                d.child(
                    div()
                        .id("workspace_recovery_details")
                        .max_h(scale.px(120.0))
                        .overflow_y_scroll()
                        .p_3()
                        .text_size(theme.design_text(16.0))
                        .text_color(theme.colors.foreground.secondary)
                        .child(self.recovery.notes.join("\n")),
                )
            })
            .into_any_element()
    }

    fn recovery_rows(
        &mut self,
        range: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = AppTheme::current(cx);
        let scale = UiScale::current(cx);
        range.filter_map(|index| {
            let candidate = self.recovery.candidates.get(index)?;
            let path = candidate.project.workdir.clone();
            let mark = if self.recovery.selected.contains(&path) { components::SelectionMark::Checked } else { components::SelectionMark::Unchecked };
            Some(div().id(("workspace_recovery_row", index)).h(recovery_row_height(scale)).px_2().flex().flex_col().justify_center().gap_1().border_t_1().border_color(theme.colors.stroke.subtle)
                .child(div().flex().items_center().gap_2().min_w(scale.px(0.0))
                    .child(components::Button::new(format!("workspace_recovery_project_{index}"), candidate.project.name.clone())
                        .style(components::ButtonStyle::Subtle).truncate_label().disabled(self.busy || self.recovery.scanning)
                        .start_slot(components::ButtonSlot::custom(move |disabled| components::selection_mark(theme, scale, mark, disabled)))
                        .on_click(theme, cx, move |this, _, _, cx| { if !this.recovery.selected.remove(&path) { this.recovery.selected.insert(path.clone()); } cx.notify(); })
                        .flex_1().min_w(scale.px(0.0)).justify_start())
                    .child(svg_icon("icons/git_branch.svg", theme.colors.foreground.secondary, scale.px(12.0)))
                    .child(div().max_w(scale.px(170.0)).truncate().text_color(theme.colors.foreground.secondary).child(candidate.project.branch.clone().unwrap_or_else(|| tr("Detached HEAD").to_owned()))))
                .child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary).truncate().child(candidate.project.workdir.display().to_string()))
                .when(needs_review(candidate), |d| d.child(div().text_size(theme.design_text(16.0)).text_color(theme.colors.foreground.secondary).truncate()
                    .child(tr("Check current branch and files before selecting. Restoring keeps their current contents."))))
                .gitcomet_tooltip(theme, format!("{}\n{}", candidate.project.name, candidate.project.workdir.display()).into())
                .into_any_element())
        }).collect()
    }
}

fn needs_review(candidate: &WorkspaceRecoveryCandidate) -> bool {
    candidate.branch_changed || candidate.original_changed || candidate.creation_interrupted
}

fn recovery_row_height(scale: UiScale) -> gpui::Pixels {
    (components::control_height(scale) + scale.design_text(16.0) * 3.0 + scale.px(24.0))
        .max(scale.px(76.0))
}

fn accept_candidate(
    cx: &mut gpui::App,
    candidate: WorkspaceRecoveryCandidate,
) -> Result<WorkspaceRecoveryCandidate, String> {
    if crate::workspaces::pending_checkout_retirements(cx).contains(&candidate.project.workdir) {
        return Err(tr("This recovery record was ignored. Refresh the list.").to_owned());
    }
    if crate::workspaces::workspaces(cx)
        .iter()
        .any(|workspace| workspace.repositories.contains(&candidate.project.workdir))
    {
        return Err(
            tr("This project is already registered. Refresh the recovery list.").to_owned(),
        );
    }
    let accepted = crate::workspaces::register_prepared_workspace_project(
        cx,
        candidate.workspace,
        candidate.project.clone(),
        candidate.replaces.as_ref(),
    );
    if !accepted {
        return Err(tr("Could not register project. Its workspace may have closed or its directory is already in use.").to_owned());
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests;
