//! Local remote configuration, read only while a project menu needs it.
use super::{
    AppTheme, Loadable, PopoverHost, PopoverKind, RemotePopoverKind, RemoteUrlKind, RepoId,
    RepoPopoverKind, components, div, popover_rule, popover_scaled_px_fn, popover_title,
    prompt_footer_row,
};
use crate::i18n::tr;
use crate::view::workspace_branches::WorkspaceBranchScope;
use gitcomet_core::{remote_url::RemoteConfiguration, services::CancellationToken};
use gpui::{Context, Div, prelude::*};

pub(super) fn width_spec(kind: &RemotePopoverKind) -> super::PopoverWidthSpec {
    match kind {
        RemotePopoverKind::Manage { .. } => super::PopoverWidthSpec::fixed(680.0),
        RemotePopoverKind::AddPrompt | RemotePopoverKind::EditUrlPrompt { .. } => {
            super::DIALOG_640_WIDTH
        }
        RemotePopoverKind::RemoveConfirm { .. } | RemotePopoverKind::DeleteBranchConfirm { .. } => {
            super::DIALOG_420_WIDTH
        }
        RemotePopoverKind::Menu { .. } => super::DEFAULT_CONTEXT_MENU_WIDTH,
        RemotePopoverKind::OpenInBrowserMenu => super::REMOTE_WEB_PICKER_WIDTH,
    }
}

pub(super) fn dispatch(
    this: &mut PopoverHost,
    repo_id: RepoId,
    kind: RemotePopoverKind,
    cx: &mut Context<PopoverHost>,
) -> Div {
    match kind {
        RemotePopoverKind::Manage { scope } => panel(this, scope, cx),
        RemotePopoverKind::AddPrompt => super::remote_add_prompt::panel(this, repo_id, cx),
        RemotePopoverKind::EditUrlPrompt { name, kind } => {
            super::remote_edit_url_prompt::panel(this, repo_id, name, kind, cx)
        }
        RemotePopoverKind::RemoveConfirm { name } => {
            super::remote_remove_confirm::panel(this, repo_id, name, cx)
        }
        RemotePopoverKind::DeleteBranchConfirm { remote, branch } => {
            super::delete_remote_branch_confirm::panel(this, repo_id, remote, branch, cx)
        }
        kind @ (RemotePopoverKind::Menu { .. } | RemotePopoverKind::OpenInBrowserMenu) => {
            this.context_menu_view(PopoverKind::remote(repo_id, kind), cx)
        }
    }
}

pub(super) struct RemoteManagement {
    key: Option<(RepoId, u64, u64)>,
    data: Loadable<Vec<RemoteConfiguration>>,
    cancellation: CancellationToken,
    task: Option<gpui::Task<()>>,
}

impl Default for RemoteManagement {
    fn default() -> Self {
        Self {
            key: None,
            data: Loadable::NotLoaded,
            cancellation: CancellationToken::new(),
            task: None,
        }
    }
}

impl RemoteManagement {
    pub(super) fn reset(&mut self) {
        self.cancellation.cancel();
        *self = Self::default();
    }
}

impl PopoverHost {
    #[cfg(test)]
    pub(in crate::view) fn remote_configuration_for_tests(
        &self,
    ) -> Option<Vec<RemoteConfiguration>> {
        self.remote_management.data.ready().cloned()
    }

    #[cfg(test)]
    pub(in crate::view) fn remote_url_text_for_tests(&self, cx: &gpui::App) -> String {
        self.remote_url_edit_input.read(cx).text().to_owned()
    }

