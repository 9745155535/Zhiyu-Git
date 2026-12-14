use super::*;
use crate::{
    diff_session::DiffSessionMsg,
    model::Loadable,
    store::workspace::tests::{git, init_fixture, restore_fixture},
};
use gitcomet_core::{
    domain::{DiffArea, DiffTarget},
    patch_action::{PatchOperation, SourceLineSelection},
};
use std::path::PathBuf;

fn open_change(
    store: &AppStore,
    repo_id: RepoId,
    view: DiffViewId,
    area: DiffArea,
    request: u64,
    prepared: bool,
) -> (WorkspaceDiffChange, SelectedCommit) {
    let lifetime = store
        .snapshot()
        .repos
        .iter()
        .find(|repo| repo.id == repo_id)
        .unwrap()
        .lifetime();
    let target = DiffTarget::working_tree("审批.txt".into(), area);
    store.dispatch(Msg::DiffSession(DiffSessionMsg::Open {
        repo_id,
        lifetime,
        view,
        target: target.clone(),
        request: Some(request),
    }));
    crate::store::tests::worktree_redirect::wait_until(
        "workspace partial diff did not load",
        || {
            store
                .snapshot()
                .repos
                .iter()
                .find(|repo| repo.id == repo_id)
                .and_then(|repo| repo.diff_sessions.get(&view))
                .is_some_and(|session| {
                    session.open_request == Some(request)
                        && matches!(session.diff_file, Loadable::Ready(_))
                        && matches!(session.diff, Loadable::Ready(_))
                })
        },
    );
    let live = store.snapshot();
    let session = live
        .repos
        .iter()
        .find(|repo| repo.id == repo_id)
        .unwrap()
        .diff_sessions
        .get(&view)
        .unwrap();
    let cancellation = CancellationToken::new();
    let repo = store
        .workspace_repository(repo_id, lifetime, &cancellation)
        .unwrap();
    let text = repo
        .diff_file_text(&target, None, &cancellation)
        .unwrap()
        .unwrap();
    let operation = if area == DiffArea::Staged {
        PatchOperation::Unstage
    } else {
        PatchOperation::Stage
    };
    let old = text
        .old
        .clone()
        .map(|text| text.to_string())
        .or_else(|| {
            text.old_source
                .as_ref()
                .map(|source| std::fs::read_to_string(&source.path).unwrap())
        })
        .unwrap_or_default();
    let new = text
        .new
        .clone()
        .map(|text| text.to_string())
        .or_else(|| {
            text.new_source
                .as_ref()
                .map(|source| std::fs::read_to_string(&source.path).unwrap())
        })
        .unwrap_or_default();
    let patch = repo
        .prepare_diff_patch(
            &target,
            operation,
            &SourceLineSelection {
                old: [2].into(),
                new: [2].into(),
            },
            &old,
            &new,
            &cancellation,
        )
        .unwrap();
    let patch = if prepared {
        WorkspaceDiffPatch::Prepared(Arc::new(patch))
    } else {
        WorkspaceDiffPatch::Unified {
            bytes: patch.patch().into(),
            reverse: area == DiffArea::Staged,
        }
    };
    (
        WorkspaceDiffChange {
            repo_id,
            lifetime,
            view,
            file_rev: session.diff_file_rev,
            generation: session.generation,
            target,
            patch,
        },
        SelectedCommit {
            paths: vec!["审批.txt".into()],
            expected_head: repo.head_commit_id().unwrap(),
            expected_branch: Some(repo.current_branch(&cancellation).unwrap()),
        },
    )
}

fn roots_fixture() -> (
    tempfile::TempDir,
    [PathBuf; 2],
    AppStore,
    smol::channel::Receiver<crate::msg::StoreEvent>,
) {
    let temp = tempfile::tempdir().unwrap();
    let roots = [temp.path().join("后端 中文"), temp.path().join("其他空间")];
    for root in &roots {
        init_fixture(root);
        let base = (1..=22)
            .map(|line| format!("原行{line}\n"))
            .collect::<String>();
        std::fs::write(root.join("审批.txt"), &base).unwrap();
        std::fs::write(root.join("keep.txt"), "base\n").unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "files"]);
        std::fs::write(
            root.join("审批.txt"),
            base.replace("原行2\n", "修改甲\n")
                .replace("原行20\n", "修改乙\n"),
        )
        .unwrap();
        std::fs::write(root.join("keep.txt"), "keep staged\n").unwrap();
        git(root, &["add", "keep.txt"]);
    }
    let (store, events) = restore_fixture(&roots);
    store.disable_repo_monitors_for_test();
    (temp, roots, store, events)
}

