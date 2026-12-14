use super::*;
use gitcomet_core::filesystem::Filesystem;
use gitcomet_state::session::{
    Workspace, WorkspaceProject, WorkspaceProjectUsage, workspace_ai_context as ai,
};
use std::{fs, path::Path, sync::Mutex};

fn spaces(root: &Path) -> Vec<Workspace> {
    ["日常开发", "功能开发"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let mut space = Workspace::native(name);
            let source = root.join("原项目 中文");
            let workdir = root.join(format!("空间{index}")).join("后端");
            fs::create_dir_all(&source).unwrap();
            fs::create_dir_all(&workdir).unwrap();
            let mut project = WorkspaceProject::existing(source.clone());
            project.name = "后端".into();
            project.workdir = workdir.clone();
            project.usage = Some(WorkspaceProjectUsage::Independent);
            space.projects = Some(vec![project]);
            space.repositories = vec![workdir];
            space
        })
        .collect()
}

#[test]
fn workspace_ai_preview_supports_parent_and_single_project_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let spaces = spaces(&root);
    let selected = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    let token = CancellationToken::new();
    for (kind, entry) in [
        (EntryKind::ParentDirectory, root.clone()),
        (EntryKind::SingleProject, root.join("原项目 中文")),
    ] {
        let preview = io::preview(
            entry.clone(),
            kind,
            selected.clone(),
            spaces.clone(),
            &token,
        )
        .unwrap();
        assert_eq!(preview.bundle.index.workspaces.len(), 2);
        assert_eq!(
            preview.bundle.index.partial,
            kind == EntryKind::SingleProject
        );
        assert!(preview.bundle.index.target_selection_required);
        assert!(
            model::copied_context(&preview).contains("实际工作")
                || model::copied_context(&preview).contains("workdir")
        );
        assert!(
            !entry
                .join(ai::AI_CONTEXT_DIRECTORY)
                .join(ai::AI_INDEX_FILE)
                .exists()
        );
        assert!(!entry.join("AGENTS.md").exists());
    }
}

#[test]
fn workspace_ai_export_ignores_project_instructions_and_is_idempotent() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let spaces = spaces(&root);
    let selected = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    // Even non-UTF8 or damaged legacy instructions are unrelated to this export.
    let base = b"user rules\r\n<!-- zhiyu-git:ai-context:begin -->\xff";
    let override_text = b"user override\r\n\xfe";
    fs::write(root.join("AGENTS.md"), base).unwrap();
    fs::write(root.join("AGENTS.override.md"), override_text).unwrap();
    let token = CancellationToken::new();
    let preview = io::preview(
        root.clone(),
        EntryKind::ParentDirectory,
        selected.clone(),
        spaces.clone(),
        &token,
    )
    .unwrap();
    assert_eq!(
        preview.guide_path(),
        root.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_GUIDE_FILE)
    );
    let filesystem = Mutex::new(Filesystem::default());
    let result = io::export(&preview, &filesystem, &token);
    assert!(result.error.is_none(), "{:?}", result.error);
    assert_eq!(result.written.len(), 2);
    assert_eq!(fs::read(root.join("AGENTS.md")).unwrap(), base);
    assert_eq!(
        fs::read(root.join("AGENTS.override.md")).unwrap(),
        override_text
    );
    let saved = fs::read_to_string(preview.guide_path()).unwrap();
    assert_eq!(saved.matches(ai::GUIDE_BLOCK_BEGIN).count(), 1);
    let preview = io::preview(
        root.clone(),
        EntryKind::ParentDirectory,
        selected,
        spaces,
        &token,
    )
    .unwrap();
    let repeat = io::export(&preview, &filesystem, &token);
    assert!(repeat.error.is_none());
    assert!(repeat.written.is_empty());
}

#[test]
fn workspace_ai_export_rejects_foreign_files_and_external_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let spaces = spaces(&root);
    let selected = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    let token = CancellationToken::new();
    let directory = root.join(ai::AI_CONTEXT_DIRECTORY);
    fs::create_dir_all(&directory).unwrap();
    let index = directory.join(ai::AI_INDEX_FILE);
    let guide = directory.join(ai::AI_GUIDE_FILE);
    fs::write(&index, "foreign app data").unwrap();
    assert!(
        io::preview(
            root.clone(),
            EntryKind::ParentDirectory,
            selected.clone(),
            spaces.clone(),
            &token
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&index).unwrap(), "foreign app data");
    fs::remove_file(&index).unwrap();
    for text in ["foreign guide", ai::GUIDE_BLOCK_BEGIN] {
        fs::write(&guide, text).unwrap();
        assert!(
            io::preview(
                root.clone(),
                EntryKind::ParentDirectory,
                selected.clone(),
                spaces.clone(),
                &token
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(&guide).unwrap(), text);
    }
    fs::remove_file(&guide).unwrap();
    let preview = io::preview(
        root.clone(),
        EntryKind::ParentDirectory,
        selected,
        spaces,
        &token,
    )
    .unwrap();
    fs::write(&guide, "new external file").unwrap();
    let result = io::export(&preview, &Mutex::new(Filesystem::default()), &token);
    assert!(result.error.is_some());
    assert!(result.written.is_empty());
    assert!(!index.exists());
    assert_eq!(fs::read_to_string(&guide).unwrap(), "new external file");
    assert!(!root.join("AGENTS.md").exists());
}

