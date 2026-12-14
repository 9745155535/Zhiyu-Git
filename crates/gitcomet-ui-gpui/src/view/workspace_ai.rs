//! Explicit, previewed AI directory mappings; never changes repository state.
use super::{GitCometView, components};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    session::{WorkspaceId, workspace_ai_context::EntryKind},
    store::AppStore,
};
use gpui::{App, AppContext as _, WeakEntity, Window};
use std::{path::PathBuf, sync::Arc};

mod io;
mod layout;
mod model;
mod skills;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Detail {
    IndexBefore,
    IndexAfter,
    GuideBefore,
    GuideAfter,
}

struct WorkspaceAi {
    root: WeakEntity<GitCometView>,
    store: Arc<AppStore>,
    dialog: u64,
    window: gpui::WindowId,
    observed_workspace: Option<WorkspaceId>,
    selected: Vec<WorkspaceId>,
    kind: EntryKind,
    entry: Option<PathBuf>,
    preview: Option<Arc<io::Preview>>,
    detail: Detail,
    skill: skills::SkillState,
    notice: Option<String>,
    busy: bool,
    generation: u64,
    catalog: serde_json::Value,
    session_cancel: CancellationToken,
    operation_cancel: CancellationToken,
    _catalog_subscription: gpui::Subscription,
}

impl Drop for WorkspaceAi {
    fn drop(&mut self) {
        self.session_cancel.cancel();
        self.operation_cancel.cancel();
    }
}

