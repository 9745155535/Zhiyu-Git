//! Uses the application's existing menu renderer and deferred action ordering.
use super::{TreeRow, WorkspaceChangesView, navigation::CursorKey};
use gitcomet_extension_api::{HostedAction, HostedMenuItem};
use gitcomet_state::session::{WorkspaceId, WorkspaceProject};
use gpui::{Pixels, Point, Window};
use std::path::PathBuf;

#[derive(Clone, Debug)]
struct MenuTarget {
    workspace: Option<WorkspaceId>,
    key: CursorKey,
    project: Option<WorkspaceProject>,
    workdir: PathBuf,
    revision: Option<(Option<String>, Option<gitcomet_core::domain::CommitId>)>,
}

impl PartialEq for MenuTarget {
    fn eq(&self, other: &Self) -> bool {
        self.workspace == other.workspace
            && self.key == other.key
            && self.workdir == other.workdir
            && self.revision == other.revision
            && super::read_snapshot::same_project(self.project.as_ref(), other.project.as_ref())
    }
}

impl WorkspaceChangesView {
    pub(super) fn inline_index_button(
        &self,
        index: usize,
        theme: crate::theme::AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        use crate::view::GitCometTooltipExt as _;
        use gitcomet_state::store::WorkspaceIndexOperation;
        use gpui::prelude::*;
        let Some(target) = self.menu_target(index, cx) else {
            return gpui::div().into_any_element();
        };
        let CursorKey::File(row) = &target.key else {
            return gpui::div().into_any_element();
        };
        let operation = match row.area {
            gitcomet_core::domain::DiffArea::Staged => WorkspaceIndexOperation::Unstage,
            gitcomet_core::domain::DiffArea::Unstaged => WorkspaceIndexOperation::Stage,
        };
        // This button acts on this exact area row, independently of both types
        // of multi-selection. Menus and toolbars retain their broader scopes.
        let scope = vec![row.file.clone()];
        let mut plans = self.index_plans(&scope, operation);
        self.bind_submission_projects(&mut plans, cx);
        let authorities: Option<Vec<_>> = plans
            .iter()
            .map(|plan| self.scan_write_authority(plan))
            .collect();
        let disabled =
            self.scanning || self.committing || plans.is_empty() || !self.scope_is_fresh(&scope);
        let stage = operation == WorkspaceIndexOperation::Stage;
        let scale = crate::ui_scale::UiScale::current(cx);
        super::components::Button::new(format!("workspace_index_file_{index}"), "")
            .style(super::components::ButtonStyle::Subtle)
            .no_focus()
            .disabled(disabled)
            .start_slot(crate::view::icons::svg_icon(
                if stage {
                    "icons/plus.svg"
                } else {
                    "icons/minus.svg"
                },
                theme.colors.foreground.primary,
                scale.px(18.0),
            ))
            .on_click(theme, cx, move |view, _, window, cx| {
                if authorities
                    .as_ref()
                    .is_some_and(|tokens| tokens.iter().all(|token| !token.is_cancelled()))
                    && let Some(index) = view.resolve_menu_target(&target, cx)
                {
                    view.focus_tree_row(index, window, cx);
                    view.update_index(plans.clone(), operation, cx);
                }
                cx.stop_propagation();
            })
            .size(scale.px(28.0))
            .gitcomet_tooltip(
                theme,
                crate::i18n::format!(
                    "{} this file; commit checkboxes are unchanged",
                    "{}此文件，不改变提交勾选",
                    if stage {
                        crate::i18n::tr("Stage")
                    } else {
                        crate::i18n::tr("Unstage")
                    }
                )
                .into(),
            )
            .into_any_element()
    }

    fn menu_target(&self, index: usize, cx: &gpui::App) -> Option<MenuTarget> {
        if !self.active || !self.owns_workspace(cx) {
            return None;
        }
        let (workdir, revision) = match self.rows.get(index)? {
            TreeRow::Repository(repo)
            | TreeRow::Area(repo, _)
            | TreeRow::Folder(repo, _)
            | TreeRow::File(repo, _, _, _) => {
                let repo = &self.repositories[*repo];
                (
                    repo.workdir.clone(),
                    repo.changes
                        .as_ref()
                        .ok()
                        .map(|changes| (changes.branch.clone(), changes.head.clone())),
                )
            }
            TreeRow::UnavailableProject(project) => {
                (self.unavailable_projects[*project].workdir.clone(), None)
            }
            TreeRow::Notice(..) => return None,
        };
        let workspace = crate::workspaces::workspace_for_window(cx, self.window_id);
        let project =
            if let Some(projects) = workspace.as_ref().and_then(|space| space.projects.as_ref()) {
                Some(
                    projects
                        .iter()
                        .find(|project| project.workdir == workdir)?
                        .clone(),
                )
            } else {
                None
            };
        Some(MenuTarget {
            workspace: self.workspace_id,
            key: self.row_key(index)?,
            project,
            workdir,
            revision,
        })
    }