#[test]
fn workspace_ai_automatic_sync_merges_spaces_by_identity_and_keeps_other_records() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let spaces = spaces(temp.path());
    let filesystem = Mutex::new(Filesystem::default());
    let token = CancellationToken::new();
    let path = root.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_INDEX_FILE);
    let sync = |spaces| {
        ai::io::synchronize(
            root.clone(),
            EntryKind::ParentDirectory,
            spaces,
            &filesystem,
            &token,
        )
        .unwrap()
    };
    sync(vec![spaces[0].clone()]);
    // A different window/catalog must not erase a space already in this index.
    sync(vec![spaces[1].clone()]);
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["workspaces"].as_array().unwrap().len(), 2);
    let mut updated = spaces.clone();
    updated[0].custom_name = Some("日常开发（改名）".into());
    updated[0].projects.as_mut().unwrap()[0].workdir = root.join("新副本");
    fs::create_dir(root.join("新副本")).unwrap();
    sync(updated.clone());
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let records = data["workspaces"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    let record = records
        .iter()
        .find(|record| record["id"] == serde_json::to_value(updated[0].id).unwrap())
        .unwrap();
    assert_eq!(
        record["projects"][0]["workdir"],
        serde_json::to_value(root.join("新副本")).unwrap()
    );
    assert_eq!(record["name"], "日常开发（改名）");
    assert!(data["target_selection_required"].as_bool().unwrap());
    assert!(!root.join("AGENTS.md").exists());
}

#[gpui::test]
fn workspace_ai_copy_registration_automatically_exports_all_same_source_spaces(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let directory = fs::canonicalize(temp.path()).unwrap();
    let mut spaces = spaces(&directory);
    for space in &mut spaces {
        space.directory = Some(directory.clone());
    }
    cx.update(|app| crate::workspaces::initialize_for_test(app, spaces.clone()));
    let original = cx.update(|app| {
        crate::workspaces::workspace(app, spaces[0].id)
            .unwrap()
            .projects
            .unwrap()[0]
            .clone()
    });
    let mut prepared = original.clone();
    prepared.workdir = directory.join("刚创建的副本");
    prepared.managed = true;
    prepared.independent = true;
    fs::create_dir(&prepared.workdir).unwrap();
    cx.update(|app| {
        assert!(crate::workspaces::register_prepared_workspace_project(
            app,
            spaces[0].id,
            prepared.clone(),
            Some(&original)
        ))
    });
    let path = directory
        .join(ai::AI_CONTEXT_DIRECTORY)
        .join(ai::AI_INDEX_FILE);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        if path.is_file() && !cx.update(|app| crate::workspaces::ai_context::is_running(app)) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "automatic AI export did not complete"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["workspaces"].as_array().unwrap().len(), 2);
    assert!(cx.update(|app| crate::workspaces::ai_context::errors(app).is_empty()));
    assert!(!directory.join("AGENTS.md").exists());
}

#[test]
fn workspace_ai_single_project_auto_update_preserves_other_projects_in_the_same_space() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let mut spaces = spaces(temp.path());
    let entry = spaces[0].projects.as_ref().unwrap()[0].source.clone();
    let mut frontend = WorkspaceProject::existing(root.join("外部前端"));
    fs::create_dir(&frontend.source).unwrap();
    frontend.name = "前端".into();
    spaces[0].projects.as_mut().unwrap().push(frontend.clone());
    let token = CancellationToken::new();
    let filesystem = Mutex::new(Filesystem::default());
    let preview = io::preview(
        entry.clone(),
        EntryKind::ParentDirectory,
        vec![spaces[0].id],
        spaces.clone(),
        &token,
    )
    .unwrap();
    assert!(io::export(&preview, &filesystem, &token).error.is_none());
    ai::io::synchronize(
        entry.clone(),
        EntryKind::SingleProject,
        spaces,
        &filesystem,
        &token,
    )
    .unwrap();
    let data: serde_json::Value = serde_json::from_slice(
        &fs::read(entry.join(ai::AI_CONTEXT_DIRECTORY).join(ai::AI_INDEX_FILE)).unwrap(),
    )
    .unwrap();
    let records = data["workspaces"].as_array().unwrap();
    let first = records
        .iter()
        .find(|space| space["projects"].as_array().unwrap().len() == 2)
        .unwrap();
    assert!(first["partial"].as_bool().unwrap());
    assert!(
        first["projects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|project| project["id"] == serde_json::to_value(frontend.id).unwrap())
    );
    assert_eq!(records.len(), 2);
}

