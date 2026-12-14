//! Workspace repositories own their references and metadata, including same-name branches.
use super::GixRepo;
use crate::util::{git_workdir_cmd_for, run_git_capture_bytes_cancellable, validate_ref_like_arg};
use gitcomet_core::error::{Error, ErrorKind};
use gitcomet_core::services::{CancellationToken, CommandOutput, Result, WorktreeCheckout};
use std::path::Path;

mod local_state;
mod nested_location;
mod remote_config;
mod snapshot;
#[cfg(test)]
mod tests;

const SEED_REMOTE: &str = "workspace-seed";

enum InitialState<'a> {
    LocalFiles,
    Committed(Option<&'a WorktreeCheckout>),
}

fn refused(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Backend(message.into()))
}

fn run(root: &Path, args: &[&str], cancellation: &CancellationToken) -> Result<Vec<u8>> {
    let mut command = git_workdir_cmd_for(root);
    command.env("GIT_OPTIONAL_LOCKS", "0").args(args);
    run_git_capture_bytes_cancellable(
        command,
        "prepare independent workspace repository",
        cancellation,
    )
}

fn text(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes)
        .map_err(|_| refused("Workspace repository metadata is not valid UTF-8"))
}

impl GixRepo {
    pub(super) fn clone_workspace_repository_impl(
        &self,
        destination: &Path,
        checkout: &WorktreeCheckout,
        cancellation: &CancellationToken,
    ) -> Result<CommandOutput> {
        self.prepare_workspace_repository(
            destination,
            InitialState::Committed(Some(checkout)),
            cancellation,
        )
    }

    pub(super) fn clone_workspace_repository_head_impl(
        &self,
        destination: &Path,
        cancellation: &CancellationToken,
    ) -> Result<CommandOutput> {
        self.prepare_workspace_repository(destination, InitialState::Committed(None), cancellation)
    }

    pub(super) fn copy_workspace_repository_impl(
        &self,
        destination: &Path,
        cancellation: &CancellationToken,
    ) -> Result<CommandOutput> {
        self.prepare_workspace_repository(destination, InitialState::LocalFiles, cancellation)
    }

    fn prepare_workspace_repository(
        &self,
        destination: &Path,
        initial: InitialState<'_>,
        cancellation: &CancellationToken,
    ) -> Result<CommandOutput> {
        cancellation.check_cancelled()?;
        let destination = nested_location::checked_destination(
            &self.spec.workdir,
            &self.common_dir_impl(),
            destination,
            matches!(initial, InitialState::Committed(_)),
        )?;
        let (checkout, local, head) = match initial {
            InitialState::LocalFiles => (
                None,
                Some(local_state::Snapshot::capture(self, cancellation)?),
                None,
            ),
            InitialState::Committed(checkout) => {
                let head = checkout
                    .is_none()
                    .then(|| {
                        Ok::<_, Error>((self.current_branch_impl()?, self.head_commit_id_impl()?))
                    })
                    .transpose()?;
                (checkout, None, head)
            }
        };
        let refs = snapshot::references(&self.spec.workdir, cancellation)?;
        let config = snapshot::configuration(&self.spec.workdir, cancellation)?;
        let tracking_ref = match checkout {
            Some(WorktreeCheckout::TrackRemote { upstream, .. }) => {
                Some(self.live_tracking_ref(upstream, "prepare workspace branch")?)
            }
            _ => None,
        };
        let _nested = nested_location::prepare(
            &self.spec.workdir,
            &destination,
            checkout_revision(checkout, tracking_ref.as_deref()),
            cancellation,
        )?;
        let mut command = self.git_workdir_cmd();
        command
            .args([
                "clone",
                "--local",
                "--no-hardlinks",
                "--no-checkout",
                "--template=",
                "--origin",
                SEED_REMOTE,
                "--",
            ])
            .arg(&self.spec.workdir)
            .arg(&destination);
        run_git_capture_bytes_cancellable(
            command,
            "clone independent workspace repository",
            cancellation,
        )?;
        // Remove the temporary local source before restoring real remote metadata.
        run(
            &destination,
            &["remote", "remove", SEED_REMOTE],
            cancellation,
        )?;
        snapshot::clear_seed_branch_configuration(&destination, cancellation)?;
        snapshot::restore_configuration(&destination, &config, cancellation)?;
        remote_config::verify(&destination, &config, cancellation)?;
        snapshot::restore_references(&destination, &refs, cancellation)?;
        if let Some(local) = local {
            local.restore(self, &destination, cancellation)?;
        } else if let Some(checkout) = checkout {
            checkout_branch(
                &destination,
                checkout,
                tracking_ref.as_deref(),
                cancellation,
            )?;
        } else if let Some((branch, head)) = head {
            checkout_committed_head(
                &destination,
                &branch,
                head.as_ref().map(|id| id.as_ref()),
                cancellation,
            )?;
        }
        detach_object_storage(&destination, cancellation)?;
        cancellation.check_cancelled()?;
        Ok(CommandOutput::empty_success(
            "create independent workspace repository",
        ))
    }
}

