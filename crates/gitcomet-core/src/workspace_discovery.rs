//! Bounded, read-only discovery of independent Git projects under a folder.

use crate::path_utils::canonicalize_or_original;
use crate::services::{CancellationToken, Result};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveredProject {
    /// Keep the selected directory's name before resolving junctions.
    pub name: String,
    pub directory: PathBuf,
}

#[derive(Clone, Copy, Debug)]
pub struct DiscoveryLimits {
    pub depth: usize,
    pub directories: usize,
    pub projects: usize,
}

impl Default for DiscoveryLimits {
    fn default() -> Self {
        Self {
            depth: 3,
            directories: 10_000,
            projects: 1_000,
        }
    }
}

#[derive(Default, Debug)]
pub struct Discovery {
    pub projects: Vec<DiscoveredProject>,
    pub incomplete: bool,
    pub unreadable_directories: usize,
}

fn looks_like_worktree(directory: &Path) -> bool {
    let marker = directory.join(".git");
    let git_dir = if marker.is_dir() {
        marker
    } else {
        let Ok(metadata) = fs::metadata(&marker) else {
            return false;
        };
        if !metadata.is_file() || metadata.len() > 64 * 1024 {
            return false;
        }
        let Ok(contents) = fs::read_to_string(&marker) else {
            return false;
        };
        let Some(path) = contents.trim().strip_prefix("gitdir: ") else {
            return false;
        };
        directory.join(path)
    };
    git_dir.join("HEAD").is_file()
        && (git_dir.join("objects").is_dir() || git_dir.join("commondir").is_file())
}

fn skipped_directory(name: &std::ffi::OsStr) -> bool {
    matches!(
        name.to_str(),
        Some(
            ".git"
                | ".zhiyu"
                | ".idea"
                | ".vscode"
                | ".vs"
                | "node_modules"
                | "target"
                | ".cache"
                | ".venv"
                | "venv"
                | "dist"
        )
    )
}

/// Includes nested repositories, since a project container can itself be a
/// repository. Depth and directory limits still bound the read-only traversal.
pub fn discover(
    root: &Path,
    limits: DiscoveryLimits,
    cancellation: &CancellationToken,
) -> Result<Discovery> {
    cancellation.check_cancelled()?;
    let mut result = Discovery::default();
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    let mut visited = HashSet::new();
    let mut examined = 0;
    while let Some((directory, depth)) = queue.pop_front() {
        cancellation.check_cancelled()?;
        if examined >= limits.directories || result.projects.len() >= limits.projects {
            result.incomplete = true;
            break;
        }
        examined += 1;
        let canonical = match fs::canonicalize(&directory) {
            Ok(path) => crate::path_utils::strip_windows_verbatim_prefix(path),
            Err(_) => {
                result.unreadable_directories += 1;
                continue;
            }
        };
        if !visited.insert(canonical.clone()) {
            continue;
        }
        if looks_like_worktree(&directory) {
            result.projects.push(DiscoveredProject {
                name: directory
                    .file_name()
                    .unwrap_or(directory.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                directory: canonical,
            });
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                result.unreadable_directories += 1;
                continue;
            }
        };
        for entry in entries {
            cancellation.check_cancelled()?;
            let Ok(entry) = entry else {
                result.unreadable_directories += 1;
                continue;
            };
            if skipped_directory(&entry.file_name()) || !entry.path().is_dir() {
                continue;
            }
            if depth >= limits.depth {
                result.incomplete = true;
                continue;
            }
            if examined + queue.len() >= limits.directories {
                result.incomplete = true;
                break;
            }
            queue.push_back((entry.path(), depth + 1));
        }
    }
    result.projects.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.directory.cmp(&b.directory))
    });
    Ok(result)
}