#[test]
fn workspace_ai_export_rejects_same_path_replacement_and_cancellation() {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let entry = root.join("入口");
    fs::create_dir(&entry).unwrap();
    let spaces = spaces(&root);
    let selected = vec![spaces[0].id];
    let token = CancellationToken::new();
    let preview = io::preview(
        entry.clone(),
        EntryKind::ParentDirectory,
        selected,
        spaces,
        &token,
    )
    .unwrap();
    fs::rename(&entry, root.join("原入口保留")).unwrap();
    fs::create_dir(&entry).unwrap();
    let filesystem = Mutex::new(Filesystem::default());
    let result = io::export(&preview, &filesystem, &token);
    assert!(result.error.is_some());
    assert!(result.written.is_empty());
    token.cancel();
    assert!(io::export(&preview, &filesystem, &token).written.is_empty());
    assert!(
        !entry
            .join(ai::AI_CONTEXT_DIRECTORY)
            .join(ai::AI_INDEX_FILE)
            .exists()
    );
    assert!(!root.join("原入口保留").join(ai::AI_INDEX_FILE).exists());
}

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

#[gpui::test]
fn workspace_ai_dialog_multiselect_copy_and_kind_change_do_not_write(
    cx: &mut gpui::TestAppContext,
) {
    let temp = tempfile::tempdir().unwrap();
    let directory = fs::canonicalize(temp.path()).unwrap();
    let spaces = spaces(&directory);
    cx.update(|app| crate::workspaces::initialize_for_test(app, spaces.clone()));
    let (store, events) = AppStore::new_test(Arc::new(crate::view::test_support::TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1400.0), gpui::px(1200.0)));
    cx.update(|window, app| {
        root.update(app, |root, cx| root.adopt_workspace(spaces[0].clone(), cx));
        open(root.downgrade(), window, app);
    });
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    let skill_root = directory.join("模拟 Codex 技能");
    fs::create_dir(&skill_root).unwrap();
    click(cx, "workspace_skill_choose_root");
    cx.simulate_path_prompt_response(|_| Some(vec![skill_root.clone()]));
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    click(cx, "workspace_skill_install");
    let installed = skill_root.join("zhiyu-workspaces/SKILL.md");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !installed.is_file() {
        cx.run_until_parked();
        assert!(
            std::time::Instant::now() < deadline,
            "skill installation button did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert_eq!(
        fs::read_to_string(installed).unwrap(),
        gitcomet_state::session::workspace_codex_skill::SKILL_CONTENT
    );
    click(cx, "workspace_skill_download");
    let zip = directory.join("下载技能.zip");
    cx.simulate_new_path_selection(|_| Some(zip.clone()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !zip.is_file() {
        cx.run_until_parked();
        assert!(
            std::time::Instant::now() < deadline,
            "skill ZIP button did not finish"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
    assert_eq!(
        fs::read(zip).unwrap(),
        gitcomet_state::session::workspace_codex_skill::SKILL_ARCHIVE
    );
    click(cx, "workspace_ai_select_all");
    click(cx, "workspace_ai_choose_entry");
    cx.simulate_path_prompt_response(|_| Some(vec![directory.clone()]));
    for _ in 0..200 {
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        if cx.debug_bounds("workspace_ai_file_text").is_some() {
            break;
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
    }
    assert!(cx.debug_bounds("workspace_ai_file_text").is_some());
    click(cx, "workspace_ai_copy");
    cx.update(|_, app| {
        let copied = root.update(app, |_, cx| crate::clipboard::read_text(cx).unwrap());
        assert!(copied.contains("日常开发") && copied.contains("功能开发"));
        assert!(copied.contains("workdir") && copied.contains("source"));
    });
    click(cx, "workspace_ai_kind_single");
    assert!(
        cx.debug_bounds("workspace_ai_file_text").is_none(),
        "changing entry kind discards old export preview"
    );
    assert!(
        !directory
            .join(ai::AI_CONTEXT_DIRECTORY)
            .join(ai::AI_INDEX_FILE)
            .exists()
    );
    assert!(!directory.join("AGENTS.md").exists());
    click(cx, "workspace_ai_close");
    retained.shutdown_for_test().recv().unwrap();
}
