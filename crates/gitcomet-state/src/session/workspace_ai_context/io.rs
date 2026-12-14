//! Worker-only observations and conditional, atomic writes of reviewed files.
use crate::session::{
    Workspace, WorkspaceId,
    workspace_ai_context::{
        self as ai, AiContextBundle, AiContextRequest, EntryKind, GuidePlan, PathComparison,
    },
};
use gitcomet_core::{
    filesystem::{DirectoryIdentity, DiskVersion, Filesystem},
    services::CancellationToken,
};
use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

const FILE_LIMIT: u64 = 8 * 1024 * 1024;
mod sync;
pub use sync::synchronize;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Before {
    bytes: Option<Vec<u8>>,
    version: Option<DiskVersion>,
}

impl Before {
    fn read(path: &Path) -> Result<Self, String> {
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    bytes: None,
                    version: None,
                });
            }
            Err(error) => return Err(format!("无法读取 {}：{error}", path.display())),
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > FILE_LIMIT {
            return Err(format!(
                "{} 不是可安全预览的普通文件，或文件超过 8 MiB；没有覆盖。",
                path.display()
            ));
        }
        let version =
            DiskVersion::read_file(path, FILE_LIMIT).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|error| error.to_string())?
            .take(FILE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > FILE_LIMIT
            || DiskVersion::read_file(path, FILE_LIMIT).map_err(|error| error.to_string())?
                != version
        {
            return Err("读取期间文件已改变，请重新预览。".into());
        }
        Ok(Self {
            bytes: Some(bytes),
            version: Some(version),
        })
    }

    pub fn text(&self) -> Result<Option<&str>, String> {
        self.bytes
            .as_deref()
            .map(std::str::from_utf8)
            .transpose()
            .map_err(|_| "已有文件不是 UTF-8 文本，请先人工核查；没有覆盖。".into())
    }

    fn unchanged(&self, path: &Path) -> Result<(), String> {
        if Self::read(path)? == *self {
            Ok(())
        } else {
            Err(format!(
                "{} 在预览后已改变，请重新预览；当前内容已保留。",
                path.display()
            ))
        }
    }
}

pub struct Preview {
    pub chosen_entry: PathBuf,
    pub entry: PathBuf,
    identity: DirectoryIdentity,
    namespace: Vec<(PathBuf, Option<DirectoryIdentity>)>,
    pub bundle: AiContextBundle,
    pub guide: GuidePlan,
    index_before: Before,
    guide_before: Before,
    pub warnings: Vec<String>,
}

impl Preview {
    pub fn index_path(&self) -> PathBuf {
        self.entry
            .join(ai::AI_CONTEXT_DIRECTORY)
            .join(ai::AI_INDEX_FILE)
    }
    pub fn guide_path(&self) -> PathBuf {
        self.entry
            .join(ai::AI_CONTEXT_DIRECTORY)
            .join(ai::AI_GUIDE_FILE)
    }
    pub fn index_before_text(&self) -> Result<Option<&str>, String> {
        self.index_before.text()
    }

    fn check_directory(&self) -> Result<(), String> {
        let resolved = fs::canonicalize(&self.chosen_entry)
            .map_err(|error| format!("入口目录已不可用：{error}"))?;
        if resolved != self.entry
            || DirectoryIdentity::read(&self.entry).map_err(|error| error.to_string())?
                != self.identity
        {
            return Err("入口目录在预览后已被替换或指向其他位置，请重新选择并预览。".into());
        }
        for (path, expected) in &self.namespace {
            let current = namespace_identity(path)?;
            if expected.is_some() && &current != expected {
                return Err("AI 索引目录在预览后被替换，请重新预览。".into());
            }
        }
        Ok(())
    }

    fn check_before(&self) -> Result<(), String> {
        self.check_directory()?;
        self.index_before.unchanged(&self.index_path())?;
        self.guide_before.unchanged(&self.guide_path())
    }
}