    fn resolve_menu_target(&self, target: &MenuTarget, cx: &gpui::App) -> Option<usize> {
        self.rows.iter().enumerate().find_map(|(index, _)| {
            (self.row_key(index).as_ref() == Some(&target.key)
                && self.menu_target(index, cx).as_ref() == Some(target))
            .then_some(index)
        })
    }

    pub(super) fn defer_workspace_manager(&self, cx: &mut gpui::Context<Self>) {
        let weak = cx.weak_entity();
        let root = self.root.clone();
        cx.defer(move |cx| {
            let Ok(handle) = root.read_with(cx, |root, _| root.window_handle) else {
                return;
            };
            let _ = handle.update(cx, |_, window, cx| {
                let allowed = weak
                    .read_with(cx, |view, cx| view.active && view.owns_workspace(cx))
                    .unwrap_or(false);
                if allowed {
                    let _ = root.update(cx, |root, cx| root.open_workspace_manager(window, cx));
                }
            });
        });
    }

    pub(super) fn open_tree_menu(
        &mut self,
        index: usize,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(target) = self.menu_target(index, cx) else {
            return;
        };
        let Ok(Some(host)) = self.root.read_with(cx, |root, _| {
            root.extension_window
                .as_ref()
                .map(|extension| extension.host())
        }) else {
            return;
        };
        let relative = match &target.key {
            CursorKey::File(row) => Some(row.file.2.clone()),
            CursorKey::Folder(_, _, path, _) => Some(path.clone()),
            _ => None,
        };
        let mut items = Vec::new();
        if matches!(target.key, CursorKey::File(_)) {
            let weak = cx.weak_entity();
            let target = target.clone();
            items.push(HostedMenuItem::action(HostedAction::new(
                crate::i18n::tr("Show diff"),
                move |cx| {
                    let _ = weak.update(cx, |view, cx| {
                        if let Some(index) = view.resolve_menu_target(&target, cx)
                            && let TreeRow::File(repo, file, _, area) = view.rows[index]
                        {
                            view.open_file_area(repo, file, area, cx);
                        }
                    });
                },
            )));
            items.push(HostedMenuItem::Separator);
        }
        for (label, path) in relative
            .as_ref()
            .map(|path| ("Copy relative path", path.clone()))
            .into_iter()
            .chain(std::iter::once((
                "Copy absolute path",
                relative
                    .as_ref()
                    .map_or_else(|| target.workdir.clone(), |path| target.workdir.join(path)),
            )))
        {
            let weak = cx.weak_entity();
            let target = target.clone();
            items.push(HostedMenuItem::action(HostedAction::new(
                crate::i18n::tr(label),
                move |cx| {
                    if weak
                        .read_with(cx, |view, cx| {
                            view.resolve_menu_target(&target, cx).is_some()
                        })
                        .unwrap_or(false)
                    {
                        crate::clipboard::write_text(
                            cx,
                            path.to_string_lossy().into_owned(),
                            crate::clipboard::CopySource::ContextMenu,
                        );
                    }
                },
            )));
        }
        self.append_index_menu(index, &target, &mut items, cx);
        items.push(HostedMenuItem::Separator);
        let weak = cx.weak_entity();
        let target = target.clone();
        items.push(HostedMenuItem::action(HostedAction::new(
            crate::i18n::tr("Manage workspaces"),
            move |cx| {
                let _ = weak.update(cx, |view, cx| {
                    if view.resolve_menu_target(&target, cx).is_some() {
                        view.defer_workspace_manager(cx);
                    }
                });
            },
        )));
        let weak = cx.weak_entity();
        let handle = window.window_handle();
        let _ = host.open_menu_with_on_closed(
            anchor,
            items,
            move |cx| {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if view.active
                                && view.owns_workspace(cx)
                                && view
                                    .root
                                    .read_with(cx, |root, cx| !root.popover_host.read(cx).is_open())
                                    .unwrap_or(false)
                            {
                                window.focus(&view.navigation.focus, cx);
                            }
                        });
                    });
                });
            },
            cx,
        );
    }
}

