//! A project branch menu and its follow-up prompts keep the original project scope.
use super::{
    BranchExistsChoice, BranchPickerPurpose, ContextMenuAction, PopoverHost, PopoverKind,
    RepoState, StaleCheckoutPrompt, components, stale_checkout_remote_branch_prompt, tr,
};

impl PopoverHost {
    /// Shares the picker's activation and guards, without rendering an intermediate picker.
    pub(in crate::view) fn activate_sidebar_checkout(
        &mut self,
        target: crate::view::workspace_branches::SidebarCheckoutTarget,
        branch: crate::view::branch_sidebar::BranchMenuTarget,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.close_popover(cx);
        let repo_id = target.repo_id;
        self.workspace_branch_scope = target.native_scope();
        self.sidebar_checkout_target = Some(target);
        if !self.guard_workspace_branch_action(cx) {
            return;
        }
        if self.active_repo().is_some_and(RepoState::is_bare) {
            self.explain_working_tree_required(cx);
            self.close_popover(cx);
            return;
        }
        let target = match branch {
            crate::view::branch_sidebar::BranchMenuTarget::Local { name } => {
                super::super::branch_picker::BranchPickerNavTarget::Ref(name)
            }
            crate::view::branch_sidebar::BranchMenuTarget::Remote { remote, branch } => {
                super::super::branch_picker::BranchPickerNavTarget::RemoteBranch { remote, branch }
            }
        };
        super::super::branch_picker::activate(self, repo_id, target, window, cx);
    }

    pub(super) fn observe_project_scope(cx: &mut gpui::Context<Self>) -> gpui::Subscription {
        cx.observe_global::<crate::workspaces::WorkspaceManager>(|this, cx| {
            this.guard_workspace_branch_scope(cx);
        })
    }

    pub(in crate::view::panels::popover) fn guard_workspace_branch_action(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if !self.guard_workspace_branch_scope(cx) {
            return false;
        }
        let repo_id = self
            .sidebar_checkout_target
            .as_ref()
            .map(|target| target.repo_id)
            .or_else(|| self.workspace_branch_scope.map(|scope| scope.repo_id));
        let Some(repo_id) = repo_id else {
            return true;
        };
        let ready = self
            .root_view
            .read_with(cx, |root, app| {
                root.project_branch_edits_ready(repo_id, app)
            })
            .unwrap_or(false);
        if ready {
            return true;
        }
        self.close_popover(cx);
        self.push_toast(
            components::ToastKind::Warning,
            tr("Save project editor changes before changing branches.").to_owned(),
            cx,
        );
        false
    }

    pub(super) fn sync_branch_prompt_scope(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.guard_workspace_branch_scope(cx) {
            return;
        }
        match stale_checkout_remote_branch_prompt(&self.state, self.popover.as_ref()) {
            Some(StaleCheckoutPrompt::BranchGone(branch)) => {
                self.close_popover(cx);
                self.push_toast(
                    components::ToastKind::Warning,
                    format!("Remote branch {branch} no longer exists."),
                    cx,
                );
            }
            Some(StaleCheckoutPrompt::RepoClosed) => self.close_popover(cx),
            None => {}
        }
    }

    pub(super) fn admit_project_branch_prompt(
        &mut self,
        kind: &PopoverKind,
        new_source: bool,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if new_source {
            self.workspace_branch_scope = None;
            self.sidebar_checkout_target = None;
        }
        if let PopoverKind::BranchPicker {
            purpose: BranchPickerPurpose::WorkspaceCheckout(scope),
        } = kind
        {
            self.workspace_branch_scope = Some(*scope);
        }
        if let PopoverKind::Repo {
            kind: super::RepoPopoverKind::Remote(super::RemotePopoverKind::Manage { scope }),
            ..
        } = kind
        {
            self.workspace_branch_scope = Some(*scope);
        }
        if !self.guard_workspace_branch_scope(cx) {
            return false;
        }
        if let Some(repo_id) = kind.working_tree_repository(self.active_repo_id())
            && self
                .state
                .repos
                .iter()
                .find(|repo| repo.id == repo_id)
                .is_some_and(RepoState::is_bare)
        {
            self.explain_working_tree_required(cx);
            return false;
        }
        true
    }

    pub(in crate::view::panels::popover) fn context_menu_action_allowed(
        &mut self,
        action: &ContextMenuAction,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if !self.guard_workspace_branch_scope(cx) {
            return false;
        }
        if matches!(
            action,
            ContextMenuAction::CheckoutBranch { .. }
                | ContextMenuAction::MergeRef { .. }
                | ContextMenuAction::SquashRef { .. }
                | ContextMenuAction::PullBranch { .. }
        ) && !self.guard_workspace_branch_action(cx)
        {
            return false;
        }
        if self.bare_action_reason(action).is_some() {
            self.explain_working_tree_required(cx);
            return false;
        }
        true
    }

    pub(in crate::view::panels::popover) fn resolve_project_branch_choice(
        &mut self,
        choice: BranchExistsChoice,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.guard_workspace_branch_action(cx) {
            self.resolve_open_branch_exists_prompt(choice);
            self.close_popover(cx);
        }
    }

    pub(in crate::view::panels::popover) fn guard_workspace_branch_scope(
        &mut self,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if let Some(target) = &self.sidebar_checkout_target {
            let snapshot = self.store.snapshot().unwrap_or_else(|| self.state.clone());
            if !target.is_current(cx, &snapshot) {
                self.close_popover(cx);
                self.push_toast(
                    components::ToastKind::Warning,
                    tr("The project changed. Open its menu again.").to_owned(),
                    cx,
                );
                return false;
            }
        }
        let Some(scope) = self.workspace_branch_scope else {
            return true;
        };
        let snapshot = self.store.snapshot().unwrap_or_else(|| self.state.clone());
        if scope.is_current(cx, &snapshot) {
            return true;
        }
        self.close_popover(cx);
        self.push_toast(
            components::ToastKind::Warning,
            tr("The project changed. Open its menu again.").to_owned(),
            cx,
        );
        false
    }
}