pub(super) fn open(root: WeakEntity<GitCometView>, window: &mut Window, app: &mut App) {
    let handle = window.window_handle();
    app.defer(move |app| {
        let _ = handle.update(app, |_, window, app| {
            let _ = root.update(app, |view, cx| {
                let store = view.store.clone();
                let root = cx.weak_entity();
                let dialog = super::extension_host::next_dialog_id();
                let session_cancel = CancellationToken::new();
                let content_cancel = session_cancel.clone();
                let window_id = window.window_handle().window_id();
                view.open_extension_dialog(
                    dialog,
                    "AI 工作空间入口".into(),
                    Box::new(move |_, app| {
                        app.new(|cx: &mut gpui::Context<WorkspaceAi>| {
                            let spaces = crate::workspaces::workspaces(cx);
                            let current = crate::workspaces::workspace_for_window(cx, window_id)
                                .map(|space| space.id);
                            let selected =
                                model::selection(&spaces, &current.into_iter().collect::<Vec<_>>());
                            let subscription = cx
                                .observe_global::<crate::workspaces::WorkspaceManager>(
                                    |this, cx| this.catalog_changed(cx),
                                );
                            WorkspaceAi {
                                root,
                                store,
                                dialog,
                                window: window_id,
                                observed_workspace: current,
                                selected,
                                kind: EntryKind::ParentDirectory,
                                entry: None,
                                preview: None,
                                detail: Detail::IndexAfter,
                                skill: skills::SkillState::load(cx),
                                notice: None,
                                busy: false,
                                generation: 0,
                                catalog: model::catalog_key(&spaces),
                                session_cancel: content_cancel.clone(),
                                operation_cancel: CancellationToken::new()
                                    .with_parent(content_cancel),
                                _catalog_subscription: subscription,
                            }
                        })
                        .into()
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
        });
    });
}

impl WorkspaceAi {
    fn invalidate(&mut self) {
        self.operation_cancel.cancel();
        self.generation = self.generation.wrapping_add(1);
        self.busy = false;
        self.preview = None;
        self.notice = None;
    }

    fn catalog_changed(&mut self, cx: &mut gpui::Context<Self>) {
        let spaces = crate::workspaces::workspaces(cx);
        let key = model::catalog_key(&spaces);
        let current =
            crate::workspaces::workspace_for_window(cx, self.window).map(|space| space.id);
        if key == self.catalog && current == self.observed_workspace {
            return;
        }
        self.invalidate();
        self.selected = if current != self.observed_workspace {
            model::selection(&spaces, &current.into_iter().collect::<Vec<_>>())
        } else {
            model::selection(&spaces, &self.selected)
        };
        self.catalog = key;
        self.observed_workspace = current;
        self.notice = Some("工作空间或上下文已变化，请重新生成预览。".into());
        cx.notify();
    }

    fn scope_current(&self, cx: &App) -> bool {
        !self.session_cancel.is_cancelled()
            && model::catalog_key(&crate::workspaces::workspaces(cx)) == self.catalog
            && crate::workspaces::workspace_for_window(cx, self.window).map(|space| space.id)
                == self.observed_workspace
    }

    fn begin(&mut self) -> (u64, CancellationToken) {
        self.operation_cancel.cancel();
        self.operation_cancel = CancellationToken::new().with_parent(self.session_cancel.clone());
        self.generation = self.generation.wrapping_add(1);
        self.busy = true;
        self.notice = None;
        (self.generation, self.operation_cancel.clone())
    }

    fn choose_entry(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.busy {
            return;
        }
        self.invalidate();
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                (if self.kind == EntryKind::ParentDirectory {
                    "选择 AI 打开的父目录"
                } else {
                    "选择 AI 打开的单项目目录"
                })
                .into(),
            ),
            directory: self.entry.clone(),
        });
        let weak = cx.weak_entity();
        let generation = self.generation;
        window
            .spawn(cx, async move |cx| {
                if let Ok(Ok(Some(paths))) = answer.await
                    && let Some(path) = paths.into_iter().next()
                {
                    let _ = weak.update(cx, |this, cx| {
                        if this.generation != generation || !this.scope_current(cx) {
                            return;
                        }
                        this.entry = Some(path);
                        this.prepare(cx);
                    });
                }
            })
            .detach();
        cx.notify();
    }

    fn prepare(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || !self.scope_current(cx) {
            return;
        }
        let Some(entry) = self.entry.clone() else {
            return;
        };
        let spaces = crate::workspaces::workspaces(cx);
        let selected = self.selected.clone();
        let kind = self.kind;
        self.preview = None;
        let (generation, token) = self.begin();
        let completion = token.clone();
        let task =
            cx.background_spawn(async move { io::preview(entry, kind, selected, spaces, &token) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                if generation != this.generation
                    || completion.is_cancelled()
                    || !this.scope_current(cx)
                {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(preview) => {
                        this.preview = Some(Arc::new(preview));
                        this.detail = Detail::IndexAfter;
                    }
                    Err(error) => this.notice = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn copy_context(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || !self.scope_current(cx) {
            return;
        }
        let Some(preview) = &self.preview else {
            return;
        };
        crate::clipboard::write_text(
            cx,
            model::copied_context(preview).to_owned(),
            crate::clipboard::CopySource::ContextMenu,
        );
        self.notice = Some(
            "已复制所选工作空间及实际项目路径。请把上下文提供给 AI，并明确本次目标空间和项目。"
                .into(),
        );
        cx.notify();
    }

    fn export_reviewed(&mut self, cx: &mut gpui::Context<Self>) {
        if self.busy || !self.scope_current(cx) {
            return;
        }
        let Some(preview) = self.preview.clone() else {
            return;
        };
        let store = self.store.clone();
        let (generation, token) = self.begin();
        let task =
            cx.background_spawn(async move { io::export(&preview, store.filesystem(), &token) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                let paths = result.written.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join("\n");
                if generation != this.generation || !this.scope_current(cx) {
                    if !paths.is_empty() {
                        this.notice = Some(format!("先前入口任务已经写入以下文件（当前选择已变化）：\n{paths}\n{}", result.error.unwrap_or_default()));
                        cx.notify();
                    }
                    return;
                }
                this.busy = false;
                this.preview = None;
                this.notice = Some(match result.error {
                    Some(error) if paths.is_empty() => error,
                    Some(error) => format!("部分文件已写入：\n{paths}\n其余未完成：{error}"),
                    None => format!("AI 入口已导出（内容相同的文件保持原样）。\n{paths}\n创建副本后自动更新同一入口下的多空间索引；其他配置变更可重新导出。"),
                });
                cx.notify();
            });
        }).detach();
        cx.notify();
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