    pub(super) fn load_remote_configuration(&mut self, repo_id: RepoId, cx: &mut Context<Self>) {
        let Some(repo) = self.state.repos.iter().find(|repo| repo.id == repo_id) else {
            return;
        };
        let key = (repo_id, repo.lifetime(), repo.remotes_rev);
        if self.remote_management.key == Some(key) {
            return;
        }
        self.remote_management.reset();
        self.remote_management.key = Some(key);
        self.remote_management.data = Loadable::Loading;
        let token = self.remote_management.cancellation.clone();
        let store = self.store.clone();
        self.remote_management.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let repo = store
                        .repository(key.0, key.1)
                        .ok_or_else(|| tr("Project unavailable. Refresh the review.").to_owned())?;
                    let _lease = repo
                        .acquire_operation_lease()
                        .map_err(|error| error.to_string())?;
                    repo.remote_configuration(&token)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.remote_management.key != Some(key) {
                    return;
                }
                this.remote_management.data = match result {
                    Ok(remotes) => Loadable::Ready(remotes),
                    Err(error) => Loadable::Error(error),
                };
                this.seed_loaded_remote_url(key.0, cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn configured_remote_url(
        &self,
        repo_id: RepoId,
        name: &str,
        kind: RemoteUrlKind,
    ) -> Option<String> {
        if !self.remote_edit_metadata_ready(repo_id) {
            return None;
        }
        self.remote_management
            .data
            .ready()?
            .iter()
            .find(|remote| remote.name == name)
            .and_then(|remote| {
                match kind {
                    RemoteUrlKind::Fetch => remote.fetch_urls.first(),
                    RemoteUrlKind::Push => remote
                        .push_urls
                        .first()
                        .or_else(|| remote.fetch_urls.first()),
                }
                .cloned()
            })
    }

    fn seed_loaded_remote_url(&mut self, repo_id: RepoId, cx: &mut Context<Self>) {
        let Some(PopoverKind::Repo {
            repo_id: current,
            kind: RepoPopoverKind::Remote(RemotePopoverKind::EditUrlPrompt { name, kind }),
        }) = &self.popover
        else {
            return;
        };
        if *current != repo_id || !self.remote_url_edit_input.read(cx).text().is_empty() {
            return;
        }
        let text = self
            .configured_remote_url(repo_id, name, *kind)
            .unwrap_or_default();
        self.remote_url_edit_input
            .update(cx, |input, cx| input.set_text(text, cx));
    }

    pub(super) fn remote_edit_metadata_ready(&self, repo_id: RepoId) -> bool {
        self.remote_management.key.is_some_and(|key| {
            self.state.repos.iter().any(|repo| {
                repo.id == repo_id && key == (repo.id, repo.lifetime(), repo.remotes_rev)
            })
        }) && matches!(self.remote_management.data, Loadable::Ready(_))
    }

    pub(super) fn remote_configuration_notice(&self) -> Option<String> {
        match &self.remote_management.data {
            Loadable::Error(error) => Some(format!(
                "{}\n{error}",
                tr("Could not read remote configuration.")
            )),
            Loadable::NotLoaded | Loadable::Loading => Some(tr("Loading…").to_owned()),
            _ => None,
        }
    }

    fn remote_management_action(
        &mut self,
        repo_id: RepoId,
        kind: RemotePopoverKind,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if self.guard_workspace_branch_scope(cx) {
            self.open_popover_centered(PopoverKind::remote(repo_id, kind), window, cx);
        }
    }
}

pub(super) fn panel(
    this: &mut PopoverHost,
    scope: WorkspaceBranchScope,
    cx: &mut Context<PopoverHost>,
) -> Div {
    this.load_remote_configuration(scope.repo_id, cx);
    let theme = AppTheme::current(cx);
    let scaled_px = popover_scaled_px_fn(cx);
    let project = crate::workspaces::workspace_for_window(cx, scope.window)
        .and_then(|space| space.projects)
        .and_then(|projects| {
            projects
                .into_iter()
                .find(|project| project.id.as_u128() == scope.project)
        });
    let mut body = div()
        .id("workspace_remotes_list")
        .max_h(scaled_px(360.0))
        .overflow_y_scroll();
    match &this.remote_management.data {
        Loadable::Ready(remotes) => {
            if remotes.is_empty() {
                body = body.child(super::popover_detail(theme, tr("No remotes configured.")));
            }
            for (index, remote) in remotes.iter().enumerate() {
                body = body.child(remote_row(scope.repo_id, remote, index, theme, cx));
            }
        }
        Loadable::Error(error) => {
            body = body.child(super::popover_detail(
                theme,
                format!("{}\n{error}", tr("Could not read remote configuration.")),
            ));
        }
        _ => {
            body = body.child(super::popover_detail(theme, tr("Loading…")));
        }
    }
    div().flex().flex_col().w_full().max_w(scaled_px(680.0))
        .child(popover_title(theme, tr("Manage remotes")))
        .when_some(project, |panel, project| panel.child(super::popover_detail(theme, format!("{}\n{}", project.name, project.workdir.display())))
            .child(super::popover_detail(theme, tr(if project.uses_independent_copy() { "Remote changes apply only to this project's independent copy." } else { "Remote changes apply to this original directory and every workspace using it." }))))
        .child(popover_rule(theme)).child(body).child(popover_rule(theme))
        .child(prompt_footer_row()
            .child(components::Button::new("workspace_remotes_close", tr("Close")).style(components::ButtonStyle::Subtle).on_click(theme, cx, |this, _, window, cx| this.close_popover_and_restore_focus(window, cx)))
            .child(components::Button::new("workspace_remotes_refresh", tr("Refresh")).style(components::ButtonStyle::Subtle).on_click(theme, cx, move |this, _, _, cx| {
                this.remote_management.reset(); this.load_remote_configuration(scope.repo_id, cx); cx.notify();
            }))
            .child(components::Button::new("workspace_remotes_add", tr("Add remote")).style(components::ButtonStyle::Filled).on_click(theme, cx, move |this, _, window, cx| this.remote_management_action(scope.repo_id, RemotePopoverKind::AddPrompt, window, cx))))
}

fn remote_row(
    repo_id: RepoId,
    remote: &RemoteConfiguration,
    index: usize,
    theme: AppTheme,
    cx: &mut Context<PopoverHost>,
) -> Div {
    let name = remote.name.clone();
    let fetch = remote
        .fetch_urls
        .iter()
        .map(|url| gitcomet_core::text_utils::redact_url_userinfo(url))
        .collect::<Vec<_>>()
        .join("\n");
    let push = if remote.push_urls.is_empty() {
        tr("Uses fetch addresses").to_owned()
    } else {
        remote
            .push_urls
            .iter()
            .map(|url| gitcomet_core::text_utils::redact_url_userinfo(url))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut row = div()
        .px_2()
        .py_2()
        .border_b_1()
        .border_color(theme.colors.stroke.subtle)
        .child(
            div()
                .text_color(theme.colors.foreground.primary)
                .child(name.clone()),
        )
        .child(super::popover_detail(
            theme,
            format!(
                "{}: {}",
                tr("Fetch addresses"),
                if fetch.is_empty() {
                    tr("No address configured")
                } else {
                    &fetch
                }
            ),
        ))
        .child(super::popover_detail(
            theme,
            format!("{}: {push}", tr("Push addresses")),
        ));
    let mut actions = div().flex().flex_wrap().gap_1();
    for (label, suffix, kind) in [
        ("Edit fetch URL…", "fetch", RemoteUrlKind::Fetch),
        ("Edit push URL…", "push", RemoteUrlKind::Push),
    ] {
        let name = name.clone();
        actions = actions.child(
            components::Button::new(
                format!("workspace_remotes_{suffix}_{index}"),
                crate::i18n::git_menus::text(label),
            )
            .style(components::ButtonStyle::Subtle)
            .on_click(theme, cx, move |this, _, window, cx| {
                this.remote_management_action(
                    repo_id,
                    RemotePopoverKind::EditUrlPrompt {
                        name: name.clone(),
                        kind,
                    },
                    window,
                    cx,
                )
            }),
        );
    }
    row = row.child(
        actions.child(
            components::Button::new(
                format!("workspace_remotes_remove_{index}"),
                crate::i18n::git_menus::text("Remove remote…"),
            )
            .style(components::ButtonStyle::Subtle)
            .on_click(theme, cx, move |this, _, window, cx| {
                this.remote_management_action(
                    repo_id,
                    RemotePopoverKind::RemoveConfirm { name: name.clone() },
                    window,
                    cx,
                )
            }),
        ),
    );
    if remote.push_urls.len() > 1 {
        row = row.child(super::popover_detail(
            theme,
            tr("Git pushes to every push address configured for this remote."),
        ));
    }
    row
}
