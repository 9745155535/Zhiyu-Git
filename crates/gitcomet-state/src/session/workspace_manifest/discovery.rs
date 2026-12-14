use super::{
    MAX_MANIFEST_BYTES, MAX_PROJECTS, WORKSPACE_MANIFEST_FILE, WorkspaceImportCandidate,
    WorkspaceManifestLimits, WorkspaceManifestScan, codec, invalid, paths,
};
use crate::session::WorkspaceId;
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Read,
    path::Path,
};

fn skipped(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git"
            | ".idea"
            | ".vscode"
            | ".vs"
            | "node_modules"
            | "target"
            | "dist"
            | ".cache"
            | ".venv"
            | "venv"
    )
}

fn manifest_name(directory: &Path, name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name.eq_ignore_ascii_case(WORKSPACE_MANIFEST_FILE)
        || name
            .to_ascii_lowercase()
            .ends_with(".zhiyu-workspaces.json")
        || (directory
            .file_name()
            .and_then(|part| part.to_str())
            .is_some_and(|part| part.eq_ignore_ascii_case(".zhiyu"))
            && (name.eq_ignore_ascii_case("workspaces.json")
                || name.eq_ignore_ascii_case("workspace.json")))
}

fn issue(scan: &mut WorkspaceManifestScan, text: String) {
    if scan.issues.len() < 256 {
        scan.issues.push(text);
    } else {
        scan.incomplete = true;
    }
}

fn append_candidate(
    scan: &mut WorkspaceManifestScan,
    seen: &mut HashMap<WorkspaceId, usize>,
    mut candidate: WorkspaceImportCandidate,
) {
    if let Some(&index) = seen.get(&candidate.workspace.id) {
        let previous = &mut scan.candidates[index];
        if previous.workspace == candidate.workspace {
            return;
        }
        let reason = format!(
            "Conflicting manifests use the same workspace identity {}: {} / {}",
            candidate.workspace.id,
            previous.source_file.display(),
            candidate.source_file.display()
        );
        previous.blocking_errors.push(reason.clone());
        candidate.blocking_errors.push(reason.clone());
        issue(scan, reason);
    } else {
        seen.insert(candidate.workspace.id, scan.candidates.len());
    }
    scan.candidates.push(candidate);
}

fn read_manifest(file: &Path, bytes: u64) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(file)?;
    if !metadata.is_file() || paths::is_link(&metadata) {
        return Err(invalid(
            "A workspace manifest must be a regular, unlinked file",
        ));
    }
    if metadata.len() > bytes {
        return Err(invalid("Workspace manifest exceeds the size limit"));
    }
    let mut contents = Vec::new();
    fs::File::open(file)?
        .take(bytes + 1)
        .read_to_end(&mut contents)?;
    if contents.len() as u64 > bytes {
        return Err(invalid("Workspace manifest exceeds the size limit"));
    }
    Ok(contents)
}

struct ScanBudget {
    directories: usize,
    entries: usize,
    manifests: usize,
    projects: usize,
}

fn entries(
    directory: &Path,
    budget: &mut ScanBudget,
    scan: &mut WorkspaceManifestScan,
    cancel: &CancellationToken,
) -> Result<Vec<fs::DirEntry>> {
    let reader = match fs::read_dir(directory) {
        Ok(reader) => reader,
        Err(error) => {
            issue(scan, format!("{}: {error}", directory.display()));
            return Ok(Vec::new());
        }
    };
    let mut found = Vec::new();
    for entry in reader {
        cancel.check_cancelled()?;
        if budget.entries == 0 {
            scan.incomplete = true;
            break;
        }
        budget.entries -= 1;
        match entry {
            Ok(entry) => found.push(entry),
            Err(error) => issue(scan, format!("{}: {error}", directory.display())),
        }
    }
    found.sort_by_key(|entry| entry.file_name());
    Ok(found)
}

