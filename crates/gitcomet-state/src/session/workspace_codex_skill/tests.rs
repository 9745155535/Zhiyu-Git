use super::*;

#[test]
fn installs_a_complete_skill_and_repeats_without_rewriting() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("中文 技能").join("skills");
    let path = install(&root).unwrap();
    assert_eq!(path, root.join(SKILL_NAME).join("SKILL.md"));
    let metadata = fs::metadata(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), SKILL_CONTENT);
    assert_eq!(install(&root).unwrap(), path);
    assert_eq!(
        fs::metadata(path).unwrap().modified().unwrap(),
        metadata.modified().unwrap()
    );
    assert!(!root.join("AGENTS.md").exists());
}

#[test]
fn export_contains_only_the_skill_and_preserves_other_skills() {
    let temp = tempfile::tempdir().unwrap();
    let unrelated = temp.path().join("other-skill");
    fs::create_dir(&unrelated).unwrap();
    fs::write(unrelated.join("SKILL.md"), "user content").unwrap();
    let path = export(temp.path()).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), SKILL_CONTENT);
    assert_eq!(
        fs::read_to_string(unrelated.join("SKILL.md")).unwrap(),
        "user content"
    );
}

#[test]
fn conflicting_or_partial_installations_are_not_overwritten() {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join(SKILL_NAME);
    fs::create_dir(&destination).unwrap();
    assert!(install(temp.path()).is_err());
    fs::write(destination.join("SKILL.md"), "user version").unwrap();
    assert!(install(temp.path()).is_err());
    assert_eq!(
        fs::read_to_string(destination.join("SKILL.md")).unwrap(),
        "user version"
    );
    fs::write(destination.join("SKILL.md"), SKILL_CONTENT).unwrap();
    fs::write(destination.join("notes.txt"), "preserve").unwrap();
    assert!(install(temp.path()).is_err());
    assert_eq!(
        fs::read_to_string(destination.join("notes.txt")).unwrap(),
        "preserve"
    );
}

#[test]
fn relative_or_file_roots_are_rejected() {
    assert!(install(Path::new("relative/skills")).is_err());
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("not-a-directory");
    fs::write(&file, "keep").unwrap();
    assert!(install(&file).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep");
    assert!(install(&temp.path().join(".. ").join("..").join("skills")).is_err());
}

#[test]
fn known_original_skill_updates_but_customized_previous_skill_is_preserved() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join(SKILL_NAME);
    fs::create_dir(&directory).unwrap();
    let path = directory.join("SKILL.md");
    fs::write(&path, PREVIOUS_SKILL_CONTENT).unwrap();
    assert_eq!(install(temp.path()).unwrap(), path);
    assert_eq!(fs::read_to_string(&path).unwrap(), SKILL_CONTENT);
    let modified = format!("{PREVIOUS_SKILL_CONTENT}\n用户自己的约定\n");
    fs::write(&path, &modified).unwrap();
    assert!(install(temp.path()).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), modified);
}

#[cfg(unix)]
#[test]
fn linked_roots_and_skill_files_are_rejected() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("real");
    fs::create_dir(&real).unwrap();
    let alias = temp.path().join("alias");
    symlink(&real, &alias).unwrap();
    assert!(install(&alias).is_err());
    let skill = real.join(SKILL_NAME);
    fs::create_dir(&skill).unwrap();
    let original = real.join("original.md");
    fs::write(&original, SKILL_CONTENT).unwrap();
    symlink(&original, skill.join("SKILL.md")).unwrap();
    assert!(install(&real).is_err());
}

#[cfg(windows)]
#[test]
fn junction_roots_are_rejected_without_writing_the_target() {
    use std::os::windows::process::CommandExt;
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("实际技能");
    fs::create_dir(&real).unwrap();
    let alias = temp.path().join("链接技能");
    let output = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&alias)
        .arg(&real)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(install(&alias).is_err());
    assert_eq!(fs::read_dir(&real).unwrap().count(), 0);
}
