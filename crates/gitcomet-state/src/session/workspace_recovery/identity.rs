//! A private repository's preparation identity survives catalog-save failures.
use super::{
    WorkspaceProjectReceipt, canonical_path, invalid, read_receipt, receipt_file, validate_receipt,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Deserialize, Eq, PartialEq, Serialize)]
struct Identity {
    workspace: super::WorkspaceId,
    checkout: uuid::Uuid,
    project: uuid::Uuid,
    source: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workdir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy_layout: Option<super::super::WorkspaceCopyLayout>,
}

fn identity(receipt: &WorkspaceProjectReceipt) -> Identity {
    Identity {
        workspace: receipt.workspace,
        checkout: receipt.checkout,
        project: receipt.project.id,
        source: receipt.project.source.clone(),
        version: (receipt.version == 2).then_some(2),
        workdir: (receipt.version == 2).then(|| receipt.project.workdir.clone()),
        copy_layout: receipt.copy_layout.clone(),
    }
}

fn marker_path(workdir: &Path) -> io::Result<PathBuf> {
    let git = workdir.join(".git");
    let metadata = fs::symlink_metadata(&git)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() || canonical_path(&git)? != git {
        return Err(invalid(
            "Independent repository metadata resolves elsewhere",
        ));
    }
    Ok(git.join("workspace-copy.json"))
}

fn path(root: &Path, receipt: &WorkspaceProjectReceipt) -> io::Result<PathBuf> {
    validate_receipt(root, receipt)?;
    marker_path(&receipt.project.workdir)
}

fn read_identity(path: &Path) -> io::Result<Identity> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > 16 * 1024
        || canonical_path(path)? != path
    {
        return Err(invalid(
            "Independent repository identity resolves elsewhere",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(16 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 {
        return Err(invalid("Independent repository identity is oversized"));
    }
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

pub(crate) fn write_independent_identity(
    root: &Path,
    receipt: &WorkspaceProjectReceipt,
) -> io::Result<()> {
    let path = path(root, receipt)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(&serde_json::to_vec(&identity(receipt)).map_err(io::Error::other)?)?;
    file.sync_all()
}

pub(crate) fn validate_independent_identity(
    root: &Path,
    receipt: &WorkspaceProjectReceipt,
) -> io::Result<()> {
    if read_identity(&path(root, receipt)?)? != identity(receipt) {
        return Err(invalid(
            "Independent repository identity does not match its recovery record",
        ));
    }
    Ok(())
}

/// A broken receipt can still name a known v1 copy, but only its original UUID
/// directory and private v1 marker establish that identity. Never infer the
/// workdir of an external/v2 copy from its receipt's basename.
pub(crate) fn verified_v1_receipt_workdir(root: &Path, record: &Path) -> Option<PathBuf> {
    let stem = record
        .file_name()?
        .to_str()?
        .strip_suffix(".project.json")?;
    let workdir = record.with_file_name(stem);
    if super::records::receipt_path(root, &workdir).ok()?.as_path() != record
        || canonical_path(&workdir).ok()? != workdir
    {
        return None;
    }
    let marker = marker_path(&workdir).ok()?;
    // A private directory cannot redirect its common metadata or object store.
    for relative in ["commondir", "objects/info/alternates"] {
        match fs::symlink_metadata(workdir.join(".git").join(relative)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return None,
        }
    }
    let identity = read_identity(&marker).ok()?;
    if receipt_file(root, identity.workspace, identity.checkout) != record
        || !identity.source.is_absolute()
        || identity.version.is_some()
        || identity.workdir.is_some()
        || identity.copy_layout.is_some()
    {
        return None;
    }
    Some(workdir)
}

/// Foreign/unmanaged copies have no trusted provenance. An owned marker must
/// match the original AppData receipt and the actual seed, not a path prefix.
pub(crate) fn independent_source(root: &Path, seed: &Path) -> io::Result<Option<PathBuf>> {
    let marker = seed.join(".git/workspace-copy.json");
    match fs::symlink_metadata(&marker) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    marker_path(seed)?;
    let identity = read_identity(&marker)?;
    let root = canonical_path(root)?;
    let document = read_receipt(
        &root,
        &receipt_file(&root, identity.workspace, identity.checkout),
    )?;
    let receipt = document.receipt;
    if receipt.project.workdir != seed || !receipt.project.independent {
        return Err(invalid(
            "Independent source does not match its recovery record",
        ));
    }
    validate_independent_identity(&root, &receipt)?;
    Ok(Some(receipt.project.source))
}
