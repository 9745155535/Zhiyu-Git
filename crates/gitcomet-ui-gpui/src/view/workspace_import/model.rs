use gitcomet_core::services::CancellationToken;
use gitcomet_state::{
    session::{
        Workspace,
        workspace_manifest::{WorkspaceImportCandidate, validate_import_candidate},
    },
    store::{AppStore, workspace_projects::WorkspaceProjectRequest},
};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// Viewing history or editing a commit draft must not revalidate every preview.
pub(super) fn catalog_key(spaces: &[Workspace]) -> u64 {
    let mut key = rustc_hash::FxHasher::default();
    for space in spaces {
        space.id.hash(&mut key);
        space.custom_name.hash(&mut key);
        space.repositories.hash(&mut key);
        space.projects.is_some().hash(&mut key);
        if let Some(projects) = &space.projects {
            for project in projects {
                project.id.hash(&mut key);
                project.source.hash(&mut key);
                project.workdir.hash(&mut key);
                project.usage().hash(&mut key);
            }
        }
    }
    key.finish()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Status {
    Ready,
    AlreadyImported,
    Blocked(String),
    Imported,
    Failed(String),
}

impl Status {
    pub(super) fn key(&self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::AlreadyImported => "already_imported",
            Self::Blocked(_) => "blocked",
            Self::Imported => "imported",
            Self::Failed(_) => "failed",
        }
    }

    pub(super) fn selectable(&self) -> bool {
        matches!(self, Self::Ready | Self::Failed(_))
    }

    pub(super) fn label(&self) -> String {
        match self {
            Self::Ready => crate::i18n::format!("Ready to import", "可导入"),
            Self::AlreadyImported => {
                crate::i18n::format!("Already imported", "已导入，无需重复添加")
            }
            Self::Imported => crate::i18n::format!("Imported", "已导入"),
            Self::Blocked(reason)
                if reason.starts_with("This workspace ID already exists")
                    || reason.starts_with("该工作空间ID已存在") =>
            {
                crate::i18n::format!(
                    "Workspace identity conflicts with the saved project grouping",
                    "工作空间身份冲突：项目分组或目录不同"
                )
            }
            Self::Blocked(reason) => super::errors::blocked_summary(reason),
            Self::Failed(reason) => {
                crate::i18n::format!("Import failed: {reason}", "导入失败：{reason}")
            }
        }
    }

    pub(super) fn diagnostic(&self) -> Option<&str> {
        match self {
            Self::Blocked(reason) | Self::Failed(reason) => Some(reason),
            _ => None,
        }
    }
}

pub(super) struct Entry {
    pub(super) candidate: WorkspaceImportCandidate,
    pub(super) selected: bool,
    pub(super) status: Status,
}

pub(super) fn availability(candidate: &WorkspaceImportCandidate, existing: &[Workspace]) -> Status {
    if let Some(saved) = existing
        .iter()
        .find(|space| space.id == candidate.workspace.id)
    {
        if !candidate.blocking_errors.is_empty() {
            Status::Blocked(candidate.blocking_errors.join("\n"))
        } else if same_reviewed_projects(&candidate.workspace, saved) {
            Status::AlreadyImported
        } else {
            Status::Blocked(crate::i18n::format!(
                "This workspace ID already exists with different project identities, directories or usage modes. The saved workspace will not be replaced.",
                "该工作空间ID已存在，但项目成员、目录或使用模式不同。不会替换已保存的工作空间，请核查清单。"
            ))
        }
    } else {
        match validate_import_candidate(candidate, existing) {
            Ok(()) => Status::Ready,
            Err(error) => Status::Blocked(error.to_string()),
        }
    }
}

/// Reads the chosen directories; it never checks out a saved branch or adopts
/// the imported directories as application-owned files.
pub(super) fn inspect_candidate(
    candidate: WorkspaceImportCandidate,
    store: &AppStore,
    cancellation: &CancellationToken,
) -> Result<WorkspaceImportCandidate, String> {
    let mut inspected =
        gitcomet_state::session::workspace_manifest::refresh_candidate(&candidate, cancellation)
            .map_err(|error| error.to_string())?;
    if !same_reviewed_projects(&candidate.workspace, &inspected.workspace) {
        return Err(crate::i18n::format!(
            "A project directory changed after the preview. Scan again before importing.",
            "预览后有项目目录发生变化，请重新扫描再导入。"
        ));
    }
    if !inspected.blocking_errors.is_empty() {
        return Ok(inspected);
    }
    let candidate = &mut inspected;
    if let Some(projects) = &mut candidate.workspace.projects {
        for project in projects {
            cancellation
                .check_cancelled()
                .map_err(|error| error.to_string())?;
            project.managed = false;
            project.branch = None;
            project.head = None;
            if candidate.missing_workdirs.contains(&project.workdir) {
                continue;
            }
            let request = WorkspaceProjectRequest {
                source: project.workdir.clone(),
                name: project.name.clone(),
                branch: None,
                create_branch: false,
            };
            match store.prepare_original_workspace_project(&request, cancellation) {
                Ok(actual) if actual.workdir == project.workdir => {
                    project.branch = actual.branch;
                    project.head = actual.head;
                }
                Ok(_) => {
                    return Err(crate::i18n::format!(
                        "The working directory of '{}' changed. Scan again.",
                        "“{}”的实际工作目录已变化，请重新扫描。",
                        project.name
                    ));
                }
                Err(error) => {
                    cancellation
                        .check_cancelled()
                        .map_err(|error| error.to_string())?;
                    candidate.warnings.push(crate::i18n::format!(
                        "Could not read '{}': {error}. The project will remain available for repair.",
                        "无法读取“{}”：{error}。导入后可修复该项目。", project.name
                    ));
                }
            }
        }
    }
    candidate.workspace.restore_on_launch = false;
    Ok(inspected)
}

fn same_reviewed_projects(reviewed: &Workspace, current: &Workspace) -> bool {
    reviewed.id == current.id
        && match (&reviewed.projects, &current.projects) {
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .map(|project| project.id)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == a.len()
                    && a.iter().all(|a| {
                        b.iter().find(|b| a.id == b.id).is_some_and(|b| {
                            a.source == b.source && a.workdir == b.workdir && a.usage() == b.usage()
                        })
                    })
            }
            _ => false,
        }
}

pub(super) fn exclusive_window_conflict(workspace: &Workspace, app: &gpui::App) -> Option<PathBuf> {
    workspace.projects.as_ref()?.iter().find_map(|project| {
        (project.uses_independent_copy()
            && crate::app::checkout_reserved_by_other_window(app, workspace.id, &project.workdir))
        .then(|| project.workdir.clone())
    })
}
