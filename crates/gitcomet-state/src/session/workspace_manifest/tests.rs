use super::{
    MAX_MANIFEST_BYTES, WORKSPACE_MANIFEST_FILE, WorkspaceManifestLimits, decode_manifest,
    encode_workspaces, paths, refresh_candidate, scan_parent, validate_import_candidate,
};
use crate::session::{Workspace, WorkspaceProject, WorkspaceProjectUsage};
use gitcomet_core::services::CancellationToken;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn repository(path: &Path) {
    fs::create_dir_all(path.join(".git/objects")).unwrap();
    fs::write(path.join(".git/HEAD"), "ref: refs/heads/dev\n").unwrap();
}

fn workspace(name: &str, source: &Path, workdir: &Path, usage: WorkspaceProjectUsage) -> Workspace {
    let mut workspace = Workspace::native(name);
    let mut project = WorkspaceProject::existing(workdir.to_owned());
    project.name = "审批 项目".into();
    project.source = source.to_owned();
    project.usage = Some(usage);
    project.independent = usage == WorkspaceProjectUsage::Independent;
    project.managed = true;
    project.branch = Some("dev/私有分支提示".into());
    project.head = Some("private cached HEAD".into());
    workspace.repositories = vec![workdir.to_owned()];
    workspace.active_repository = Some(workdir.to_owned());
    workspace.projects = Some(vec![project]);
    workspace.changes_ui.draft = "private draft must not travel".into();
    workspace.layout.sidebar_width = Some(471);
    workspace
}

fn write_manifest(folder: &Path, workspaces: &[Workspace], base: &Path) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let file = folder.join(WORKSPACE_MANIFEST_FILE);
    fs::write(&file, encode_workspaces(workspaces, base).unwrap()).unwrap();
    file
}

#[test]
fn workspace_manifest_round_trip_keeps_groups_ids_and_unicode_without_private_session_data() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let source = root.join("来源 后端");
    let daily = root.join("日常开发/后端");
    let feature = root.join("功能开发/后端");
    for path in [&source, &daily, &feature] {
        repository(path);
    }
    let workspaces = [
        workspace(
            "日常开发",
            &source,
            &daily,
            WorkspaceProjectUsage::Independent,
        ),
        workspace(
            "功能开发",
            &source,
            &feature,
            WorkspaceProjectUsage::Independent,
        ),
    ];
    let bytes = encode_workspaces(&workspaces, &root).unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    for excluded in [
        "private draft",
        "private cached HEAD",
        "私有分支提示",
        "changes_ui",
        "extensions",
        "managed",
        "sidebar_width",
    ] {
        assert!(
            !text.contains(excluded),
            "private session field leaked: {excluded}"
        );
    }
    let candidates = decode_manifest(&bytes, &root.join(WORKSPACE_MANIFEST_FILE)).unwrap();
    assert_eq!(candidates.len(), 2);
    for (candidate, original) in candidates.iter().zip(&workspaces) {
        assert_eq!(candidate.workspace.id, original.id);
        assert_eq!(candidate.workspace.display_name(), original.display_name());
        assert_eq!(candidate.workspace.repositories, original.repositories);
        assert_eq!(
            candidate.workspace.active_repository,
            original.active_repository
        );
        let imported = &candidate.workspace.projects.as_ref().unwrap()[0];
        let before = &original.projects.as_ref().unwrap()[0];
        assert_eq!(imported.id, before.id);
        assert_eq!(imported.name, before.name);
        assert_eq!(imported.source, source);
        assert_eq!(imported.usage(), WorkspaceProjectUsage::Independent);
        assert!(!imported.managed);
        assert!(imported.branch.is_none() && imported.head.is_none());
        assert!(!candidate.workspace.restore_on_launch);
        assert!(candidate.workspace.changes_ui.draft.is_empty());
        assert!(candidate.blocking_errors.is_empty());
    }
    validate_import_candidate(&candidates[1], &[candidates[0].workspace.clone()]).unwrap();
}

