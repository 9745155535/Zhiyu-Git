use super::invalid;
use gitcomet_core::services::Result;
use std::path::{Component, Path, PathBuf};

/// Resolve existing ancestors too, so a missing child of a junction has one identity.
pub(super) fn absolute(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid("Workspace paths must be absolute"));
    }
    if path.components().count() > 256 {
        return Err(invalid("Workspace path has too many components"));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !clean.pop() {
                    return Err(invalid("Workspace path escapes its filesystem root"));
                }
            }
            component => clean.push(component.as_os_str()),
        }
    }
    let mut ancestor = clean.as_path();
    let mut tail = Vec::new();
    loop {
        match std::fs::canonicalize(ancestor) {
            Ok(resolved) => {
                let mut resolved =
                    gitcomet_core::path_utils::strip_windows_verbatim_prefix(resolved);
                for component in tail.iter().rev() {
                    resolved.push(component);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::symlink_metadata(ancestor) {
                    Ok(metadata) if is_link(&metadata) => {
                        return Err(invalid(
                            "Workspace path traverses an unresolved directory link",
                        ));
                    }
                    Ok(_) => {}
                    Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
                    Err(cause) => return Err(cause.into()),
                }
                let Some(name) = ancestor.file_name() else {
                    // A portable workspace can refer to a volume that is not
                    // mounted on this machine. Keep its absolute spelling so
                    // the project remains repairable, rather than dropping it.
                    if ancestor.has_root() && ancestor.parent().is_none() {
                        return Ok(gitcomet_core::path_utils::strip_windows_verbatim_prefix(
                            clean,
                        ));
                    }
                    return Err(error.into());
                };
                tail.push(name.to_owned());
                let Some(parent) = ancestor.parent() else {
                    return Err(error.into());
                };
                ancestor = parent;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub(super) fn decode(value: &str, base: &Path) -> Result<PathBuf> {
    if value.is_empty() || value.len() > 32768 || value.chars().any(char::is_control) {
        return Err(invalid(
            "A workspace path is empty, oversized, or contains control characters",
        ));
    }
    if value.starts_with(r"\\?\") || value.starts_with(r"\\.\") {
        return Err(invalid("Device paths are not portable workspace paths"));
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return absolute(path);
    }
    if value.contains('\\') || value.as_bytes().get(1) == Some(&b':') {
        return Err(invalid(
            "A relative workspace path must use portable path components",
        ));
    }
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir))
    {
        return Err(invalid(
            "A relative workspace path must not escape its manifest directory",
        ));
    }
    let resolved = absolute(&base.join(path))?;
    if !key(&resolved).starts_with(key(base)) {
        return Err(invalid(
            "A relative workspace path resolves outside its manifest directory",
        ));
    }
    Ok(resolved)
}

pub(super) fn encode(path: &Path, base: &Path) -> Result<String> {
    let resolved = absolute(path)?;
    let value =
        if let Ok(relative) = resolved.strip_prefix(base) {
            if relative.as_os_str().is_empty() {
                ".".to_owned()
            } else {
                let mut names = Vec::new();
                for component in relative.components() {
                    names.push(component.as_os_str().to_str().ok_or_else(|| {
                        invalid("A workspace path cannot be represented as Unicode")
                    })?);
                }
                names.join("/")
            }
        } else {
            resolved
                .to_str()
                .ok_or_else(|| invalid("A workspace path cannot be represented as Unicode"))?
                .to_owned()
        };
    if value.chars().any(char::is_control) {
        return Err(invalid("Workspace paths cannot contain control characters"));
    }
    Ok(value)
}

pub(super) fn key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let path = gitcomet_core::path_utils::strip_windows_verbatim_prefix(path.to_owned());
        PathBuf::from(path.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

pub(super) fn is_link(metadata: &std::fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}
