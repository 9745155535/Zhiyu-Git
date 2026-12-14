use super::{
    MAX_RECEIPT_BYTES, ReceiptDocument, WorkspaceProjectReceipt, WorkspaceReceiptState,
    canonical_path, invalid,
};
use crate::session::{WorkspaceId, WorkspaceProject};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// Receipt identities always live in the original UUID namespace, independently
/// of the actual checkout directory or the user's current destination setting.
pub(crate) fn receipt_file(root: &Path, workspace: WorkspaceId, checkout: Uuid) -> PathBuf {
    root.join(workspace.to_string())
        .join(format!("{checkout}.project.json"))
}

/// Strict v1/legacy mapping. Never use it to infer an external copy's record.
pub(crate) fn receipt_path(root: &Path, workdir: &Path) -> io::Result<PathBuf> {
    let container = workdir
        .parent()
        .ok_or_else(|| invalid("Missing workspace directory"))?;
    if container.parent() != Some(root) {
        return Err(invalid("Checkout is outside the managed directory"));
    }
    let parse = |component: Option<&std::ffi::OsStr>| {
        let text = component
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("Invalid checkout identity"))?;
        let id = Uuid::parse_str(text).map_err(|_| invalid("Invalid checkout identity"))?;
        if id.to_string() != text {
            return Err(invalid("Checkout identity is not canonical"));
        }
        Ok(id)
    };
    let workspace = parse(container.file_name())?;
    let checkout = parse(workdir.file_name())?;
    Ok(receipt_file(
        root,
        WorkspaceId::from_u128(workspace.as_u128()),
        checkout,
    ))
}

pub(crate) fn validate_receipt(root: &Path, receipt: &WorkspaceProjectReceipt) -> io::Result<()> {
    let expected = receipt_file(root, receipt.workspace, receipt.checkout);
    if !root.is_absolute() || !receipt.project.managed || !receipt.project.source.is_absolute() {
        return Err(invalid(
            "Recovery record identity or directory does not match",
        ));
    }
    match (receipt.version, &receipt.copy_layout) {
        (1, None) if receipt_path(root, &receipt.project.workdir)? == expected => Ok(()),
        (2, Some(layout))
            if receipt.project.independent
                && receipt.project.uses_independent_copy()
                && layout.workdir(receipt.workspace, receipt.project.id, receipt.checkout)?
                    == receipt.project.workdir
                && valid_copy_location(receipt)? =>
        {
            Ok(())
        }
        _ => Err(invalid(
            "Recovery record identity or directory does not match",
        )),
    }
}

/// The reserved namespace names its real host; source provenance does not.
/// Only that exact normal Git host receives an ancestor exception.
pub(crate) fn dedicated_copy_owner(copy_root: &Path) -> io::Result<Option<PathBuf>> {
    crate::session::workspace_copy_location::validate_absolute(copy_root)?;
    if copy_root.components().any(|part| matches!(part, std::path::Component::Normal(name) if name.to_string_lossy().eq_ignore_ascii_case(".git"))) {
        return Err(invalid("Copy namespace cannot be inside Git metadata"));
    }
    let owner = reserved_git_host(copy_root)?;
    for ancestor in copy_root.ancestors() {
        validate_plain_directory(ancestor)?;
        if bare_metadata(ancestor)?
            || (git_metadata(ancestor)?
                && !owner
                    .as_deref()
                    .is_some_and(|host| host.starts_with(ancestor)))
        {
            return Err(invalid(
                "Copies inside a Git host must use its exact .zhiyu/workspaces namespace",
            ));
        }
    }
    Ok(owner)
}

