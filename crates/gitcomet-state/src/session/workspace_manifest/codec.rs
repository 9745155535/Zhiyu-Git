use super::{
    FORMAT, FORMAT_VERSION, MAX_MANIFEST_BYTES, MAX_PROJECTS, MAX_WORKSPACES,
    WorkspaceImportCandidate, invalid, paths,
};
use crate::session::{
    Workspace, WorkspaceColor, WorkspaceContextText, WorkspaceId, WorkspaceProject,
    WorkspaceProjectUsage,
};
use gitcomet_core::services::{CancellationToken, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
struct PortableProject {
    id: Uuid,
    name: String,
    source: String,
    workdir: String,
    usage: WorkspaceProjectUsage,
}

#[derive(Deserialize, Serialize)]
struct PortableWorkspace {
    id: WorkspaceId,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<WorkspaceColor>,
    projects: Vec<PortableProject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_project_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    directory: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    contexts: Vec<WorkspaceContextText>,
}

#[derive(Serialize)]
struct PortableManifest {
    format: &'static str,
    format_version: u32,
    workspaces: Vec<PortableWorkspace>,
}

#[derive(Deserialize)]
struct ManifestEnvelope {
    format: String,
    format_version: u32,
    workspaces: Vec<serde_json::Value>,
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
        return Err(invalid(
            "A workspace or project name is empty, oversized, or contains control characters",
        ));
    }
    Ok(())
}

fn project_to_portable(project: &WorkspaceProject, base: &Path) -> Result<PortableProject> {
    check_name(&project.name)?;
    if project.id.is_nil() {
        return Err(invalid("A project identity must not be nil"));
    }
    Ok(PortableProject {
        id: project.id,
        name: project.name.clone(),
        source: paths::encode(&project.source, base)?,
        workdir: paths::encode(&project.workdir, base)?,
        usage: project.usage(),
    })
}

fn workspace_to_portable(workspace: &Workspace, base: &Path) -> Result<PortableWorkspace> {
    let name = workspace.display_name();
    check_name(&name)?;
    if workspace.id.as_uuid().is_nil() {
        return Err(invalid("A workspace identity must not be nil"));
    }
    let projects = workspace.projects.as_ref().ok_or_else(|| {
        invalid("Only native workspaces with a saved project catalog can be exported")
    })?;
    if projects.len() > MAX_PROJECTS || projects.len() != workspace.repositories.len() {
        return Err(invalid(
            "The workspace project catalog is oversized or inconsistent",
        ));
    }
    let mut identities = HashSet::new();
    let mut directories = HashSet::new();
    let mut encoded = Vec::new();
    for path in &workspace.repositories {
        let project = projects
            .iter()
            .find(|project| &project.workdir == path)
            .ok_or_else(|| invalid("A workspace repository has no saved project identity"))?;
        if !identities.insert(project.id)
            || !directories.insert(paths::key(&paths::absolute(path)?))
        {
            return Err(invalid(
                "A workspace contains a duplicate project identity or working directory",
            ));
        }
        encoded.push(project_to_portable(project, base)?);
    }
    let active_project_id = workspace.active_repository.as_ref().and_then(|path| {
        projects
            .iter()
            .find(|project| &project.workdir == path)
            .map(|project| project.id)
    });
    Ok(PortableWorkspace {
        id: workspace.id,
        name,
        contexts: workspace.contexts.clone(),
        color: workspace.color,
        projects: encoded,
        active_project_id,
        directory: workspace
            .directory
            .as_ref()
            .map(|path| paths::encode(path, base))
            .transpose()?,
    })
}

pub(super) fn encode_workspaces(workspaces: &[Workspace], base: &Path) -> Result<Vec<u8>> {
    let base = paths::absolute(base)?;
    if workspaces.len() > MAX_WORKSPACES {
        return Err(invalid("Too many workspaces in one manifest"));
    }
    let mut ids = HashSet::new();
    let mut encoded = Vec::new();
    let mut project_count = 0usize;
    for workspace in workspaces {
        if !ids.insert(workspace.id) {
            return Err(invalid(
                "A manifest contains a duplicate workspace identity",
            ));
        }
        project_count = project_count.saturating_add(workspace.repositories.len());
        if project_count > MAX_PROJECTS {
            return Err(invalid("Too many projects in one workspace manifest"));
        }
        encoded.push(workspace_to_portable(workspace, &base)?);
    }
    let bytes = serde_json::to_vec_pretty(&PortableManifest {
        format: FORMAT,
        format_version: FORMAT_VERSION,
        workspaces: encoded,
    })
    .map_err(|error| invalid(format!("Could not encode workspace manifest: {error}")))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(invalid("Workspace manifest exceeds the size limit"));
    }
    Ok(bytes)
}

