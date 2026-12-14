//! Copy local state into an empty private checkout; never write to the seed.
use super::{GixRepo, refused, run, text};
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

pub(super) struct Snapshot {
    head: Vec<u8>,
    index: Option<Vec<u8>>,
    shared_index: Option<(PathBuf, Vec<u8>)>,
    stash_log: Option<Vec<u8>>,
    refs: Vec<u8>,
    config: Vec<(String, String)>,
    paths: Vec<String>,
    files: BTreeMap<String, Option<String>>,
}

impl Snapshot {
    pub(super) fn capture(repo: &GixRepo, token: &CancellationToken) -> Result<Self> {
        token.check_cancelled()?;
        let git_dir = repo.repo().path().to_path_buf();
        if repo.operation_state_on_disk()? || git_dir.join("BISECT_START").try_exists()? {
            return Err(refused(
                "Finish the current Git operation before copying this project. The original files have been kept",
            ));
        }
        // Sparse checkouts and gitlinks need their own explicit migration rather
        // than silently producing incomplete project files.
        if git_dir.join("info/sparse-checkout").try_exists()?
            || repo
                .common_dir_impl()
                .join("info/sparse-checkout")
                .try_exists()?
        {
            return Err(refused(
                "Expand the sparse checkout before copying this project. The original files have been kept",
            ));
        }
        let entries = text(run(
            &repo.spec.workdir,
            &["ls-files", "--stage", "-z"],
            token,
        )?)?;
        if entries
            .split_terminator('\0')
            .any(|entry| entry.starts_with("160000 "))
        {
            return Err(refused(
                "This project contains submodules. Copying their local state is not supported yet; the original files have been kept",
            ));
        }
        if !run(&repo.spec.workdir, &["ls-files", "--unmerged", "-z"], token)?.is_empty() {
            return Err(refused(
                "Resolve index conflicts before copying this project. The original files have been kept",
            ));
        }
        let paths = paths(&repo.spec.workdir, token)?;
        let mut files = BTreeMap::new();
        for path in &paths {
            files.insert(
                path.clone(),
                digest(&repo.spec.workdir, Path::new(path), token)?,
            );
        }
        let shared = text(run(
            &repo.spec.workdir,
            &["rev-parse", "--shared-index-path"],
            token,
        )?)?;
        let shared = shared.trim();
        let shared_index = if shared.is_empty() {
            None
        } else {
            let path = repo.spec.workdir.join(shared);
            let name = path
                .file_name()
                .filter(|name| name.to_string_lossy().starts_with("sharedindex."))
                .ok_or_else(|| refused("Invalid shared index path"))?;
            Some((
                PathBuf::from(name),
                read_regular(&path)?.ok_or_else(|| refused("Shared index is missing"))?,
            ))
        };
        Ok(Self {
            head: read_regular(&git_dir.join("HEAD"))?
                .ok_or_else(|| refused("Source HEAD is missing"))?,
            index: read_regular(&git_dir.join("index"))?,
            shared_index,
            stash_log: read_regular(&repo.common_dir_impl().join("logs/refs/stash"))?,
            refs: references(&repo.spec.workdir, token)?,
            config: super::snapshot::configuration(&repo.spec.workdir, token)?,
            paths,
            files,
        })
    }

    pub(super) fn restore(
        self,
        repo: &GixRepo,
        target: &Path,
        token: &CancellationToken,
    ) -> Result<()> {
        let git_dir = target.join(".git");
        let head = std::str::from_utf8(&self.head)
            .map_err(|_| refused("Source HEAD is not valid UTF-8"))?
            .trim();
        if let Some(reference) = head.strip_prefix("ref: ") {
            run(target, &["symbolic-ref", "HEAD", reference], token)?;
        } else if !head.is_empty() && head.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            run(target, &["update-ref", "--no-deref", "HEAD", head], token)?;
        } else {
            return Err(refused("Source HEAD is invalid"));
        }
        // --no-checkout leaves this directory empty. Only individually validated
        // Git paths are copied, including deletions (represented by absence).
        for path in &self.paths {
            token.check_cancelled()?;
            let relative = Path::new(path);
            let before = digest(&repo.spec.workdir, relative, token)?;
            if self.files.get(path) != Some(&before) {
                return Err(changed());
            }
            if before.is_some() {
                copy_file(&repo.spec.workdir, target, relative, token)?;
                if digest(target, relative, token)? != before {
                    return Err(changed());
                }
            }
        }
        if let Some((name, data)) = &self.shared_index {
            fs::write(git_dir.join(name), data)?;
        }
        if let Some(index) = &self.index {
            fs::write(git_dir.join("index"), index)?;
            run(
                target,
                &[
                    "update-index",
                    "--no-split-index",
                    "--no-untracked-cache",
                    "--no-fsmonitor",
                ],
                token,
            )?;
        }
        // Preserve the whole stash stack, not only its most recent ref. Local
        // cloning copies its objects; dissociation runs after restoring reflogs.
        let stash = text(run(
            &repo.spec.workdir,
            &["for-each-ref", "--format=%(objectname)", "refs/stash"],
            token,
        )?)?;
        if !stash.trim().is_empty() {
            run(target, &["update-ref", "refs/stash", stash.trim()], token)?;
        }
        if let Some(log) = &self.stash_log {
            fs::create_dir_all(git_dir.join("logs/refs"))?;
            fs::write(git_dir.join("logs/refs/stash"), log)?;
        }
        // Detect external editors/Git clients as well as cooperating app writers.
        // An interrupted/changed copy is left unregistered for explicit review.
        let after = Self::capture(repo, token)?;
        if self.head != after.head
            || self.index != after.index
            || self.refs != after.refs
            || self.config != after.config
            || self.paths != after.paths
            || self.files != after.files
            || self.stash_log != after.stash_log
            || self.shared_index != after.shared_index
        {
            return Err(changed());
        }
        Ok(())
    }
}

