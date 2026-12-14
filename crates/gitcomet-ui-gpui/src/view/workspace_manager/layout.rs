//! Workspace management uses the same surfaces and controls as the IDE shell.
use super::{WorkspaceManagerView, components, tr};
use crate::{theme::AppTheme, view::icons::svg_icon};
use gitcomet_state::session::Workspace;
use gpui::{AnyElement, FontWeight, Render, Window, div, prelude::*, px, uniform_list};

fn badge(text: impl Into<gpui::SharedString>, theme: AppTheme) -> gpui::Div {
    div()
        .px_1()
        .text_color(theme.colors.foreground.secondary)
        .text_size(theme.design_text(16.0))
        .child(text.into())
}

fn section_title(text: &'static str, theme: AppTheme) -> gpui::Div {
    div()
        .text_size(theme.design_text(18.0))
        .font_weight(FontWeight::MEDIUM)
        .child(tr(text))
}

impl Render for WorkspaceManagerView {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = AppTheme::current(cx);
        div()
            .id("workspace_manager_surface")
            .debug_selector(|| "workspace_manager_surface".to_owned())
            .flex()
            .size_full()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .text_size(theme.design_text(18.0))
            .text_color(theme.colors.foreground.primary)
            .bg(theme.colors.surface.canvas)
            .child(self.workspace_list(theme, cx))
            .child(self.workspace_contents(theme, cx))
    }
}