fn decode_workspace(
    value: serde_json::Value,
    file: &Path,
    base: &Path,
    cancel: &CancellationToken,
    project_budget: &mut usize,
) -> Result<WorkspaceImportCandidate> {
    let portable: PortableWorkspace = serde_json::from_value(value)
        .map_err(|error| invalid(format!("Invalid workspace entry: {error}")))?;
    check_name(&portable.name)?;
    if portable.id.as_uuid().is_nil() || portable.projects.len() > MAX_PROJECTS {
        return Err(invalid(
            "A workspace has an invalid identity or too many projects",
        ));
    }
    if portable.projects.len() > *project_budget {
        *project_budget = 0;
        return Err(invalid("Workspace project inspection limit reached"));
    }
    let mut workspace = Workspace::native(portable.name);
    workspace.id = portable.id;
    workspace.color = portable.color;
    workspace.directory = portable
        .directory
        .as_deref()
        .map(|path| paths::decode(path, base))
        .transpose()?;
    workspace.restore_on_launch = false;
    workspace.contexts = portable.contexts;
    workspace.created_at = None;
    let mut ids = HashSet::new();
    let mut directories = HashSet::new();
    let mut projects = Vec::new();
    for project in portable.projects {
        cancel.check_cancelled()?;
        *project_budget -= 1;
        check_name(&project.name)?;
        let source = paths::decode(&project.source, base)?;
        let workdir = paths::decode(&project.workdir, base)?;
        if project.id.is_nil()
            || !ids.insert(project.id)
            || !directories.insert(paths::key(&workdir))
        {
            return Err(invalid(
                "A workspace contains a duplicate or invalid project identity or working directory",
            ));
        }
        let mut decoded = WorkspaceProject::existing(workdir.clone());
        decoded.id = project.id;
        decoded.name = project.name;
        decoded.source = source;
        decoded.managed = false;
        decoded.independent = project.usage == WorkspaceProjectUsage::Independent;
        decoded.usage = Some(project.usage);
        projects.push(decoded);
        workspace.repositories.push(workdir);
    }
    if let Some(active) = portable.active_project_id {
        workspace.active_repository = projects
            .iter()
            .find(|project| project.id == active)
            .map(|project| project.workdir.clone());
        if workspace.active_repository.is_none() {
            return Err(invalid("The active project is not part of its workspace"));
        }
    } else {
        workspace.active_repository = workspace.repositories.first().cloned();
    }
    workspace.projects = Some(projects);
    super::validation::inspect_with_cancel(
        &WorkspaceImportCandidate {
            workspace,
            source_file: file.to_path_buf(),
            missing_workdirs: Vec::new(),
            warnings: Vec::new(),
            blocking_errors: Vec::new(),
        },
        cancel,
    )
}

pub(super) fn decode_report(
    bytes: &[u8],
    file: &Path,
    cancel: &CancellationToken,
    project_budget: &mut usize,
) -> Result<(Vec<WorkspaceImportCandidate>, Vec<String>)> {
    cancel.check_cancelled()?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(invalid("Workspace manifest exceeds the size limit"));
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let envelope: ManifestEnvelope = serde_json::from_slice(bytes)
        .map_err(|error| invalid(format!("Invalid workspace manifest: {error}")))?;
    if envelope.format != FORMAT {
        return Err(invalid("This file is not a native workspace manifest"));
    }
    if envelope.format_version != FORMAT_VERSION {
        return Err(invalid(format!(
            "Unsupported workspace manifest version: {}",
            envelope.format_version
        )));
    }
    if envelope.workspaces.len() > MAX_WORKSPACES {
        return Err(invalid("Too many workspaces in one manifest"));
    }
    let project_count = envelope.workspaces.iter().fold(0usize, |count, value| {
        count.saturating_add(
            value
                .get("projects")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len),
        )
    });
    if project_count > MAX_PROJECTS {
        return Err(invalid("Too many projects in one workspace manifest"));
    }
    let file = paths::absolute(file)?;
    let base = file
        .parent()
        .ok_or_else(|| invalid("The manifest has no parent directory"))?;
    let mut candidates = Vec::new();
    let mut issues = Vec::new();
    for (index, value) in envelope.workspaces.into_iter().enumerate() {
        cancel.check_cancelled()?;
        match decode_workspace(value, &file, base, cancel, project_budget) {
            Ok(candidate) => candidates.push(candidate),
            Err(error) => {
                cancel.check_cancelled()?;
                issues.push(format!(
                    "{} · workspace {}: {error}",
                    file.display(),
                    index + 1
                ));
            }
        }
    }
    Ok((candidates, issues))
}

pub(super) fn decode_manifest(bytes: &[u8], file: &Path) -> Result<Vec<WorkspaceImportCandidate>> {
    let mut project_budget = MAX_PROJECTS;
    let (candidates, issues) =
        decode_report(bytes, file, &CancellationToken::new(), &mut project_budget)?;
    if let Some(issue) = issues.first() {
        return Err(invalid(issue.clone()));
    }
    let mut ids = HashSet::new();
    if candidates
        .iter()
        .any(|candidate| !ids.insert(candidate.workspace.id))
    {
        return Err(invalid(
            "A manifest contains a duplicate workspace identity",
        ));
    }
    Ok(candidates)
}
