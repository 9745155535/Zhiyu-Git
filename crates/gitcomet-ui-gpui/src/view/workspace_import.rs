//! Global import preserves workspace groups instead of flattening Git projects.
use super::{GitCometView, components};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    session::{
        Workspace,
        workspace_manifest::{self, WorkspaceManifestLimits},
    },
    store::AppStore,
};
use gpui::{App, AppContext as _, WeakEntity, Window};
use std::{path::PathBuf, sync::Arc};

mod errors;
mod export;
mod layout;
mod model;
#[cfg(test)]
mod tests;
use model::{Entry, Status};

#[derive(Clone, Copy)]
enum Operation {
    Scan,
    Import,
    Export,
}

struct WorkspaceImport {
    root: WeakEntity<GitCometView>,
    store: Arc<AppStore>,
    dialog: u64,
    parent: PathBuf,
    entries: Vec<Entry>,
    issues: Vec<String>,
    detail: Option<usize>,
    notice: Option<String>,
    operation: Option<Operation>,
    generation: u64,
    session_cancel: CancellationToken,
    cancellation: CancellationToken,
    scroll: gpui::UniformListScrollHandle,
    detail_scroll: gpui::UniformListScrollHandle,
    export_target: Option<PathBuf>,
    export_spaces: Vec<Workspace>,
    _catalog_subscription: gpui::Subscription,
    catalog_key: Option<(u64, Option<String>, bool)>,
}

impl Drop for WorkspaceImport {
    fn drop(&mut self) {
        self.session_cancel.cancel();
        self.cancellation.cancel();
    }
}

pub(super) fn open(root: WeakEntity<GitCometView>, window: &mut Window, app: &mut App) {
    let answer = app.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(crate::i18n::format!("Import existing workspaces", "导入已有工作空间").into()),
        directory: None,
    });
    let handle = window.window_handle();
    window
        .spawn(app, async move |cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(parent) = paths.into_iter().next()
            {
                let _ = handle.update(cx, |_, window, app| open_parent(root, parent, window, app));
            }
        })
        .detach();
}

/// Opening or dropping a known parent can use this without prompting again.
/// Always deferred, including when the caller is already updating the root.
pub(super) fn open_parent(
    root: WeakEntity<GitCometView>,
    parent: PathBuf,
    window: &mut Window,
    app: &mut App,
) {
    let handle = window.window_handle();
    app.defer(move |app| {
        let _ = handle.update(app, |_, window, app| open_dialog(root, parent, window, app));
    });
}

fn open_dialog(
    root: WeakEntity<GitCometView>,
    parent: PathBuf,
    window: &mut Window,
    app: &mut App,
) {
    let _ = root.update(app, |view, cx| {
        let store = view.store.clone();
        let root = cx.weak_entity();
        let dialog = super::extension_host::next_dialog_id();
        let session_cancel = CancellationToken::new();
        let content_cancel = session_cancel.clone();
        view.open_extension_dialog(
            dialog,
            crate::i18n::format!("Import existing workspaces", "导入已有工作空间").into(),
            Box::new(move |_, app| {
                let importer = app.new(|cx: &mut gpui::Context<WorkspaceImport>| {
                    let subscription =
                        cx.observe_global::<crate::workspaces::WorkspaceManager>(|this, cx| {
                            this.refresh_availability(cx)
                        });
                    WorkspaceImport {
                        root,
                        store,
                        dialog,
                        parent,
                        entries: vec![],
                        issues: vec![],
                        detail: None,
                        notice: None,
                        operation: None,
                        generation: 0,
                        cancellation: CancellationToken::new().with_parent(content_cancel.clone()),
                        session_cancel: content_cancel,
                        scroll: gpui::UniformListScrollHandle::new(),
                        detail_scroll: gpui::UniformListScrollHandle::new(),
                        export_target: None,
                        export_spaces: vec![],
                        _catalog_subscription: subscription,
                        catalog_key: None,
                    }
                });
                #[cfg(test)]
                tests::observe(&importer, app);
                importer.update(app, |this, cx| this.scan(cx));
                importer.into()
            }),
            window,
            cx,
        );
        view.popover_host.update(cx, |host, cx| {
            host.cancel_when_dialog_closes(dialog, session_cancel);
            host.set_dialog_presentation(
                dialog,
                super::panels::popover::ExtensionDialogPresentation::WorkspaceDrawer,
            );
            cx.notify();
        });
    });
}

impl WorkspaceImport {
    fn refresh_availability(&mut self, cx: &mut gpui::Context<Self>) {
        let key = (
            crate::workspaces::with_workspaces(cx, model::catalog_key),
            crate::workspaces::workspace_save_error(cx),
            crate::workspaces::workspace_save_retrying(cx),
        );
        if self.catalog_key.as_ref() == Some(&key) {
            return;
        }
        self.catalog_key = Some(key);
        let existing = crate::workspaces::workspaces(cx);
        for entry in &mut self.entries {
            if entry.status == Status::Imported {
                continue;
            }
            let fresh = model::availability(&entry.candidate, &existing);
            if fresh == Status::Ready && matches!(entry.status, Status::Failed(_)) {
                continue;
            }
            if !fresh.selectable() {
                entry.selected = false;
            }
            entry.status = fresh;
        }
        cx.notify();
    }

