//! Freeze the seed's effective remote destinations before moving its config.
use super::{refused, run, text};
use gitcomet_core::services::{CancellationToken, Result};
use gix::bstr::ByteSlice as _;
use std::{collections::BTreeSet, path::Path};

fn remote_name(key: &str) -> Option<&str> {
    let section = key.strip_prefix("remote.")?;
    section
        .strip_suffix(".url")
        .or_else(|| section.strip_suffix(".pushurl"))
}

fn url_key(key: &str) -> bool {
    key.starts_with("remote.") && (key.ends_with(".url") || key.ends_with(".pushurl"))
}

fn destinations(
    root: &Path,
    remote: &str,
    push: bool,
    token: &CancellationToken,
) -> Result<Vec<String>> {
    let mut args = vec!["remote", "get-url", "--all"];
    if push {
        args.push("--push");
    }
    args.extend(["--", remote]);
    text(run(root, &args, token)?)?
        .lines()
        .map(|value| {
            let mut url = gix::url::parse(value.as_bytes().as_bstr())
                .map_err(|_| refused("A workspace remote URL is invalid"))?;
            if url.scheme == gix::url::Scheme::File && url.host.is_none() {
                let path = Path::new(
                    std::str::from_utf8(url.path.as_ref())
                        .map_err(|_| refused("A workspace remote path is not valid UTF-8"))?,
                );
                if path.is_relative() {
                    let absolute = root.join(path);
                    url.path = absolute
                        .to_str()
                        .ok_or_else(|| refused("A workspace remote path is not valid UTF-8"))?
                        .as_bytes()
                        .into();
                    return String::from_utf8(url.to_bstring().into())
                        .map_err(|_| refused("A workspace remote URL is not valid UTF-8"));
                }
            }
            Ok(value.to_owned())
        })
        .collect()
}

pub(super) fn relocate(
    root: &Path,
    values: &mut Vec<(String, String)>,
    token: &CancellationToken,
) -> Result<()> {
    if values
        .iter()
        .any(|(key, value)| url_key(key) && value.contains(['\n', '\r']))
    {
        return Err(refused("A workspace remote URL must fit on one line"));
    }
    let remotes: BTreeSet<String> = values
        .iter()
        .filter_map(|(key, _)| remote_name(key).map(str::to_owned))
        .collect();
    let mut urls = Vec::new();
    for remote in remotes {
        let fetch_count = values
            .iter()
            .filter(|(key, _)| key == &format!("remote.{remote}.url"))
            .count();
        let push_count = values
            .iter()
            .filter(|(key, _)| key == &format!("remote.{remote}.pushurl"))
            .count();
        // A push-only remote has no fetch URL. Git's get-url would otherwise
        // echo its name, which must not become a new local-path fetch target.
        let fetch = if fetch_count == 0 {
            Vec::new()
        } else {
            destinations(root, &remote, false, token)?
        };
        let push = destinations(root, &remote, true, token)?;
        let explicit_push = push_count > 0;
        if fetch.len() != fetch_count
            || push.len()
                != if explicit_push {
                    push_count
                } else {
                    fetch_count
                }
        {
            return Err(refused("A workspace remote URL must fit on one line"));
        }
        urls.extend(
            fetch
                .iter()
                .cloned()
                .map(|value| (format!("remote.{remote}.url"), value)),
        );
        // Preserve a push-only rewrite even when the seed had no pushurl entry.
        if explicit_push || push != fetch {
            urls.extend(
                push.into_iter()
                    .map(|value| (format!("remote.{remote}.pushurl"), value)),
            );
        }
    }
    values.retain(|(key, _)| !url_key(key));
    values.extend(urls);
    Ok(())
}

pub(super) fn verify(
    destination: &Path,
    expected: &[(String, String)],
    token: &CancellationToken,
) -> Result<()> {
    let expected: Vec<_> = expected
        .iter()
        .filter(|(key, _)| url_key(key))
        .cloned()
        .collect();
    let mut actual = expected.clone();
    relocate(destination, &mut actual, token)?;
    if actual != expected {
        return Err(refused(
            "The workspace remote destination changed while preparing its configuration",
        ));
    }
    Ok(())
}
