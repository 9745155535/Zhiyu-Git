//! Defaults follow the opened folder; receipts remain separate internal metadata.
use crate::session::Workspace;
use std::path::PathBuf;

pub fn common_source_directory(sources: &[PathBuf]) -> Option<PathBuf> {
    let mut paths = sources.iter();
    let mut common = paths.next()?.clone();
    if !common.is_absolute() {
        return None;
    }
    for path in paths {
        if !path.is_absolute() {
            return None;
        }
        while !path.starts_with(&common) {
            if !common.pop() {
                return None;
            }
        }
    }
    common.file_name()?;
    Some(common)
}

impl Workspace {
    pub fn default_copy_root(&self, pending_sources: &[PathBuf]) -> Option<PathBuf> {
        let inferred = || {
            let mut sources: Vec<_> = self.projects.as_ref().map_or_else(
                || self.repositories.clone(),
                |projects| {
                    projects
                        .iter()
                        .map(|project| project.source.clone())
                        .collect()
                },
            );
            if sources.is_empty() {
                sources.extend_from_slice(pending_sources);
            }
            common_source_directory(&sources)
        };
        self.directory
            .as_ref()
            .filter(|path| path.is_absolute())
            .cloned()
            .or_else(inferred)
            .map(|directory| directory.join(".zhiyu").join("workspaces"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_follow_opened_directory_and_legacy_sources_without_moving_copies() {
        let temp = tempfile::tempdir().unwrap();
        let opened = temp.path().join("打开的 中文目录");
        let a = opened.join("后端");
        let b = opened.join("前端");
        let mut space = Workspace::new(vec![a.clone(), b.clone()]);
        assert_eq!(
            space.default_copy_root(&[]),
            Some(opened.join(".zhiyu/workspaces"))
        );
        space.directory = Some(opened.clone());
        assert_eq!(
            space.default_copy_root(&[temp.path().join("外部项目")]),
            Some(opened.join(".zhiyu/workspaces"))
        );
        space.directory = None;
        space.repositories = vec![a.clone()];
        assert_eq!(
            space.default_copy_root(&[]),
            Some(a.join(".zhiyu/workspaces"))
        );
        space.enable_project_catalog();
        let copy = temp.path().join("旧副本");
        space.projects.as_mut().unwrap()[0].workdir = copy.clone();
        space.repositories = vec![copy.clone()];
        assert_eq!(
            space.default_copy_root(&[]),
            Some(a.join(".zhiyu/workspaces"))
        );
        assert_eq!(space.repositories, vec![copy]);
        let native = Workspace::native("空空间");
        assert!(native.default_copy_root(&[]).is_none());
        assert_eq!(
            native.default_copy_root(&[b.clone()]),
            Some(b.join(".zhiyu/workspaces"))
        );
        assert!(common_source_directory(&[PathBuf::from("relative")]).is_none());
    }
}
