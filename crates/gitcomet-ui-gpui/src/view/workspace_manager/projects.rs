//! Project cards keep names, actual directories and secondary actions distinct.
use super::{
    WorkspaceManagerView, components,
    project_actions::{PathKind, ProjectTarget},
    tr,
};
use crate::{
    theme::AppTheme,
    ui_scale::UiScale,
    view::{GitCometTooltipExt as _, icons::svg_icon},
};
use gpui::{AnyElement, Context, div, prelude::*};

pub(super) fn rows(
    this: &mut WorkspaceManagerView,
    range: std::ops::Range<usize>,
    cx: &mut Context<WorkspaceManagerView>,
) -> Vec<AnyElement> {
    let Some(space) = this.current(cx) else {
        return vec![];
    };
    let scale = UiScale::current(cx);
    let theme = AppTheme::current(cx);
    let projects = space.projects.unwrap_or_default();
    range
        .filter_map(|index| {
            let project = projects.get(index)?.clone();
            let target = ProjectTarget {
                workspace: space.id,
                project: project.clone(),
                index,
            };
            Some(
                div()
                    .id(("workspace_project_row", index))
                    .debug_selector(move || format!("workspace_project_row_{index}"))
                    .w_full()
                    .min_w(scale.px(0.0))
                    .h(super::rows::project_row_height(scale))
                    .pb(scale.px(12.0))
                    .child(
                        div()
                            .debug_selector(move || format!("workspace_project_card_{index}"))
                            .w_full()
                            .h_full()
                            .min_w(scale.px(0.0))
                            .min_h(scale.px(150.0))
                            .px(scale.px(20.0))
                            .py(scale.px(20.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(scale.px(16.0))
                            .rounded(scale.px(8.0))
                            .border_1()
                            .border_color(theme.colors.stroke.default)
                            .bg(theme.colors.surface.canvas)
                            .child(header(this, target.clone(), theme, scale, cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(scale.px(9.0))
                                    .child(path_row(
                                        target.clone(),
                                        PathKind::Source,
                                        theme,
                                        scale,
                                        cx,
                                    ))
                                    .child(path_row(target, PathKind::Working, theme, scale, cx)),
                            ),
                    )
                    .into_any_element(),
            )
        })
        .collect()
}

fn header(
    this: &WorkspaceManagerView,
    target: ProjectTarget,
    theme: AppTheme,
    scale: UiScale,
    cx: &mut Context<WorkspaceManagerView>,
) -> AnyElement {
    let project = &target.project;
    let activate = target.clone();
    let index = target.index;
    div()
        .w_full()
        .flex()
        .items_center()
        .min_w(scale.px(0.0))
        .h((scale.design_text(22.0) * 1.4).max(scale.px(30.0)))
        .gap_2()
        .child(svg_icon(
            "icons/folder.svg",
            theme.colors.foreground.secondary,
            scale.px(22.0),
        ))
        .child(
            components::Button::new(format!("workspace_project_{index}"), project.name.clone())
                .style(components::ButtonStyle::Subtle)
                .borderless()
                .truncate_label()
                .on_click(theme, cx, move |this, _, window, cx| {
                    this.activate_project(activate.clone(), window, cx)
                })
                .flex_shrink(1.0)
                .min_w(scale.px(0.0))
                .h((scale.design_text(22.0) * 1.4).max(scale.px(30.0)))
                .px_0()
                .text_size(theme.design_text(22.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .justify_start()
                .gitcomet_tooltip(theme, project.name.clone().into()),
        )
        .child(
            div()
                .id(("workspace_project_usage", index))
                .flex_none().flex().items_center()
                .h(scale.px(28.0).max(scale.design_text(16.0) * 1.4))
                .px_2()
                .rounded(scale.px(5.0))
                .bg(if project.uses_independent_copy() { theme.colors.accent.subtle_background } else { theme.colors.surface.panel })
                .text_size(theme.design_text(16.0))
                .text_color(if project.uses_independent_copy() { theme.colors.accent.foreground } else { theme.colors.foreground.secondary })
                .child(if project.uses_independent_copy() { tr("Independent copy").to_owned() } else { crate::i18n::format!("Original directory", "原目录") })
                .gitcomet_tooltip(theme, tr(if project.uses_independent_copy() { "Independent copy: operations use this working directory." } else { "Shared original directory: branch and file changes affect every workspace using it." }).into()),
        )
        .child(
            components::Button::new(format!("workspace_project_more_{index}"), "⋯")
                .style(components::ButtonStyle::Subtle)
                .borderless()
                .disabled(this.busy)
                .on_click(theme, cx, move |this, _, window, cx| {
                    this.open_project_menu(target.clone(), window, cx)
                })
                .ml_auto()
                .gitcomet_tooltip(theme, tr("More").into())
                .size(scale.px(28.0)).text_size(scale.design_text(25.0)),
        )
        .into_any_element()
}

fn path_row(
    target: ProjectTarget,
    kind: PathKind,
    theme: AppTheme,
    scale: UiScale,
    cx: &mut Context<WorkspaceManagerView>,
) -> AnyElement {
    let index = target.index;
    let path = kind.path(&target.project).display().to_string();
    let label = kind.label();
    let label_width = scale.design_text(18.0) * if label.is_ascii() { 8.5 } else { 5.0 };
    let open = target.clone();
    div()
        .id(format!("workspace_project_{}_{index}", kind.key()))
        .w_full()
        .debug_selector(move || {
            format!(
                "workspace_project_{}_{index}",
                if matches!(kind, PathKind::Working) {
                    "path"
                } else {
                    "source"
                }
            )
        })
        .flex()
        .items_center()
        .gap_2()
        .pl(scale.px(0.0))
        .min_w(scale.px(0.0))
        .h((scale.design_text(18.0) * 1.4).max(scale.px(25.0)))
        .child(
            div()
                .flex_none()
                .w(label_width)
                .text_size(theme.design_text(18.0))
                .text_color(theme.colors.foreground.secondary)
                .child(label),
        )
        .child(
            div()
                .id(format!("workspace_project_{}_text_{index}", kind.key()))
                .flex_shrink(1.0)
                .min_w(scale.px(0.0))
                .overflow_hidden()
                .child(
                    components::TruncatedText::path(path.clone(), theme.design_text(18.0))
                        .text_color(theme.colors.foreground.primary)
                        .render(cx),
                )
                .gitcomet_tooltip(theme, path.into()),
        )
        .child(
            components::Button::new(format!("workspace_copy_{}_{index}", kind.key()), "")
                .style(components::ButtonStyle::Subtle)
                .borderless()
                .start_slot(svg_icon(
                    "icons/copy.svg",
                    theme.colors.foreground.secondary,
                    scale.px(20.0),
                ))
                .on_click(theme, cx, move |this, _, _, cx| {
                    this.project_path_action(target.clone(), kind, false, cx)
                })
                .size((scale.design_text(18.0) * 1.4).max(scale.px(25.0)))
                .gitcomet_tooltip(theme, kind.copy_label().into()),
        )
        .child(
            div()
                .flex_none()
                .w(scale.px(1.0))
                .h(scale.px(18.0))
                .bg(theme.colors.stroke.subtle),
        )
        .child(
            components::Button::new(format!("workspace_open_{}_{index}", kind.key()), "")
                .style(components::ButtonStyle::Subtle)
                .borderless()
                .start_slot(svg_icon(
                    "icons/folder.svg",
                    theme.colors.foreground.secondary,
                    scale.px(20.0),
                ))
                .on_click(theme, cx, move |this, _, _, cx| {
                    this.project_path_action(open.clone(), kind, true, cx)
                })
                .size((scale.design_text(18.0) * 1.4).max(scale.px(25.0)))
                .gitcomet_tooltip(theme, kind.open_label().into()),
        )
        .into_any_element()
}