fn changed() -> gitcomet_core::error::Error {
    refused(
        "The source changed while copying. Its original files are intact; refresh and try again",
    )
}

fn references(root: &Path, token: &CancellationToken) -> Result<Vec<u8>> {
    run(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(symref)",
        ],
        token,
    )
}

fn paths(root: &Path, token: &CancellationToken) -> Result<Vec<String>> {
    let data = text(run(
        root,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
        token,
    )?)?;
    let mut paths: Vec<_> = data.split_terminator('\0').map(str::to_owned).collect();
    paths.sort();
    paths.dedup();
    for path in &paths {
        validate(Path::new(path))?;
    }
    Ok(paths)
}

fn validate(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty()
        || path.components().any(|part| match part {
            Component::Normal(name) => name.to_string_lossy().eq_ignore_ascii_case(".git"),
            _ => true,
        })
    {
        return Err(refused("A project file path escapes its working directory"));
    }
    Ok(())
}

fn safe_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    validate(relative)?;
    let mut parent = root.to_path_buf();
    for component in relative.parent().unwrap_or(Path::new("")).components() {
        parent.push(component);
        match fs::symlink_metadata(&parent) {
            Ok(metadata) if metadata.is_dir() && !reparse(&metadata) => {}
            Ok(_) => {
                return Err(refused(
                    "A project path contains a linked or non-directory parent",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(root.join(relative))
}

fn reparse(metadata: &fs::Metadata) -> bool {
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

fn read_regular(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !reparse(&metadata) => {
            Ok(Some(fs::read(path).map_err(|error| {
                gitcomet_core::error::Error::from(error)
                    .with_context("read project-copy Git metadata", Some(path))
            })?))
        }
        Ok(_) => Err(refused("Git metadata is not a regular local file")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn digest(root: &Path, relative: &Path, token: &CancellationToken) -> Result<Option<String>> {
    let path = safe_path(root, relative)?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || reparse(&metadata) {
        return Err(refused(
            "Copying linked files or nested repositories is not supported yet. The original files have been kept",
        ));
    }
    let mut hash = gix::hash::hasher(gix::hash::Kind::Sha256);
    let mut file = fs::File::open(&path).map_err(|error| {
        gitcomet_core::error::Error::from(error)
            .with_context("read source project file for copy", Some(&path))
    })?;
    let mut buffer = [0; 64 * 1024];
    loop {
        token.check_cancelled()?;
        let size = file.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        hash.update(&metadata.permissions().mode().to_le_bytes());
    }
    Ok(Some(
        hash.try_finalize()
            .map_err(|error| refused(error.to_string()))?
            .to_string(),
    ))
}

fn copy_file(
    source: &Path,
    target: &Path,
    relative: &Path,
    token: &CancellationToken,
) -> Result<()> {
    use std::io::Write as _;
    let source = safe_path(source, relative)?;
    let target = safe_path(target, relative)?;
    fs::create_dir_all(
        target
            .parent()
            .ok_or_else(|| refused("Missing target parent"))?,
    )?;
    // Destination belongs solely to this still-unregistered preparation.
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    let mut input = fs::File::open(&source)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        token.check_cancelled()?;
        let size = input.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        output.write_all(&buffer[..size])?;
    }
    fs::set_permissions(&target, fs::metadata(source)?.permissions())?;
    Ok(())
}
