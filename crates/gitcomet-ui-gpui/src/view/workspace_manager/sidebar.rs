//! Compact project navigation with cached, nonzero upstream counts.
use super::{GitCometView, components, tr};
use crate::ui_scale::UiScale;
use crate::view::GitCometTooltipExt as _;
use gitcomet_core::domain::UpstreamDivergence;
use gitcomet_state::model::Loadable;
use gpui::{AnyElement, Context, Pixels, div, prelude::*, px};

pub(super) fn row_height(scale: UiScale) -> Pixels {
    scale
        .px(scale.appearance.ramp(40.0, 44.0))
        .max(scale.design_text(18.0) * 1.5 + scale.px(12.0))
        + scale.px(4.0)
}

impl GitCometView {
    pub(in crate::view) fn workspace_project_sidebar_changed(
        &self,
        previous: &gitcomet_state::model::AppState,
        next: &gitcomet_state::model::AppState,
        cx: &gpui::App,
    ) -> bool {
        crate::workspaces::with_workspace_for_window(cx, self.window_handle.window_id(), |space| {
            space.projects.as_ref().is_some_and(|projects| {
                previous.active_repo != next.active_repo
                    || projects.iter().any(|project| {
                        let old = previous
                            .repos
                            .iter()
                            .find(|repo| repo.spec.workdir == project.workdir);
                        let new = next
                            .repos
                            .iter()
                            .find(|repo| repo.spec.workdir == project.workdir);
                        match (old, new) {
                            (Some(a), Some(b)) => {
                                a.lifetime() != b.lifetime()
                                    || a.head_branch_rev != b.head_branch_rev
                                    || a.upstream_divergence_rev != b.upstream_divergence_rev
                            }
                            (None, None) => false,
                            _ => true,
                        }
                    })
            })
        })
        .unwrap_or(false)
    }
}

fn upstream_counts(value: Option<&Loadable<Option<UpstreamDivergence>>>) -> (String, &'static str) {
    let reason = match value {
        Some(Loadable::Ready(Some(counts))) => {
            return (
                match (counts.behind, counts.ahead) {
                    (0, 0) => String::new(),
                    (behind, 0) => format!("↓{behind}"),
                    (0, ahead) => format!("↑{ahead}"),
                    (behind, ahead) => format!("↓{behind}  ↑{ahead}"),
                },
                "Commits behind / ahead of the tracking branch, using the last fetched data.",
            );
        }
        Some(Loadable::Ready(None)) => "No tracking branch",
        Some(Loadable::Error(_)) => "Could not read tracking counts",
        Some(Loadable::Loading | Loadable::NotLoaded) => "Tracking counts not loaded",
        None => "Project not loaded",
    };
    ("↓—  ↑—".into(), reason)
}

pub(super) fn rows(
    root: &mut GitCometView,
    range: std::ops::Range<usize>,
    cx: &mut Context<GitCometView>,
) -> Vec<AnyElement> {
    let theme = root.theme;
    let scale = root.ui_scale();
    let projects = crate::workspaces::workspace_for_window(cx, root.window_handle.window_id())
        .and_then(|workspace| workspace.projects)
        .unwrap_or_default();
    range
        .filter_map(|index| {
            let project = projects.get(index)?;
            let path = project.workdir.clone();
            let repo = root
                .state
                .repos
                .iter()
                .find(|repo| repo.spec.workdir == path);
            let active = root
                .active_repo()
                .is_some_and(|repo| repo.spec.workdir == path);
            let (counts, explanation) = upstream_counts(repo.map(|repo| &repo.upstream_divergence));
            let tooltip = format!("{}\n{}", project.name, path.display());
            Some(
                div()
                    .id(("workspace_sidebar_row", index))
                    .debug_selector(move || format!("workspace_sidebar_row_{index}"))
                    .h(row_height(scale))
                    .w_full()
                    .px(scale.px(8.0))
                    .pb(scale.px(4.0))
                    .overflow_hidden()
                    .flex()
                    .child(
                        components::Button::new(
                            format!("workspace_sidebar_project_{index}"),
                            project.name.clone(),
                        )
                        .style(components::ButtonStyle::Subtle)
                        .borderless()
                        .selected(active)
                        .selected_bg(theme.colors.accent.subtle_background)
                        .truncate_label()
                        .start_slot(crate::view::icons::svg_icon(
                            "icons/folder.svg",
                            theme.colors.foreground.secondary,
                            scale.px(20.0),
                        ))
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.activate_or_open_repo_path(path.clone(), cx)
                        })
                        .w_full()
                        .min_w(px(0.0))
                        .h(row_height(scale) - scale.px(4.0))
                        .px(scale.px(12.0))
                        .rounded(scale.px(6.0))
                        .text_size(scale.design_text(18.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .justify_start()
                        .when(!counts.is_empty(), |button| {
                            button.child(
                                div()
                                    .id(("workspace_sidebar_counts", index))
                                    .debug_selector(move || {
                                        format!("workspace_sidebar_counts_{index}")
                                    })
                                    .ml_auto()
                                    .flex_none()
                                    .pl(scale.px(4.0))
                                    .text_size(scale.design_text(16.0))
                                    .text_color(theme.colors.foreground.secondary)
                                    .child(counts)
                                    .gitcomet_tooltip(theme, tr(explanation).into()),
                            )
                        })
                        .gitcomet_tooltip(theme, tooltip.into()),
                    )
                    .into_any_element(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracking_counts_distinguish_known_zero_from_unavailable_states() {
        assert_eq!(
            upstream_counts(Some(&Loadable::Ready(Some(UpstreamDivergence {
                ahead: 2,
                behind: 3
            }))))
            .0,
            "↓3  ↑2"
        );
        assert_eq!(
            upstream_counts(Some(&Loadable::Ready(Some(UpstreamDivergence::default())))).0,
            ""
        );
        for (ahead, behind, expected) in [(0, 3, "↓3"), (2, 0, "↑2")] {
            assert_eq!(
                upstream_counts(Some(&Loadable::Ready(Some(UpstreamDivergence {
                    ahead,
                    behind,
                }))))
                .0,
                expected
            );
        }
        let states = [
            Loadable::NotLoaded,
            Loadable::Loading,
            Loadable::Ready(None),
            Loadable::Error("offline".into()),
        ];
        let reasons: std::collections::HashSet<_> = states
            .iter()
            .map(|state| {
                let (label, reason) = upstream_counts(Some(state));
                assert_eq!(label, "↓—  ↑—");
                reason
            })
            .chain(std::iter::once(upstream_counts(None).1))
            .collect();
        assert_eq!(reasons.len(), 4);
    }
}