    fn begin(&mut self, operation: Operation) -> (u64, CancellationToken) {
        self.cancellation.cancel();
        self.cancellation = CancellationToken::new().with_parent(self.session_cancel.clone());
        self.generation = self.generation.wrapping_add(1);
        self.operation = Some(operation);
        self.notice = None;
        (self.generation, self.cancellation.clone())
    }

    fn scan(&mut self, cx: &mut gpui::Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let (generation, cancellation) = self.begin(Operation::Scan);
        let completion = cancellation.clone();
        let parent = self.parent.clone();
        let task = cx.background_spawn(async move {
            workspace_manifest::scan_parent(
                &parent,
                WorkspaceManifestLimits::default(),
                &cancellation,
            )
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.operation = None;
                if completion.is_cancelled() {
                    this.cancelled(cx);
                    return;
                }
                match result {
                    Ok(scan) => {
                        let existing = crate::workspaces::workspaces(cx);
                        this.entries = scan
                            .candidates
                            .into_iter()
                            .map(|candidate| Entry {
                                status: model::availability(&candidate, &existing),
                                candidate,
                                selected: false,
                            })
                            .collect();
                        this.issues = scan.issues;
                        if scan.incomplete {
                            this.issues.push(crate::i18n::format!(
                                "Scan limit reached. Select a more specific parent folder.",
                                "已达到扫描上限，请选择更具体的父目录。"
                            ));
                        }
                        this.detail = (!this.entries.is_empty()).then_some(0);
                    }
                    Err(error) => this.notice = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn import_selected(&mut self, cx: &mut gpui::Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let jobs: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.selected && entry.status.selectable())
            .map(|(index, entry)| (index, entry.candidate.clone()))
            .collect();
        if jobs.is_empty() {
            return;
        }
        let (generation, cancellation) = self.begin(Operation::Import);
        let store = self.store.clone();
        cx.spawn(async move |view, cx| {
            for (index, candidate) in jobs {
                if cancellation.is_cancelled() {
                    break;
                }
                let store = store.clone();
                let token = cancellation.clone();
                let checked = cx
                    .background_spawn(
                        async move { model::inspect_candidate(candidate, &store, &token) },
                    )
                    .await;
                if cancellation.is_cancelled() {
                    break;
                }
                let alive = view
                    .update(cx, |this, cx| {
                        if this.generation != generation || this.session_cancel.is_cancelled() {
                            return false;
                        }
                        match checked {
                            Ok(candidate) => this.register(index, candidate, cx),
                            Err(error) => this.entries[index].status = Status::Failed(error),
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
            let barrier = view.update(cx, |_, cx| crate::workspaces::workspace_save_barrier(cx));
            if let Ok(barrier) = barrier {
                barrier.await;
            }
            let _ = view.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.operation = None;
                if cancellation.is_cancelled() {
                    this.cancelled(cx);
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn register(
        &mut self,
        index: usize,
        mut candidate: workspace_manifest::WorkspaceImportCandidate,
        cx: &mut gpui::Context<Self>,
    ) {
        let available = model::availability(&candidate, &crate::workspaces::workspaces(cx));
        if available != Status::Ready {
            self.entries[index].status = available;
            self.entries[index].selected = false;
            return;
        }
        if let Some(path) = model::exclusive_window_conflict(&candidate.workspace, cx) {
            self.entries[index].status = Status::Blocked(crate::i18n::format!(
                "An open window is already using {}",
                "已有窗口正在使用目录 {}",
                path.display()
            ));
            self.entries[index].selected = false;
            return;
        }
        candidate.workspace.restore_on_launch = false;
        let saved = crate::workspaces::register_native_workspace(cx, candidate.workspace.clone());
        self.entries[index].candidate = candidate;
        self.entries[index].status = if saved {
            Status::Imported
        } else {
            Status::Failed(crate::i18n::format!(
                "Workspace configuration is unavailable. Try again.",
                "工作空间配置暂不可用，请重试。"
            ))
        };
        if saved {
            self.entries[index].selected = false;
        }
    }

    fn cancelled(&mut self, cx: &mut gpui::Context<Self>) {
        self.notice = Some(crate::i18n::format!(
            "Cancelled. Previously imported workspaces were kept.",
            "已取消，已经导入的工作空间已保留。"
        ));
        cx.notify();
    }

    fn choose_parent(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                crate::i18n::format!("Choose a parent folder", "选择工作空间父目录").into(),
            ),
            directory: Some(self.parent.clone()),
        });
        let view = cx.weak_entity();
        let generation = self.generation;
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = answer.await
                    && let Some(parent) = paths.into_iter().next()
                {
                    let _ = view.update(cx, |this, cx| {
                        if this.operation.is_some()
                            || this.generation != generation
                            || this.session_cancel.is_cancelled()
                        {
                            return;
                        }
                        this.parent = parent;
                        this.entries.clear();
                        this.issues.clear();
                        this.detail = None;
                        this.export_target = None;
                        this.export_spaces.clear();
                        this.scan(cx);
                    });
                }
            })
            .detach();
    }

    fn close(&self, cx: &mut gpui::Context<Self>) {
        self.session_cancel.cancel();
        let root = self.root.clone();
        let dialog = self.dialog;
        cx.defer(move |app| {
            let Ok(handle) = root.read_with(app, |root, _| root.window_handle) else {
                return;
            };
            let _ = handle.update(app, |_, window, app| {
                let _ = root.update(app, |root, cx| {
                    root.close_extension_dialog(dialog, window, cx)
                });
            });
        });
    }
}
