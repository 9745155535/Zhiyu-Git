//! A workspace's project catalog is independent of its currently open tabs.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceProjectUsage {
    Original,
    Independent,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct WorkspaceProject {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default, deserialize_with = "super::lenient")]
    pub name: String,
    pub source: PathBuf,
    pub workdir: PathBuf,
    #[serde(default, deserialize_with = "super::lenient")]
    pub branch: Option<String>,
    #[serde(default, deserialize_with = "super::lenient")]
    pub head: Option<String>,
    #[serde(default, deserialize_with = "super::lenient")]
    pub managed: bool,
    /// False for legacy adopted directories and linked worktrees.
    #[serde(default)]
    pub independent: bool,
    /// Explicit user intent wins over the legacy storage flag. Missing values
    /// keep existing private copies private and existing directories usable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<WorkspaceProjectUsage>,
    #[serde(
        default,
        deserialize_with = "super::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub history: Option<super::WorkspaceHistoryView>,
}

impl WorkspaceProject {
    pub fn existing(workdir: PathBuf) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: default_name(&workdir),
            source: workdir.clone(),
            workdir,
            branch: None,
            head: None,
            managed: false,
            independent: false,
            usage: None,
            history: Some(super::WorkspaceHistoryView::default()),
        }
    }

    pub fn usage(&self) -> WorkspaceProjectUsage {
        self.usage.unwrap_or(if self.independent {
            WorkspaceProjectUsage::Independent
        } else {
            WorkspaceProjectUsage::Original
        })
    }

    pub fn uses_independent_copy(&self) -> bool {
        self.usage() == WorkspaceProjectUsage::Independent
    }
}

impl super::Workspace {
    /// Resolve saved aliases once during startup, before checkout ownership is
    /// checked. Rendering and routine workspace reads never resolve paths.
    pub fn resolve_checkout_paths(&mut self) -> bool {
        let before = self.clone();
        let resolved: std::collections::HashMap<_, _> = self
            .repositories
            .iter()
            .map(|path| {
                (
                    path.clone(),
                    gitcomet_core::path_utils::canonicalize_or_original(path.clone()),
                )
            })
            .collect();
        let resolve = |path: &PathBuf| resolved.get(path).cloned().unwrap_or_else(|| path.clone());
        let mut seen = std::collections::HashSet::new();
        self.repositories = self
            .repositories
            .iter()
            .map(resolve)
            .filter(|path| seen.insert(path.clone()))
            .collect();
        self.active_repository = self.active_repository.as_ref().map(resolve);
        for path in &mut self.changes_ui.collapsed_repositories {
            *path = resolve(path);
        }
        for (path, _) in &mut self.changes_ui.collapsed_folders {
            *path = resolve(path);
        }
        self.changes_ui = self.changes_ui.retained_for(&self.repositories);
        if let Some(projects) = &mut self.projects {
            for project in projects.iter_mut() {
                project.workdir = resolve(&project.workdir);
                project.source =
                    gitcomet_core::path_utils::canonicalize_or_original(project.source.clone());
            }
            *projects = retained_projects(projects, &self.repositories);
        }
        *self != before
    }
}

