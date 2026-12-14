//! Bundled workspace skill, installed only into an explicitly selected skill root.
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

pub const SKILL_NAME: &str = "zhiyu-workspaces";
pub const SKILL_CONTENT: &str = include_str!("../../../../assets/skills/zhiyu-workspaces/SKILL.md");
pub const SKILL_ARCHIVE: &[u8] = include_bytes!("../../../../assets/skills/zhiyu-workspaces.zip");
const PREVIOUS_SKILL_CONTENT: &str =
    include_str!("../../../../assets/skills/compat/zhiyu-workspaces-v1.md");

/// Standard user discovery location documented by current Codex versions.
pub fn standard_skills_root() -> Result<PathBuf, String> {
    Ok(user_home()?.join(".agents").join("skills"))
}

/// Preserve this desktop host's established skill location where present.
/// The caller shows this path and lets the user select another supported root.
pub fn default_skills_root() -> Result<PathBuf, String> {
    if let Some(home) = std::env::var_os("CODEX_HOME").filter(|value| !value.is_empty()) {
        let home = PathBuf::from(home);
        validate_absolute(&home)?;
        return Ok(home.join("skills"));
    }
    let home = user_home()?;
    let legacy = home.join(".codex").join("skills");
    match fs::symlink_metadata(&legacy) {
        Ok(metadata) if metadata.is_dir() && !linked(&metadata) => Ok(legacy),
        Ok(_) => Err("已有 Codex 技能目录不是普通目录，请手动选择安装位置。".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok(home.join(".agents").join("skills"))
        }
        Err(error) => Err(format!("无法读取 Codex 技能目录：{error}")),
    }
}

fn user_home() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let value = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let value = std::env::var_os("HOME");
    let path = value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or("无法确定用户主目录，请手动选择技能安装位置。")?;
    validate_absolute(&path)?;
    Ok(path)
}

/// Returns the installed SKILL.md. It neither edits Codex configuration nor
/// installs a second copy in another discovery location.
pub fn install(skills_root: &Path) -> Result<PathBuf, String> {
    validate_absolute(skills_root)?;
    prepare_directory(skills_root)?;
    let directory = skills_root.join(SKILL_NAME);
    match fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return identical_installation(&directory);
        }
        Err(error) => return Err(format!("无法创建技能目录 {}：{error}", directory.display())),
    }
    check_directory(&directory)?;
    let destination = directory.join("SKILL.md");
    let mut staged = tempfile::NamedTempFile::new_in(&directory)
        .map_err(|error| format!("无法准备技能文件：{error}"))?;
    staged
        .write_all(SKILL_CONTENT.as_bytes())
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|error| format!("无法写入技能文件：{error}"))?;
    // Revalidate all components before publishing. Persist refuses any existing
    // destination instead of replacing another process's file.
    check_directory(&directory)?;
    staged
        .persist_noclobber(&destination)
        .map_err(|error| format!("技能文件未覆盖，请检查目录后重试：{}", error.error))?;
    Ok(destination)
}

/// Export the self-contained skill folder beneath the user-selected directory.
pub fn export(directory: &Path) -> Result<PathBuf, String> {
    install(directory)
}

fn validate_absolute(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err("请选择不含相对跳转的绝对技能目录。".into());
    }
    Ok(())
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn check_directory(path: &Path) -> Result<(), String> {
    for ancestor in path.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)
            .map_err(|error| format!("无法核对技能目录 {}：{error}", ancestor.display()))?;
        if !metadata.is_dir() || linked(&metadata) {
            return Err(format!(
                "技能目录包含链接或非目录，未安装：{}",
                ancestor.display()
            ));
        }
    }
    Ok(())
}

fn prepare_directory(path: &Path) -> Result<(), String> {
    let mut missing = Vec::new();
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(_) => {
                check_directory(ancestor)?;
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => missing.push(ancestor),
            Err(error) => return Err(format!("无法读取技能目录：{error}")),
        }
    }
    for directory in missing.into_iter().rev() {
        match fs::create_dir(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("无法创建技能目录：{error}")),
        }
        check_directory(directory)?;
    }
    check_directory(path)
}

fn identical_installation(directory: &Path) -> Result<PathBuf, String> {
    check_directory(directory)?;
    let entries = fs::read_dir(directory)
        .map_err(|error| error.to_string())?
        .collect::<io::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?;
    let destination = directory.join("SKILL.md");
    if entries.len() != 1 || entries[0].file_name() != "SKILL.md" {
        return Err("已存在同名技能目录，未覆盖；请选择其他位置或先人工核查。".into());
    }
    let metadata = fs::symlink_metadata(&destination).map_err(|error| error.to_string())?;
    if !metadata.is_file()
        || linked(&metadata)
        || (metadata.len() != SKILL_CONTENT.len() as u64
            && metadata.len() != PREVIOUS_SKILL_CONTENT.len() as u64)
    {
        return Err("已存在不同版本或用户修改的同名技能，未覆盖。".into());
    }
    let version = gitcomet_core::filesystem::DiskVersion::read_file(
        &destination,
        SKILL_CONTENT.len().max(PREVIOUS_SKILL_CONTENT.len()) as u64,
    )
    .map_err(|error| error.to_string())?;
    let contents = fs::read(&destination).map_err(|error| error.to_string())?;
    if contents == SKILL_CONTENT.as_bytes() {
        return Ok(destination);
    }
    if contents != PREVIOUS_SKILL_CONTENT.as_bytes() {
        return Err("已存在用户修改或无法识别的技能版本，未覆盖。".into());
    }
    check_directory(directory)?;
    gitcomet_core::filesystem::Filesystem::default()
        .save(
            &destination,
            SKILL_CONTENT.as_bytes(),
            Some(&version),
            false,
        )
        .map_err(|error| format!("技能更新未完成，已有文件已保留：{error}"))?;
    Ok(destination)
}

#[cfg(test)]
mod tests;