#[test]
fn workspace_partial_staging_and_unstaging_keep_other_hunks_files_and_projects() {
    let (_temp, roots, store, _events) = roots_fixture();
    let id = store.snapshot().active_repo.unwrap();
    let other_index = std::fs::read(roots[1].join(".git/index")).unwrap();
    let working = std::fs::read(roots[0].join("审批.txt")).unwrap();
    let view = DiffViewId::next();
    let (change, checkout) = open_change(&store, id, view, DiffArea::Unstaged, 1, true);
    store
        .apply_workspace_diff_change(&change, &checkout, &CancellationToken::new())
        .unwrap();
    let index = git(&roots[0], &["show", ":审批.txt"]);
    assert!(index.contains("修改甲") && index.contains("原行20") && !index.contains("修改乙"));
    let (change, checkout) = open_change(&store, id, view, DiffArea::Staged, 2, false);
    store
        .apply_workspace_diff_change(&change, &checkout, &CancellationToken::new())
        .unwrap();
    assert_eq!(
        git(&roots[0], &["show", ":审批.txt"]),
        git(&roots[0], &["show", "HEAD:审批.txt"])
    );
    assert_eq!(git(&roots[0], &["show", ":keep.txt"]), "keep staged");
    assert_eq!(std::fs::read(roots[0].join("审批.txt")).unwrap(), working);
    assert_eq!(
        std::fs::read(roots[1].join(".git/index")).unwrap(),
        other_index
    );
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn workspace_partial_changes_refuse_revoked_closed_wrong_file_and_changed_branch_requests() {
    let (_temp, roots, store, _events) = roots_fixture();
    let id = store.snapshot().active_repo.unwrap();
    let view = DiffViewId::next();
    let (change, checkout) = open_change(&store, id, view, DiffArea::Unstaged, 1, false);
    let before = std::fs::read(roots[0].join(".git/index")).unwrap();
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        store
            .apply_workspace_diff_change(&change, &checkout, &cancelled)
            .is_err()
    );
    let mut wrong = change.clone();
    wrong.patch=WorkspaceDiffPatch::Unified {bytes: b"diff --git a/keep.txt b/keep.txt\n--- a/keep.txt\n+++ b/keep.txt\n@@ -1 +1 @@\n-keep staged\n+wrong\n".as_slice().into(),reverse:false};
    assert!(
        store
            .apply_workspace_diff_change(&wrong, &checkout, &CancellationToken::new())
            .is_err()
    );
    assert_eq!(std::fs::read(roots[0].join(".git/index")).unwrap(), before);
    git(&roots[0], &["switch", "-c", "other"]);
    let before = std::fs::read(roots[0].join(".git/index")).unwrap();
    assert!(
        store
            .apply_workspace_diff_change(&change, &checkout, &CancellationToken::new())
            .is_err()
    );
    store.dispatch(Msg::DiffSession(DiffSessionMsg::Close {
        repo_id: id,
        lifetime: change.lifetime,
        view,
    }));
    crate::store::tests::worktree_redirect::wait_until("comparison did not close", || {
        store
            .snapshot()
            .repos
            .iter()
            .find(|repo| repo.id == id)
            .unwrap()
            .diff_sessions
            .is_empty()
    });
    assert!(
        store
            .apply_workspace_diff_change(&change, &checkout, &CancellationToken::new())
            .is_err()
    );
    assert_eq!(std::fs::read(roots[0].join(".git/index")).unwrap(), before);
    assert_eq!(git(&roots[0], &["show", ":keep.txt"]), "keep staged");
    store.shutdown_for_test().recv().unwrap();
}

#[test]
fn partial_patch_scope_checks_both_names_and_unframed_extra_sections_without_misreading_body_lines()
{
    let valid = "diff --git a/带 空格.rs b/带 空格.rs\n--- a/带 空格.rs\t\n+++ b/带 空格.rs\t\n@@ -1 +1 @@\n--- code\n+++ code\n";
    let path = std::path::Path::new("带 空格.rs");
    assert!(validate_unified_patch(valid.as_bytes(), path).is_ok());
    let extra = format!("{valid}--- a/other.rs\n+++ b/other.rs\n@@ -1 +1 @@\n-old\n+new\n");
    assert!(validate_unified_patch(extra.as_bytes(), path).is_err());
    assert!(
        validate_unified_patch(
            valid
                .replace("--- a/带 空格.rs", "--- a/other.rs")
                .as_bytes(),
            path
        )
        .is_err()
    );
    assert!(
        validate_unified_patch(
            valid.replace("@@ -1 +1 @@", "@@ -2,3 +2,3 @@").as_bytes(),
            path
        )
        .is_err()
    );
    let rename = "diff --git a/other.rs b/带 空格.rs\nrename from other.rs\nrename to 带 空格.rs\n--- a/other.rs\n+++ b/带 空格.rs\n@@ -1 +1 @@\n-old\n+new\n";
    assert!(validate_unified_patch(rename.as_bytes(), path).is_err());
}