#[test]
fn workspace_manifest_relative_paths_relocate_with_the_parent_and_external_sources_stay_absolute() {
    let temp = tempfile::tempdir().unwrap();
    let old = temp.path().join("旧位置");
    let moved = temp.path().join("新位置");
    let outside = temp.path().join("外部来源");
    repository(&outside);
    repository(&old.join("项目"));
    let mut saved = workspace(
        "可移动",
        &outside,
        &old.join("项目"),
        WorkspaceProjectUsage::Independent,
    );
    saved.directory = Some(old.clone());
    let bytes = encode_workspaces(&[saved], &old).unwrap();
    assert!(old.parent() == Some(temp.path()) && moved.parent() == Some(temp.path()));
    fs::rename(&old, &moved).unwrap();
    let decoded = decode_manifest(&bytes, &moved.join(WORKSPACE_MANIFEST_FILE)).unwrap();
    assert_eq!(
        decoded[0].workspace.directory,
        Some(paths::absolute(&moved).unwrap())
    );
    let project = &decoded[0].workspace.projects.as_ref().unwrap()[0];
    assert_eq!(
        project.workdir,
        paths::absolute(&moved.join("项目")).unwrap()
    );
    assert_eq!(project.source, paths::absolute(&outside).unwrap());
    assert!(decoded[0].missing_workdirs.is_empty());
}

#[test]
fn workspace_manifest_missing_directories_are_repairable_and_do_not_grant_directory_ownership() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let missing = root.join("尚未恢复的项目");
    let saved = workspace(
        "待恢复",
        &missing,
        &missing,
        WorkspaceProjectUsage::Original,
    );
    let bytes = encode_workspaces(&[saved], &root).unwrap();
    let decoded = decode_manifest(&bytes, &root.join(WORKSPACE_MANIFEST_FILE)).unwrap();
    assert_eq!(decoded[0].missing_workdirs, vec![missing.clone()]);
    assert!(!decoded[0].warnings.is_empty());
    assert!(decoded[0].blocking_errors.is_empty());
    validate_import_candidate(&decoded[0], &[]).unwrap();
    assert!(
        !missing.exists(),
        "decoding must not prepare a missing directory"
    );
    assert!(!decoded[0].workspace.projects.as_ref().unwrap()[0].managed);
}

#[test]
fn workspace_manifest_preserves_empty_spaces_and_accepts_utf8_bom() {
    let temp = tempfile::tempdir().unwrap();
    let empty = Workspace::native("尚未添加项目");
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend(encode_workspaces(&[empty.clone()], temp.path()).unwrap());
    let decoded = decode_manifest(&bytes, &temp.path().join(WORKSPACE_MANIFEST_FILE)).unwrap();
    assert_eq!(decoded[0].workspace.id, empty.id);
    assert!(decoded[0].workspace.projects.as_ref().unwrap().is_empty());
    validate_import_candidate(&decoded[0], &[]).unwrap();
    assert!(encode_workspaces(&[Workspace::new(Vec::new())], temp.path()).is_err());
}

#[cfg(windows)]
#[test]
fn workspace_manifest_preserves_projects_on_an_unmounted_windows_volume() {
    let missing_volume = (b'A'..=b'Z')
        .map(|letter| PathBuf::from(format!("{}:/", char::from(letter))))
        .find(|root| {
            fs::canonicalize(root).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && fs::symlink_metadata(root)
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        });
    let Some(volume) = missing_volume else {
        // This host has no absent volume with which to exercise the boundary.
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let missing = volume.join("code/./临时/../项目 未恢复");
    let normalized = volume.join("code/项目 未恢复");
    let saved = workspace(
        "另一台机器的空间",
        &missing,
        &missing,
        WorkspaceProjectUsage::Original,
    );
    let bytes = encode_workspaces(&[saved.clone()], temp.path()).unwrap();
    let decoded = decode_manifest(&bytes, &temp.path().join(WORKSPACE_MANIFEST_FILE)).unwrap();
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].workspace.id, saved.id);
    assert_eq!(decoded[0].missing_workdirs, vec![normalized.clone()]);
    let imported = &decoded[0].workspace.projects.as_ref().unwrap()[0];
    assert_eq!(imported.source, normalized);
    assert_eq!(imported.workdir, normalized);
    assert!(!imported.managed);
    assert!(decoded[0].blocking_errors.is_empty());
    validate_import_candidate(&decoded[0], &[]).unwrap();
    assert!(
        fs::symlink_metadata(&volume)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    );
    assert!(
        fs::symlink_metadata(&missing)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    );
}

