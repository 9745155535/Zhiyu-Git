use super::{Component, Path, PathBuf, fs, refused};
use gitcomet_core::services::Result;

pub(super) fn canonical(path: &Path) -> Result<PathBuf> {
    Ok(gitcomet_core::path_utils::strip_windows_verbatim_prefix(
        path.canonicalize()?,
    ))
}

pub(super) fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

pub(super) fn regular(path: &Path, directory: bool) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if reparse(&metadata)
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(refused(format!(
            "Workspace-copy metadata must be a regular local {}: {}",
            if directory { "directory" } else { "file" },
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn options(directory: bool) -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const OPEN_REPARSE_POINT: u32 = 0x00200000;
        const BACKUP_SEMANTICS: u32 = 0x02000000;
        options.custom_flags(OPEN_REPARSE_POINT | if directory { BACKUP_SEMANTICS } else { 0 });
        // Hold directory identity through the clone without preventing child writes.
        options.share_mode(if directory { 3 } else { 7 });
    }
    #[cfg(not(windows))]
    let _ = directory;
    options
}

pub(super) struct Directory {
    path: PathBuf,
    handle: same_file::Handle,
}

impl Directory {
    pub(super) fn open(path: &Path) -> Result<Self> {
        regular(path, true)?;
        let file = options(true).open(path)?;
        if !file.metadata()?.is_dir() {
            return Err(refused("Workspace-copy parent is not a directory"));
        }
        let value = Self {
            path: path.to_owned(),
            handle: same_file::Handle::from_file(file)?,
        };
        value.verify()?;
        Ok(value)
    }

    pub(super) fn verify(&self) -> Result<()> {
        regular(&self.path, true)?;
        if same_file::Handle::from_path(&self.path)? != self.handle {
            return Err(refused(
                "A workspace-copy directory changed during preparation",
            ));
        }
        Ok(())
    }
}

pub(in super::super) fn checked_destination(
    source: &Path,
    common: &Path,
    destination: &Path,
    committed: bool,
) -> Result<PathBuf> {
    if !destination.is_absolute()
        || destination
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(refused(
            "Workspace destination must be a new absolute directory without parent traversal",
        ));
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => return Err(refused("Workspace destination already exists")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = canonical(
        destination
            .parent()
            .ok_or_else(|| refused("Workspace destination has no parent"))?,
    )?;
    let lexical_source =
        gitcomet_core::path_utils::strip_windows_verbatim_prefix(source.to_owned());
    let source = canonical(source)?;
    let common = canonical(common)?;
    let normalized =
        gitcomet_core::path_utils::strip_windows_verbatim_prefix(destination.to_owned());
    let nested = parent.starts_with(&source)
        || normalized.starts_with(&source)
        || normalized.starts_with(lexical_source);
    let root = if common.file_name().is_some_and(|name| name == ".git") {
        common.parent()
    } else {
        None
    };
    if parent.starts_with(&common)
        || root.is_some_and(|root| root != source.as_path() && parent.starts_with(root))
    {
        return Err(refused(
            "Workspace destination must be outside Git metadata and other repository directories",
        ));
    }
    let host = destination_host(&normalized)?;
    if nested || host.is_some() {
        if !committed {
            return Err(refused(
                "Copying local files into a repository namespace is not supported; choose an external location",
            ));
        }
        if host.is_none() {
            return Err(refused(
                "Nested workspace copies require a dedicated namespace in a standalone Git host",
            ));
        }
    }
    Ok(parent.join(
        destination
            .file_name()
            .ok_or_else(|| refused("Workspace destination has no name"))?,
    ))
}

/// The closest repository boundary owns the destination; a higher ancestor may
/// not authorize an ordinary nested path or an intervening linked repository.
pub(super) fn destination_host(destination: &Path) -> Result<Option<PathBuf>> {
    if destination.components().any(|part| {
        part.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(".git")
    }) {
        return Err(refused(
            "A workspace-copy destination cannot be inside Git metadata",
        ));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| refused("Workspace destination has no parent"))?;
    let mut owner = None;
    for host in parent.ancestors() {
        if host.join("HEAD").try_exists()? && host.join("objects").try_exists()? {
            return Err(refused("A bare repository cannot host workspace copies"));
        }
        if owner.is_none() {
            match fs::symlink_metadata(host.join(".git")) {
                Ok(_) => {
                    if hooks_only_marker(&host.join(".git"))? {
                        if destination
                            .strip_prefix(host)
                            .is_ok_and(|path| path.starts_with(".zhiyu/workspaces"))
                        {
                            namespace_directories(host, destination)?;
                        }
                        continue;
                    }
                    nested_directories(host, &host.join(".git"), destination)?;
                    owner = Some(canonical(host)?);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(owner)
}

fn hooks_only_marker(path: &Path) -> Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || reparse(&metadata) {
        return Ok(false);
    }
    let mut entries = fs::read_dir(path)?;
    let Some(entry) = entries.next().transpose()? else {
        return Ok(false);
    };
    if entry.file_name() != "hooks" || entries.next().transpose()?.is_some() {
        return Ok(false);
    }
    let hooks = fs::symlink_metadata(entry.path())?;
    Ok(hooks.is_dir() && !reparse(&hooks))
}

pub(super) fn nested_directories(
    host: &Path,
    common: &Path,
    destination: &Path,
) -> Result<Vec<Directory>> {
    let host = canonical(host)?;
    let git = host.join(".git");
    regular(&git, true)?;
    if canonical(&git)? != canonical(common)? {
        return Err(refused(
            "Nested workspace copies require a standalone working repository, not a linked worktree",
        ));
    }
    let mut guards = namespace_directories(&host, destination)?;
    guards.push(Directory::open(&git)?);
    Ok(guards)
}

fn namespace_directories(host: &Path, destination: &Path) -> Result<Vec<Directory>> {
    let host = canonical(host)?;
    let relative = destination
        .strip_prefix(&host)
        .map_err(|_| refused("An aliased destination cannot enter the workspace-copy namespace"))?;
    let parts: Vec<_> = relative.components().collect();
    if parts.len() < 3
        || parts[0].as_os_str() != ".zhiyu"
        || parts[1].as_os_str() != "workspaces"
        || parts.iter().any(|part| {
            !matches!(part, Component::Normal(_))
                || part
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(".git")
        })
    {
        return Err(refused(
            "Nested workspace destinations must be inside the host/.zhiyu/workspaces namespace and outside Git metadata",
        ));
    }
    let mut guards = vec![Directory::open(&host)?];
    let mut path = host;
    for part in &parts[..parts.len() - 1] {
        path.push(part);
        guards.push(Directory::open(&path)?);
        if path.join(".git").try_exists()? {
            return Err(refused(
                "A workspace-copy destination cannot be inside another existing repository",
            ));
        }
    }
    Ok(guards)
}