fn scan_file(
    file: &Path,
    root: &Path,
    limits: WorkspaceManifestLimits,
    budget: &mut ScanBudget,
    scan: &mut WorkspaceManifestScan,
    seen: &mut HashMap<WorkspaceId, usize>,
    cancel: &CancellationToken,
) -> Result<()> {
    if budget.manifests == 0
        || budget.projects == 0
        || scan.candidates.len() >= limits.workspaces.min(8192)
    {
        scan.incomplete = true;
        return Ok(());
    }
    budget.manifests -= 1;
    let read = (|| {
        let file = paths::absolute(file)?;
        if !paths::key(&file).starts_with(paths::key(root)) {
            return Err(invalid(
                "Workspace manifest resolves outside the selected parent",
            ));
        }
        let contents = read_manifest(&file, limits.file_bytes.min(MAX_MANIFEST_BYTES))?;
        codec::decode_report(&contents, &file, cancel, &mut budget.projects)
    })();
    cancel.check_cancelled()?;
    match read {
        Ok((candidates, issues)) => {
            for text in issues {
                issue(scan, text);
            }
            for candidate in candidates {
                cancel.check_cancelled()?;
                if scan.candidates.len() >= limits.workspaces.min(8192) {
                    scan.incomplete = true;
                    break;
                }
                append_candidate(scan, seen, candidate);
            }
        }
        Err(error) => issue(scan, format!("{}: {error}", file.display())),
    }
    if budget.projects == 0 {
        scan.incomplete = true;
    }
    Ok(())
}

pub(super) fn scan_parent(
    parent: &Path,
    limits: WorkspaceManifestLimits,
    cancel: &CancellationToken,
) -> Result<WorkspaceManifestScan> {
    cancel.check_cancelled()?;
    let root = paths::absolute(parent)?;
    if !root.is_dir() {
        return Err(invalid(
            "Choose a parent directory to discover saved workspaces",
        ));
    }
    let mut scan = WorkspaceManifestScan::default();
    let mut queue = VecDeque::from([(root.clone(), 0)]);
    let mut visited = HashSet::new();
    let mut seen = HashMap::new();
    let mut budget = ScanBudget {
        directories: limits.directories.min(100_000),
        entries: limits.directories.saturating_mul(32).min(100_000),
        manifests: limits.manifests.min(4096),
        projects: MAX_PROJECTS * 4,
    };
    while let Some((directory, depth)) = queue.pop_front() {
        cancel.check_cancelled()?;
        if budget.directories == 0
            || budget.entries == 0
            || budget.manifests == 0
            || budget.projects == 0
            || scan.candidates.len() >= limits.workspaces.min(8192)
        {
            scan.incomplete = true;
            break;
        }
        budget.directories -= 1;
        let canonical = match paths::absolute(&directory) {
            Ok(path) => path,
            Err(error) => {
                issue(&mut scan, format!("{}: {error}", directory.display()));
                continue;
            }
        };
        if !paths::key(&canonical).starts_with(paths::key(&root))
            || !visited.insert(paths::key(&canonical))
        {
            continue;
        }
        for entry in entries(&canonical, &mut budget, &mut scan, cancel)? {
            cancel.check_cancelled()?;
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    issue(&mut scan, format!("{}: {error}", path.display()));
                    continue;
                }
            };
            if paths::is_link(&metadata) {
                continue;
            }
            if metadata.is_file() && manifest_name(&canonical, &entry.file_name()) {
                scan_file(
                    &path,
                    &root,
                    limits,
                    &mut budget,
                    &mut scan,
                    &mut seen,
                    cancel,
                )?;
            } else if metadata.is_dir() && !skipped(&entry.file_name()) {
                if depth >= limits.depth.min(32) || queue.len() >= budget.directories {
                    scan.incomplete = true;
                } else {
                    queue.push_back((path, depth + 1));
                }
            }
        }
    }
    scan.candidates.sort_by(|a, b| {
        a.workspace
            .display_name()
            .cmp(&b.workspace.display_name())
            .then_with(|| a.workspace.id.cmp(&b.workspace.id))
            .then_with(|| a.source_file.cmp(&b.source_file))
    });
    Ok(scan)
}
