//! One native-project branch control, with tracking configuration in its menu.
use super::{ActionBarView, upstream_badge_state};
use crate::{
    i18n::tr,
    view::{BranchPickerPurpose, PopoverKind},
};
use gitcomet_state::model::RepoState;
use gitcomet_state::session::WorkspaceProject;
use gpui::{App, Bounds, Pixels, SharedString, Window};

pub(super) fn native_project(
    repo: &RepoState,
    window: &Window,
    cx: &App,
) -> Option<WorkspaceProject> {
    crate::workspaces::workspace_for_window(cx, window.window_handle().window_id())?
        .projects?
        .into_iter()
        .find(|project| project.workdir == repo.spec.workdir)
}

pub(super) fn branch_tooltip(repo: &RepoState) -> SharedString {
    let head = repo
        .head_branch
        .ready()
        .map(String::as_str)
        .unwrap_or("HEAD");
    if repo.is_bare() {
        return format!(
            "HEAD: {head}\n{}",
            tr(gitcomet_core::domain::WORKING_TREE_REQUIRED_MESSAGE)
        )
        .into();
    }
    if head == "HEAD" {
        return tr("Detached HEAD — click to check out a branch").into();
    }
    if let Some((base, _)) = gitcomet_core::annex::adjusted_branch(head) {
        return crate::i18n::format!("On git-annex adjusted branch {head}; commits propagate to {base} through git-annex sync, pull and push", "当前是 git-annex 调整分支 {head}；提交通过 git-annex 同步、拉取和推送传递到 {base}").into();
    }
    let tracking = match upstream_badge_state(&repo.head_branch, &repo.branches) {
        Some((_, Some(upstream))) => {
            crate::i18n::format!("Tracking branch: {upstream}", "跟踪分支：{upstream}")
        }
        Some((_, None)) => tr("No tracking branch").to_owned(),
        None => tr("Tracking data not loaded").to_owned(),
    };
    crate::i18n::format!(
        "On branch {head} — click to switch\n{tracking}",
        "当前分支：{head}（点击切换）\n{tracking}"
    )
    .into()
}

impl ActionBarView {
    pub(super) fn open_current_branch_picker(
        &mut self,
        bounds: Bounds<Pixels>,
        invoker: SharedString,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if let Some(project) = self
            .active_repo()
            .and_then(|repo| native_project(repo, window, cx))
        {
            crate::view::workspace_branches::defer_project_picker(
                self.root_view.clone(),
                project,
                bounds,
                window,
                cx,
            );
        } else if crate::workspaces::workspace_for_window(cx, window.window_handle().window_id())
            .is_some_and(|space| space.projects.is_some())
        {
            let root = self.root_view.clone();
            window.defer(cx, move |_, cx| {
                let _ = root.update(cx, |root, cx| {
                    root.push_toast(
                        crate::view::components::ToastKind::Warning,
                        tr("The project changed. Open its menu again.").to_owned(),
                        cx,
                    )
                });
            });
        } else {
            self.open_popover_for_bounds(
                (PopoverKind::BranchPicker {
                    purpose: BranchPickerPurpose::Checkout,
                })
                .invoked_by(invoker),
                bounds,
                window,
                cx,
            );
        }
    }
}
