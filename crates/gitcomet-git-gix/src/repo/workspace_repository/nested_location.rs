//! The destination's standalone Git host owns its dedicated, untracked namespace.
use super::{refused, run};
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

mod exclude;
mod paths;
pub(super) use paths::checked_destination;

pub(super) struct Permit {
    _directories: Vec<paths::Directory>,
}

pub(super) fn prepare(
    source: &Path,
    destination: &Path,
    revision: Option<String>,
    token: &CancellationToken,
) -> Result<Option<Permit>> {
    let source = paths::canonical(source)?;
    let Some(host) = paths::destination_host(destination)? else {
        return Ok(None);
    };
    let git = host.join(".git");
    let mut directories = paths::nested_directories(&host, &git, destination)?;
    verify_host(&host, &git, token)?;
    if host == source {
        check_tracked(
            &source,
            revision.as_deref(),
            RepositoryRole::HostAndSource,
            token,
        )?;
    } else {
        check_tracked(&host, None, RepositoryRole::Host, token)?;
        check_tracked(&source, revision.as_deref(), RepositoryRole::Source, token)?;
    }
    let info = git.join("info");
    if !info.try_exists()? {
        fs::create_dir(&info)?;
    }
    directories.push(paths::Directory::open(&info)?);
    exclude::ensure(&host, &info, &directories, token)?;
    for directory in &directories {
        directory.verify()?;
    }
    Ok(Some(Permit {
        _directories: directories,
    }))
}

fn verify_host(host: &Path, git: &Path, token: &CancellationToken) -> Result<()> {
    let top = super::text(run(host, &["rev-parse", "--show-toplevel"], token)?)?;
    let common = super::text(run(host, &["rev-parse", "--git-common-dir"], token)?)?;
    if paths::canonical(Path::new(top.trim_end_matches(['\r', '\n'])))?.as_path() != host
        || paths::canonical(&host.join(common.trim_end_matches(['\r', '\n'])))?
            != paths::canonical(git)?
    {
        return Err(refused(
            "The workspace host must own its working directory and Git metadata. Choose an external copy location",
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum RepositoryRole {
    Host,
    Source,
    HostAndSource,
}

fn inspect_entries(entries: &[u8], role: RepositoryRole) -> Result<()> {
    for entry in entries
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        if !matches!(role, RepositoryRole::Host) && entry.starts_with(b"160000 ") {
            return Err(refused(
                "Nested workspace copies of projects with submodules are not supported. The source is unchanged",
            ));
        }
        let Some(path) = entry.splitn(2, |byte| *byte == b'\t').nth(1) else {
            return Err(refused("Could not verify tracked workspace-copy paths"));
        };
        let path = String::from_utf8_lossy(path);
        let path = if cfg!(windows) {
            path.to_ascii_lowercase()
        } else {
            path.into_owned()
        };
        if !matches!(role, RepositoryRole::Source)
            && (path == ".zhiyu/workspaces" || path.starts_with(".zhiyu/workspaces/"))
        {
            return Err(refused(
                "The .zhiyu/workspaces namespace contains tracked files. Choose another copy location; tracked files will not be hidden",
            ));
        }
    }
    Ok(())
}

fn check_tracked(
    source: &Path,
    revision: Option<&str>,
    role: RepositoryRole,
    token: &CancellationToken,
) -> Result<()> {
    inspect_entries(&run(source, &["ls-files", "--stage", "-z"], token)?, role)?;
    let mut command = crate::util::git_workdir_cmd_for(source);
    command.args(["rev-parse", "--verify", "--quiet", "HEAD"]);
    let head = crate::util::run_git_preview_output(
        command,
        "inspect source HEAD before nesting a workspace",
        token,
    )?;
    match head.status.code() {
        Some(0) => inspect_entries(
            &run(source, &["ls-tree", "-r", "-z", "HEAD", "--"], token)?,
            role,
        )?,
        Some(1) => {}
        _ => {
            return Err(crate::util::git_command_failed_error(
                "inspect source HEAD before nesting a workspace",
                head,
            ));
        }
    }
    if let Some(revision) = revision {
        crate::util::validate_ref_like_arg(revision, "workspace source revision")?;
        inspect_entries(
            &run(source, &["ls-tree", "-r", "-z", revision, "--"], token)?,
            role,
        )?;
    }
    Ok(())
}