pub fn preview(
    chosen_entry: PathBuf,
    kind: EntryKind,
    selected: Vec<WorkspaceId>,
    mut spaces: Vec<Workspace>,
    token: &CancellationToken,
) -> Result<Preview, String> {
    check_cancel(token)?;
    if selected.is_empty() {
        return Err("请先勾选工作空间。".into());
    }
    let entry =
        fs::canonicalize(&chosen_entry).map_err(|error| format!("无法打开入口目录：{error}"))?;
    let identity = DirectoryIdentity::read(&entry)
        .map_err(|error| format!("入口不是可用的实际目录：{error}"))?;
    let namespace = [entry.join(".zhiyu"), entry.join(ai::AI_CONTEXT_DIRECTORY)]
        .into_iter()
        .map(|path| namespace_identity(&path).map(|identity| (path, identity)))
        .collect::<Result<Vec<_>, _>>()?;
    let mut warnings = Vec::new();
    for space in &mut spaces {
        if !selected.contains(&space.id) {
            continue;
        }
        for project in space.projects.iter_mut().flatten() {
            check_cancel(token)?;
            resolve_path(
                &mut project.source,
                "来源目录",
                &project.name,
                &mut warnings,
            );
            resolve_path(
                &mut project.workdir,
                "实际工作目录",
                &project.name,
                &mut warnings,
            );
        }
    }
    let bundle = ai::generate_ai_context(
        &spaces,
        AiContextRequest {
            entry: &entry,
            kind,
            selected_workspace_ids: &selected,
            path_comparison: if cfg!(windows) {
                PathComparison::AsciiCaseInsensitive
            } else {
                PathComparison::Exact
            },
        },
    )?;
    if bundle.index.workspaces.is_empty() {
        return Err("所选空间没有与此单项目入口匹配的项目。请选择来源目录或实际工作目录，或改用父目录入口。".into());
    }
    let index_before = Before::read(&entry.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_INDEX_FILE))?;
    verify_index(&index_before)?;
    let guide_before = Before::read(&entry.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_GUIDE_FILE))?;
    let guide = ai::plan_workspace_guide(guide_before.text()?)?;
    warnings.push("导出只写入枝域 Git 专用索引与说明，不修改项目的 AGENTS.md 或 AGENTS.override.md；AI 需显式读取说明或接收复制的上下文。".into());
    check_cancel(token)?;
    let preview = Preview {
        chosen_entry,
        entry,
        identity,
        namespace,
        bundle,
        guide,
        index_before,
        guide_before,
        warnings,
    };
    preview.check_before()?;
    Ok(preview)
}

fn namespace_identity(path: &Path) -> Result<Option<DirectoryIdentity>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("无法读取 AI 索引目录 {}：{error}", path.display())),
    };
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let linked = metadata.file_type().is_symlink();
    if !metadata.is_dir() || linked {
        return Err(format!(
            "AI 索引目录不是普通目录，未写入：{}",
            path.display()
        ));
    }
    DirectoryIdentity::read(path)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn resolve_path(path: &mut PathBuf, label: &str, name: &str, warnings: &mut Vec<String>) {
    match fs::canonicalize(&*path) {
        Ok(resolved) if resolved.is_dir() => *path = resolved,
        Ok(_) => warnings.push(format!(
            "{name}：{label}不是目录（{}）；映射保留，使用前需修复。",
            path.display()
        )),
        Err(error) => warnings.push(format!(
            "{name}：{label}不可用（{}）：{error}；映射保留。",
            path.display()
        )),
    }
}

fn verify_index(before: &Before) -> Result<(), String> {
    let Some(bytes) = &before.bytes else {
        return Ok(());
    };
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| "已有同名索引无法识别，不会覆盖；请选择其他入口或先人工处理。".to_owned())?;
    if value.get("format").and_then(|v| v.as_str()) != Some(ai::AI_INDEX_FORMAT)
        || value.get("format_version").and_then(|v| v.as_u64()) != Some(1)
    {
        return Err("同名索引不属于本应用支持的 AI 入口，不会覆盖。".into());
    }
    Ok(())
}

fn check_cancel(token: &CancellationToken) -> Result<(), String> {
    token
        .check_cancelled()
        .map_err(|_| "操作已取消，尚未开始的写入不会执行。".into())
}

pub struct ExportResult {
    pub written: Vec<PathBuf>,
    pub error: Option<String>,
}

pub fn export(
    preview: &Preview,
    filesystem: &Mutex<Filesystem>,
    token: &CancellationToken,
) -> ExportResult {
    let mut written = Vec::new();
    let result = export_checked(preview, filesystem, token, &mut written);
    ExportResult {
        written,
        error: result.err(),
    }
}

fn export_checked(
    preview: &Preview,
    filesystem: &Mutex<Filesystem>,
    token: &CancellationToken,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    check_cancel(token)?;
    preview.check_before()?;
    let mut filesystem = filesystem
        .lock()
        .map_err(|_| "文件服务当前不可用，请重新预览后再试。".to_owned())?;
    check_cancel(token)?;
    preview.check_before()?;
    for (path, _) in &preview.namespace {
        if namespace_identity(path)?.is_none() {
            fs::create_dir(path)
                .map_err(|error| format!("无法创建 AI 索引目录 {}：{error}", path.display()))?;
        }
    }
    preview.check_directory()?;
    check_cancel(token)?;
    save(
        &mut filesystem,
        &preview.index_path(),
        &preview.bundle.json,
        &preview.index_before,
        written,
    )?;
    check_cancel(token)?;
    preview.check_directory()?;
    preview.guide_before.unchanged(&preview.guide_path())?;
    check_cancel(token)?;
    save(
        &mut filesystem,
        &preview.guide_path(),
        preview.guide.after.as_bytes(),
        &preview.guide_before,
        written,
    )
}

fn save(
    filesystem: &mut Filesystem,
    path: &Path,
    bytes: &[u8],
    before: &Before,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    if before.bytes.as_deref() == Some(bytes) {
        return Ok(());
    }
    filesystem
        .save(path, bytes, before.version.as_ref(), false)
        .map_err(|error| format!("写入 {} 失败：{error}；请重新预览后再试。", path.display()))?;
    written.push(path.to_owned());
    Ok(())
}
