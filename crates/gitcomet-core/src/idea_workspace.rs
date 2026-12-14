//! Import IntelliJ's explicit VCS mappings without recursively scanning projects.

use crate::path_utils::strip_windows_verbatim_prefix;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const MAX_MAPPING_BYTES: u64 = 1024 * 1024;

#[derive(Debug)]
pub struct IdeaWorkspace {
    pub project_directory: PathBuf,
    pub repositories: Vec<PathBuf>,
    pub project_names: std::collections::BTreeMap<PathBuf, String>,
    /// Invalid mappings are reported even when the remaining roots can open.
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("Could not read IDEA workspace: {0}")]
    Io(#[from] io::Error),
    #[error("IDEA VCS configuration exceeds the 1 MiB limit")]
    TooLarge,
    #[error("Invalid IDEA VCS XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("IDEA VCS configuration is not UTF-8: {0}")]
    Encoding(#[from] std::string::FromUtf8Error),
    #[error("IDEA configuration has no VcsDirectoryMappings component")]
    MissingMappings,
}

/// `None` means this is an ordinary path, not an IDEA project. A broken or
/// unreadable configuration is an error, never an ordinary repository fallback.
/// Call from a worker: canonicalization follows Windows junctions.
pub fn import(path: &Path) -> Result<Option<IdeaWorkspace>, ImportError> {
    let config = if path.file_name().is_some_and(|name| name == "vcs.xml") {
        path.to_path_buf()
    } else if path.file_name().is_some_and(|name| name == ".idea") {
        path.join("vcs.xml")
    } else {
        path.join(".idea/vcs.xml")
    };
    let file = match fs::File::open(&config) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let project = config
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."));
    let project = strip_windows_verbatim_prefix(fs::canonicalize(project)?);
    let mut bytes = Vec::new();
    file.take(MAX_MAPPING_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MAPPING_BYTES {
        return Err(ImportError::TooLarge);
    }
    let text = String::from_utf8(bytes)?;
    resolve(&project, text.trim_start_matches('\u{feff}')).map(Some)
}

fn resolve(project: &Path, xml: &str) -> Result<IdeaWorkspace, ImportError> {
    let document = roxmltree::Document::parse(xml)?;
    let component = document
        .descendants()
        .find(|node| {
            node.has_tag_name("component") && node.attribute("name") == Some("VcsDirectoryMappings")
        })
        .ok_or(ImportError::MissingMappings)?;
    let mut imported = IdeaWorkspace {
        project_directory: project.to_path_buf(),
        repositories: Vec::new(),
        project_names: Default::default(),
        warnings: Vec::new(),
    };
    let mut seen = HashSet::new();
    for mapping in component
        .children()
        .filter(|node| node.has_tag_name("mapping") && node.attribute("vcs") == Some("Git"))
    {
        let directory = mapping.attribute("directory").unwrap_or("");
        match resolve_mapping(project, directory) {
            Ok((root, alias)) if seen.insert(root.clone()) => {
                imported.project_names.insert(
                    root.clone(),
                    alias
                        .file_name()
                        .unwrap_or(alias.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                );
                imported.repositories.push(root);
            }
            Ok(_) => {}
            Err(reason) => imported.warnings.push(format!("{directory}: {reason}")),
        }
    }
    Ok(imported)
}

fn resolve_mapping(project: &Path, directory: &str) -> Result<(PathBuf, PathBuf), String> {
    // Replace a leading path macro only: a literal '$' in a filename is valid.
    let path = if directory == "$PROJECT_DIR$" || directory.is_empty() {
        project.to_path_buf()
    } else if let Some(relative) = directory
        .strip_prefix("$PROJECT_DIR$/")
        .or_else(|| directory.strip_prefix("$PROJECT_DIR$\\"))
    {
        project.join(relative)
    } else if directory.starts_with('$') {
        return Err("unsupported IDEA path macro".into());
    } else {
        let path = Path::new(directory);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            project.join(path)
        }
    };
    let canonical =
        strip_windows_verbatim_prefix(fs::canonicalize(&path).map_err(|error| error.to_string())?);
    if !canonical.is_dir() {
        return Err("mapping is not a directory".into());
    }
    // A mapping can name a subdirectory of a working tree. Deduplicate by
    // working-tree root, never common gitdir: linked worktrees are independent.
    let root = canonical
        .ancestors()
        .find(|candidate| candidate.join(".git").exists())
        .map(Path::to_path_buf)
        .ok_or_else(|| "no Git working tree found".to_owned())?;
    let depth = canonical
        .strip_prefix(&root)
        .map_or(0, |suffix| suffix.components().count());
    let alias = path.ancestors().nth(depth).unwrap_or(&path).to_path_buf();
    Ok((root, alias))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(project: &Path, mappings: &str) {
        fs::create_dir_all(project.join(".idea")).unwrap();
        fs::write(
            project.join(".idea/vcs.xml"),
            format!(
                "<project><component name=\"VcsDirectoryMappings\">{mappings}</component></project>"
            ),
        )
        .unwrap();
    }

    #[test]
    fn imports_unicode_relative_external_and_duplicate_roots() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("中文 工作空间");
        fs::create_dir_all(project.join("后端/.git")).unwrap();
        fs::create_dir_all(project.join("后端/src")).unwrap();
        fs::create_dir_all(temp.path().join("前端/.git")).unwrap();
        config(
            &project,
            r#"<mapping directory="$PROJECT_DIR$/后端" vcs="Git"/>
               <mapping vcs="Git" directory="后端/src"/>
               <mapping directory="$PROJECT_DIR$/../前端" vcs="Git"/>
               <mapping directory="不存在" vcs="Git"/>
               <mapping directory="忽略" vcs="Subversion"/>"#,
        );
        let imported = import(&project).unwrap().unwrap();
        assert_eq!(
            imported.repositories,
            vec![
                strip_windows_verbatim_prefix(fs::canonicalize(project.join("后端")).unwrap()),
                strip_windows_verbatim_prefix(fs::canonicalize(temp.path().join("前端")).unwrap())
            ]
        );
        assert_eq!(imported.warnings.len(), 1);
    }

    #[test]
    fn keeps_linked_worktrees_distinct_and_decodes_xml_entities() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path();
        fs::create_dir_all(project.join("a&b")).unwrap();
        fs::write(project.join("a&b/.git"), "gitdir: ../common/worktrees/a").unwrap();
        fs::create_dir_all(project.join("other")).unwrap();
        fs::write(project.join("other/.git"), "gitdir: ../common/worktrees/b").unwrap();
        config(
            project,
            r#"<mapping directory="a&amp;b" vcs="Git"/><mapping directory="other" vcs="Git"/>"#,
        );
        assert_eq!(
            import(&project.join(".idea/vcs.xml"))
                .unwrap()
                .unwrap()
                .repositories
                .len(),
            2
        );
    }

    #[test]
    fn distinguishes_absent_invalid_and_empty_configurations() {
        let temp = tempfile::tempdir().unwrap();
        assert!(import(temp.path()).unwrap().is_none());
        config(
            temp.path(),
            r#"<mapping directory="$UNKNOWN$/x" vcs="Git"/>"#,
        );
        let imported = import(temp.path()).unwrap().unwrap();
        assert!(imported.repositories.is_empty());
        assert_eq!(imported.warnings.len(), 1);
        fs::write(temp.path().join(".idea/vcs.xml"), "<invalid").unwrap();
        assert!(matches!(import(temp.path()), Err(ImportError::Xml(_))));
        fs::write(temp.path().join(".idea/vcs.xml"), "<project/>").unwrap();
        assert!(matches!(
            import(temp.path()),
            Err(ImportError::MissingMappings)
        ));
    }

    #[test]
    fn accepts_root_mapping_and_rejects_oversized_xml() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        config(temp.path(), r#"<mapping directory="" vcs="Git"/>"#);
        let imported = import(temp.path()).unwrap().unwrap();
        assert_eq!(
            imported.project_names.values().collect::<Vec<_>>(),
            vec![
                &temp
                    .path()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            ]
        );
        assert_eq!(
            imported.repositories,
            vec![strip_windows_verbatim_prefix(
                fs::canonicalize(temp.path()).unwrap()
            )]
        );
        fs::write(
            temp.path().join(".idea/vcs.xml"),
            vec![b' '; MAX_MAPPING_BYTES as usize + 1],
        )
        .unwrap();
        assert!(matches!(import(temp.path()), Err(ImportError::TooLarge)));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn follows_directory_links_and_deduplicates_the_target() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("real/.git")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("real", temp.path().join("linked")).unwrap();
        #[cfg(windows)]
        {
            // Fixed relative names keep cmd independent of profile spelling.
            let result = std::process::Command::new("cmd")
                .current_dir(temp.path())
                .args(["/d", "/c", "mklink", "/J", "linked", "real"])
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
        }
        config(
            temp.path(),
            r#"<mapping directory="linked" vcs="Git"/><mapping directory="real" vcs="Git"/>"#,
        );
        let imported = import(temp.path()).unwrap().unwrap();
        assert_eq!(
            imported
                .project_names
                .values()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["linked"]
        );
        assert_eq!(
            imported.repositories,
            vec![strip_windows_verbatim_prefix(
                fs::canonicalize(temp.path().join("real")).unwrap()
            )]
        );
    }
}
