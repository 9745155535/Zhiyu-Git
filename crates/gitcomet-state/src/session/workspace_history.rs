//! A project's viewing preferences belong to its workspace, even when two
//! spaces deliberately use the same original checkout.
use super::history_mode::{HistoryFocusSetting, HistoryModeSetting};
use gitcomet_core::domain::{HistoryFocusSet, HistoryMode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct WorkspaceHistoryView {
    mode: HistoryModeSetting,
    #[serde(default)]
    focus: Vec<HistoryFocusSetting>,
    #[serde(default)]
    author: Option<String>,
}

impl Default for WorkspaceHistoryView {
    fn default() -> Self {
        Self::new(HistoryMode::FirstParent, HistoryFocusSet::default(), None)
    }
}

impl WorkspaceHistoryView {
    pub fn new(mode: HistoryMode, focus: HistoryFocusSet, author: Option<String>) -> Self {
        Self {
            mode: mode.into(),
            focus: focus.iter().map(HistoryFocusSetting::from).collect(),
            author,
        }
    }

    pub fn mode(&self) -> HistoryMode {
        self.mode.into()
    }

    pub fn focus(&self) -> HistoryFocusSet {
        self.focus.iter().cloned().map(Into::into).collect()
    }

    pub fn author(&self) -> Option<String> {
        self.author.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_history_legacy_catalog_conversion_preserves_repository_preferences() {
        let mut legacy = crate::session::Workspace::new(vec![std::path::PathBuf::from("legacy")]);
        assert!(legacy.enable_project_catalog());
        assert!(legacy.projects.as_ref().unwrap()[0].history.is_none());
        assert!(!legacy.enable_project_catalog());
        assert!(legacy.projects.as_ref().unwrap()[0].history.is_none());
        let new_project = crate::session::WorkspaceProject::existing("new".into());
        assert_eq!(
            new_project.history.unwrap().mode(),
            HistoryMode::FirstParent
        );
    }

    #[test]
    fn workspace_history_round_trips_independently_for_the_same_original_directory() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("session.json");
        let mut daily = crate::session::Workspace::native("日常开发");
        daily.repositories = vec![temp.path().join("原项目")];
        daily.projects = Some(vec![crate::session::WorkspaceProject::existing(
            daily.repositories[0].clone(),
        )]);
        let mut feature = daily.clone();
        feature.id = crate::session::WorkspaceId::new();
        feature.custom_name = Some("功能开发".into());
        let selected = WorkspaceHistoryView::new(
            HistoryMode::FullReachable,
            HistoryFocusSet::from_iter([gitcomet_core::domain::HistoryFocus::local_branch(
                "功能/审批",
            )]),
            Some("张三".into()),
        );
        feature.projects.as_mut().unwrap()[0].history = Some(selected.clone());
        crate::session::persist_workspaces_to_path(&[daily.clone(), feature.clone()], &path)
            .unwrap();
        let spaces = crate::session::load_from_path(&path).workspaces;
        assert_eq!(spaces, vec![daily, feature]);
        assert_eq!(
            spaces[0].projects.as_ref().unwrap()[0]
                .history
                .as_ref()
                .unwrap()
                .mode(),
            HistoryMode::FirstParent
        );
        assert_eq!(
            spaces[1].projects.as_ref().unwrap()[0].history,
            Some(selected)
        );
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["workspaces"][0]["projects"][0]["history"] =
            serde_json::json!({"mode":"future-mode","focus":false});
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        let spaces = crate::session::load_from_path(&path).workspaces;
        assert_eq!(spaces.len(), 2);
        assert_eq!(spaces[0].projects.as_ref().unwrap().len(), 1);
        assert!(spaces[0].projects.as_ref().unwrap()[0].history.is_none());
    }
}
