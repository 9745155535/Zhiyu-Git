//! An explicit IDEA import can rename an existing catalog entry without Git work.
use super::{DiscoveredProject, WorkspaceManagerView, tr};
use gitcomet_state::session::{Workspace, WorkspaceId, WorkspaceProject};

#[derive(Clone)]
pub(super) struct NameImport {
    pub(super) workspace: WorkspaceId,
    pub(super) expected: WorkspaceProject,
}

pub(super) fn existing_name_import(
    workspace: Option<&Workspace>,
    project: &DiscoveredProject,
    explicit: bool,
) -> Result<Option<NameImport>, ()> {
    if !explicit {
        return Ok(None);
    }
    let Some(workspace) = workspace else {
        return Ok(None);
    };
    let projects = workspace.projects.as_deref().unwrap_or_default();
    let exact = projects
        .iter()
        .find(|saved| saved.workdir == project.directory);
    let target = if let Some(exact) = exact {
        Some(exact)
    } else {
        let mut matches = projects
            .iter()
            .filter(|saved| saved.source == project.directory);
        let target = matches.next();
        if matches.next().is_some() {
            return Err(());
        }
        target
    };
    Ok(target.map(|expected| NameImport {
        workspace: workspace.id,
        expected: expected.clone(),
    }))
}

impl WorkspaceManagerView {
    pub(super) fn apply_imported_names(
        &mut self,
        workspace: WorkspaceId,
        names: Vec<(NameImport, DiscoveredProject)>,
        cx: &mut gpui::Context<Self>,
    ) {
        let mut changed = false;
        for (import, project) in names {
            if import.workspace != workspace
                || !crate::workspaces::rename_workspace_project_from_import(
                    cx,
                    workspace,
                    &import.expected,
                    &project.name,
                )
            {
                self.messages.push(format!("{}: {}", project.name, tr("The project changed after the preview. Import it again to review its current name.")));
                continue;
            }
            changed = true;
            self.messages
                .push(format!("{}: {}", tr("Updated project name"), project.name));
            self.candidates
                .retain(|row| row.project.directory != project.directory);
        }
        if changed {
            let _ = self.root.update(cx, |root, cx| {
                if root.workspace_id == Some(workspace) {
                    root.workspace_changed(cx);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests;
