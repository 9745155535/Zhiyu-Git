//! Naming policy for new copies. Existing workdirs are never derived again.
use super::WorkspaceId;
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

mod default_directory;
pub use default_directory::common_source_directory;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceCopyLocation {
    pub root: PathBuf,
    pub workspace_name: String,
}

/// Frozen naming inputs in a v2 receipt, unaffected by later catalog renames.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkspaceCopyLayout {
    pub root: PathBuf,
    pub workspace_name: String,
    pub project_name: String,
}

/// Pure naming shared by preparation and UI previews. This does not reserve a
/// directory or validate filesystem ownership; preparation still performs all
/// admission checks before creating anything.
pub fn workspace_copy_destination(
    receipt_root: &Path,
    layout: Option<&WorkspaceCopyLayout>,
    workspace: WorkspaceId,
    project: Uuid,
    checkout: Uuid,
) -> io::Result<PathBuf> {
    match layout {
        Some(layout) => layout.workdir(workspace, project, checkout),
        None => {
            validate_absolute(receipt_root)?;
            Ok(receipt_root
                .join(workspace.to_string())
                .join(checkout.to_string()))
        }
    }
}

impl WorkspaceCopyLayout {
    pub fn new(location: &WorkspaceCopyLocation, project_name: &str) -> Self {
        Self {
            root: location.root.clone(),
            workspace_name: location.workspace_name.clone(),
            project_name: project_name.to_owned(),
        }
    }

    pub fn workdir(
        &self,
        workspace: WorkspaceId,
        project: Uuid,
        checkout: Uuid,
    ) -> io::Result<PathBuf> {
        validate_absolute(&self.root)?;
        let container = format!(
            "{}-{}",
            directory_name(&self.workspace_name),
            short_id(workspace.as_uuid())
        );
        let directory = format!(
            "{}-{}-{checkout}",
            directory_name(&self.project_name),
            short_id(project)
        );
        let path = self.root.join(container).join(directory);
        #[cfg(windows)]
        if path.as_os_str().encode_wide().count() > 240 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose a shorter workspace copy root (the complete project path exceeds 240 characters)",
            ));
        }
        Ok(path)
    }
}

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

fn short_id(id: Uuid) -> String {
    id.simple().to_string()[..12].to_owned()
}

/// Keep Chinese readable; separators, Windows device names and trailing dots
/// cannot become filesystem control syntax. The suffix always contains IDs.
fn directory_name(name: &str) -> String {
    let mut value = String::new();
    let mut units = 0;
    for character in name.trim().chars() {
        let character = if character.is_control() || "<>:\"/\\|?*".contains(character) {
            '_'
        } else {
            character
        };
        units += character.len_utf16();
        if units > 24 {
            break;
        }
        value.push(character);
    }
    let value = value.trim_matches([' ', '.']);
    if value.is_empty() {
        return "workspace".to_owned();
    }
    // CON.txt-<id> is still a Windows device name: inspect before the dot.
    let stem = value
        .split('.')
        .next()
        .unwrap()
        .trim_end()
        .to_ascii_uppercase();
    let numbered_device = ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered_device {
        format!("_{value}")
    } else {
        value.to_owned()
    }
}

pub(crate) fn validate_absolute(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::CurDir | Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Workspace copy paths must be normalized absolute paths",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_names_are_bounded_safe_and_branch_independent() {
        let root = tempfile::tempdir().unwrap();
        let layout = WorkspaceCopyLayout::new(
            &WorkspaceCopyLocation {
                root: root.path().to_owned(),
                workspace_name: "中文开发 / CON:<test> .".into(),
            },
            "后端 / ..\\ NUL:? 🧪 很长很长很长很长很长很长",
        );
        let checkout = Uuid::new_v4();
        let result = layout
            .workdir(WorkspaceId::new(), Uuid::new_v4(), checkout)
            .unwrap();
        assert_eq!(result.parent().unwrap().parent(), Some(root.path()));
        assert!(result.to_string_lossy().contains("中文开发"));
        assert!(
            result
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with(&checkout.to_string())
        );
        assert!(!result.exists());
        assert_eq!(directory_name("CON.txt"), "_CON.txt");
        assert_eq!(directory_name("com1.log"), "_com1.log");
        assert_eq!(directory_name(" . "), "workspace");
    }
    #[test]
    fn destination_resolver_keeps_default_and_external_naming_without_creating_paths() {
        let directory = tempfile::tempdir().unwrap();
        let receipts = directory.path().join("原始 收据根");
        let workspace = WorkspaceId::new();
        let project = Uuid::new_v4();
        let checkout = Uuid::new_v4();
        assert_eq!(
            workspace_copy_destination(&receipts, None, workspace, project, checkout).unwrap(),
            receipts
                .join(workspace.to_string())
                .join(checkout.to_string())
        );
        let location = WorkspaceCopyLocation {
            root: directory.path().join("中文 副本根"),
            workspace_name: "开发 / 同名空间".into(),
        };
        let layout = WorkspaceCopyLayout::new(&location, "后端 / 项目");
        let actual =
            workspace_copy_destination(&receipts, Some(&layout), workspace, project, checkout)
                .unwrap();
        assert_eq!(
            actual,
            layout.workdir(workspace, project, checkout).unwrap()
        );
        assert!(actual.starts_with(&location.root));
        assert!(!actual.starts_with(&receipts));
        assert!(!receipts.exists() && !location.root.exists());
        assert!(
            workspace_copy_destination(Path::new("relative"), None, workspace, project, checkout)
                .is_err()
        );
    }
}
