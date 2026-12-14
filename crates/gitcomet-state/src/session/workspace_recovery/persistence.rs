use super::super::{
    SessionUpdate, StoredSession, Workspace, default_session_file_path, load_stored,
    path_from_storage_key, path_storage_key, update_session_file, workspaces::apply_workspaces,
};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

pub(crate) fn lenient_retirements<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default())
}

pub fn workspace_checkout_retirements() -> io::Result<BTreeSet<PathBuf>> {
    default_session_file_path().map_or_else(
        || Ok(BTreeSet::new()),
        |path| workspace_checkout_retirements_from_path(&path),
    )
}

pub fn workspace_checkout_retirements_from_path(path: &Path) -> io::Result<BTreeSet<PathBuf>> {
    Ok(match load_stored(path)? {
        StoredSession::Read { file, .. } => file
            .workspace_checkout_retirements
            .into_iter()
            .map(|path| path_from_storage_key(&path))
            .filter(|path| path.is_absolute())
            .collect(),
        StoredSession::Absent => BTreeSet::new(),
        StoredSession::Unreadable { .. } => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Session recovery metadata is unreadable",
            ));
        }
    })
}

/// None means there was no session location; no receipt may be acknowledged.
pub fn persist_workspaces_with_retirements(
    workspaces: &[Workspace],
    retired: &BTreeSet<PathBuf>,
) -> io::Result<Option<BTreeSet<PathBuf>>> {
    default_session_file_path().map_or_else(
        || Ok(None),
        |path| persist_workspaces_with_retirements_to_path(workspaces, retired, &path).map(Some),
    )
}

/// Tombstones and the catalog land in one atomic session transaction. An older
/// snapshot which still contains a checkout cannot prematurely retire it.
pub fn persist_workspaces_with_retirements_to_path(
    workspaces: &[Workspace],
    retired: &BTreeSet<PathBuf>,
    path: &Path,
) -> io::Result<BTreeSet<PathBuf>> {
    let live: BTreeSet<_> = workspaces
        .iter()
        .flat_map(|workspace| &workspace.repositories)
        .collect();
    let mut effective = BTreeSet::new();
    update_session_file(path, |file| {
        effective.extend(
            file.workspace_checkout_retirements
                .iter()
                .map(|path| path_from_storage_key(path)),
        );
        effective.extend(retired.iter().cloned());
        effective.retain(|path| path.is_absolute() && !live.contains(path));
        file.workspace_checkout_retirements = effective
            .iter()
            .map(|path| path_storage_key(path))
            .collect();
        apply_workspaces(file, workspaces);
        SessionUpdate::Write
    })?;
    Ok(effective)
}