impl WorkspaceChangesView {
    fn append_index_menu(
        &self,
        index: usize,
        target: &MenuTarget,
        items: &mut Vec<HostedMenuItem>,
        cx: &gpui::Context<Self>,
    ) {
        use gitcomet_state::store::WorkspaceIndexOperation;
        let scope = self.row_file_scope(index);
        if scope.is_empty() {
            return;
        }
        items.push(HostedMenuItem::Separator);
        items.push(HostedMenuItem::Header(
            crate::i18n::format!(
                "File selection: {} (independent of commit checkboxes)",
                "文件选择：{} 个（与提交勾选独立）",
                scope.len()
            )
            .into(),
        ));
        if let TreeRow::File(repo, file, _, _) = self.rows[index] {
            let Some(status) = self
                .displayed_changes(&self.repositories[repo])
                .and_then(|changes| changes.files.get(file))
            else {
                return;
            };
            for (area, available, label) in [
                (
                    gitcomet_core::domain::DiffArea::Staged,
                    status.staged,
                    "Show staged diff",
                ),
                (
                    gitcomet_core::domain::DiffArea::Unstaged,
                    status.unstaged,
                    "Show unstaged diff",
                ),
            ] {
                if !available {
                    continue;
                }
                let weak = cx.weak_entity();
                let target = target.clone();
                items.push(HostedMenuItem::action(HostedAction::new(
                    crate::i18n::tr(label),
                    move |cx| {
                        let _ = weak.update(cx, |view, cx| {
                            if let Some(index) = view.resolve_menu_target(&target, cx)
                                && let TreeRow::File(repo, file, _, _) = view.rows[index]
                            {
                                view.open_file_area(repo, file, area, cx);
                            }
                        });
                    },
                )));
            }
        }
        for (operation, label) in [
            (WorkspaceIndexOperation::Stage, "Stage selected files"),
            (WorkspaceIndexOperation::Unstage, "Unstage selected files"),
        ] {
            let operation_scope = self.row_index_scope(index, operation);
            let mut plans = self.index_plans(&operation_scope, operation);
            self.bind_submission_projects(&mut plans, cx);
            let disabled = plans.is_empty()
                || self.committing
                || self.scanning
                || !self.scope_is_fresh(&scope);
            let authorities: Option<Vec<_>> = plans
                .iter()
                .map(|plan| self.scan_write_authority(plan))
                .collect();
            let weak = cx.weak_entity();
            let target = target.clone();
            items.push(
                HostedMenuItem::action(HostedAction::new(crate::i18n::tr(label), move |cx| {
                    let _ = weak.update(cx, |view, cx| {
                        if authorities
                            .as_ref()
                            .is_some_and(|tokens| tokens.iter().all(|token| !token.is_cancelled()))
                            && view.resolve_menu_target(&target, cx).is_some()
                        {
                            view.update_index(plans.clone(), operation, cx);
                        }
                    });
                }))
                .disabled(disabled),
            );
        }
        let plans = self.revert_plans(&scope, cx);
        let authorities: Option<Vec<_>> = plans.as_ref().ok().and_then(|plans| {
            plans
                .iter()
                .map(|plan| self.scan_write_authority(plan))
                .collect()
        });
        let weak = cx.weak_entity();
        let target = target.clone();
        items.push(HostedMenuItem::action(HostedAction::new(
            crate::i18n::format!("Revert selected changes ({} files)…", "回退所选更改（{} 个文件）…", scope.len()),
            move |cx| {
                let _ = weak.update(cx, |view, cx| {
                    if view.resolve_menu_target(&target, cx).is_none()
                        || authorities.as_ref().is_none_or(|tokens| tokens.iter().any(|token| token.is_cancelled())) {
                        view.revert_notice(crate::i18n::tr("The selected files or project changed. Refresh and select them again.").to_owned(), cx);
                    } else {
                        match &plans {
                            Ok(plans) => view.open_revert(plans.clone(), cx),
                            Err(error) => view.revert_notice(super::revert::error_text(error), cx),
                        }
                    }
                });
            },
        )).disabled(self.committing || self.scanning));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::keyboard::setup;
    use super::*;

    fn keys(cx: &mut gpui::VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
    }

    #[gpui::test]
    fn workspace_tree_menu_pairs_right_release_and_supports_keyboard_copy_and_focus(
        cx: &mut gpui::TestAppContext,
    ) {
        let (root, tree, cx) = setup(cx);
        let bounds = cx.debug_bounds("workspace_row_3").unwrap();
        let point = gpui::point(bounds.right() - gpui::px(12.0), bounds.center().y);
        cx.simulate_mouse_down(point, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.update(|_, app| {
            assert!(
                root.read(app)
                    .popover_host
                    .read(app)
                    .popover_kind_for_tests()
                    .is_none()
            )
        });
        cx.simulate_mouse_up(point, gpui::MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        cx.update(|_, app| {
            assert!(matches!(
                root.read(app)
                    .popover_host
                    .read(app)
                    .popover_kind_for_tests(),
                Some(crate::view::PopoverKind::Hosted { menu: true, .. })
            ))
        });
        keys(cx, "home down enter");
        cx.update(|window, app| {
            tree.update(app, |_, cx| {
                assert_eq!(
                    crate::clipboard::read_text(cx).as_deref(),
                    Some("src/审批/a.rs")
                )
            });
            assert!(tree.read(app).navigation.focus.is_focused(window));
            assert!(tree.read(app).selected.is_empty());
        });
        keys(cx, "shift-f10");
        cx.update(|_, app| {
            assert!(matches!(
                root.read(app)
                    .popover_host
                    .read(app)
                    .popover_kind_for_tests(),
                Some(crate::view::PopoverKind::Hosted { menu: true, .. })
            ))
        });
        keys(cx, "escape");
        cx.update(|window, app| assert!(tree.read(app).navigation.focus.is_focused(window)));
        keys(cx, "shift-f10 end enter");
        cx.update(|_, app| {
            assert!(root.read(app).repositories.manager.open);
            assert!(!tree.read(app).active);
        });
    }

    #[gpui::test]
    fn workspace_tree_menu_targets_follow_files_and_reject_changed_head_lifetime_and_membership(
        cx: &mut gpui::TestAppContext,
    ) {
        let (_, tree, cx) = setup(cx);
        cx.update(|_, app| {
            tree.update(app, |view, cx| {
                let first = view
                    .rows
                    .iter()
                    .position(|row| {
                        matches!(
                            row,
                            TreeRow::File(0, _, _, gitcomet_core::domain::DiffArea::Unstaged)
                        )
                    })
                    .unwrap();
                let target = view.menu_target(first, cx).unwrap();
                let repo = &mut view.repositories[0];
                repo.changes.as_mut().unwrap().files.swap(0, 1);
                view.rebuild_rows();
                let index = view.resolve_menu_target(&target, cx).unwrap();
                let TreeRow::File(repo, file, _, _) = view.rows[index] else {
                    panic!("file moved")
                };
                assert_eq!(
                    view.repositories[repo].changes.as_ref().unwrap().files[file].path,
                    PathBuf::from("src/审批/a.rs")
                );
                view.repositories[0].changes.as_mut().unwrap().head =
                    Some(gitcomet_core::domain::CommitId("changed".into()));
                assert!(view.resolve_menu_target(&target, cx).is_none());
                let target = view.menu_target(index, cx).unwrap();
                view.repositories[0].lifetime += 1;
                assert!(view.resolve_menu_target(&target, cx).is_none());
                let target = view.menu_target(index, cx).unwrap();
                view.active = false;
                assert!(view.resolve_menu_target(&target, cx).is_none());
                view.active = true;
                let id = view.workspace_id.unwrap();
                assert!(crate::workspaces::remove_workspace_project(
                    cx,
                    id,
                    &target.workdir
                ));
                // Removing catalog ownership, rather than merely closing a tab,
                // makes old menu actions ineligible.
                assert!(view.resolve_menu_target(&target, cx).is_none());
            })
        });
    }
    #[gpui::test]
    fn workspace_menu_area_identity_never_redirects_to_another_copy_of_the_path(
        cx: &mut gpui::TestAppContext,
    ) {
        let (_, tree, cx) = setup(cx);
        cx.update(|_, app| {
            tree.update(app, |view, cx| {
                let file = &mut view.repositories[0].changes.as_mut().unwrap().files[0];
                file.staged = true;
                file.staged_kind = Some(gitcomet_core::domain::FileStatusKind::Modified);
                view.rebuild_rows();
                let index = view
                    .rows
                    .iter()
                    .position(|row| {
                        matches!(
                            row,
                            TreeRow::File(0, 0, _, gitcomet_core::domain::DiffArea::Staged)
                        )
                    })
                    .unwrap();
                let target = view.menu_target(index, cx).unwrap();
                let key = target.key.clone();
                view.repositories[0].changes.as_mut().unwrap().files[0].staged = false;
                view.repositories[0].changes.as_mut().unwrap().files[0].staged_kind = None;
                view.rebuild_rows();
                assert!(view.resolve_menu_target(&target, cx).is_none());
                assert!(view.resolve_row_key(&key).is_none());
                assert!(view.rows.iter().any(|row| matches!(
                    row,
                    TreeRow::File(0, 0, _, gitcomet_core::domain::DiffArea::Unstaged)
                )));
            })
        });
    }
}
