use super::refused;
use gitcomet_core::{error::Error, services::Result};
use gix::bstr::ByteSlice as _;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub(super) fn read(path: &Path, kind: gix::hash::Kind) -> Result<gix::index::File> {
    let index = gix::index::File::at(path, kind, false, Default::default())
        .map_err(|error| refused(format!("Cannot read prepared revert index: {error}")))?;
    if index
        .entries()
        .iter()
        .any(|entry| entry.mode == gix::index::entry::Mode::DIR)
    {
        return Err(refused(
            "Expand the sparse index before reverting workspace files.",
        ));
    }
    Ok(index)
}

pub(super) fn paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut paths = paths
        .iter()
        .map(|path| {
            gitcomet_core::path_utils::validated_repo_relative_path(path).map_err(Error::from)
        })
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    paths.dedup();
    Ok(paths)
}

pub(super) fn path_bytes(path: &Path) -> Result<Vec<u8>> {
    let raw = gix::path::into_bstr(path)
        .map_err(|error| refused(format!("Cannot encode revert path: {error}")))?;
    Ok(gix::path::to_unix_separators_on_windows(raw)
        .into_owned()
        .into())
}

pub(super) fn nul_paths(paths: &[Vec<u8>]) -> Vec<u8> {
    paths
        .iter()
        .flat_map(|path| path.iter().copied().chain(std::iter::once(0)))
        .collect()
}

pub(super) fn selected_entry<'a>(
    index: &'a gix::index::File,
    path: &Path,
) -> Result<Option<&'a gix::index::Entry>> {
    use gix::index::entry::{Flags, Mode, Stage};
    let raw = path_bytes(path)?;
    if [Stage::Base, Stage::Ours, Stage::Theirs]
        .iter()
        .any(|stage| {
            index
                .entry_by_path_and_stage(raw.as_bstr(), *stage)
                .is_some()
        })
    {
        return Err(refused(
            "Resolve this file's conflicts before reverting it.",
        ));
    }
    let entry = index.entry_by_path_and_stage(raw.as_bstr(), Stage::Unconflicted);
    if entry.is_some_and(|entry| entry.mode == Mode::COMMIT || entry.mode == Mode::DIR) {
        return Err(refused("Open the nested project to revert its files."));
    }
    Ok(entry.filter(|entry| !entry.flags.contains(Flags::INTENT_TO_ADD)))
}

pub(super) fn verify_unselected(
    original: &gix::index::File,
    candidate: &gix::index::File,
    paths: &[PathBuf],
) -> Result<()> {
    let selected = paths
        .iter()
        .map(|path| path_bytes(path))
        .collect::<Result<BTreeSet<_>>>()?;
    let entries = |index: &gix::index::File| {
        index
            .entries()
            .iter()
            .filter_map(|entry| {
                let path: &[u8] = entry.path(index).as_ref();
                (!selected.contains(path)).then(|| {
                    (
                        path.to_vec(),
                        entry.mode.bits(),
                        entry.id,
                        entry.stage_raw(),
                        entry
                            .flags
                            .contains(gix::index::entry::Flags::INTENT_TO_ADD),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    if entries(original) != entries(candidate) {
        return Err(refused(
            "Revert preparation changed unselected staged content.",
        ));
    }
    Ok(())
}

pub(super) fn entry_changed(
    original: &gix::index::File,
    target: &gix::index::File,
    path: &Path,
) -> Result<bool> {
    let path = path_bytes(path)?;
    let entry = |index: &gix::index::File| {
        index
            .entry_by_path_and_stage(path.as_bstr(), gix::index::entry::Stage::Unconflicted)
            .map(|entry| {
                (
                    entry.mode.bits(),
                    entry.id,
                    entry
                        .flags
                        .contains(gix::index::entry::Flags::INTENT_TO_ADD),
                )
            })
    };
    Ok(entry(original) != entry(target))
}