#[test]
fn workspace_manifest_rejects_version_escape_and_duplicate_project_records() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let project = root.join("项目");
    repository(&project);
    let bytes = encode_workspaces(
        &[workspace(
            "校验",
            &project,
            &project,
            WorkspaceProjectUsage::Original,
        )],
        &root,
    )
    .unwrap();
    let valid: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    for broken in [
        {
            let mut value = valid.clone();
            value["format_version"] = 9.into();
            value
        },
        {
            let mut value = valid.clone();
            value["workspaces"][0]["projects"][0]["workdir"] = "../其他项目".into();
            value
        },
        {
            let mut value = valid.clone();
            value["workspaces"][0]["projects"][0]["source"] = "C:relative".into();
            value
        },
        {
            let mut value = valid.clone();
            let duplicate = value["workspaces"][0]["projects"][0].clone();
            value["workspaces"][0]["projects"]
                .as_array_mut()
                .unwrap()
                .push(duplicate);
            value
        },
    ] {
        assert!(
            decode_manifest(
                &serde_json::to_vec(&broken).unwrap(),
                &root.join(WORKSPACE_MANIFEST_FILE)
            )
            .is_err()
        );
    }
    assert!(
        decode_manifest(
            &vec![b' '; MAX_MANIFEST_BYTES as usize + 1],
            &root.join(WORKSPACE_MANIFEST_FILE)
        )
        .is_err()
    );
}

#[test]
fn workspace_manifest_admission_allows_explicit_original_sharing_but_refuses_any_independent_overlap()
 {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let path = root.join("同一实际目录");
    repository(&path);
    let first = workspace("原目录甲", &path, &path, WorkspaceProjectUsage::Original);
    let second = workspace("原目录乙", &path, &path, WorkspaceProjectUsage::Original);
    let decoded = decode_manifest(
        &encode_workspaces(&[first, second], &root).unwrap(),
        &root.join(WORKSPACE_MANIFEST_FILE),
    )
    .unwrap();
    validate_import_candidate(&decoded[1], &[decoded[0].workspace.clone()]).unwrap();
    assert!(validate_import_candidate(&decoded[0], &[decoded[0].workspace.clone()]).is_err());
    let mut candidate = decoded[1].clone();
    candidate.workspace.projects.as_mut().unwrap()[0].usage =
        Some(WorkspaceProjectUsage::Independent);
    assert!(validate_import_candidate(&candidate, &[decoded[0].workspace.clone()]).is_err());
    let mut existing = decoded[0].workspace.clone();
    existing.projects.as_mut().unwrap()[0].usage = Some(WorkspaceProjectUsage::Independent);
    assert!(validate_import_candidate(&decoded[1], &[existing]).is_err());
}

#[test]
fn workspace_manifest_refresh_detects_a_private_directory_replaced_by_a_linked_worktree() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let source = root.join("source");
    let linked = root.join("linked");
    repository(&source);
    fs::create_dir(&linked).unwrap();
    let saved = workspace(
        "声明独立",
        &source,
        &linked,
        WorkspaceProjectUsage::Independent,
    );
    let decoded = decode_manifest(
        &encode_workspaces(&[saved], &root).unwrap(),
        &root.join(WORKSPACE_MANIFEST_FILE),
    )
    .unwrap();
    assert!(
        decoded[0].blocking_errors.is_empty(),
        "missing Git metadata remains a repairable record"
    );
    fs::write(
        linked.join(".git"),
        "gitdir: ../source/.git/worktrees/linked\n",
    )
    .unwrap();
    let refreshed = refresh_candidate(&decoded[0], &CancellationToken::new()).unwrap();
    assert!(!refreshed.blocking_errors.is_empty());
    assert!(validate_import_candidate(&refreshed, &[]).is_err());
    assert_eq!(
        fs::read_to_string(linked.join(".git")).unwrap(),
        "gitdir: ../source/.git/worktrees/linked\n"
    );
}

