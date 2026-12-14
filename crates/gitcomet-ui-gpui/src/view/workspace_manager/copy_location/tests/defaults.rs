use super::*;

#[derive(Clone, Copy)]
enum Container {
    Plain,
    Repository,
    HooksOnly,
    OuterRepository,
}

fn init_host(path: &Path) {
    std::fs::create_dir_all(path).unwrap();
    git(path, &["init", "-q", "-b", "host-main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(path, &["config", key, value]);
    }
    std::fs::write(path.join("宿主说明.txt"), "host unchanged\n").unwrap();
    git(path, &["add", "."]);
    git(path, &["commit", "-qm", "host base"]);
}

fn default_copy(cx: &mut TestAppContext, single: bool, container: Container) {
    let temp = tempfile::tempdir().unwrap();
    let outer = temp.path().join("外层 Git");
    let opened = if matches!(container, Container::OuterRepository) {
        init_host(&outer);
        outer.join("打开的 中文文件夹")
    } else {
        temp.path().join("打开的 中文文件夹")
    };
    std::fs::create_dir(&opened).unwrap();
    let opened = gitcomet_core::path_utils::canonicalize_or_original(opened);
    if matches!(container, Container::Repository) {
        init_host(&opened);
    }
    if matches!(container, Container::HooksOnly) {
        std::fs::create_dir_all(opened.join(".git/hooks")).unwrap();
        std::fs::write(
            opened.join(".git/hooks/shared-sentinel"),
            b"preserve shared hooks\r\n",
        )
        .unwrap();
    }
    let sources = if single {
        vec![opened.clone()]
    } else {
        vec![opened.join("后端"), opened.join("前端")]
    };
    let mut space = Workspace::native("日常开发");
    let mut before = Vec::new();
    for source in &sources {
        std::fs::create_dir_all(source).unwrap();
        git(source, &["init", "-q", "-b", "dev"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(source, &["config", key, value]);
        }
        std::fs::write(source.join("说明.txt"), "committed\n").unwrap();
        git(source, &["add", "."]);
        git(source, &["commit", "-qm", "base"]);
        std::fs::write(source.join("说明.txt"), "staged\n").unwrap();
        git(source, &["add", "."]);
        std::fs::write(source.join("说明.txt"), "working\n").unwrap();
        std::fs::write(source.join("未跟踪.txt"), "kept\n").unwrap();
        before.push((
            git(source, &["rev-parse", "HEAD"]),
            git(source, &["ls-files", "--stage"]),
            git(
                source,
                &["status", "--porcelain=v1", "--untracked-files=all"],
            ),
        ));
    }
    let hosts: Vec<_> = match container {
        Container::Repository => vec![opened.clone()],
        Container::OuterRepository => vec![outer.clone()],
        _ => Vec::new(),
    };
    let host_before: Vec<_> = hosts
        .iter()
        .map(|host| {
            (
                git(host, &["rev-parse", "HEAD"]),
                git(host, &["ls-files", "--stage"]),
                git(host, &["status", "--porcelain=v1", "--untracked-files=all"]),
            )
        })
        .collect();
    let projects: Vec<_> = sources
        .iter()
        .cloned()
        .map(WorkspaceProject::existing)
        .collect();
    space.repositories = sources.clone();
    space.projects = Some(projects.clone());
    let (store, events) = AppStore::new_test(Arc::new(gitcomet_git_gix::GixBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (_, manager, cx) = open(&space, store, events, cx);
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            manager.discover(vec![opened.clone()], if single { 0 } else { 1 }, cx)
        })
    });
    let discovery_deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if cx.update(|_, app| {
            !manager.read(app).busy && !crate::workspaces::ai_context::is_running(app)
        }) {
            break;
        }
        assert!(
            Instant::now() < discovery_deadline,
            "folder discovery did not finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    cx.update(|_, app| {
        assert_eq!(
            crate::workspaces::workspace(app, space.id)
                .unwrap()
                .directory,
            None
        )
    });
    let receipts = temp.path().join("内部恢复记录");
    let previews = cx.update(|window, app| {
        manager.update(app, |manager, cx| {
            manager.managed_root = Some(receipts.clone());
            manager.plan_project_copies(
                projects
                    .iter()
                    .map(|project| {
                        (
                            super::super::super::DiscoveredProject {
                                name: project.name.clone(),
                                directory: project.source.clone(),
                            },
                            Some(project.clone()),
                        )
                    })
                    .collect(),
                window,
                cx,
            );
            let previews: Vec<_> = manager
                .candidates
                .iter()
                .map(|row| manager.candidate_copy_destination(row, cx))
                .collect();
            manager.add(cx);
            previews
        })
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        cx.run_until_parked();
        if cx.update(|_, app| !manager.read(app).busy) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "default-copy batch did not finish"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let saved = cx.update(|_, app| crate::workspaces::workspace(app, space.id).unwrap());
    assert!(saved.copy_root.is_none());
    assert_eq!(saved.directory, Some(opened.clone()));
    for ((actual, source), (head, index, status)) in saved
        .projects
        .as_ref()
        .unwrap()
        .iter()
        .zip(&sources)
        .zip(&before)
    {
        assert!(
            actual.uses_independent_copy(),
            "batch result={:?}",
            cx.update(|_, app| manager.read(app).tasks.counts())
        );
        assert!(actual.workdir.starts_with(opened.join(".zhiyu/workspaces")));
        assert!(!actual.workdir.starts_with(&receipts));
        assert!(previews.iter().any(|preview| {
            preview.starts_with(&actual.workdir.parent().unwrap().display().to_string())
        }));
        assert_eq!(git(&actual.workdir, &["rev-parse", "HEAD"]), *head);
        assert_eq!(git(&actual.workdir, &["status", "--porcelain=v1"]), "");
        assert_eq!(
            std::fs::read_to_string(actual.workdir.join("说明.txt")).unwrap(),
            "committed\n"
        );
        assert!(!actual.workdir.join("未跟踪.txt").exists());
        assert_eq!(git(source, &["rev-parse", "HEAD"]), *head);
        assert_eq!(git(source, &["ls-files", "--stage"]), *index);
        assert_eq!(
            git(
                source,
                &["status", "--porcelain=v1", "--untracked-files=all"]
            ),
            *status
        );
        assert_eq!(
            std::fs::read_to_string(source.join("说明.txt")).unwrap(),
            "working\n"
        );
    }
    for (host, (head, index, status)) in hosts.iter().zip(&host_before) {
        assert_eq!(git(host, &["rev-parse", "HEAD"]), *head);
        assert_eq!(git(host, &["ls-files", "--stage"]), *index);
        assert_eq!(
            git(host, &["status", "--porcelain=v1", "--untracked-files=all"]),
            *status
        );
        assert_eq!(
            std::fs::read_to_string(host.join("宿主说明.txt")).unwrap(),
            "host unchanged\n"
        );
    }
    if matches!(container, Container::HooksOnly) {
        assert_eq!(
            std::fs::read(opened.join(".git/hooks/shared-sentinel")).unwrap(),
            b"preserve shared hooks\r\n"
        );
        let entries: Vec<_> = std::fs::read_dir(opened.join(".git"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("hooks")]);
    }
    retained.shutdown_for_test().recv().unwrap();
}

#[gpui::test]
fn default_batch_copies_live_inside_the_opened_parent_and_match_the_preview(
    cx: &mut TestAppContext,
) {
    default_copy(cx, false, Container::Plain);
}

#[gpui::test]
fn default_single_project_copy_stays_inside_the_opened_project_without_becoming_a_change(
    cx: &mut TestAppContext,
) {
    default_copy(cx, true, Container::Plain);
}

#[gpui::test]
fn shared_hooks_container_does_not_block_default_batch_copies(cx: &mut TestAppContext) {
    default_copy(cx, false, Container::HooksOnly);
}

#[gpui::test]
fn git_parent_container_keeps_its_own_status_and_accepts_child_project_copies(
    cx: &mut TestAppContext,
) {
    default_copy(cx, false, Container::Repository);
}

#[gpui::test]
fn single_project_inside_a_git_parent_accepts_its_own_internal_copies(cx: &mut TestAppContext) {
    default_copy(cx, true, Container::OuterRepository);
}

#[test]
fn location_preference_and_idea_entry_paths_do_not_fall_back_to_internal_storage() {
    let temp = tempfile::tempdir().unwrap();
    let root = gitcomet_core::path_utils::canonicalize_or_original(temp.path().to_path_buf());
    let mut space = Workspace::native("开发");
    space.directory = Some(root.clone());
    assert_eq!(
        for_workspace(&space, &[]).unwrap().root,
        root.join(".zhiyu/workspaces")
    );
    space.copy_root = Some(root.join("自选目录"));
    assert_eq!(
        for_workspace(&space, &[]).unwrap().root,
        root.join("自选目录")
    );
    for path in [root.clone(), root.join(".idea"), root.join(".idea/vcs.xml")] {
        assert_eq!(discovery_directory(&[path], 2), Some(root.clone()));
    }
    assert!(for_workspace(&Workspace::native("空"), &[]).is_none());
}