/// Single-folder entry, preserving its alias even when Git lives elsewhere.
pub fn project_at(directory: &Path) -> Option<DiscoveredProject> {
    looks_like_worktree(directory).then(|| DiscoveredProject {
        name: directory
            .file_name()
            .unwrap_or(directory.as_os_str())
            .to_string_lossy()
            .into_owned(),
        directory: canonicalize_or_original(directory.to_path_buf()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(path: &Path) {
        fs::create_dir_all(path.join(".git/objects")).unwrap();
        fs::write(path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }

    #[test]
    fn discovers_chinese_and_spaced_projects_without_creating_a_parent_repository() {
        let temp = tempfile::tempdir().unwrap();
        repository(&temp.path().join("后端 项目"));
        repository(&temp.path().join("frontend"));
        repository(&temp.path().join("node_modules/dependency"));
        repository(&temp.path().join(".zhiyu/workspaces/日常/后端副本"));
        fs::create_dir_all(temp.path().join("broken/.git")).unwrap();
        let discovery = discover(
            temp.path(),
            DiscoveryLimits::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(
            discovery
                .projects
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["frontend", "后端 项目"]
        );
        assert!(!temp.path().join(".git").exists());
        assert!(!discovery.incomplete);
        assert_eq!(
            project_at(&temp.path().join("后端 项目")).unwrap().name,
            "后端 项目"
        );
    }

    #[test]
    fn discovers_nested_projects_even_when_the_selected_container_is_a_worktree() {
        let temp = tempfile::tempdir().unwrap();
        let worktree = temp.path().join("linked");
        let git_dir = temp.path().join("metadata");
        fs::create_dir_all(&git_dir).unwrap();
        fs::create_dir_all(&worktree).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/功能\n").unwrap();
        fs::write(git_dir.join("commondir"), "../common\n").unwrap();
        fs::write(worktree.join(".git"), "gitdir: ../metadata\n").unwrap();
        repository(&worktree.join("nested"));
        let result = discover(
            &worktree,
            DiscoveryLimits::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.projects.len(), 2);
        assert_eq!(result.projects[0].name, "linked");
        assert_eq!(result.projects[1].name, "nested");
        assert!(!result.incomplete);
    }

    #[test]
    fn limits_are_explicit_and_cancellation_returns_no_partial_success() {
        let temp = tempfile::tempdir().unwrap();
        repository(&temp.path().join("one"));
        repository(&temp.path().join("deep/two"));
        let limits = DiscoveryLimits {
            depth: 1,
            ..Default::default()
        };
        let result = discover(temp.path(), limits, &CancellationToken::new()).unwrap();
        assert_eq!(result.projects.len(), 1);
        assert!(result.incomplete);
        let result = discover(
            temp.path(),
            DiscoveryLimits {
                directories: 1,
                ..Default::default()
            },
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(result.projects.is_empty() && result.incomplete);
        let result = discover(
            temp.path(),
            DiscoveryLimits {
                projects: 1,
                ..Default::default()
            },
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.projects.len(), 1);
        assert!(result.incomplete);
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(discover(temp.path(), limits, &cancelled).is_err());
    }

    #[test]
    fn directory_aliases_are_deduplicated_and_cycles_terminate() {
        let temp = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        repository(&external.path().join("actual"));
        #[cfg(unix)]
        let link = |from: &Path, to: &Path| std::os::unix::fs::symlink(from, to).unwrap();
        #[cfg(windows)]
        let link = |from: &Path, to: &Path| {
            let output = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(to)
                .arg(from)
                .output()
                .unwrap();
            assert!(output.status.success(), "{:?}", output);
        };
        link(
            &external.path().join("actual"),
            &temp.path().join("中文名称"),
        );
        link(
            &external.path().join("actual"),
            &temp.path().join("duplicate"),
        );
        link(temp.path(), &temp.path().join("cycle"));
        let result = discover(
            temp.path(),
            DiscoveryLimits::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.projects.len(), 1);
        assert_eq!(
            result.projects[0].directory,
            canonicalize_or_original(external.path().join("actual"))
        );
        assert_eq!(
            project_at(&temp.path().join("中文名称")).unwrap().name,
            "中文名称"
        );
    }
}
