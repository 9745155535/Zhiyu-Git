//! Durable workspace changes UI state; file selections are intentionally ephemeral.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(default)]
pub struct WorkspaceChangesUiState {
    #[serde(deserialize_with = "super::lenient")]
    pub draft: String,
    #[serde(deserialize_with = "super::lenient")]
    pub collapsed_repositories: Vec<PathBuf>,
    #[serde(deserialize_with = "super::lenient")]
    pub collapsed_folders: Vec<(PathBuf, PathBuf)>,
    #[serde(deserialize_with = "lenient_panel_width")]
    pub panel_width: u32,
    #[serde(deserialize_with = "super::lenient")]
    pub commit_staged: bool,
}

fn lenient_panel_width<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or(436))
}

impl Default for WorkspaceChangesUiState {
    fn default() -> Self {
        Self {
            draft: String::new(),
            collapsed_repositories: Vec::new(),
            collapsed_folders: Vec::new(),
            panel_width: 436,
            commit_staged: false,
        }
    }
}

impl WorkspaceChangesUiState {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub fn retained_for(&self, repositories: &[PathBuf]) -> Self {
        let mut state = self.clone();
        state.panel_width = state.panel_width.clamp(280, 1200);
        state
            .collapsed_repositories
            .retain(|repo| repositories.contains(repo));
        state.collapsed_repositories.sort();
        state.collapsed_repositories.dedup();
        state.collapsed_folders.retain(|(repo, folder)| {
            repositories.contains(repo)
                && gitcomet_core::path_utils::validated_repo_relative_path(folder).is_ok()
        });
        state.collapsed_folders.sort();
        state.collapsed_folders.dedup();
        state
    }
}

#[cfg(test)]
mod tests {
    use super::WorkspaceChangesUiState;
    use crate::session::{Workspace, load_from_path, persist_workspaces_to_path};
    use std::path::PathBuf;

    #[test]
    fn workspace_changes_state_round_trips_chinese_drafts_and_isolates_workspaces() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.json");
        let root = temp.path().join("中文仓库 with spaces");
        let mut first = Workspace::new(vec![root.clone()]);
        first.changes_ui = WorkspaceChangesUiState {
            draft: "中文草稿 🧪\n\n保留末尾空格  ".into(),
            panel_width: 578,
            commit_staged: true,
            collapsed_repositories: vec![root.clone()],
            collapsed_folders: vec![(root, PathBuf::from("文档/草稿"))],
        };
        let second = Workspace::new(vec![temp.path().join("second")]);
        persist_workspaces_to_path(&[first.clone(), second.clone()], &file).unwrap();
        let restored = load_from_path(&file).workspaces;
        assert_eq!(restored.len(), 2);
        assert_eq!(restored[0].changes_ui, first.changes_ui);
        assert_eq!(restored[1].changes_ui, second.changes_ui);
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        legacy["workspaces"][0]
            .as_object_mut()
            .unwrap()
            .remove("changes_ui");
        std::fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(
            load_from_path(&file).workspaces[0].changes_ui,
            WorkspaceChangesUiState::default()
        );
        legacy["workspaces"][0]["changes_ui"] = serde_json::json!({"draft": 42});
        std::fs::write(&file, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(load_from_path(&file).workspaces.len(), 2);
        assert_eq!(
            load_from_path(&file).workspaces[0].changes_ui,
            WorkspaceChangesUiState::default()
        );
    }

    #[test]
    fn workspace_changes_state_rejects_stale_roots_and_escaping_folders() {
        let root = PathBuf::from("/repo");
        let state = WorkspaceChangesUiState {
            draft: "keep exactly\n".into(),
            panel_width: u32::MAX,
            commit_staged: false,
            collapsed_repositories: vec![root.clone(), "/closed".into(), root.clone()],
            collapsed_folders: vec![
                (root.clone(), "../escape".into()),
                (root.clone(), "src".into()),
                ("/closed".into(), "src".into()),
            ],
        }
        .retained_for(std::slice::from_ref(&root));
        assert_eq!(state.panel_width, 1200);
        assert_eq!(state.draft, "keep exactly\n");
        assert_eq!(state.collapsed_repositories, vec![root.clone()]);
        assert_eq!(state.collapsed_folders, vec![(root, PathBuf::from("src"))]);
    }

    #[test]
    fn malformed_layout_fields_do_not_erase_a_valid_commit_draft() {
        let draft = "尚未提交的中文草稿 🧪\n\n保留空格  ";
        let state: WorkspaceChangesUiState = serde_json::from_value(serde_json::json!({
            "draft": draft,
            "collapsed_repositories": 42,
            "collapsed_folders": ["broken"],
            "panel_width": "invalid"
        }))
        .unwrap();
        assert_eq!(state.draft, draft);
        assert_eq!(state.panel_width, 436);
        assert!(state.collapsed_repositories.is_empty());
        assert!(state.collapsed_folders.is_empty());

        let state: WorkspaceChangesUiState = serde_json::from_value(serde_json::json!({
            "draft": false,
            "collapsed_repositories": ["中文仓库"],
            "panel_width": 578
        }))
        .unwrap();
        assert!(state.draft.is_empty());
        assert_eq!(state.panel_width, 578);
        assert_eq!(
            state.collapsed_repositories,
            vec![PathBuf::from("中文仓库")]
        );
    }
}
