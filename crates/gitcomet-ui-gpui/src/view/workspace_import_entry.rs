//! Explicit folder opens can discover saved workspace groups without opening
//! their projects or treating the parent as a Git repository.
use super::{GitCometView, workspace_import};
use gitcomet_core::services::CancellationToken;
use gitcomet_state::session::workspace_manifest;
use gpui::AppContext as _;
use std::path::{Path, PathBuf};

fn has_native_workspaces(path: &Path) -> bool {
    workspace_manifest::parent_has_workspaces(path, &CancellationToken::new()).unwrap_or(false)
}

impl GitCometView {
    pub(super) fn open_folder_or_repository(
        &mut self,
        path: PathBuf,
        dropped: bool,
        cx: &mut gpui::Context<Self>,
    ) {
        let parent = path.clone();
        let task = cx.background_spawn(async move { has_native_workspaces(&parent) });
        cx.spawn(async move |view, cx| {
            let discovered = task.await;
            let _ = view.update(cx, |this, cx| {
                if !discovered {
                    if dropped {
                        this.open_dropped_repository_only(path, cx);
                    } else {
                        this.open_repository_or_idea(path, cx);
                    }
                    return;
                }
                let root = cx.weak_entity();
                let handle = this.window_handle;
                cx.defer(move |app| {
                    let _ = handle.update(app, |_, window, app| {
                        workspace_import::open_parent(root, path, window, app)
                    });
                });
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_parent_open_detects_groups_without_guessing_plain_git_folders() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path();
        let project = parent.join("原项目");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        assert!(!has_native_workspaces(parent));
        let space = gitcomet_state::session::Workspace::native("日常开发");
        std::fs::write(
            parent.join(workspace_manifest::WORKSPACE_MANIFEST_FILE),
            workspace_manifest::encode_workspaces(&[space], parent).unwrap(),
        )
        .unwrap();
        assert!(has_native_workspaces(parent));
        assert!(!has_native_workspaces(&project));
        std::fs::create_dir(parent.join(".git")).unwrap();
        assert!(!has_native_workspaces(parent));
    }
}