fn checkout_committed_head(
    destination: &Path,
    branch: &str,
    head: Option<&str>,
    cancellation: &CancellationToken,
) -> Result<()> {
    if branch != "HEAD" && !branch.is_empty() {
        if head.is_some() {
            checkout_branch(
                destination,
                &WorktreeCheckout::Existing {
                    reference: branch.to_owned(),
                },
                None,
                cancellation,
            )?;
        } else {
            validate_ref_like_arg(branch, "workspace branch")?;
            run(
                destination,
                &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
                cancellation,
            )?;
        }
    } else if let Some(head) = head {
        run(
            destination,
            &["checkout", "--detach", head, "--"],
            cancellation,
        )?;
    } else {
        return Err(refused(
            "A project without commits must have a named branch",
        ));
    }
    Ok(())
}

fn checkout_revision(
    checkout: Option<&WorktreeCheckout>,
    tracking: Option<&str>,
) -> Option<String> {
    checkout.map(|checkout| match checkout {
        WorktreeCheckout::Existing { reference } => format!("refs/heads/{reference}"),
        WorktreeCheckout::NewBranch { start, .. } => start.as_deref().unwrap_or("HEAD").to_owned(),
        WorktreeCheckout::TrackRemote { .. } => tracking.unwrap_or("HEAD").to_owned(),
    })
}

fn detach_object_storage(destination: &Path, cancellation: &CancellationToken) -> Result<()> {
    let alternate = destination.join(".git/objects/info/alternates");
    if !alternate.try_exists()? {
        return Ok(());
    }
    let metadata = std::fs::symlink_metadata(&alternate)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(refused(
            "Workspace object storage is not a regular local file",
        ));
    }
    run(destination, &["repack", "-a", "-d"], cancellation)?;
    let parent = alternate.parent().unwrap().canonicalize()?;
    if !parent.starts_with(destination.join(".git").canonicalize()?) {
        return Err(refused(
            "Workspace object storage resolves outside its repository",
        ));
    }
    std::fs::remove_file(alternate)?;
    Ok(())
}

fn checkout_branch(
    destination: &Path,
    checkout: &WorktreeCheckout,
    tracking_ref: Option<&str>,
    cancellation: &CancellationToken,
) -> Result<()> {
    let expected = match checkout {
        WorktreeCheckout::Existing { reference } => {
            validate_ref_like_arg(reference, "workspace branch")?;
            run(
                destination,
                &["show-ref", "--verify", &format!("refs/heads/{reference}")],
                cancellation,
            )?;
            run(
                destination,
                &["checkout", "--no-guess", reference],
                cancellation,
            )?;
            reference
        }
        WorktreeCheckout::NewBranch { name, start } => {
            validate_ref_like_arg(name, "workspace branch")?;
            let mut args = vec!["checkout", "--no-guess", "--no-track", "-b", name.as_str()];
            if let Some(start) = start {
                validate_ref_like_arg(start, "workspace start")?;
                args.push(start);
            }
            run(destination, &args, cancellation)?;
            name
        }
        WorktreeCheckout::TrackRemote { name, .. } => {
            validate_ref_like_arg(name, "workspace branch")?;
            let reference = tracking_ref
                .ok_or_else(|| refused("Workspace tracking reference is unavailable"))?;
            run(
                destination,
                &["checkout", "--no-guess", "--track", "-b", name, reference],
                cancellation,
            )?;
            name
        }
    };
    let actual = text(run(destination, &["symbolic-ref", "HEAD"], cancellation)?)?;
    if actual.trim() != format!("refs/heads/{expected}") {
        return Err(refused(
            "Workspace checkout did not select the requested local branch",
        ));
    }
    Ok(())
}
