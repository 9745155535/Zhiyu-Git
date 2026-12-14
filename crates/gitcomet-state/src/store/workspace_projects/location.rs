//! Destination admission is shared by legacy and readable copy layouts.
use super::refused;
use crate::session::workspace_recovery::{
    canonical_path, dedicated_copy_owner, hooks_only_git_directory,
};
use crate::session::{WorkspaceCopyLayout, WorkspaceCopyLocation, WorkspaceId, WorkspaceProject};
use gitcomet_core::{path_utils::canonicalize_or_original, services::Result};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) struct CopyDirectories {
    pub receipt_root: PathBuf,
    pub destination: PathBuf,
    pub layout: Option<WorkspaceCopyLayout>,
    pub checkout: uuid::Uuid,
}

pub(super) fn prepare_directories(
    receipt_root: &Path,
    location: Option<&WorkspaceCopyLocation>,
    workspace: WorkspaceId,
    project: &WorkspaceProject,
    repo: &dyn gitcomet_core::services::GitRepository,
) -> Result<CopyDirectories> {
    let seed = canonicalize_or_original(repo.spec().workdir.clone());
    let common = repo
        .common_dir()
        .ok_or_else(|| refused("Source repository identity is unavailable"))?;
    let forbidden = [
        seed.clone(),
        canonicalize_or_original(common),
        project.source.clone(),
    ];
    let receipt_root = checked_root(receipt_root, &forbidden, None)?;
    let owner = location
        .map(|location| dedicated_copy_owner(&location.root))
        .transpose()?
        .flatten();
    let copy_root = location
        .map(|location| checked_root(&location.root, &forbidden, owner.as_deref()))
        .transpose()?;
    let checkout = uuid::Uuid::new_v4();
    let layout = location.zip(copy_root.as_ref()).map(|(location, root)| {
        WorkspaceCopyLayout::new(
            &WorkspaceCopyLocation {
                root: root.clone(),
                workspace_name: location.workspace_name.clone(),
            },
            &project.name,
        )
    });
    let destination = crate::session::workspace_copy_destination(
        &receipt_root,
        layout.as_ref(),
        workspace,
        project.id,
        checkout,
    )?;
    if overlaps_forbidden(&destination, &forbidden, owner.as_deref()) {
        return Err(refused(
            "Independent workspace directories must be outside source repositories and Git metadata",
        ));
    }
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(refused("Workspace destination already exists")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    // Validate all roots before creating either namespace. Each component is
    // checked again while descending; a linked/moved parent is never accepted.
    create_directory(&receipt_root, None)?;
    create_directory(&receipt_root.join(workspace.to_string()), None)?;
    create_directory(destination.parent().unwrap(), owner.as_deref())?;
    Ok(CopyDirectories {
        receipt_root,
        destination,
        layout,
        checkout,
    })
}

fn overlaps_forbidden(path: &Path, forbidden: &[PathBuf], owner: Option<&Path>) -> bool {
    forbidden
        .iter()
        .any(|forbidden| path.starts_with(forbidden) && Some(forbidden.as_path()) != owner)
}

fn checked_root(path: &Path, forbidden: &[PathBuf], owner: Option<&Path>) -> Result<PathBuf> {
    crate::session::workspace_copy_location::validate_absolute(path)?;
    if path.components().any(|part| matches!(part, std::path::Component::Normal(name) if name.to_string_lossy().eq_ignore_ascii_case(".git"))) {
        return Err(refused("Workspace directories cannot be inside Git metadata"));
    }
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) => {
                if !metadata.is_dir() || linked(&metadata) {
                    return Err(refused(
                        "Workspace copy root contains a linked or non-directory component",
                    ));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        }
        if has_git_metadata(ancestor)? && !owner.is_some_and(|host| host.starts_with(ancestor)) {
            return Err(refused(
                "Workspace copy roots cannot be inside another Git repository",
            ));
        }
    }
    let mut ancestor = path;
    let mut suffix = Vec::new();
    let root = loop {
        match canonical_path(ancestor) {
            Ok(root) => break root,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                suffix.push(
                    ancestor
                        .file_name()
                        .ok_or_else(|| refused("Workspace copy root is unavailable"))?
                        .to_owned(),
                );
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| refused("Workspace copy root is unavailable"))?;
            }
            Err(error) => return Err(error.into()),
        }
    };
    let root = suffix
        .into_iter()
        .rev()
        .fold(root, |path, name| path.join(name));
    if overlaps_forbidden(&root, forbidden, owner) {
        return Err(refused(
            "Independent workspace directories must be outside source repositories and Git metadata",
        ));
    }
    Ok(root)
}

fn create_directory(path: &Path, owner: Option<&Path>) -> Result<()> {
    let mut missing = Vec::new();
    let mut ancestor = path;
    while !ancestor.try_exists()? {
        missing.push(ancestor);
        ancestor = ancestor
            .parent()
            .ok_or_else(|| refused("Workspace copy root is unavailable"))?;
    }
    check_directory(ancestor, owner)?;
    for path in missing.into_iter().rev() {
        match fs::create_dir(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        check_directory(path, owner)?;
    }
    check_directory(path, owner)
}

fn check_directory(path: &Path, owner: Option<&Path>) -> Result<()> {
    if let Some(owner) = owner
        && dedicated_copy_owner(&owner.join(".zhiyu/workspaces"))?.as_deref() != Some(owner)
    {
        return Err(refused(
            "Embedded copy owner changed while preparing directories",
        ));
    }

    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || linked(&metadata) || canonical_path(path)? != path {
        return Err(refused(
            "Workspace destination resolves outside its selected directory",
        ));
    }
    if Some(path) != owner && has_git_metadata(path)? {
        return Err(refused(
            "Workspace copy roots cannot be inside another Git repository",
        ));
    }
    Ok(())
}

fn has_git_metadata(path: &Path) -> io::Result<bool> {
    fn exists(path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
    // Bare repositories and private Git metadata have no nested .git entry.
    Ok(
        (exists(&path.join(".git"))? && !hooks_only_git_directory(&path.join(".git"))?)
            || (exists(&path.join("HEAD"))?
                && exists(&path.join("objects"))?
                && exists(&path.join("config"))?),
    )
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}