impl WorkspaceManagerView {
    fn workspace_list(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let ui_scale = crate::ui_scale::UiScale::current(cx);
        let current = self.current(cx).map(|workspace| workspace.id);
        let spaces = crate::workspaces::workspaces(cx);
        div()
            .id("workspace_manager_sidebar")
            .debug_selector(|| "workspace_manager_sidebar".into())
            .w(ui_scale.px(310.0))
            .flex_none()
            .flex()
            .flex_col()
            .min_h(ui_scale.px(0.0))
            .bg(theme.colors.surface.panel)
            .border_r_1()
            .border_color(theme.colors.stroke.default)
            .child(
                div()
                    .h(ui_scale.px(74.0))
                    .px(ui_scale.px(18.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(ui_scale.design_text(24.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::i18n::format!("Workspaces", "工作空间")),
                    )
                    .child(
                        components::Button::new("workspace_create_shortcut", "+")
                            .style(components::ButtonStyle::Subtle)
                            .disabled(self.busy)
                            .on_click(theme, cx, |this, _, window, cx| {
                                this.show_create_form(window, cx)
                            })
                            .size(ui_scale.px(28.0)),
                    ),
            )
            .child(
                div()
                    .id("workspace_manager_spaces")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h(ui_scale.px(0.0))
                    .px(ui_scale.px(14.0))
                    .flex()
                    .flex_col()
                    .gap(ui_scale.px(7.0))
                    .children(spaces.into_iter().map(|workspace| {
                        let id = workspace.id;
                        let window_id = self.window_id;
                        let selected = current == Some(id);
                        let count = workspace.repositories.len().to_string();
                        components::Button::new(
                            format!("workspace_open_{id}"),
                            workspace.display_name(),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .selected(selected)
                        .selected_bg(theme.colors.accent.subtle_background)
                        .truncate_label()
                        .start_slot(svg_icon(
                            "icons/folder.svg",
                            if selected {
                                theme.colors.accent.foreground
                            } else {
                                theme.colors.foreground.secondary
                            },
                            ui_scale.px(22.0),
                        ))
                        .end_slot(components::ButtonSlot::custom(move |_| {
                            badge(count, theme).text_color(if selected {
                                theme.colors.accent.foreground
                            } else {
                                theme.colors.foreground.secondary
                            })
                        }))
                        .disabled(self.busy)
                        .on_click(theme, cx, move |_, _, _, cx| {
                            cx.defer(move |cx| {
                                crate::app::open_workspace_in_window(cx, window_id, id)
                            })
                        })
                        .w_full()
                        .h(ui_scale.px(44.0))
                        .text_size(theme.design_text(18.0))
                        .flex_none()
                        .justify_start()
                    })),
            )
            .child(self.workspace_creation_controls(theme, cx))
            .into_any_element()
    }

    fn workspace_creation_controls(
        &self,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = crate::ui_scale::UiScale::current(cx);
        div()
            .p(scale.px(18.0))
            .pb(scale.px(32.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap(scale.px(14.0))
            .child(
                components::Button::new(
                    "workspace_import_open",
                    crate::i18n::format!("Import existing workspaces…", "导入已有工作空间…"),
                )
                .style(components::ButtonStyle::Outlined)
                .start_slot(svg_icon(
                    "icons/folder_plus.svg",
                    theme.colors.foreground.primary,
                    scale.px(20.0),
                ))
                .on_click(theme, cx, |this, _, window, cx| {
                    let root = this.root.clone();
                    window.defer(cx, move |window, app| {
                        crate::view::workspace_import::open(root, window, app)
                    });
                })
                .w_full(),
            )
            .child(
                components::Button::new(
                    "workspace_begin_create",
                    crate::i18n::format!("New workspace", "新建工作空间"),
                )
                .style(components::ButtonStyle::Filled)
                .disabled(self.busy)
                .start_slot(svg_icon(
                    "icons/plus.svg",
                    theme.colors.foreground.primary,
                    scale.px(20.0),
                ))
                .on_click(theme, cx, |this, _, window, cx| {
                    this.show_create_form(window, cx);
                })
                .w_full(),
            )
            .when(self.presentation.create_open, |footer| {
                footer.child(self.workspace_create_form(theme, cx))
            })
            .child(
                components::Button::new(
                    "workspace_ai_open",
                    crate::i18n::format!("AI workspace context…", "AI 工作空间入口…"),
                )
                .style(components::ButtonStyle::Subtle)
                .disabled(self.busy)
                .on_click(theme, cx, |this, _, window, cx| {
                    crate::view::workspace_ai::open(this.root.clone(), window, cx)
                })
                .w_full()
                .text_size(scale.design_text(14.0)),
            )
            .when(
                !crate::workspaces::ai_context::errors(cx).is_empty(),
                |footer| {
                    footer.child(
                        div()
                            .text_size(scale.design_text(14.0))
                            .child("AI 索引更新失败。")
                            .children(
                                crate::workspaces::ai_context::errors(cx)
                                    .into_iter()
                                    .map(|error| div().child(error)),
                            )
                            .child(
                                components::Button::new("workspace_ai_retry_sync", "重试 AI 索引")
                                    .style(components::ButtonStyle::Subtle)
                                    .on_click(theme, cx, |_, _, _, cx| {
                                        crate::workspaces::ai_context::request(cx)
                                    }),
                            ),
                    )
                },
            )
            .into_any_element()
    }

    fn workspace_create_form(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.name.clone())
            .child(
                components::Button::new("workspace_create_native", tr("Create and open"))
                    .style(components::ButtonStyle::Filled)
                    .disabled(self.busy || self.name.read(cx).text().trim().is_empty())
                    .on_click(theme, cx, |this, _, _, cx| this.create(cx))
                    .w_full(),
            )
            .child(
                components::Button::new("workspace_cancel_create", tr("Cancel"))
                    .style(components::ButtonStyle::Subtle)
                    .disabled(self.busy)
                    .on_click(theme, cx, |this, _, _, cx| {
                        this.presentation.create_open = false;
                        cx.notify();
                    })
                    .w_full(),
            )
            .into_any_element()
    }

    fn workspace_heading(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let scale = crate::ui_scale::UiScale::current(cx);
        let current = self.current(cx);
        div().px(scale.px(24.0)).pt(scale.px(28.0)).flex_none().flex().flex_col().gap(scale.px(16.0))
            .child(div().w_full().min_h(scale.px(40.0)).flex().flex_wrap().items_center().gap(scale.px(18.0))
                .child(div().min_w(scale.px(0.0)).truncate().text_size(scale.design_text(26.0)).font_weight(FontWeight::SEMIBOLD)
                    .child(current.as_ref().map_or_else(|| tr("Workspace management").to_owned(), Workspace::display_name)))
                .when_some(current.as_ref(), |row, space| row.child(div().text_size(scale.design_text(18.0)).child(crate::i18n::format!("{} projects", "{} 个项目", space.repositories.len()))))
                .when_some(current.as_ref(), |row, space| row.child(
                    components::Button::new("workspace_context_toggle", if self.contexts.open { "收起上下文".to_owned() } else { format!("上下文（{}）", space.contexts.len()) })
                        .style(components::ButtonStyle::Outlined)
                        .on_click(theme, cx, |this, _, _, cx| {
                            this.contexts.open = !this.contexts.open;
                            this.reconcile_contexts(cx);
                            if this.contexts.open { this.body_scroll.set_offset(gpui::point(px(0.0), px(0.0))); }
                            cx.notify();
                        })))
                .when(current.is_some() && !self.renaming, |row| row.child(
                    components::Button::new("workspace_begin_rename", tr("Rename")).style(components::ButtonStyle::Subtle).disabled(self.busy)
                        .start_slot(svg_icon("icons/pencil.svg", theme.colors.foreground.primary, scale.px(18.0)))
                        .on_click(theme, cx, |this, _, window, cx| this.begin_rename(window, cx))))
                .child(div().flex_1()).child(self.discovery_controls(theme, current.is_some(), cx)))
            .child(div().text_size(scale.design_text(18.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!("Manage projects using their original directories, or create independent copies from them.", "管理当前工作空间的项目，可使用项目的原目录，或基于原目录创建独立副本。")))
            .into_any_element()
    }

    fn workspace_contents(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let ui_scale = crate::ui_scale::UiScale::current(cx);
        let current = self.current(cx);
        div().debug_selector(|| "workspace_manager_contents".to_owned()).flex_1().min_w(ui_scale.px(0.0)).min_h(ui_scale.px(0.0)).flex().flex_col()
            .child(self.workspace_heading(theme, cx))
            .child(div().id("workspace_manager_body").overflow_y_scroll().track_scroll(&self.body_scroll)
                .flex_1().min_w(ui_scale.px(0.0)).min_h(ui_scale.px(0.0)).p(ui_scale.px(24.0)).flex().flex_col().gap(ui_scale.px(20.0))
                .when(self.renaming, |d| d.child(self.rename_controls(theme, cx)))
                .when(self.remove_confirm.is_some(), |d| d.child(self.removal_confirmation(theme, cx)))
                .when_some(self.batch_task_panel(theme, cx), |d, panel| d.child(panel))
                .when(self.contexts.open && current.is_some(), |d| d.child(self.context_section(theme, cx)))
                .when((self.busy || !self.candidates.is_empty()) && self.running_batch.is_none(), |d| d.child(self.candidate_section(theme, cx)))
                .child(self.project_section(current.as_ref(), theme, cx))
                .when(current.is_some() && self.presentation.settings_open, |d| d.child(self.copy_location_section(theme, cx)))
                .when(self.recovery_visible(), |d| d.child(self.recovery_section(theme, cx)))
                .when(!self.messages.is_empty(), |d| d.child(self.operation_messages(theme, ui_scale, cx)))
                .child(div().flex().min_w(px(0.0)).items_start().gap_2().text_size(theme.design_text(16.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(svg_icon("icons/git_branch.svg", theme.colors.foreground.secondary, ui_scale.px(14.0)))
                    .child(div().flex_1().min_w(px(0.0)).child(tr("Projects are independent Git repositories. Scanning never initializes the parent folder.")))))
            .into_any_element()
    }

    fn rename_controls(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let ui_scale = crate::ui_scale::UiScale::current(cx);
        div()
            .flex()
            .items_center()
            .gap_2()
            .p_3()
            .rounded(px(theme.radii.panel))
            .bg(theme.colors.surface.canvas)
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .child(section_title("Workspace name", theme))
            .child(
                div()
                    .flex_1()
                    .min_w(ui_scale.px(0.0))
                    .child(self.rename_name.clone()),
            )
            .child(
                components::Button::new("workspace_rename_current", tr("Save"))
                    .style(components::ButtonStyle::Filled)
                    .disabled(self.busy || self.rename_name.read(cx).text().trim().is_empty())
                    .on_click(theme, cx, |this, _, _, cx| this.save_rename(cx)),
            )
            .child(
                components::Button::new("workspace_cancel_rename", tr("Cancel"))
                    .style(components::ButtonStyle::Subtle)
                    .on_click(theme, cx, |this, _, _, cx| {
                        this.renaming = false;
                        cx.notify();
                    }),
            )
            .into_any_element()
    }

    fn project_section(
        &self,
        current: Option<&Workspace>,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let ui_scale = crate::ui_scale::UiScale::current(cx);
        let count = current.map_or(0, |workspace| workspace.repositories.len());
        div()
            .w_full()
            .min_w(ui_scale.px(0.0))
            .flex_none()
            .overflow_hidden()
            .bg(theme.colors.surface.canvas)
            .child(self.project_batch_controls(theme, current.is_some(), cx))
            .when(count > 0, |d| {
                d.child(
                    div()
                        .debug_selector(|| "workspace_project_list".to_owned())
                        .h(super::rows::project_row_height(ui_scale) * count.min(3) as f32)
                        .min_h(ui_scale.px(0.0))
                        .child(
                            uniform_list(
                                "workspace_manager_projects",
                                count,
                                cx.processor(Self::project_rows),
                            )
                            .size_full()
                            .track_scroll(&self.project_scroll),
                        ),
                )
            })
            .when(count == 0, |d| {
                d.child(self.empty_projects(current.is_some(), theme, ui_scale))
            })
            .into_any_element()
    }

    fn empty_projects(
        &self,
        has_workspace: bool,
        theme: AppTheme,
        ui_scale: crate::ui_scale::UiScale,
    ) -> AnyElement {
        div().py_6().px_4().flex().flex_col().items_center().gap_2()
            .child(svg_icon("icons/folder_plus.svg", theme.colors.foreground.secondary, ui_scale.px(20.0)))
            .child(div().font_weight(FontWeight::MEDIUM).text_size(theme.design_text(20.0))
                .child(tr(if has_workspace { "Add your first project" } else { "A workspace for each task" })))
            .child(div().max_w(ui_scale.px(440.0)).text_center().text_size(theme.design_text(18.0))
                .text_color(theme.colors.foreground.secondary)
                .child(tr(if has_workspace {
                    "Add Git projects from any folders, or scan a parent folder to select several at once."
                } else {
                    "Create a named workspace on the left, then add the projects you need."
                })))
            .into_any_element()
    }

    fn discovery_controls(
        &self,
        theme: AppTheme,
        enabled: bool,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = crate::ui_scale::UiScale::current(cx);
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .child(
                components::Button::new(
                    "workspace_add_existing",
                    crate::i18n::format!("Add project", "添加项目"),
                )
                .style(components::ButtonStyle::Filled)
                .disabled(self.busy || !enabled)
                .start_slot(svg_icon(
                    "icons/plus.svg",
                    theme.colors.foreground.primary,
                    scale.px(20.0),
                ))
                .on_click(theme, cx, |this, _, window, cx| this.choose(0, window, cx)),
            )
            .child(
                components::Button::new("workspace_add_options", "▾")
                    .style(components::ButtonStyle::Outlined)
                    .disabled(self.busy || !enabled)
                    .on_click(theme, cx, |this, _, window, cx| {
                        this.open_add_options(window, cx)
                    }),
            )
            .into_any_element()
    }

    fn project_batch_controls(
        &self,
        theme: AppTheme,
        enabled: bool,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let scale = crate::ui_scale::UiScale::current(cx);
        let has_originals = self
            .current(cx)
            .and_then(|space| space.projects)
            .is_some_and(|projects| {
                projects
                    .iter()
                    .any(|project| !project.uses_independent_copy())
            });
        div().w_full().mb(scale.px(24.0)).flex().flex_wrap().items_center().gap(scale.px(16.0))
            .child(components::Button::new("workspace_copy_originals", crate::i18n::format!("Create project copies…", "批量创建副本"))
                .style(components::ButtonStyle::Outlined).disabled(self.busy || !enabled || !has_originals)
                .start_slot(svg_icon("icons/copy_plus.svg", theme.colors.foreground.primary, scale.px(20.0)))
                .on_click(theme, cx, |this, _, window, cx| this.copy_original_projects(window, cx)))
            .child(div().h(scale.px(20.0)).w(scale.px(1.0)).bg(theme.colors.stroke.subtle))
            .child(div().flex_1().min_w(scale.px(0.0)).text_size(scale.design_text(16.0)).text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!("Create independent copies from local committed content; source edits stay in place.", "基于本地已提交内容批量创建副本，原目录中的改动会保留。")))
            .child(components::Button::new("workspace_copy_settings_toggle", crate::i18n::format!("Copy location", "副本位置"))
                .style(components::ButtonStyle::Subtle).selected(self.presentation.settings_open).disabled(!enabled)
                .on_click(theme, cx, |this, _, _, cx| { this.presentation.settings_open = !this.presentation.settings_open; cx.notify(); }))
            .into_any_element()
    }

    fn candidate_section(&self, theme: AppTheme, cx: &mut gpui::Context<Self>) -> AnyElement {
        let ui_scale = crate::ui_scale::UiScale::current(cx);
        let count = self.candidates.len();
        let selected = self.candidates.iter().filter(|row| row.selected).count();
        let repairing = self.candidates.iter().any(|row| row.replaces.is_some());
        let restoring = self
            .candidates
            .iter()
            .any(|row| row.replaces.is_some() && !row.independent);
        let naming = self.candidates.iter().any(|row| row.name_import.is_some());
        div()
            .flex_none()
            .rounded(px(theme.radii.panel))
            .overflow_hidden()
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .bg(theme.colors.surface.canvas)
            .child(
                div()
                    .p_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.colors.stroke.subtle)
                    .child(section_title(
                        if self.busy {
                            "Working…"
                        } else if restoring {
                            "Use original directory"
                        } else if repairing {
                            "Create project copies"
                        } else {
                            "Projects to add"
                        },
                        theme,
                    ))
                    .child(badge(crate::i18n::format!("Selected {selected} / {count} · awaiting confirmation", "已选 {selected} / {count} · 待确认"), theme))
                    .child(div().flex_1())
                    .when(self.busy, |d| {
                        d.child(
                            components::Button::new("workspace_cancel_operation", tr("Cancel"))
                                .style(components::ButtonStyle::Subtle)
                                .on_click(theme, cx, |this, _, _, cx| {
                                    this.cancellation.cancel();
                                    cx.notify();
                                }),
                        )
                    }),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .h(self.candidate_list_row_height(ui_scale) * count.min(3) as f32)
                        .child(
                            uniform_list(
                                "workspace_discovered_projects",
                                count,
                                cx.processor(Self::candidate_rows),
                            )
                            .size_full()
                            .track_scroll(&self.candidate_scroll),
                        ),
                )
            })
            .when(count > 0, |d| {
                d.child(
                    div()
                        .p_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .border_t_1()
                        .border_color(theme.colors.stroke.subtle)
                        .bg(theme.colors.surface.panel)
                        .child(
                            div()
                                .text_size(theme.design_text(18.0))
                                .text_color(theme.colors.foreground.secondary)
                                .child(tr(if naming {
                                    "Review imported names. Only selected projects will be updated."
                                } else if self.candidates.iter().all(|row| !row.independent) {
                                    "Use the selected original directories directly. Shared directories share branch and file changes."
                                } else {
                                    "Independent copies start from local committed content. Source changes are kept in the source directory; no network access is needed."
                                })),
                        )
                        .child(
                            components::Button::new(
                                "workspace_add_selected",
                                tr(if self.busy {
                                    "Working…"
                                } else if restoring {
                                    "Use original directory"
                                } else if repairing {
                                    "Create copies for selected projects"
                                } else if naming {
                                    "Apply selected projects"
                                } else {
                                    "Add selected projects"
                                }),
                            )
                            .style(components::ButtonStyle::Filled)
                            .disabled(self.busy || selected == 0 || self.pending_retry_reviews(cx))
                            .on_click(theme, cx, |this, _, _, cx| this.add(cx)),
                        ),
                )
            })
            .into_any_element()
    }

    fn operation_messages(
        &self,
        theme: AppTheme,
        ui_scale: crate::ui_scale::UiScale,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let failed = self
            .messages
            .iter()
            .any(|message| message.starts_with(tr("Failed")));
        let color = if failed {
            theme.colors.status.danger.foreground
        } else {
            theme.colors.foreground.secondary
        };
        let summary = self
            .messages
            .last()
            .and_then(|message| message.lines().find(|line| !line.is_empty()))
            .unwrap_or_default()
            .to_owned();
        div()
            .id("workspace_operation_messages")
            .px_3()
            .py_2()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(theme.radii.panel))
            .bg(theme.colors.surface.canvas)
            .text_size(theme.design_text(18.0))
            .text_color(color)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.0)).truncate().child(summary))
                    .child(
                        components::Button::new(
                            "workspace_message_details",
                            tr(if self.messages_expanded {
                                "Hide details"
                            } else {
                                "Show details"
                            }),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .on_click(theme, cx, |this, _, _, cx| {
                            this.messages_expanded = !this.messages_expanded;
                            cx.notify();
                        })
                        .h(components::in_row_control_height(ui_scale)),
                    )
                    .child(
                        components::Button::new("workspace_message_dismiss", tr("Dismiss"))
                            .style(components::ButtonStyle::Subtle)
                            .disabled(self.busy)
                            .on_click(theme, cx, |this, _, _, cx| {
                                this.messages.clear();
                                this.messages_expanded = false;
                                cx.notify();
                            })
                            .h(components::in_row_control_height(ui_scale)),
                    ),
            )
            .when(self.messages_expanded, |d| {
                d.child(
                    div()
                        .id("workspace_operation_details")
                        .debug_selector(|| "workspace_operation_details".to_owned())
                        .max_h(ui_scale.px(160.0))
                        .overflow_y_scroll()
                        .child(self.messages.join("\n")),
                )
                .child(
                    components::Button::new("workspace_message_copy", tr("Copy details"))
                        .style(components::ButtonStyle::Subtle)
                        .on_click(theme, cx, |this, _, _, cx| {
                            crate::clipboard::write_text(
                                cx,
                                this.messages.join("\n"),
                                crate::clipboard::CopySource::ErrorDetails,
                            )
                        }),
                )
            })
            .into_any_element()
    }
}
