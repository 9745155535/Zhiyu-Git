use super::{Operation, Workspace, WorkspaceImport, workspace_manifest};
use gitcomet_core::filesystem::Filesystem;
use gpui::{AppContext as _, Window};
use std::{path::Path, sync::Mutex};

fn export_new_file(
    target: &Path,
    spaces: &[Workspace],
    token: &gitcomet_core::services::CancellationToken,
    filesystem: &Mutex<Filesystem>,
) -> Result<(), String> {
    token.check_cancelled().map_err(|error| error.to_string())?;
    let base = target
        .parent()
        .ok_or_else(|| crate::i18n::format!("Choose an export directory.", "请选择导出目录。"))?;
    let bytes =
        workspace_manifest::encode_workspaces(spaces, base).map_err(|error| error.to_string())?;
    token.check_cancelled().map_err(|error| error.to_string())?;
    let mut filesystem = filesystem.lock().map_err(|error| error.to_string())?;
    token.check_cancelled().map_err(|error| error.to_string())?;
    filesystem.save(target, &bytes, None, false)
        .map(|_| ())
        .map_err(|error| crate::i18n::format!(
            "Could not export {}: {error}. Choose a writable directory without an existing manifest; existing files are preserved.",
            "无法导出 {}：{error}。请选择可写且没有同名清单的目录；已有文件保持不变。",
            target.display()
        ))
}

impl WorkspaceImport {
    pub(super) fn choose_export(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                crate::i18n::format!("Export saved workspaces", "选择已保存工作空间的导出目录")
                    .into(),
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
                        this.export_target =
                            Some(parent.join(workspace_manifest::WORKSPACE_MANIFEST_FILE));
                        this.export_spaces = crate::workspaces::workspaces(cx)
                            .into_iter()
                            .filter(|space| space.projects.is_some())
                            .collect();
                        this.notice = None;
                        cx.notify();
                    });
                }
            })
            .detach();
    }

    pub(super) fn export_reviewed(&mut self, cx: &mut gpui::Context<Self>) {
        if self.operation.is_some() {
            return;
        }
        let Some(target) = self.export_target.clone() else {
            return;
        };
        let spaces = self.export_spaces.clone();
        if spaces.is_empty() {
            return;
        }
        let (generation, token) = self.begin(Operation::Export);
        let output = target.clone();
        let store = self.store.clone();
        let task = cx.background_spawn(async move {
            export_new_file(&output, &spaces, &token, store.filesystem())
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.operation = None;
                this.notice = Some(match result {
                    Ok(()) => crate::i18n::format!(
                        "Workspace manifest exported to {}",
                        "工作空间清单已导出到 {}",
                        target.display()
                    ),
                    Err(error) => error,
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_export_never_overwrites_an_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp
            .path()
            .join(workspace_manifest::WORKSPACE_MANIFEST_FILE);
        assert!(
            workspace_manifest::encode_workspaces(&[Workspace::native("开发")], temp.path())
                .is_ok()
        );
        std::fs::write(&target, b"user-owned data").unwrap();
        let result = export_new_file(
            &target,
            &[Workspace::native("开发")],
            &gitcomet_core::services::CancellationToken::new(),
            &Mutex::new(Filesystem::default()),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(target).unwrap(), b"user-owned data");
    }
}
