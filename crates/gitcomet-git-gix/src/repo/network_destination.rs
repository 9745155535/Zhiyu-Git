//! Resolve local push configuration without probing a remote or guessing a ref mapping.
use super::GixRepo;
use gitcomet_core::{
    domain::Upstream,
    error::{Error, ErrorKind},
    services::{CancellationToken, Result},
};
use gix::bstr::ByteSlice as _;

fn choose_target() -> Error {
    Error::new(ErrorKind::Unsupported(
        "The default push target requires an explicit remote and branch.",
    ))
}

impl GixRepo {
    pub(super) fn configured_push_destination_impl(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Option<Upstream>> {
        cancellation.check_cancelled()?;
        let Some(branch) = self.current_branch_name()? else {
            return Err(choose_target());
        };
        let repo = self.repo_with_current_config()?;
        let config = repo.config_snapshot();
        let subsection = Some(gix::bstr::BStr::new(&branch));
        let names: Vec<_> = repo
            .remote_names()
            .into_iter()
            .map(|name| name.to_str_lossy().into_owned())
            .collect();
        let fetch_remote = config
            .string_by("branch", subsection, "remote")
            .map(|value| value.to_string());
        let remote = config
            .string_by("branch", subsection, "pushRemote")
            .or_else(|| config.string("remote.pushDefault"))
            .map(|value| value.to_string())
            .or_else(|| fetch_remote.clone())
            .or_else(|| {
                if names.len() == 1 {
                    names.first().cloned()
                } else {
                    names.iter().find(|name| *name == "origin").cloned()
                }
            });
        let Some(remote) = remote else {
            return Ok(None);
        };
        if !names.contains(&remote) {
            return Err(choose_target());
        }
        let specs = config
            .strings_by("remote", Some(gix::bstr::BStr::new(&remote)), "push")
            .unwrap_or_default();
        let destination = if specs.is_empty() {
            let merges = config
                .strings_by("branch", subsection, "merge")
                .unwrap_or_default();
            let upstream = if merges.is_empty() {
                None
            } else {
                if merges.iter().any(|value| value != &merges[0]) {
                    return Err(choose_target());
                }
                Some(
                    merges[0]
                        .to_str()
                        .map_err(|_| choose_target())?
                        .strip_prefix("refs/heads/")
                        .ok_or_else(choose_target)?
                        .to_owned(),
                )
            };
            let mode = config
                .string("push.default")
                .map(|value| value.to_string())
                .unwrap_or_else(|| "simple".into());
            match mode.as_str() {
                "current" => branch.clone(),
                "upstream" if fetch_remote.as_deref() == Some(remote.as_str()) => {
                    upstream.ok_or_else(choose_target)?
                }
                "simple" if fetch_remote.as_deref().unwrap_or("origin") != remote => branch.clone(),
                "simple" => match upstream {
                    None => return Ok(None),
                    Some(upstream) if upstream == branch => branch.clone(),
                    _ => return Err(choose_target()),
                },
                _ => return Err(choose_target()),
            }
        } else {
            let [spec] = specs.as_slice() else {
                return Err(choose_target());
            };
            let (source, destination) = spec
                .to_str()
                .map_err(|_| choose_target())?
                .split_once(':')
                .ok_or_else(choose_target)?;
            if source != format!("refs/heads/{branch}") || destination.contains('*') {
                return Err(choose_target());
            }
            destination
                .strip_prefix("refs/heads/")
                .ok_or_else(choose_target)?
                .to_owned()
        };
        let _: gix::refs::FullName = format!("refs/heads/{destination}")
            .try_into()
            .map_err(|_| choose_target())?;
        cancellation.check_cancelled()?;
        Ok(Some(Upstream {
            remote,
            branch: destination,
        }))
    }
}
