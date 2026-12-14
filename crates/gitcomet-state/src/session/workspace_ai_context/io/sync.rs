//! Automatic exports preserve other workspace identities already in the index.
use super::{export, preview};
use crate::session::{
    Workspace,
    workspace_ai_context::{AiWorkspaceMapping, EntryKind},
};
use gitcomet_core::{filesystem::Filesystem, services::CancellationToken};
use std::{collections::HashSet, fs, path::PathBuf, sync::Mutex};

pub fn synchronize(
    entry: PathBuf,
    kind: EntryKind,
    mut spaces: Vec<Workspace>,
    filesystem: &Mutex<Filesystem>,
    token: &CancellationToken,
) -> Result<(), String> {
    let canonical = fs::canonicalize(&entry).map_err(|error| error.to_string())?;
    // Apply the same resolution before selection that preview uses afterwards.
    // Windows may otherwise compare D:\ paths to canonical \\?\D:\ paths.
    for space in &mut spaces {
        if let Some(path) = &mut space.directory {
            *path = fs::canonicalize(&*path).unwrap_or_else(|_| path.clone());
        }
        for project in space.projects.iter_mut().flatten() {
            project.source =
                fs::canonicalize(&project.source).unwrap_or_else(|_| project.source.clone());
            project.workdir =
                fs::canonicalize(&project.workdir).unwrap_or_else(|_| project.workdir.clone());
        }
    }
    let selected = spaces
        .iter()
        .filter(|space| {
            (kind == EntryKind::ParentDirectory && space.directory.as_ref() == Some(&canonical))
                || space.projects.as_ref().is_some_and(|projects| {
                    projects.iter().any(|project| match kind {
                        EntryKind::SingleProject => {
                            project.source == canonical || project.workdir == canonical
                        }
                        EntryKind::ParentDirectory => {
                            project.source.starts_with(&canonical)
                                || project.workdir.starts_with(&canonical)
                                || space.directory.as_ref() == Some(&canonical)
                        }
                    })
                })
        })
        .map(|space| space.id)
        .collect();
    let mut preview = preview(entry, kind, selected, spaces, token)?;
    if let Some(bytes) = &preview.index_before.bytes {
        let old: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let old_entry: PathBuf = serde_json::from_value(
            old.get("entry")
                .cloned()
                .ok_or("已有 AI 索引缺少入口，未覆盖。")?,
        )
        .map_err(|_| "已有 AI 索引入口无法识别，未覆盖。")?;
        if old_entry != preview.entry {
            return Err("已有 AI 索引属于其他入口，未覆盖。".into());
        }
        let old_spaces: Vec<AiWorkspaceMapping> = serde_json::from_value(
            old.get("workspaces")
                .cloned()
                .ok_or("已有 AI 索引缺少空间清单，未覆盖。")?,
        )
        .map_err(|_| "已有 AI 索引空间清单损坏，未覆盖。")?;
        let mut old_ids = HashSet::new();
        for space in old_spaces {
            let mut project_ids = HashSet::new();
            if !old_ids.insert(space.id)
                || space.projects.iter().any(|project| {
                    !project_ids.insert(project.id)
                        || !project.source.is_absolute()
                        || !project.workdir.is_absolute()
                })
            {
                return Err("已有 AI 索引含重复身份或无效路径，未覆盖。".into());
            }
            if let Some(current) = preview
                .bundle
                .index
                .workspaces
                .iter_mut()
                .find(|current| current.id == space.id)
            {
                if current.partial {
                    for project in space.projects {
                        if !current.projects.iter().any(|known| known.id == project.id) {
                            current.projects.push(project);
                        }
                    }
                    current.total_project_count = current
                        .total_project_count
                        .max(space.total_project_count)
                        .max(current.projects.len());
                    current.omitted_project_count =
                        current.total_project_count - current.projects.len();
                }
            } else {
                preview.bundle.index.workspaces.push(space);
            }
        }
        preview.bundle.index.target_selection_required = preview.bundle.index.workspaces.len() != 1;
        preview.bundle.index.partial = preview
            .bundle
            .index
            .workspaces
            .iter()
            .any(|space| space.partial);
        preview.bundle.json =
            serde_json::to_vec_pretty(&preview.bundle.index).map_err(|error| error.to_string())?;
    }
    let result = export(&preview, filesystem, token);
    match result.error {
        None => Ok(()),
        Some(error) if result.written.is_empty() => Err(error),
        Some(error) => Err(format!(
            "部分 AI 文件已写入：{}；{error}",
            result
                .written
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("、")
        )),
    }
}