fn reserved_git_host(copy_root: &Path) -> io::Result<Option<PathBuf>> {
    let Some(namespace) = copy_root.parent().filter(|parent| {
        copy_root.file_name() == Some(std::ffi::OsStr::new("workspaces"))
            && parent.file_name() == Some(std::ffi::OsStr::new(".zhiyu"))
    }) else {
        return Ok(None);
    };
    let Some(host) = namespace.parent() else {
        return Ok(None);
    };
    let git = host.join(".git");
    let metadata = match fs::symlink_metadata(&git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !bare_metadata(host)? => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    if hooks_only_git_directory(&git)? && !bare_metadata(host)? {
        return Ok(None);
    }
    if !metadata.is_dir()
        || is_linked(&metadata)
        || canonical_path(&git)? != git
        || path_exists(&git.join("commondir"))?
        || bare_metadata(host)?
    {
        return Err(invalid(
            "Copy host must be a normal independent Git working tree",
        ));
    }
    for (name, directory) in [("HEAD", false), ("config", false), ("objects", true)] {
        let path = git.join(name);
        let metadata = fs::symlink_metadata(&path)?;
        if is_linked(&metadata)
            || metadata.is_dir() != directory
            || (!directory && !metadata.is_file())
            || canonical_path(&path)? != path
        {
            return Err(invalid("Copy host Git metadata is linked or incomplete"));
        }
    }
    Ok(Some(host.to_path_buf()))
}

fn valid_copy_location(receipt: &WorkspaceProjectReceipt) -> io::Result<bool> {
    let layout = receipt.copy_layout.as_ref().unwrap();
    let owner = dedicated_copy_owner(&layout.root)?;
    for source in std::iter::once(receipt.project.source.as_path()).chain(receipt.seed.as_deref()) {
        if (layout.root.starts_with(source) || receipt.project.workdir.starts_with(source))
            && owner.as_deref() != Some(source)
        {
            return Ok(false);
        }
    }
    for ancestor in receipt.project.workdir.ancestors() {
        validate_plain_directory(ancestor)?;
        if ancestor == layout.root {
            break;
        }
    }
    Ok(true)
}

fn validate_plain_directory(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if !metadata.is_dir() || is_linked(&metadata) || canonical_path(path)? != path =>
        {
            Err(invalid(
                "Embedded copy directory is linked or resolves elsewhere",
            ))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn path_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn bare_metadata(path: &Path) -> io::Result<bool> {
    Ok(path_exists(&path.join("HEAD"))?
        && path_exists(&path.join("objects"))?
        && path_exists(&path.join("config"))?)
}
/// A pre-existing shared-hooks container is not a repository. No other partial
/// .git shape is exempted, and no entry is created, rewritten, or removed.
pub(crate) fn hooks_only_git_directory(git: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(git) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !metadata.is_dir() || is_linked(&metadata) || canonical_path(git)? != git {
        return Ok(false);
    }
    let mut entries = fs::read_dir(git)?;
    let Some(entry) = entries.next().transpose()? else {
        return Ok(false);
    };
    if entry.file_name() != std::ffi::OsStr::new("hooks") || entries.next().transpose()?.is_some() {
        return Ok(false);
    }
    let path = entry.path();
    let metadata = fs::symlink_metadata(&path)?;
    Ok(metadata.is_dir() && !is_linked(&metadata) && canonical_path(&path)? == path)
}

fn git_metadata(path: &Path) -> io::Result<bool> {
    let git = path.join(".git");
    Ok(bare_metadata(path)? || (path_exists(&git)? && !hooks_only_git_directory(&git)?))
}

fn is_linked(metadata: &fs::Metadata) -> bool {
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

fn record_ids(root: &Path, path: &Path) -> io::Result<(WorkspaceId, Uuid)> {
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".project.json"))
        .ok_or_else(|| invalid("Invalid recovery record name"))?;
    let workdir = path.with_file_name(stem);
    if receipt_path(root, &workdir)? != path {
        return Err(invalid("Unexpected recovery record location"));
    }
    let workspace = Uuid::parse_str(
        path.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .map_err(|_| invalid("Invalid workspace identity"))?;
    let checkout = Uuid::parse_str(stem).map_err(|_| invalid("Invalid checkout identity"))?;
    Ok((WorkspaceId::from_u128(workspace.as_u128()), checkout))
}

pub(crate) fn read_receipt(root: &Path, path: &Path) -> io::Result<ReceiptDocument> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > MAX_RECEIPT_BYTES
        || canonical_path(path)? != path
    {
        return Err(invalid(
            "Recovery record is linked, oversized, or outside its directory",
        ));
    }
    let (workspace, checkout) = record_ids(root, path)?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_RECEIPT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECEIPT_BYTES {
        return Err(invalid("Recovery record is oversized"));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    let legacy = value.get("version").is_none() && value.get("project").is_none();
    if !legacy
        && (value.get("replaces").is_none()
            || value
                .get("project")
                .and_then(|project| project.get("id"))
                .and_then(|id| id.as_str())
                .and_then(|id| Uuid::parse_str(id).ok())
                .is_none())
    {
        return Err(invalid(
            "Recovery record is missing its explicit project identity or replacement intent",
        ));
    }
    let receipt: WorkspaceProjectReceipt = if legacy {
        let project: WorkspaceProject = serde_json::from_value(value).map_err(io::Error::other)?;
        if project.id != checkout {
            return Err(invalid("Legacy recovery identity does not match its file"));
        }
        let mut receipt = WorkspaceProjectReceipt::new(workspace, checkout, project, None);
        receipt.state = WorkspaceReceiptState::Prepared;
        receipt
    } else {
        serde_json::from_value(value).map_err(io::Error::other)?
    };
    if receipt.workspace != workspace || receipt.checkout != checkout {
        return Err(invalid(
            "Recovery record identity or directory does not match",
        ));
    }
    validate_receipt(root, &receipt)?;
    Ok(ReceiptDocument { receipt, legacy })
}

pub(crate) fn write_receipt(root: &Path, receipt: &WorkspaceProjectReceipt) -> io::Result<()> {
    validate_receipt(root, receipt)?;
    let path = receipt_file(root, receipt.workspace, receipt.checkout);
    if canonical_path(path.parent().unwrap())? != path.parent().unwrap() {
        return Err(invalid("Recovery directory resolves elsewhere"));
    }
    gitcomet_core::fs_utils::write_private_file(
        &path,
        &serde_json::to_vec(receipt).map_err(io::Error::other)?,
    )
}

#[cfg(test)]
mod tests;
