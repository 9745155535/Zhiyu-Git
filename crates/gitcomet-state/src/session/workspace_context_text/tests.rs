use super::WorkspaceContextText;
use crate::session::{
    SessionReposSnapshot, Workspace, load_from_path, persist_repos_snapshot_to_path,
    persist_workspaces_to_path,
};
use std::sync::Arc;

#[test]
fn context_text_edit_rename_and_delete_preserve_identity_and_exact_chinese_body() {
    let mut space = Workspace::native("测试环境");
    let first = space.add_context();
    let second = space.add_context();
    assert_eq!(first.name, "新建上下文");
    assert_eq!(second.name, "新建上下文 2");
    assert_ne!(first.id, second.id);
    let body = "数据库说明\r\n连接保留本地变量：${DB_URL}\r\n\r\n  中文缩进 🧪\n";
    let updated = space
        .update_context(&first, "  测试环境连接  ", body)
        .unwrap();
    assert_eq!(updated.id, first.id);
    assert_eq!(updated.name, "测试环境连接");
    assert_eq!(updated.content, body);
    assert!(
        space
            .update_context(&updated, " \t\n", "不应覆盖正文")
            .is_err()
    );
    assert_eq!(space.contexts[0], updated);
    space.remove_context(&updated).unwrap();
    assert_eq!(space.contexts, [second]);
}

#[test]
fn stale_context_edits_and_deletes_do_not_overwrite_newer_content() {
    let mut space = Workspace::native("功能开发");
    let original = space.add_context();
    let current = space.update_context(&original, "约定", "最新内容").unwrap();
    assert!(
        space
            .update_context(&original, "旧窗口", "过期内容")
            .is_err()
    );
    assert!(space.remove_context(&original).is_err());
    assert_eq!(space.contexts, [current.clone()]);
    space.remove_context(&current).unwrap();
    assert!(
        space
            .update_context(&current, "重新出现", "不应复活")
            .is_err()
    );
    assert!(space.contexts.is_empty());
}

#[test]
fn equal_context_names_in_two_workspaces_keep_their_own_content() {
    let mut first = Workspace::native("开发");
    let mut second = Workspace::native("开发");
    let first_text = first.add_context();
    let second_text = second.add_context();
    assert_eq!(first_text.name, second_text.name);
    let first_text = first
        .update_context(&first_text, "环境", "第一个空间")
        .unwrap();
    let second_text = second
        .update_context(&second_text, "环境", "第二个空间")
        .unwrap();
    assert!(second.remove_context(&first_text).is_err());
    assert!(
        first
            .update_context(&second_text, "环境", "写错空间")
            .is_err()
    );
    first.remove_context(&first_text).unwrap();
    assert_eq!(second.contexts, [second_text]);
}

#[test]
fn context_only_workspace_and_text_survive_session_saves_and_legacy_repo_snapshots() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("工作空间.json");
    // A formerly anonymous workspace must survive closing its last project.
    let mut space = Workspace::new(vec![directory.path().join("原项目")]);
    let context = space.add_context();
    let context = space
        .update_context(&context, "连接与启动", "中文说明\r\n\n保留空行")
        .unwrap();
    space.repositories.clear();
    space.active_repository = None;
    assert!(space.is_customized());
    persist_workspaces_to_path(&[space.clone()], &path).unwrap();
    let loaded = load_from_path(&path);
    assert_eq!(loaded.workspaces, [space]);
    assert_eq!(loaded.workspaces[0].contexts, [context]);
    persist_repos_snapshot_to_path(
        &SessionReposSnapshot {
            open_repos: Arc::from([Arc::<str>::from("/unrelated/legacy-project")]),
            active_repo_index: Some(0),
        },
        &path,
    )
    .unwrap();
    assert_eq!(load_from_path(&path).workspaces, loaded.workspaces);
    persist_workspaces_to_path(&loaded.workspaces, &path).unwrap();
    assert_eq!(load_from_path(&path).workspaces, loaded.workspaces);
}

#[test]
fn old_workspaces_without_contexts_load_as_empty_and_keep_legacy_projection_compatible() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("旧版本.json");
    let space = Workspace::native("旧空间");
    let mut json = serde_json::to_value(&space).unwrap();
    json.as_object_mut().unwrap().remove("contexts");
    let restored: Workspace = serde_json::from_value(json).unwrap();
    assert!(restored.contexts.is_empty());
    assert_eq!(restored, space);
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "version":6,
            "workspaces":[{"id":space.id,"custom_name":"旧空间","projects":[]}]
        }))
        .unwrap(),
    )
    .unwrap();
    let loaded = load_from_path(&path);
    assert_eq!(loaded.workspaces.len(), 1);
    assert!(loaded.workspaces[0].contexts.is_empty());
    // The text type stores data only and round-trips without interpreting it.
    let context = WorkspaceContextText {
        id: uuid::Uuid::new_v4(),
        name: "约定".into(),
        content: "${DB_URL}\r\n".into(),
    };
    assert_eq!(
        serde_json::from_value::<WorkspaceContextText>(serde_json::to_value(&context).unwrap())
            .unwrap(),
        context
    );
}
