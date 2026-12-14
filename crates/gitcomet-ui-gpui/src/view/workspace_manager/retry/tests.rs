use super::*;
use crate::view::{GitCometView, test_support::TestBackend};
use gitcomet_state::{
    session::{Workspace, WorkspaceProject},
    store::{AppStore, workspace_projects::WorkspaceFailedPreparation},
};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    crate::test_support::refresh_and_draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    crate::test_support::refresh_and_draw(cx);
}

fn open<'a>(
    space: &Workspace,
    cx: &'a mut TestAppContext,
) -> (
    AppStore,
    Entity<WorkspaceManagerView>,
    &'a mut VisualTestContext,
) {
    cx.update(|app| crate::workspaces::initialize_for_test(app, vec![space.clone()]));
    let (store, events) = AppStore::new_test(Arc::new(TestBackend));
    store.disable_repo_monitors_for_test();
    let retained = store.clone();
    let (root, cx) =
        cx.add_window_view(|window, cx| GitCometView::new(store, events, None, window, cx));
    cx.simulate_resize(gpui::size(gpui::px(1800.0), gpui::px(1600.0)));
    let manager = cx.update(|window, app| {
        root.update(app, |root, cx| {
            root.adopt_workspace(space.clone(), cx);
            root.open_workspace_manager(window, cx);
            root.repositories.manager.view.clone().unwrap()
        })
    });
    cx.run_until_parked();
    (retained, manager, cx)
}

fn failed(
    source: &std::path::Path,
    workdir: &std::path::Path,
    branch: &str,
    head: &str,
) -> WorkspaceFailedPreparation {
    let mut project = WorkspaceProject::existing(source.to_path_buf());
    project.name = "同源后端".into();
    project.workdir = workdir.to_path_buf();
    project.independent = true;
    project.branch = Some(branch.into());
    project.head = Some(head.into());
    WorkspaceFailedPreparation {
        project,
        replaces: None,
        seed: source.to_path_buf(),
        has_workdir: true,
        failure: None,
    }
}

#[gpui::test]
fn failed_copy_retry_keeps_same_source_tasks_and_requires_explicit_branch_review(
    cx: &mut TestAppContext,
) {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("源项目");
    let partial = directory.path().join("失败副本");
    std::fs::create_dir(&source).unwrap();
    std::fs::create_dir(&partial).unwrap();
    std::fs::write(source.join("工作文件.txt"), "未提交的源文件").unwrap();
    std::fs::write(partial.join("保留.txt"), "已有部分副本").unwrap();
    let (store, manager, cx) = open(&Workspace::native("重试空间"), cx);
    let original_input = cx.update(|window, app| {
        manager.update(app, |manager, cx| {
            manager.managed_root = Some(directory.path().join("内部收据"));
            manager.plan_project_copies(
                vec![(
                    DiscoveredProject {
                        name: "同源后端".into(),
                        directory: source.clone(),
                    },
                    None,
                )],
                window,
                cx,
            );
            manager.candidates[0]
                .branch
                .update(cx, |input, cx| input.set_text("feature/原输入", cx));
            manager.candidates[0].create_branch = true;
            let input = manager.candidates[0].branch.clone();
            manager.recovery.failed = vec![
                failed(&source, &partial, "feature/原输入", "1111111"),
                failed(
                    &source,
                    &directory.path().join("另一个失败副本"),
                    "feature/另一任务",
                    "2222222",
                ),
            ];
            manager.plan_failed_copy_retries(window, cx);
            assert_eq!(
                manager.candidates.len(),
                2,
                "same source must not collapse different tasks"
            );
            assert_eq!(manager.candidates[0].branch.entity_id(), input.entity_id());
            assert!(manager.candidates[0].create_branch);
            assert_eq!(
                manager.candidates[0].retry.as_ref().unwrap().mode,
                Some(true)
            );
            assert_eq!(
                manager.candidates[1].retry.as_ref().unwrap().mode,
                None,
                "old receipt cannot infer checkout kind"
            );
            assert_eq!(
                manager.candidates[1].branch.read(cx).text(),
                "feature/另一任务"
            );
            assert!(manager.pending_retry_reviews(cx));
            manager.add(cx);
            assert!(!manager.busy, "unreviewed retry must not execute");
            input
        })
    });
    click(cx, "workspace_retry_mode_1_false");
    click(cx, "workspace_retry_review_0");
    click(cx, "workspace_retry_review_1");
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            assert!(!manager.pending_retry_reviews(cx));
            assert_eq!(
                manager.candidates[0].branch.entity_id(),
                original_input.entity_id()
            );
            manager.candidates[1]
                .branch
                .update(cx, |input, cx| input.set_text("feature/修改目标", cx));
            assert!(
                manager.pending_retry_reviews(cx),
                "editing target invalidates previous review"
            );
            manager.add(cx);
            assert!(!manager.busy);
        })
    });
    cx.update(|_, app| {
        manager.update(app, |manager, cx| {
            let completed = manager.candidates[0].branch.entity_id();
            let first_receipt = manager.candidates[0]
                .retry
                .as_ref()
                .unwrap()
                .receipt_workdir
                .clone();
            let second_receipt = manager.candidates[1]
                .retry
                .as_ref()
                .unwrap()
                .receipt_workdir
                .clone();
            manager.finish_prepared_candidate(completed, Some(&first_receipt), cx);
            assert_eq!(
                manager.candidates.len(),
                1,
                "one success must not clear another same-source task"
            );
            assert_eq!(
                manager.candidates[0].branch.read(cx).text(),
                "feature/修改目标"
            );
            let retired = crate::workspaces::pending_checkout_retirements(cx);
            assert!(retired.contains(&first_receipt));
            assert!(
                !retired.contains(&second_receipt),
                "only the successful task's receipt may be retired"
            );
        })
    });
    assert_eq!(
        std::fs::read_to_string(source.join("工作文件.txt")).unwrap(),
        "未提交的源文件"
    );
    assert_eq!(
        std::fs::read_to_string(partial.join("保留.txt")).unwrap(),
        "已有部分副本"
    );
    store.shutdown_for_test().recv().unwrap();
}
