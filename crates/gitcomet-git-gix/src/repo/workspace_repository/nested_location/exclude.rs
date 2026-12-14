//! Git's own exclude lock coordinates append-only rule publication.
use super::{fs, paths, refused};
use gitcomet_core::services::{CancellationToken, Result};
use std::{
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
};

const RULE: &[u8] = b"/.zhiyu/workspaces/\n";

struct Original {
    bytes: Option<Vec<u8>>,
    identity: Option<same_file::Handle>,
}

fn original(path: &Path) -> Result<Original> {
    match fs::symlink_metadata(path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Original {
                bytes: None,
                identity: None,
            });
        }
        Err(error) => return Err(error.into()),
    }
    paths::regular(path, false)?;
    let mut file = paths::options(false).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(refused("Git exclude is not a regular file"));
    }
    let identity = same_file::Handle::from_file(file.try_clone()?)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    paths::regular(path, false)?;
    if same_file::Handle::from_path(path)? != identity {
        return Err(refused("Git exclude changed while it was being read"));
    }
    Ok(Original {
        bytes: Some(bytes),
        identity: Some(identity),
    })
}

fn ignored(source: &Path, token: &CancellationToken) -> Result<bool> {
    let mut command = crate::util::git_workdir_cmd_for(source);
    command.env("GIT_OPTIONAL_LOCKS", "0").args([
        "check-ignore",
        "--quiet",
        "--no-index",
        "--",
        ".zhiyu/workspaces/",
    ]);
    let output = crate::util::run_git_preview_output(
        command,
        "verify local workspace-copy exclusion",
        token,
    )?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(crate::util::git_command_failed_error(
            "verify local workspace-copy exclusion",
            output,
        )),
    }
}

struct Lock {
    path: PathBuf,
    file: fs::File,
    identity: same_file::Handle,
    published: bool,
}

impl Lock {
    fn new(info: &Path) -> Result<Self> {
        let path = info.join("exclude.lock");
        let file = paths::options(false)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                gitcomet_core::error::Error::from(error).with_context(
                    "lock Git info/exclude before creating an internal workspace copy",
                    Some(&path),
                )
            })?;
        let identity = same_file::Handle::from_file(file.try_clone()?)?;
        Ok(Self {
            path,
            file,
            identity,
            published: false,
        })
    }

    fn publish(
        &mut self,
        path: &Path,
        expected: Original,
        directories: &[paths::Directory],
        token: &CancellationToken,
    ) -> Result<()> {
        let mut bytes = expected.bytes.clone().unwrap_or_default();
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(RULE);
        self.file.write_all(&bytes)?;
        self.file.sync_all()?;
        token.check_cancelled()?;
        for directory in directories {
            directory.verify()?;
        }
        let current = original(path)?;
        if current.bytes != expected.bytes || current.identity != expected.identity {
            return Err(refused(
                "Git info/exclude changed during workspace preparation. Refresh and retry; no source files were changed",
            ));
        }
        if expected.bytes.is_some() {
            let permissions = fs::metadata(path)?.permissions();
            if permissions.readonly() {
                return Err(refused(
                    "Git info/exclude is read-only. Choose another workspace-copy location",
                ));
            }
            self.file.set_permissions(permissions)?;
        }
        paths::regular(&self.path, false)?;
        if same_file::Handle::from_path(&self.path)? != self.identity {
            return Err(refused(
                "The Git exclude lock was replaced during workspace preparation",
            ));
        }
        fs::rename(&self.path, path)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if !self.published
            && same_file::Handle::from_path(&self.path)
                .is_ok_and(|identity| identity == self.identity)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) fn ensure(
    source: &Path,
    info: &Path,
    directories: &[paths::Directory],
    token: &CancellationToken,
) -> Result<()> {
    let path = info.join("exclude");
    let original = original(&path)?;
    if ignored(source, token)? {
        return Ok(());
    }
    let mut lock = Lock::new(info)?;
    lock.publish(&path, original, directories, token)?;
    if !ignored(source, token)? {
        return Err(refused(
            "Repository ignore rules override the internal workspace exclusion. Choose another copy location; no checkout was created",
        ));
    }
    Ok(())
}