fn default_name(workdir: &Path) -> String {
    workdir
        .file_name()
        .unwrap_or(workdir.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub fn managed_workspaces_root() -> Option<PathBuf> {
    Some(
        super::default_session_file_path()?
            .parent()?
            .join("workspaces"),
    )
}

/// Repair one malformed entry without losing the membership saved separately.
pub(super) fn retained_projects(
    projects: &[WorkspaceProject],
    repositories: &[PathBuf],
) -> Vec<WorkspaceProject> {
    let mut ids = std::collections::HashSet::new();
    repositories
        .iter()
        .map(|workdir| {
            let mut project = projects
                .iter()
                .find(|project| &project.workdir == workdir)
                .cloned()
                .unwrap_or_else(|| WorkspaceProject::existing(workdir.clone()));
            if !ids.insert(project.id) {
                project.id = Uuid::new_v4();
                ids.insert(project.id);
            }
            if project.name.trim().is_empty() {
                project.name = default_name(workdir);
            }
            if project.source.as_os_str().is_empty() {
                project.source = workdir.clone();
            }
            project
        })
        .collect()
}

pub(super) fn lenient_project_catalog<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<WorkspaceProject>>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_array().map(|rows| {
        rows.iter()
            .filter_map(|row| serde_json::from_value(row.clone()).ok())
            .collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Workspace, load_from_path, persist_workspaces_to_path};

    #[test]
    fn a_copy_root_alone_keeps_an_empty_legacy_workspace_customized() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.json");
        let mut workspace = Workspace::new(vec![]);
        workspace.copy_root = Some(temp.path().join("副本根"));
        assert!(workspace.is_customized());
        persist_workspaces_to_path(&[workspace.clone()], &file).unwrap();
        let restored = load_from_path(&file).workspaces;
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].copy_root, workspace.copy_root);
        assert_eq!(restored[0].projects, None);
        assert!(!workspace.copy_root.unwrap().exists());
    }

    #[test]
    fn copy_root_round_trips_leniently_and_changing_it_does_not_rewrite_workdirs() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.json");
        let mut workspace = Workspace::native("开发 中文");
        let project = WorkspaceProject::existing(temp.path().join("已有目录"));
        workspace.repositories.push(project.workdir.clone());
        workspace.projects = Some(vec![project.clone()]);
        workspace.copy_root = Some(temp.path().join("新副本 根"));
        persist_workspaces_to_path(&[workspace.clone()], &file).unwrap();
        let mut restored = load_from_path(&file).workspaces.remove(0);
        assert_eq!(restored.copy_root, workspace.copy_root);
        restored.custom_name = Some("新空间名".into());
        restored.copy_root = Some(temp.path().join("再换一个根"));
        persist_workspaces_to_path(&[restored.clone()], &file).unwrap();
        let saved = load_from_path(&file).workspaces.remove(0);
        assert_eq!(saved.copy_root, restored.copy_root);
        assert_eq!(
            saved.projects.as_deref(),
            Some(std::slice::from_ref(&project))
        );
        assert!(!restored.copy_root.as_ref().unwrap().exists());
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["workspaces"][0]["copy_root"] = false.into();
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let saved = load_from_path(&file).workspaces.remove(0);
        assert_eq!(saved.copy_root, None);
        assert_eq!(
            saved.projects.as_deref(),
            Some(std::slice::from_ref(&project))
        );
        persist_workspaces_to_path(&[saved], &file).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert!(json["workspaces"][0].get("copy_root").is_none());
    }

    #[test]
    fn usage_modes_round_trip_and_legacy_copies_keep_their_intent() {
        let mut project = WorkspaceProject::existing("中文/原目录".into());
        assert_eq!(project.usage(), WorkspaceProjectUsage::Original);
        project.independent = true;
        assert_eq!(project.usage(), WorkspaceProjectUsage::Independent);
        project.usage = Some(WorkspaceProjectUsage::Original);
        let restored: WorkspaceProject =
            serde_json::from_slice(&serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(restored, project);
        assert_eq!(restored.usage(), WorkspaceProjectUsage::Original);
        project.usage = Some(WorkspaceProjectUsage::Independent);
        let restored: WorkspaceProject =
            serde_json::from_slice(&serde_json::to_vec(&project).unwrap()).unwrap();
        assert!(restored.uses_independent_copy());
    }

    #[test]
    fn startup_resolves_directory_aliases_without_losing_project_names_or_drafts() {
        let temp = tempfile::tempdir().unwrap();
        let actual = temp.path().join("真实 中文项目");
        let alias = temp.path().join("IDEA 映射目录");
        std::fs::create_dir(&actual).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&actual, &alias).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&alias)
                .arg(&actual)
                .output()
                .unwrap()
                .status
                .success()
        );
        let actual = gitcomet_core::path_utils::canonicalize_or_original(actual);
        let mut workspace = Workspace::new(vec![alias.clone(), actual.clone()]);
        let mut project = WorkspaceProject::existing(alias.clone());
        project.name = "IDEA 映射后端".to_owned();
        let id = project.id;
        workspace.projects = Some(vec![project, WorkspaceProject::existing(actual.clone())]);
        workspace.changes_ui.draft = "中文草稿 🧪".to_owned();
        workspace.changes_ui.collapsed_repositories = vec![alias.clone()];
        workspace.changes_ui.collapsed_folders = vec![(alias, "src/文档".into())];
        assert!(workspace.resolve_checkout_paths());
        assert_eq!(workspace.repositories, vec![actual.clone()]);
        assert_eq!(workspace.active_repository, Some(actual.clone()));
        let projects = workspace.projects.as_ref().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].id, id);
        assert_eq!(projects[0].name, "IDEA 映射后端");
        assert_eq!(projects[0].source, actual);
        assert_eq!(workspace.changes_ui.draft, "中文草稿 🧪");
        assert_eq!(
            workspace.changes_ui.collapsed_repositories,
            vec![actual.clone()]
        );
        assert_eq!(
            workspace.changes_ui.collapsed_folders,
            vec![(actual, "src/文档".into())]
        );
        assert!(!workspace.resolve_checkout_paths());
    }

    #[test]
    fn native_empty_workspaces_and_independent_chinese_branch_combinations_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.json");
        let source = temp.path().join("原始 项目");
        let mut first = Workspace::native("日常开发");
        let mut project = WorkspaceProject::existing(temp.path().join("空间一/后端"));
        project.source = source.clone();
        project.name = "后端服务".into();
        project.branch = Some("dev".into());
        project.managed = true;
        first.repositories = vec![project.workdir.clone()];
        first.projects = Some(vec![project.clone()]);
        let mut second = Workspace::native("功能开发");
        let mut other = project.clone();
        other.id = Uuid::new_v4();
        other.workdir = temp.path().join("空间二/后端");
        other.branch = Some("feature/审批".into());
        second.repositories = vec![other.workdir.clone()];
        second.projects = Some(vec![other.clone()]);
        let empty = Workspace::native("稍后添加项目");
        persist_workspaces_to_path(&[first, second, empty], &file).unwrap();
        let restored = load_from_path(&file).workspaces;
        assert_eq!(restored.len(), 3);
        assert_eq!(
            restored[0].projects.as_deref(),
            Some(std::slice::from_ref(&project))
        );
        assert_eq!(
            restored[1].projects.as_deref(),
            Some(std::slice::from_ref(&other))
        );
        assert_eq!(restored[2].projects, Some(vec![]));
        assert!(restored[2].repositories.is_empty());
    }

    #[test]
    fn a_broken_project_entry_preserves_other_aliases_branches_and_membership() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("session.json");
        let mut workspace = Workspace::native("中文空间");
        let a = temp.path().join("actual-a");
        let b = temp.path().join("actual-b");
        let mut project = WorkspaceProject::existing(a.clone());
        project.name = "IDEA 映射名".into();
        project.branch = Some("功能/中文".into());
        workspace.repositories = vec![a.clone(), b.clone()];
        workspace.projects = Some(vec![project.clone()]);
        persist_workspaces_to_path(&[workspace], &file).unwrap();
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        json["workspaces"][0]["projects"][1] = serde_json::json!({"name":"broken","workdir":false});
        std::fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        let restored = load_from_path(&file).workspaces;
        assert_eq!(restored[0].repositories, vec![a, b.clone()]);
        let projects = restored[0].projects.as_ref().unwrap();
        assert_eq!(projects.len(), 2);
        assert_eq!(projects[0], project);
        assert_eq!(projects[1].workdir, b);
        assert_eq!(projects[1].name, "actual-b");
    }
}
