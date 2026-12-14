use super::{refused, run, text};
use gitcomet_core::services::{CancellationToken, Result};
use std::path::Path;

pub(super) struct Reference {
    name: String,
    object: String,
    symbolic: String,
}

pub(super) fn references(root: &Path, cancellation: &CancellationToken) -> Result<Vec<Reference>> {
    let data = text(run(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(symref)",
        ],
        cancellation,
    )?)?;
    data.lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let name = fields.next()?;
            if name == "refs/stash"
                || ["refs/bisect/", "refs/worktree/", "refs/rewritten/"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix))
            {
                return None;
            }
            Some((|| {
                let object = fields
                    .next()
                    .ok_or_else(|| refused("Incomplete workspace reference metadata"))?;
                let symbolic = fields
                    .next()
                    .ok_or_else(|| refused("Incomplete workspace symbolic reference metadata"))?;
                if !name.starts_with("refs/")
                    || object.is_empty()
                    || !object.bytes().all(|byte| byte.is_ascii_hexdigit())
                {
                    return Err(refused("Invalid workspace reference metadata"));
                }
                Ok(Reference {
                    name: name.into(),
                    object: object.into(),
                    symbolic: symbolic.into(),
                })
            })())
        })
        .collect()
}

pub(super) fn configuration(
    root: &Path,
    cancellation: &CancellationToken,
) -> Result<Vec<(String, String)>> {
    let data = text(run(
        root,
        &["config", "--local", "--includes", "--null", "--list"],
        cancellation,
    )?)?;
    let local = entries(&data);
    let worktree = local.iter().any(|(key, value)| {
        key.eq_ignore_ascii_case("extensions.worktreeconfig")
            && matches!(value.as_str(), "true" | "yes" | "on" | "1")
    });
    let mut result: Vec<_> = local
        .into_iter()
        .filter(|(key, _)| copied_key(key))
        .collect();
    if worktree {
        let path = text(run(
            root,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--git-path",
                "config.worktree",
            ],
            cancellation,
        )?)?;
        // Enabling extensions.worktreeConfig does not require every worktree
        // to have this optional file. `git config --worktree --list` alone
        // treats its absence as a fatal read error, unlike normal Git usage.
        if !Path::new(path.trim()).try_exists()? {
            super::remote_config::relocate(root, &mut result, cancellation)?;
            return Ok(result);
        }
        let data = text(run(
            root,
            &["config", "--worktree", "--includes", "--null", "--list"],
            cancellation,
        )?)?;
        result.extend(
            entries(&data)
                .into_iter()
                .filter(|(key, _)| copied_key(key)),
        );
    }
    super::remote_config::relocate(root, &mut result, cancellation)?;
    Ok(result)
}

fn entries(data: &str) -> Vec<(String, String)> {
    data.split_terminator('\0')
        .map(|entry| {
            let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

pub(super) fn clear_seed_branch_configuration(
    root: &Path,
    cancellation: &CancellationToken,
) -> Result<()> {
    let sections: std::collections::BTreeSet<_> = configuration(root, cancellation)?
        .into_iter()
        .filter(|(key, _)| key.starts_with("branch."))
        .filter_map(|(key, _)| key.rsplit_once('.').map(|(section, _)| section.to_owned()))
        .collect();
    for section in sections {
        run(
            root,
            &["config", "--local", "--remove-section", &section],
            cancellation,
        )?;
    }
    Ok(())
}

fn copied_key(key: &str) -> bool {
    [
        "remote.",
        "branch.",
        "user.",
        "filter.",
        "push.",
        "pull.",
        "fetch.",
        "credential.",
    ]
    .iter()
    .any(|prefix| key.starts_with(prefix))
        || matches!(
            key,
            "core.autocrlf"
                | "core.eol"
                | "core.safecrlf"
                | "core.longpaths"
                | "core.sshcommand"
                | "commit.gpgsign"
                | "gpg.format"
                | "gpg.program"
                | "gpg.ssh.program"
        )
}

pub(super) fn restore_configuration(
    root: &Path,
    values: &[(String, String)],
    cancellation: &CancellationToken,
) -> Result<()> {
    for (key, value) in values {
        run(
            root,
            &["config", "--local", "--add", key, value],
            cancellation,
        )?;
    }
    Ok(())
}

pub(super) fn restore_references(
    root: &Path,
    refs: &[Reference],
    cancellation: &CancellationToken,
) -> Result<()> {
    for reference in refs {
        if reference.symbolic.is_empty() {
            run(
                root,
                &["update-ref", &reference.name, &reference.object],
                cancellation,
            )?;
        } else {
            run(
                root,
                &["symbolic-ref", &reference.name, &reference.symbolic],
                cancellation,
            )?;
        }
    }
    Ok(())
}