#[test]
fn workspace_manifest_scan_keeps_valid_groups_when_other_entries_or_files_are_invalid() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let project = root.join("代码");
    repository(&project);
    let saved = workspace(
        "有效空间",
        &project,
        &project,
        WorkspaceProjectUsage::Original,
    );
    let mut value: serde_json::Value =
        serde_json::from_slice(&encode_workspaces(&[saved.clone()], &root).unwrap()).unwrap();
    value["workspaces"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name":"缺少身份"}));
    fs::write(
        root.join(WORKSPACE_MANIFEST_FILE),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
    fs::create_dir(root.join("损坏")).unwrap();
    fs::write(root.join("损坏").join(WORKSPACE_MANIFEST_FILE), b"{broken").unwrap();
    let found = scan_parent(
        &root,
        WorkspaceManifestLimits::default(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(found.candidates.len(), 1);
    assert_eq!(found.candidates[0].workspace.id, saved.id);
    assert_eq!(found.issues.len(), 2);
    assert!(!found.incomplete);
}

#[test]
fn workspace_manifest_scan_deduplicates_identity_and_exposes_conflicting_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    let project = root.join("project");
    repository(&project);
    let saved = workspace(
        "同一空间",
        &project,
        &project,
        WorkspaceProjectUsage::Original,
    );
    write_manifest(&root, &[saved.clone()], &root);
    write_manifest(&root.join("重复"), &[saved.clone()], &root.join("重复"));
    let found = scan_parent(
        &root,
        WorkspaceManifestLimits::default(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(found.candidates.len(), 1);
    let mut changed = saved;
    changed.custom_name = Some("不同配置".into());
    write_manifest(&root.join("冲突"), &[changed], &root.join("冲突"));
    let found = scan_parent(
        &root,
        WorkspaceManifestLimits::default(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(found.candidates.len(), 2);
    assert!(
        found
            .candidates
            .iter()
            .all(|candidate| !candidate.blocking_errors.is_empty())
    );
}

#[test]
fn workspace_manifest_scan_is_bounded_cancellable_and_does_not_guess_git_project_groups() {
    let temp = tempfile::tempdir().unwrap();
    let root = paths::absolute(temp.path()).unwrap();
    repository(&root.join("普通 Git 项目"));
    fs::write(
        root.join("old.project.json"),
        br#"{"workspaces":[{"name":"not a workspace manifest"}]}"#,
    )
    .unwrap();
    let none = scan_parent(
        &root,
        WorkspaceManifestLimits::default(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(none.candidates.is_empty());
    assert!(!root.join(WORKSPACE_MANIFEST_FILE).exists());
    let limited = scan_parent(
        &root,
        WorkspaceManifestLimits {
            directories: 0,
            ..Default::default()
        },
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(limited.incomplete && limited.candidates.is_empty());
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert!(scan_parent(&root, WorkspaceManifestLimits::default(), &cancel).is_err());
}

#[cfg(unix)]
fn directory_link(_fixture: &Path, target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn directory_link(fixture: &Path, target: &Path, link: &Path) {
    use std::os::windows::process::CommandExt as _;
    assert!(target.starts_with(fixture) && link.starts_with(fixture));
    let script = fixture.join("create-junction.ps1");
    fs::write(&script, b"param([string]$Link,[string]$Target)\nNew-Item -ItemType Junction -Path $Link -Target $Target -ErrorAction Stop | Out-Null\n").unwrap();
    let result = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg("-Link")
        .arg(link)
        .arg("-Target")
        .arg(target)
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn workspace_manifest_scan_does_not_follow_directory_links_or_relative_path_escapes() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = paths::absolute(temp.path()).unwrap();
    let root = fixture.join("选择的父目录");
    let outside = fixture.join("外部空间");
    fs::create_dir(&root).unwrap();
    repository(&outside.join("project"));
    let saved = workspace(
        "外部",
        &outside.join("project"),
        &outside.join("project"),
        WorkspaceProjectUsage::Original,
    );
    write_manifest(&outside, &[saved.clone()], &outside);
    directory_link(&fixture, &outside, &root.join("关联目录"));
    let found = scan_parent(
        &root,
        WorkspaceManifestLimits::default(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(
        found.candidates.is_empty(),
        "linked child directories are outside discovery's scope"
    );
    let mut value: serde_json::Value =
        serde_json::from_slice(&encode_workspaces(&[saved], &outside).unwrap()).unwrap();
    value["workspaces"][0]["projects"][0]["source"] = "关联目录/project".into();
    value["workspaces"][0]["projects"][0]["workdir"] = "关联目录/project".into();
    assert!(
        decode_manifest(
            &serde_json::to_vec(&value).unwrap(),
            &root.join(WORKSPACE_MANIFEST_FILE)
        )
        .is_err()
    );
}
