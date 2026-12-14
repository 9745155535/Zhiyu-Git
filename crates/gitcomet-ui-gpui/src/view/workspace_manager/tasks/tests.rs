use super::{Counts, State, Status};
use gitcomet_state::session::{WorkspaceId, WorkspaceProject};

fn project(name: &str) -> WorkspaceProject {
    let mut project = WorkspaceProject::existing(std::path::PathBuf::from(name));
    project.name = name.to_owned();
    project
}

#[test]
fn cancellation_skips_only_queued_work_and_keeps_the_running_result_and_total() {
    let workspace = WorkspaceId::from_u128(1);
    let mut state = State::<u8>::default();
    let id = state
        .begin(
            workspace,
            vec![(8, "后端".into()), (3, "前端".into()), (9, "工具".into())],
        )
        .unwrap();
    assert_eq!(
        state.counts(),
        Counts {
            total: 3,
            queued: 3,
            ..Default::default()
        }
    );
    assert!(!state.finish(id, workspace, 8, Ok(project("not started"))));
    assert!(state.start(id, workspace, 8));
    assert!(
        !state.start(id, workspace, 8),
        "running task cannot be started twice"
    );
    assert_eq!(state.cancel_remaining(id, workspace), 2);
    assert_eq!(state.cancel_remaining(id, workspace), 0);
    assert!(!state.start(id, workspace, 3));
    assert!(
        !state.dismiss(id, workspace),
        "running work must remain tracked"
    );
    assert_eq!(
        state.counts().completed(),
        0,
        "skipped jobs were never executed"
    );
    assert_eq!(state.counts().settled(), 2);
    assert!(!state.counts().finished());
    let actual = project("后端 实际结果");
    assert!(state.finish(id, workspace, 8, Ok(actual.clone())));
    let batch = state.batch().unwrap();
    assert_eq!(batch.tasks[0].name, "后端");
    assert_eq!(batch.tasks[0].status, Status::Succeeded(Box::new(actual)));
    assert_eq!(batch.tasks[1].status, Status::Cancelled);
    assert_eq!(state.counts().total, 3);
    assert_eq!(state.counts().completed(), 1);
    assert_eq!(state.counts().settled(), 3);
    assert!(state.counts().finished());
    assert!(
        batch.expanded,
        "mixed success and cancellation keeps details available"
    );
}

#[test]
fn partial_failure_retains_success_and_error_and_rejects_late_or_duplicate_callbacks() {
    let workspace = WorkspaceId::from_u128(2);
    let other = WorkspaceId::from_u128(3);
    let mut state = State::<u8>::default();
    let old = state
        .begin(
            workspace,
            vec![(1, "成功项目".into()), (2, "失败项目".into())],
        )
        .unwrap();
    assert!(state.start(old, workspace, 1));
    assert!(
        state
            .begin(other, vec![(1, "another batch".into())])
            .is_none()
    );
    assert!(!state.finish(old, other, 1, Ok(project("wrong workspace"))));
    assert_eq!(state.cancel_remaining(old, other), 0);
    let success = project("保留的成功结果");
    assert!(state.finish(old, workspace, 1, Ok(success.clone())));
    assert!(state.start(old, workspace, 2));
    assert!(state.set_expanded(old, workspace, false));
    assert!(state.finish(old, workspace, 2, Err("无法写入副本，目录仍保留".into())));
    assert!(state.batch().unwrap().expanded);
    assert_eq!(
        state.batch().unwrap().tasks[0].status,
        Status::Succeeded(Box::new(success))
    );
    assert_eq!(
        state.batch().unwrap().tasks[1].status,
        Status::Failed("无法写入副本，目录仍保留".into())
    );
    assert_eq!(state.counts().completed(), 2);
    assert_eq!(state.counts().failed, 1);
    assert!(!state.finish(old, workspace, 2, Ok(project("duplicate result"))));
    let new = state.begin(other, vec![(1, "新空间任务".into())]).unwrap();
    assert_ne!(new, old);
    assert!(!state.start(old, workspace, 1));
    assert!(!state.finish(old, workspace, 1, Ok(project("stale result"))));
    assert_eq!(state.cancel_remaining(old, workspace), 0);
    assert!(!state.dismiss(old, workspace));
    assert!(!state.set_expanded(old, workspace, false));
    assert!(!state.start(new, workspace, 1));
    assert_eq!(state.batch().unwrap().workspace, other);
    assert_eq!(
        state.counts(),
        Counts {
            total: 1,
            queued: 1,
            ..Default::default()
        }
    );
}

#[test]
fn all_success_collapses_but_can_expand_and_duplicate_keys_never_replace_a_batch() {
    let workspace = WorkspaceId::from_u128(4);
    let mut state = State::<u8>::default();
    assert!(
        state
            .begin(
                workspace,
                vec![(5, "first".into()), (5, "duplicate".into())]
            )
            .is_none()
    );
    assert!(state.batch().is_none());
    let id = state
        .begin(workspace, vec![(5, "本地项目".into())])
        .unwrap();
    assert!(
        state
            .begin(workspace, vec![(6, "replace queued".into())])
            .is_none()
    );
    assert!(state.start(id, workspace, 5));
    assert!(state.finish(id, workspace, 5, Ok(project("实际副本"))));
    assert!(!state.batch().unwrap().expanded);
    assert_eq!(state.counts().completed(), 1);
    assert!(state.set_expanded(id, workspace, true));
    assert!(state.batch().unwrap().expanded);
    assert!(state.dismiss(id, workspace));
    assert!(state.batch().is_none());
    assert_eq!(state.counts(), Counts::default());
}

#[test]
fn typed_running_cancellation_settles_only_after_confirmation_and_rejects_stale_reports() {
    let workspace = WorkspaceId::from_u128(5);
    let other = WorkspaceId::from_u128(6);
    let mut state = State::<u8>::default();
    let old = state
        .begin(
            workspace,
            vec![(1, "正在复制".into()), (2, "尚未执行".into())],
        )
        .unwrap();
    assert!(
        !state.confirm_cancelled(old, workspace, 1),
        "queued work has no returned cancellation"
    );
    assert!(state.start(old, workspace, 1));
    assert_eq!(state.cancel_remaining(old, workspace), 1);
    assert_eq!(state.counts().running, 1);
    assert!(
        !state.counts().finished(),
        "a token request does not settle running work"
    );
    assert!(!state.confirm_cancelled(old, other, 1));
    assert!(state.confirm_cancelled(old, workspace, 1));
    assert_eq!(state.counts().cancelled, 2);
    assert_eq!(state.counts().failed, 0);
    assert_eq!(state.counts().completed(), 0);
    assert!(state.counts().finished());
    assert!(!state.confirm_cancelled(old, workspace, 1));
    let new = state
        .begin(other, vec![(1, "新空间正在执行".into())])
        .unwrap();
    assert!(state.start(new, other, 1));
    assert!(!state.confirm_cancelled(old, workspace, 1));
    assert!(!state.confirm_cancelled(new, workspace, 1));
    assert_eq!(state.counts().running, 1);
    assert!(state.finish(new, other, 1, Ok(project("真实成功"))));
    assert_eq!(state.counts().succeeded, 1);
}
