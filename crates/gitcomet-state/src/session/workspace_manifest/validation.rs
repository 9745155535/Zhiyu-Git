use super::{WorkspaceImportCandidate, invalid, paths};
use crate::session::{Workspace, WorkspaceProjectUsage};
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
};

pub(super) fn inspect_with_cancel(
    candidate: &WorkspaceImportCandidate,
    cancel: &CancellationToken,
) -> Result<WorkspaceImportCandidate> {
    let mut inspected = candidate.clone();
    inspected.missing_workdirs.clear();
    inspected.warnings.clear();
    inspected.blocking_errors.clear();
    let projects = inspected
        .workspace
        .projects
        .as_mut()
        .ok_or_else(|| invalid("The imported workspace has no project catalog"))?;
    for project in projects {
        cancel.check_cancelled()?;
        project.source = paths::absolute(&project.source)?;
        project.workdir = paths::absolute(&project.workdir)?;
        project.managed = false;
        match fs::metadata(&project.workdir) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                inspected.missing_workdirs.push(project.workdir.clone());
                inspected.warnings.push(format!(
                    "{}: working directory is not a directory: {}",
                    project.name,
                    project.workdir.display()
                ));
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                inspected.missing_workdirs.push(project.workdir.clone());
                inspected.warnings.push(format!(
                    "{}: working directory is missing: {}",
                    project.name,
                    project.workdir.display()
                ));
                continue;
            }
            Err(error) => {
                inspected.warnings.push(format!(
                    "{}: working directory could not be read: {error}",
                    project.name
                ));
                inspected.blocking_errors.push(format!(
                    "Cannot verify working directory identity: {}",
                    project.workdir.display()
                ));
                continue;
            }
        }
        cancel.check_cancelled()?;
        let marker = project.workdir.join(".git");
        match fs::symlink_metadata(&marker) {
            Ok(metadata)
                if project.usage() == WorkspaceProjectUsage::Independent
                    && (!metadata.is_dir()
                        || paths::is_link(&metadata)
                        || marker.join("commondir").exists()) =>
            {
                inspected.blocking_errors.push(format!(
                    "{}: independent usage requires private Git metadata; linked worktrees share local refs: {}",
                    project.name, project.workdir.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                inspected.warnings.push(format!(
                    "{}: Git metadata is missing; repair this project before opening it: {}",
                    project.name,
                    project.workdir.display()
                ))
            }
            Err(error) => inspected.blocking_errors.push(format!(
                "{}: Git metadata could not be inspected: {error}",
                project.name
            )),
        }
        if project.source != project.workdir && !project.source.is_dir() {
            inspected.warnings.push(format!(
                "{}: source directory is unavailable: {}",
                project.name,
                project.source.display()
            ));
        }
    }
    inspected.workspace.repositories = inspected
        .workspace
        .projects
        .as_ref()
        .unwrap()
        .iter()
        .map(|project| project.workdir.clone())
        .collect();
    if let Some(active) = &inspected.workspace.active_repository {
        let active = paths::absolute(active)?;
        inspected.workspace.active_repository = inspected
            .workspace
            .repositories
            .contains(&active)
            .then_some(active);
    }
    inspected.warnings.sort();
    inspected.warnings.dedup();
    inspected.blocking_errors.sort();
    inspected.blocking_errors.dedup();
    Ok(inspected)
}

/// Admission is memory-only. Directory facts are captured by the worker above.
pub(super) fn validate_import_candidate(
    candidate: &WorkspaceImportCandidate,
    existing: &[Workspace],
) -> Result<()> {
    if let Some(error) = candidate.blocking_errors.first() {
        return Err(invalid(error.clone()));
    }
    let workspace = &candidate.workspace;
    if workspace.id.as_uuid().is_nil() {
        return Err(invalid("A workspace identity must not be nil"));
    }
    if existing.iter().any(|old| old.id == workspace.id) {
        return Err(invalid(format!(
            "Workspace is already imported: {} ({})",
            workspace.display_name(),
            workspace.id
        )));
    }
    let projects = workspace
        .projects
        .as_ref()
        .ok_or_else(|| invalid("The imported workspace has no project catalog"))?;
    let mut ids = HashSet::new();
    let mut directories = HashSet::new();
    let mut occupied: HashMap<PathBuf, (bool, String)> = HashMap::new();
    for old in existing {
        for path in &old.repositories {
            let independent = old
                .projects
                .as_ref()
                .and_then(|projects| projects.iter().find(|project| &project.workdir == path))
                .is_some_and(|project| project.usage() == WorkspaceProjectUsage::Independent);
            let entry = occupied
                .entry(paths::key(path))
                .or_insert_with(|| (false, old.display_name()));
            entry.0 |= independent;
        }
    }
    for project in projects {
        if project.managed || project.usage.is_none() {
            return Err(invalid(
                "Imported projects require explicit usage and must not acquire managed-directory ownership",
            ));
        }
        if !project.workdir.is_absolute() || !project.source.is_absolute() {
            return Err(invalid(
                "Imported project paths must be resolved before registration",
            ));
        }
        let key = paths::key(&project.workdir);
        if project.id.is_nil() || !ids.insert(project.id) || !directories.insert(key.clone()) {
            return Err(invalid(
                "A workspace contains a duplicate project identity or working directory",
            ));
        }
        if let Some((other_independent, name)) = occupied.get(&key)
            && (*other_independent || project.usage() == WorkspaceProjectUsage::Independent)
        {
            return Err(invalid(format!(
                "Independent working directory is already used by workspace '{name}': {}",
                project.workdir.display()
            )));
        }
    }
    let members: HashSet<_> = workspace
        .repositories
        .iter()
        .map(|path| paths::key(path))
        .collect();
    if workspace.repositories.len() != projects.len()
        || members.len() != workspace.repositories.len()
        || members != directories
        || workspace
            .active_repository
            .as_ref()
            .is_some_and(|path| !members.contains(&paths::key(path)))
    {
        return Err(invalid(
            "Imported workspace membership does not match its project catalog",
        ));
    }
    Ok(())
}
