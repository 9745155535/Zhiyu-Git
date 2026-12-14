use super::super::super::*;
use crate::kit::interaction as controls;
use gitcomet_state::model::{DefaultRowState, SelectedWorkingTree};
use std::cell::RefCell;
use std::rc::Rc;

use super::HistoryView;
use crate::view::caches::{HistoryListPlan, HistoryListRow};
use crate::view::components::{ControlInteractionExt, InteractionState, InteractionStyle};
mod focus_chips;

/// The log's column-header bar and the chips inside it ("All branches", the
/// author filter). Bar and chips lift together, so the targets track the row.
const HISTORY_HEADER_HEIGHT_PX: f32 = 24.0;
const HISTORY_HEADER_COMFORTABLE_HEIGHT_PX: f32 = 58.0;
const HISTORY_HEADER_CHIP_HEIGHT_PX: f32 = 18.0;
const HISTORY_HEADER_CHIP_COMFORTABLE_HEIGHT_PX: f32 = 38.0;
const HISTORY_FILTER_HEIGHT_PX: f32 = 28.0;
const HISTORY_FILTER_COMFORTABLE_HEIGHT_PX: f32 = 66.0;

fn history_bar_height(scale: ui_scale::UiScale, compact: f32, comfortable: f32) -> Pixels {
    scale.px(scale.appearance.ramp(compact, comfortable)
        + (scale.appearance.ui_font_size_px as f32 - 16.0).max(0.0) * 1.5)
}

fn history_chip_height(scale: ui_scale::UiScale) -> Pixels {
    history_bar_height(
        scale,
        HISTORY_HEADER_CHIP_HEIGHT_PX,
        HISTORY_HEADER_CHIP_COMFORTABLE_HEIGHT_PX,
    )
    .max(components::control_height(scale))
}

fn history_filter_height(scale: ui_scale::UiScale) -> Pixels {
    history_bar_height(
        scale,
        HISTORY_FILTER_HEIGHT_PX,
        HISTORY_FILTER_COMFORTABLE_HEIGHT_PX,
    )
    .max(history_chip_height(scale) + scale.px(16.0))
}

fn history_headers_height(scale: ui_scale::UiScale) -> Pixels {
    history_bar_height(
        scale,
        HISTORY_HEADER_HEIGHT_PX,
        HISTORY_HEADER_COMFORTABLE_HEIGHT_PX,
    ) + history_filter_height(scale)
}

struct HistoryFilterChip {
    id: &'static str,
    label: SharedString,
    tooltip: SharedString,
    kind: Option<PopoverKind>,
    emphasized: bool,
}

impl HistoryView {
    fn history_message_label(&self, cx: &gpui::App) -> Option<SharedString> {
        if self
            .active_repo()
            .is_some_and(|repo| repo.history_state.indexed.error.is_some())
        {
            Some(crate::i18n::tr("Full history unavailable · retry").into())
        } else if self.loading.status_visible(cx.background_executor().now()) {
            Some(
                self.active_repo()
                    .filter(|repo| repo.history_state.indexed.loading)
                    .and_then(|repo| repo.history_state.indexed.progress.as_ref())
                    .map(|progress| {
                        crate::i18n::format!(
                            "Loading history · {} commits found",
                            "正在加载历史 · 已找到 {} 条提交",
                            progress.matched
                        )
                    })
                    .unwrap_or_else(|| crate::i18n::tr("Loading history…").to_owned())
                    .into(),
            )
        } else {
            self.indexed.presentation.as_ref().map(|shown| {
                crate::i18n::format!("{} commits", "{} 条提交", shown.graph.projection.len()).into()
            })
        }
    }
}

#[cfg(test)]
mod filter_geometry_tests {
    use super::{history_chip_height, history_filter_height, history_headers_height};
    use crate::{
        appearance::{Appearance, UiDensity},
        ui_scale::UiScale,
    };

    #[test]
    fn saved_font_sizes_and_density_keep_filter_controls_inside_the_toolbar() {
        for font in [14, 16, 24] {
            for density in UiDensity::ALL {
                for zoom in [100, 150] {
                    let scale = UiScale::from_percent(zoom).with_appearance(Appearance {
                        ui_font_size_px: font,
                        density,
                        ..Appearance::default()
                    });
                    let chip = history_chip_height(scale);
                    let toolbar = history_filter_height(scale);
                    assert!(chip >= crate::view::components::control_height(scale));
                    assert!(toolbar >= chip + scale.px(16.0));
                    assert!(history_headers_height(scale) > toolbar);
                    if font == 16 && density == UiDensity::Comfortable {
                        assert_eq!(chip, scale.px(38.0));
                        assert_eq!(toolbar, scale.px(66.0));
                        assert_eq!(history_headers_height(scale), scale.px(124.0));
                    }
                }
            }
        }
    }
}

impl Render for HistoryView {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        self.last_window_size = window.viewport_size();
        let headers = self.sync_history_annotations(window, cx);
        let content = self.history_view_inner(window, cx);
        self.publish_lane_focus(cx);
        if headers.is_empty() {
            return content.into_any_element();
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .children(headers)
            .child(content)
            .into_any_element()
    }
}

impl HistoryView {
    pub(super) fn dismiss_history_refs_hover(&self, cx: &mut gpui::Context<Self>) {
        let root_view = self.root_view.clone();
        // History reveal completion can run while GitCometView is already inside a root update.
        // Defer hover dismissal so GPUI does not attempt to lease the root view twice.
        cx.defer(move |cx| {
            let _ = root_view.update(cx, |root, cx| {
                root.dismiss_history_refs_menus(cx);
            });
        });
    }

    fn history_view_inner(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let theme = AppTheme::current(cx);
        let scrollbar_gutter = super::history_scrollbar_gutter();
        let manual = std::mem::take(&mut self.scroll_interaction.borrow_mut().manual_pending);
        if manual {
            self.cancel_history_scroll_reveal();
        }
        // Lets a new indexed viewport start from the pitch its rows will get.
        let row_height = crate::view::rows::history_row_height(self.ui_scale());
        self.scroll_interaction.borrow_mut().snapped_row_height = Some((
            row_height,
            f64::from(f32::from(window.pixel_snap(row_height))),
        ));
        self.ensure_indexed_history(cx);
        self.apply_indexed_history(cx);
        if self.indexed.presentation.is_none() && !self.indexed_is_building() {
            self.apply_pending_history_cache();
            self.ensure_history_cache(cx);
        }
        self.sync_indexed_plan(cx);
        self.prepare_indexed_window(cx);
        self.sync_history_loading(cx);
        self.ensure_relative_time_tick(cx);
        self.drive_pending_history_reveal(cx);
        if self.sync_history_find(cx) {
            // The jump happens after preparing this frame's text window.
            // Notify during drawing cannot invalidate the next frame.
            window.request_animation_frame();
        }
        let plan = self.ensure_history_list_plan();
        if self.indexed.presentation.is_none() {
            self.sync_history_viewport(&plan, cx);
        }
        self.sync_signature_viewport(&plan, cx);
        let repo = self.active_repo();
        let commits_count = self
            .history_cache
            .as_ref()
            .map(|cache| cache.base.visible_indices.len())
            .unwrap_or(0);
        let count = self.indexed.presentation.as_ref().map_or_else(
            || plan.list_len(commits_count),
            |shown| self.indexed.plan.list_len(shown.graph.projection.len()),
        );

        let bg = theme.colors.surface.canvas;

        let body: AnyElement = if count == 0 && self.history_initial_loading() {
            // Decorative only: these boxes never contribute a fabricated scroll range.
            let height = crate::view::rows::history_row_height(self.ui_scale());
            let rows =
                (f32::from(self.last_window_size.height) / f32::from(height)).ceil() as usize;
            div()
                .h_full()
                .min_h(px(0.0))
                .overflow_hidden()
                .pr(scrollbar_gutter)
                .when(
                    self.loading
                        .initial_skeleton_visible(cx.background_executor().now()),
                    |el| el.children((0..rows).map(|ix| self.history_skeleton_row(ix, None, cx))),
                )
                .into_any_element()
        } else if count == 0 {
            match repo.map(|r| &r.history_state.log) {
                None => {
                    components::empty_state(theme, "History", "No repository.").into_any_element()
                }
                Some(Loadable::Loading) => div().into_any_element(),
                Some(Loadable::Error(e)) => {
                    components::empty_state(theme, "History", e.clone()).into_any_element()
                }
                Some(Loadable::NotLoaded) | Some(Loadable::Ready(_)) => {
                    components::empty_state(theme, "History", "No commits.").into_any_element()
                }
            }
        } else if self.indexed.presentation.is_some() {
            self.indexed_history_body(cx).into_any_element()
        } else {
            let list = uniform_list(
                "history_main",
                count,
                cx.processor(Self::render_history_table_rows),
            )
            .h_full()
            .track_scroll(&self.history_scroll)
            .on_scroll_wheel(cx.listener(Self::history_wheel));
            let list = restrict_scroll_to_vertical_axis(list);
            div()
                .id("history_main_scroll_container")
                .relative()
                .h_full()
                .child(
                    div()
                        .h_full()
                        .min_h(px(0.0))
                        .pr(scrollbar_gutter)
                        .child(list)
                        .when_some(self.next_history_page(), |wrapper, (repo_id, page)| {
                            let page = Arc::clone(page);
                            let view = cx.weak_entity();
                            let scroll = self.history_scroll.clone();
                            wrapper.on_children_prepainted(move |_, _, cx| {
                                let state = scroll.0.borrow();
                                let Some(size) = state.last_item_size else {
                                    return;
                                };
                                let remaining = size.contents.height - size.item.height
                                    + state.base_handle.offset().y;
                                if remaining <= px(240.0) {
                                    let weak = view.clone();
                                    let page = Arc::clone(&page);
                                    cx.defer(move |cx| {
                                        let _ = weak.update(cx, |view, _| {
                                            view.load_next_history_page(repo_id, &page)
                                        });
                                    });
                                }
                            })
                        }),
                )
                .child({
                    let mut scrollbar = components::Scrollbar::new(
                        "history_main_scrollbar",
                        super::scroll::HistoryScrollDriver {
                            view: cx.entity().downgrade(),
                            handle: self.history_scroll.clone(),
                            interaction: self.scroll_interaction.clone(),
                        },
                    )
                    .always_visible()
                    .focus_on_press(self.history_panel_focus_handle.clone());
                    if self
                        .history_cache
                        .as_ref()
                        .is_some_and(|cache| cache.page.next_cursor.is_some())
                    {
                        scrollbar = scrollbar.max_thumb_length(px(48.0));
                    }
                    scrollbar.render(theme)
                })
                .into_any_element()
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .w_full()
            .h_full()
            .min_h(px(0.0))
            .bg(bg)
            .track_focus(&self.history_panel_focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e: &MouseDownEvent, window, cx| {
                    window.focus(&this.history_panel_focus_handle, cx);
                }),
            )
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if !this.history_panel_focus_handle.is_focused(window) {
                    return;
                }
                let key = e.keystroke.key.as_str();
                let mods = e.keystroke.modifiers;

                if key == "f10" && mods.shift && mods.number_of_modifiers() == 1 {
                    if this.open_review_commit_menu(window, cx) {
                        cx.stop_propagation();
                    }
                    return;
                }

                let handled = !mods.control
                    && !mods.alt
                    && !mods.platform
                    && !mods.function
                    && !mods.shift
                    && match key {
                        "up" => this.history_select_adjacent_commit(-1, cx),
                        "down" => this.history_select_adjacent_commit(1, cx),
                        "pageup" if this.history_panel_focus_handle.is_focused(window) => {
                            this.history_select_page(-1, cx)
                        }
                        "pagedown" if this.history_panel_focus_handle.is_focused(window) => {
                            this.history_select_page(1, cx)
                        }
                        "home" if this.history_panel_focus_handle.is_focused(window) => {
                            this.history_select_edge(-1, cx)
                        }
                        "end" if this.history_panel_focus_handle.is_focused(window) => {
                            this.history_select_edge(1, cx)
                        }
                        "enter" => {
                            if !this.history_open_selected_worktree(window, cx) {
                                crate::view::review_navigation::defer(
                                    this.root_view.clone(),
                                    crate::view::review_navigation::ReviewNavigation::Files {
                                        from_graph: true,
                                    },
                                    window,
                                    cx,
                                );
                            }
                            true
                        }
                        "escape" if this.history_find_is_open() => {
                            this.close_history_find(window, cx);
                            true
                        }
                        "escape" => {
                            crate::view::review_navigation::defer(
                                this.root_view.clone(),
                                crate::view::review_navigation::ReviewNavigation::WorkingCopy,
                                window,
                                cx,
                            );
                            true
                        }
                        _ => false,
                    };

                if handled {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(self.history_headers(scrollbar_gutter, window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(div().flex_1().min_h(px(0.0)).child(body)),
            )
    }

    /// Enter on a worktree row opens that worktree, matching what clicking its
    /// badge does. Returns `false` for every other selection so the key keeps
    /// falling through to whatever else handles it.
    pub(in crate::view) fn history_open_selected_worktree(
        &mut self,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let Some(path) = self
            .active_repo()
            .and_then(|repo| repo.history_state.worktree_selection.clone())
        else {
            return false;
        };
        crate::app::open_repository_from_view(cx, window.window_handle().window_id(), path);
        true
    }

    fn open_review_commit_menu(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let Some(repo) = self.active_repo() else {
            return false;
        };
        let Some(commit_id) = repo.history_state.selected_commit.clone() else {
            return false;
        };
        let Some(bounds) = self.history_viewport_bounds() else {
            return false;
        };
        let repo_id = repo.id;
        let y = self
            .history_selected_list_index_cache
            .as_ref()
            .filter(|cache| {
                cache.repo_id == repo_id && cache.selected_commit.as_ref() == Some(&commit_id)
            })
            .map(|cache| {
                bounds.top()
                    + crate::view::rows::history_row_height(self.ui_scale())
                        * (cache.list_ix + 1) as f32
                    - px(self.history_scroll_position() as f32)
            })
            .unwrap_or(bounds.center().y)
            .max(bounds.top())
            .min(bounds.bottom());
        let invoker: SharedString =
            format!("history_commit_menu_{}_{}", repo_id.0, commit_id.as_ref()).into();
        self.open_popover_at(
            PopoverKind::CommitMenu {
                repo_id,
                commit_id,
                refs: CommitMenuRefs::All,
            }
            .invoked_by(invoker),
            point(bounds.left() + self.ui_scale().px(24.0), y),
            window,
            cx,
        );
        true
    }

    pub(in crate::view) fn history_select_adjacent_commit(
        &mut self,
        direction: i8,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        self.history_select_by_rows(direction, 1, false, cx)
    }

    pub(in crate::view) fn history_select_page(
        &mut self,
        direction: i8,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let rows = self.history_page_rows();
        self.history_select_by_rows(direction, rows, true, cx)
    }

    pub(in crate::view) fn history_select_edge(
        &mut self,
        direction: i8,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        self.history_select_by_rows(direction, usize::MAX, true, cx)
    }

    pub(super) fn history_page_rows(&self) -> usize {
        let interaction = self.scroll_interaction.borrow();
        let metrics = if self.indexed.presentation.is_some() {
            interaction
                .logical
                .as_ref()
                .map(|logical| (logical.viewport, logical.height))
        } else {
            self.history_scroll.0.borrow().last_item_size.map(|size| {
                (
                    f64::from(f32::from(size.item.height)),
                    interaction.row_height(crate::view::rows::history_row_height(self.ui_scale())),
                )
            })
        };
        metrics
            .filter(|(viewport, height)| {
                viewport.is_finite() && height.is_finite() && *height > 0.0
            })
            .map_or(1, |(viewport, height)| {
                (viewport / height).floor().max(1.0) as usize
            })
    }

    fn history_select_by_rows(
        &mut self,
        direction: i8,
        rows: usize,
        paging: bool,
        _cx: &mut gpui::Context<Self>,
    ) -> bool {
        self.cancel_history_find_navigation();
        if self.indexed.presentation.is_some() {
            return self.select_indexed_by_rows(direction, rows, paging, _cx);
        }
        let Some(repo_id) = self.active_repo_id() else {
            return false;
        };

        let plan = self.ensure_history_list_plan();
        let show_working_tree_summary_row = plan.show_working_tree_summary_row();
        let offset = usize::from(show_working_tree_summary_row);

        let (primary_selection, page, log_rev, stashes_rev, history_scope) =
            match self.active_repo() {
                Some(repo) => {
                    let Some(cache) = self
                        .history_cache
                        .as_ref()
                        .filter(|cache| cache.base.request.repo_id == repo.id)
                    else {
                        return false;
                    };
                    let page = Arc::clone(&cache.page);
                    (
                        self.history_navigation_selection(repo),
                        page,
                        cache.base.request.log_source as u64,
                        cache.base.request.stashes_rev,
                        cache.base.request.history_scope,
                    )
                }
                None => return false,
            };

        let cache = self
            .history_cache
            .as_ref()
            .filter(|cache| cache.base.request.repo_id == repo_id);
        let Some(cache) = cache else {
            return false;
        };

        let total_commits = cache.base.visible_indices.len();
        if total_commits == 0 {
            return false;
        }

        let list_len = plan.list_len(total_commits);

        let selected_worktree = match &primary_selection {
            Some(super::HistoryPrimarySelection::Worktree(path)) => Some(path.clone()),
            Some(
                super::HistoryPrimarySelection::WorkingTree
                | super::HistoryPrimarySelection::Commit(_),
            )
            | None => None,
        };

        let current_list_ix = super::resolve_history_selected_list_index(
            &mut self.history_selected_list_index_cache,
            repo_id,
            log_rev,
            stashes_rev,
            history_scope,
            &plan,
            primary_selection.as_ref(),
            &cache.base.visible_indices,
            &page.commits,
        );

        let current_list_ix = selected_worktree
            .as_deref()
            .and_then(|path| super::worktree_row_list_ix(&plan, self.active_repo(), path))
            .or(current_list_ix);

        // A selected worktree with nothing to anchor to -- it went clean, its
        // HEAD left the loaded page, or the scan has not answered yet -- leaves
        // no row to step from. The `None` arms below mean "nothing is selected"
        // and wrap to the far end of the list, which from a live selection reads
        // as the log teleporting rather than moving by one.
        if current_list_ix.is_none() && selected_worktree.is_some() {
            return false;
        }

        let next_list_ix = match (current_list_ix, direction.is_negative()) {
            (Some(current_list_ix), true) => current_list_ix.saturating_sub(rows),
            (Some(current_list_ix), false) => {
                current_list_ix.saturating_add(rows).min(list_len - 1)
            }
            // Home/End (`rows == usize::MAX`) go to the list edge, even with no selection.
            (None, true) if rows == usize::MAX => 0,
            (None, false) if rows == usize::MAX => list_len - 1,
            // A page key enters the list at its first row, as in indexed history.
            (None, _) if paging => offset,
            (None, true) => list_len.saturating_sub(1),
            (None, false) => offset,
        };

        if current_list_ix.is_some_and(|ix| ix == next_list_ix) {
            return true;
        }

        if let Some(HistoryListRow::WorktreeUncommitted { worktree_ix, .. }) =
            plan.row_at(next_list_ix)
        {
            let path = self
                .active_repo()
                .and_then(|repo| match &repo.worktree_dirty {
                    Loadable::Ready(dirty) => dirty.get(worktree_ix).map(|s| s.path.clone()),
                    _ => None,
                });
            let Some(path) = path else {
                return false;
            };
            let request_id = Some(self.note_history_selection(
                repo_id,
                super::HistoryPrimarySelection::Worktree(path.clone()),
            ));
            self.store.dispatch(Msg::SelectWorktreeUncommitted {
                request_id,
                repo_id,
                path,
            });
            self.dismiss_history_refs_hover(_cx);
            self.history_scroll
                .scroll_to_item_strict(next_list_ix, gpui::ScrollStrategy::Center);
            return true;
        }
        if show_working_tree_summary_row && next_list_ix == 0 {
            self.select_working_tree_summary_row(repo_id, _cx);
            super::set_history_selected_list_index_cache(
                &mut self.history_selected_list_index_cache,
                repo_id,
                log_rev,
                stashes_rev,
                history_scope,
                &plan,
                None,
                0,
            );
            return true;
        }

        let Some(HistoryListRow::Commit { visible_ix }) = plan.row_at(next_list_ix) else {
            return false;
        };
        self.select_paged_commit_row(repo_id, &plan, visible_ix, _cx)
    }

    /// Select the commit on a visible row of the paged list the way clicking
    /// it would, and scroll it to the middle of the list.
    pub(in crate::view) fn select_paged_commit_row(
        &mut self,
        repo_id: RepoId,
        plan: &HistoryListPlan,
        visible_ix: usize,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let Some(cache) = self
            .history_cache
            .as_ref()
            .filter(|cache| cache.base.request.repo_id == repo_id)
        else {
            return false;
        };
        let Some(commit) = cache
            .base
            .visible_indices
            .get(visible_ix)
            .and_then(|commit_ix| cache.page.commits.get(commit_ix))
        else {
            return false;
        };
        let commit_id = commit.id.clone();
        let request = &cache.base.request;
        let (log_rev, stashes_rev, history_scope) = (
            request.log_source as u64,
            request.stashes_rev,
            request.history_scope,
        );
        let list_ix = plan.list_ix_for_visible(visible_ix);
        self.select_history_commit(
            repo_id,
            commit_id.clone(),
            gitcomet_state::msg::CommitSelectMode::Single,
            None,
        );
        super::set_history_selected_list_index_cache(
            &mut self.history_selected_list_index_cache,
            repo_id,
            log_rev,
            stashes_rev,
            history_scope,
            plan,
            Some(commit_id),
            list_ix,
        );
        self.dismiss_history_refs_hover(cx);
        self.history_scroll
            .scroll_to_item_strict(list_ix, gpui::ScrollStrategy::Center);
        true
    }

    pub(in crate::view) fn note_history_selection(
        &mut self,
        repo_id: RepoId,
        selection: super::HistoryPrimarySelection,
    ) -> u64 {
        let multi_selection = match &selection {
            super::HistoryPrimarySelection::Commit(id) => {
                gitcomet_state::model::CommitMultiSelection::default()
                    .select(
                        id.clone(),
                        gitcomet_state::msg::CommitSelectMode::Single,
                        None,
                        None,
                        0,
                    )
                    .0
            }
            _ => Default::default(),
        };
        self.note_history_selection_with_members(
            repo_id,
            selection,
            super::PendingHistoryMembers::Commits(multi_selection),
        )
    }

    fn note_history_selection_with_members(
        &mut self,
        repo_id: RepoId,
        selection: super::HistoryPrimarySelection,
        multi_selection: super::PendingHistoryMembers,
    ) -> u64 {
        static NEXT_REQUEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let request_id = NEXT_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.active_repo_id() == Some(repo_id) {
            self.pending_history_selections
                .push_back(super::PendingHistorySelection {
                    request_id,
                    selection,
                    multi_selection,
                });
        }
        request_id
    }

    /// Dispatches the same modifier-aware selection for both row renderers.
    /// Prediction uses the reducer's rules, including the focus after a toggle.
    pub(in crate::view) fn select_history_commit(
        &mut self,
        repo_id: RepoId,
        commit_id: CommitId,
        mode: gitcomet_state::msg::CommitSelectMode,
        clicked_index: Option<usize>,
    ) {
        use gitcomet_state::msg::CommitSelectMode;
        let projection = self
            .indexed
            .presentation
            .as_ref()
            .filter(|shown| shown.key.repo_id == repo_id)
            .map(|shown| shown.graph.projection.clone());
        let Some(repo) = self.active_repo().filter(|repo| repo.id == repo_id) else {
            return;
        };
        let pending = self.pending_history_selections.back();
        let previous_anchor = pending.map_or(
            repo.history_state.multi_selection.anchor.as_ref(),
            |pending| pending.multi_selection.anchor(),
        );
        let clicked_index = if projection.is_some() {
            None
        } else {
            clicked_index
        };
        let visible_order = (mode == CommitSelectMode::Range && projection.is_none())
            .then(|| self.visible_commit_ids_for_repo(repo_id))
            .flatten();
        let (multi, focus) = if mode == CommitSelectMode::Range
            && let Some(projection) = projection.as_ref()
            && let Some(clicked) = projection.position(commit_id.as_ref())
        {
            let anchor = previous_anchor
                .and_then(|id| projection.position(id.as_ref()))
                .unwrap_or(clicked);
            let first = anchor.min(clicked);
            (
                super::PendingHistoryMembers::IndexedRange {
                    projection: projection.clone(),
                    rows: first..=anchor.max(clicked),
                    anchor: previous_anchor.cloned().or_else(|| Some(commit_id.clone())),
                    anchor_index: anchor - first,
                    log_rev: repo.history_state.log_rev,
                },
                Some(commit_id.clone()),
            )
        } else {
            let previous = match mode {
                CommitSelectMode::Single => Default::default(),
                CommitSelectMode::Toggle => self.seeded_history_members(repo),
                CommitSelectMode::Range | CommitSelectMode::PreserveIfSelected => pending
                    .map_or_else(
                        || repo.history_state.multi_selection.clone(),
                        |pending| pending.multi_selection.materialize(),
                    ),
            };
            let (multi, focus) = previous.select(
                commit_id.clone(),
                mode,
                clicked_index,
                visible_order.clone(),
                repo.history_state.log_rev,
            );
            (super::PendingHistoryMembers::Commits(multi), focus)
        };
        let selection = focus
            .map(super::HistoryPrimarySelection::Commit)
            .unwrap_or(super::HistoryPrimarySelection::WorkingTree);
        let request_id = Some(self.note_history_selection_with_members(repo_id, selection, multi));
        if let Some(projection) = projection {
            self.store.dispatch(Msg::IndexedHistory(
                gitcomet_state::indexed_history::IndexedHistoryMsg::Select {
                    request_id,
                    repo_id,
                    commit_id,
                    mode,
                    projection,
                },
            ));
        } else if mode == CommitSelectMode::Single {
            self.store.dispatch(Msg::SelectCommit {
                request_id,
                repo_id,
                commit_id,
            });
        } else {
            self.store.dispatch(Msg::SelectCommitMulti {
                request_id,
                repo_id,
                commit_id,
                mode,
                clicked_index,
                visible_order,
            });
        }
    }

    pub(in crate::view) fn toggle_history_working_tree(
        &mut self,
        repo_id: RepoId,
        tree: SelectedWorkingTree,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(repo) = self.active_repo().filter(|repo| repo.id == repo_id) else {
            return;
        };
        let members = self
            .seeded_history_members(repo)
            .toggle_working_tree(tree.clone());
        let focus = match self.pending_history_selections.back() {
            Some(pending) => match &pending.selection {
                super::HistoryPrimarySelection::Commit(commit_id) => Some(commit_id.clone()),
                super::HistoryPrimarySelection::WorkingTree
                | super::HistoryPrimarySelection::Worktree(_) => None,
            },
            None => repo.history_state.selected_commit.clone(),
        }
        .filter(|commit_id| members.contains(commit_id))
        .or_else(|| members.commits.last().cloned());
        let selection = focus
            .map(super::HistoryPrimarySelection::Commit)
            .unwrap_or(super::HistoryPrimarySelection::WorkingTree);
        self.cancel_history_find_navigation();
        let request_id = self.note_history_selection_with_members(
            repo_id,
            selection,
            super::PendingHistoryMembers::Commits(members),
        );
        self.store.dispatch(Msg::ToggleHistoryWorkingTree {
            request_id: Some(request_id),
            repo_id,
            tree,
        });
        cx.notify();
    }

    fn seeded_history_members(
        &self,
        repo: &RepoState,
    ) -> gitcomet_state::model::CommitMultiSelection {
        match self.pending_history_selections.back() {
            Some(pending) => {
                let members = pending.multi_selection.materialize();
                let shown = members.shown_working_tree(DefaultRowState {
                    other_row_selected: !matches!(
                        pending.selection,
                        super::HistoryPrimarySelection::WorkingTree
                    ),
                    uncommitted_row_listed: repo.shows_uncommitted_changes_row(),
                });
                members.seeded(shown)
            }
            None => repo
                .history_state
                .multi_selection
                .clone()
                .seeded(repo.shown_working_tree_selection()),
        }
    }

    pub(super) fn history_navigation_selection(
        &self,
        repo: &RepoState,
    ) -> Option<super::HistoryPrimarySelection> {
        match self.pending_history_selections.back() {
            Some(pending) => match &pending.selection {
                super::HistoryPrimarySelection::WorkingTree
                    if !repo.shows_uncommitted_changes_row() =>
                {
                    repo.head_commit_id()
                        .map(super::HistoryPrimarySelection::Commit)
                }
                selection => Some(selection.clone()),
            },
            None => super::history_primary_selection(repo),
        }
    }

    fn history_headers(
        &mut self,
        scrollbar_gutter: Pixels,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Div {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        div()
            .w_full()
            .min_h(
                history_headers_height(scale) - history_filter_height(scale)
                    + self.history_filter_toolbar_height(),
            )
            .bg(theme.colors.surface.canvas)
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(self.history_filter_toolbar(window, cx))
            .child(
                div()
                    .pr(scrollbar_gutter)
                    .child(self.history_column_headers(cx)),
            )
    }

    fn history_filter_toolbar(
        &mut self,
        window: &Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let scale = self.ui_scale();
        let theme = AppTheme::current(cx);
        let find_open = self.history_find_is_open();
        let search = self
            .render_history_find(cx)
            .unwrap_or_else(|| self.history_search_entry(cx));
        if self.history_filter_is_stacked() {
            return self.history_stacked_search_toolbar(search, cx);
        }
        let chips = self.history_selected_focus_chips(window, find_open, cx);
        div()
            .id("history_filter_toolbar")
            .debug_selector(|| "history_filter_toolbar".into())
            .flex()
            .items_center()
            .gap(scale.px(10.0))
            .px(scale.px(16.0))
            .min_w(px(0.0))
            .w_full()
            .h(self.history_filter_toolbar_height())
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .overflow_x_scroll()
            .child(self.branch_filter_header(cx))
            .when_some(chips, |toolbar, chips| toolbar.child(chips))
            .child(self.history_mode_filter(cx))
            .child(self.history_author_filter(cx))
            .child(
                div()
                    .flex_1()
                    .min_w(scale.px(if find_open { 300.0 } else { 190.0 }))
                    .child(search),
            )
    }

    fn branch_filter_header(&self, cx: &gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        let label = self
            .active_repo()
            .map(crate::view::history_branch_filter::range_label)
            .unwrap_or_else(|| crate::i18n::tr("Current branch").to_owned());
        components::Button::new("history_branch_filter_toggle", label.clone())
            .style(components::ButtonStyle::Outlined)
            .truncate_label()
            .end_slot(svg_icon(
                "icons/chevron_down.svg",
                theme.colors.foreground.secondary,
                scale.px(12.0),
            ))
            .disabled(self.active_repo_id().is_none())
            .on_click_handler(
                theme,
                scale,
                cx.listener(|this, _, window, cx| {
                    if let Some(repo) = this.active_repo_id() {
                        crate::view::history_branch_filter::open(
                            this.root_view.clone(),
                            repo,
                            window,
                            cx,
                        );
                    }
                }),
            )
            .min_w(scale.px(100.0))
            .max_w(scale.px(210.0))
            .flex_none()
            .h(history_chip_height(scale))
            .debug_selector(|| "history_branch_filter_toggle".into())
            .gitcomet_tooltip(
                theme,
                crate::i18n::format!("Branch filter: {label}", "分支筛选：{label}").into(),
            )
            .into_any_element()
    }

    fn history_mode_filter(&self, cx: &gpui::Context<Self>) -> AnyElement {
        let label = self.history_mode_caption();
        let tooltip = match self
            .active_repo()
            .and_then(crate::view::history_focus::history_focus_label)
        {
            Some(focused_on) => crate::i18n::format!(
                "Focused on {focused_on} · History mode: {label}",
                "筛选：{focused_on} · 历史模式：{label}"
            ),
            None => crate::i18n::format!("History mode: {label}", "历史模式：{label}"),
        };
        self.history_filter_chip(
            HistoryFilterChip {
                id: "history_mode_header",
                label: label.into(),
                tooltip: tooltip.into(),
                kind: self
                    .active_repo_id()
                    .map(|repo_id| PopoverKind::HistoryBranchFilter { repo_id }),
                emphasized: false,
            },
            cx,
        )
    }

    fn history_author_filter(&self, cx: &gpui::Context<Self>) -> AnyElement {
        let author = self
            .active_repo()
            .and_then(|repo| repo.history_state.history_author_filter.clone());
        let tooltip = author
            .as_ref()
            .map(|author| crate::i18n::format!("Author filter: {author}", "作者筛选：{author}"))
            .unwrap_or_else(|| crate::i18n::tr("Filter history by author").to_owned());
        self.history_filter_chip(
            HistoryFilterChip {
                id: "history_author_filter_header",
                label: author
                    .clone()
                    .unwrap_or_else(|| crate::i18n::tr("Author").to_owned())
                    .into(),
                tooltip: tooltip.into(),
                kind: self
                    .active_repo_id()
                    .map(|repo_id| PopoverKind::HistoryAuthorFilter { repo_id }),
                emphasized: author.is_some(),
            },
            cx,
        )
    }

    fn history_filter_chip(&self, chip: HistoryFilterChip, cx: &gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        let anchor: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::new(RefCell::new(None));
        let prepaint_anchor = Rc::clone(&anchor);
        let invoker: SharedString = chip.id.into();
        let active = self.active_context_menu_invoker.as_deref() == Some(chip.id);
        let interaction = InteractionStyle::header(theme).dim_when_disabled(true);
        let state = InteractionState::default()
            .open(active)
            .disabled(chip.kind.is_none());
        div()
            .flex_none()
            .min_w(px(0.0))
            .max_w(scale.px(190.0))
            .on_children_prepainted(move |bounds, _, _| {
                *prepaint_anchor.borrow_mut() = bounds.first().copied();
            })
            .child(
                div()
                    .id(chip.id)
                    .debug_selector(move || chip.id.into())
                    .flex()
                    .min_w(px(0.0))
                    .max_w_full()
                    .items_center()
                    .gap(scale.px(8.0))
                    .px(scale.px(12.0))
                    .h(history_chip_height(scale))
                    .rounded(scale.px(6.0))
                    .border_1()
                    .border_color(theme.colors.stroke.control)
                    .text_size(theme.design_text(16.0))
                    .line_height(scale.design_text(24.0))
                    .text_color(interaction.color(
                        if chip.emphasized {
                            theme.colors.accent.foreground
                        } else {
                            theme.colors.foreground.primary
                        },
                        state,
                    ))
                    .tab_index(0)
                    .control_interaction(interaction, state)
                    .child(div().min_w(px(0.0)).truncate().child(chip.label))
                    .child(
                        svg_icon(
                            "icons/chevron_down.svg",
                            theme.colors.foreground.secondary,
                            scale.px(12.0),
                        )
                        .flex_none(),
                    )
                    .when_some(chip.kind, |control, kind| {
                        control.on_activate(
                            false,
                            controls::ControlActivation::Action,
                            cx.listener(move |this, event: &ClickEvent, window, cx| {
                                let request = kind.clone().invoked_by(invoker.clone());
                                if let Some(bounds) = *anchor.borrow() {
                                    this.open_popover_for_bounds(request, bounds, window, cx);
                                } else {
                                    this.open_popover_at(request, event.position(), window, cx);
                                }
                            }),
                        )
                    })
                    .gitcomet_tooltip(theme, chip.tooltip),
            )
            .into_any_element()
    }

    fn history_search_entry(&self, cx: &gpui::Context<Self>) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        let (tooltip, keys) = components::quick_search_toggle_tooltip("Find commits", false);
        components::Button::new("history_find_toggle", crate::i18n::tr("Find commits"))
            .style(components::ButtonStyle::Outlined)
            .start_slot(svg_icon(
                components::QUICK_SEARCH_ICON,
                theme.colors.foreground.secondary,
                scale.px(16.0),
            ))
            .truncate_label()
            .disabled(self.active_repo_id().is_none())
            .on_click_handler(
                theme,
                scale,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_history_find(window, cx)
                }),
            )
            .w_full()
            .min_w(px(0.0))
            .h(history_chip_height(scale))
            .gitcomet_tooltip_keyed(theme, tooltip, keys)
            .debug_selector(|| "history_find_toggle".into())
            .into_any_element()
    }

    fn history_column_headers(&mut self, cx: &mut gpui::Context<Self>) -> gpui::Div {
        let scaled_px = ui_scale::scaler(self.ui_scale_percent);
        let (show_graph, show_author, show_date, show_sha) = self.history_visible_columns();
        let inline_refs = self.history_branch_names == HistoryBranchNamesMode::Inline;
        let col_branch = self.history_ref_column_width();
        let col_author = self.history_col_author;
        let col_date = self.history_col_date;
        let col_sha = self.history_col_sha;
        let handle_half = scaled_px(HISTORY_COL_HANDLE_PX / 2.0);
        let header = self.history_header_cells(cx);

        // Absolute insets resolve against the header's padding box, while the
        // cells start one `.px_2()` (0.5 rem = 8 design px) further in — the
        // same inset the row canvas applies. Without this correction every
        // handle renders 8px off its column boundary (the author handle's
        // hairline used to touch the AUTHOR label).
        let cell_edge_pad = scaled_px(8.0);

        let mut header_with_handles = header.when(!inline_refs, |header| {
            header.child(
                self.history_column_resize_handle(
                    "history_col_resize_branch",
                    HistoryColResizeHandle::Branch,
                    cx,
                )
                .left((cell_edge_pad + col_branch - handle_half).max(px(0.0))),
            )
        });

        if show_graph {
            header_with_handles = header_with_handles.child(
                self.history_column_resize_handle(
                    "history_col_resize_graph",
                    HistoryColResizeHandle::Graph,
                    cx,
                )
                .left(
                    (cell_edge_pad + col_branch + self.history_col_graph - handle_half)
                        .max(px(0.0)),
                ),
            );
        }

        if show_author {
            let right_fixed = col_author
                + if show_date { col_date } else { px(0.0) }
                + if show_sha { col_sha } else { px(0.0) };
            header_with_handles = header_with_handles.child(
                self.history_column_resize_handle(
                    "history_col_resize_author",
                    HistoryColResizeHandle::Author,
                    cx,
                )
                .right((cell_edge_pad + right_fixed - handle_half).max(px(0.0))),
            );
        }

        if show_date {
            let right_fixed = col_date + if show_sha { col_sha } else { px(0.0) };
            header_with_handles = header_with_handles.child(
                self.history_column_resize_handle(
                    "history_col_resize_date",
                    HistoryColResizeHandle::Date,
                    cx,
                )
                .right((cell_edge_pad + right_fixed - handle_half).max(px(0.0))),
            );
        }

        if show_sha {
            header_with_handles = header_with_handles.child(
                self.history_column_resize_handle(
                    "history_col_resize_sha",
                    HistoryColResizeHandle::Sha,
                    cx,
                )
                .right((cell_edge_pad + col_sha - handle_half).max(px(0.0))),
            );
        }

        header_with_handles
    }

    fn history_header_cells(&self, cx: &gpui::Context<Self>) -> gpui::Div {
        let theme = AppTheme::current(cx);
        let ui_scale = self.ui_scale();
        let (show_graph, show_author, show_date, show_sha) = self.history_visible_columns();
        let inline_refs = self.history_branch_names == HistoryBranchNamesMode::Inline;
        let col_branch = self.history_ref_column_width();
        let col_author = self.history_col_author;
        let col_date = self.history_col_date;
        let col_sha = self.history_col_sha;
        let handle_half = ui_scale.px(HISTORY_COL_HANDLE_PX / 2.0);
        let cell_pad = handle_half;
        div()
            .relative()
            .flex()
            .w_full()
            .items_center()
            .px_2()
            .debug_selector(|| "history_column_headers".into())
            .h(history_bar_height(
                ui_scale,
                HISTORY_HEADER_HEIGHT_PX,
                HISTORY_HEADER_COMFORTABLE_HEIGHT_PX,
            ))
            .text_size(theme.design_text(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.colors.foreground.secondary)
            .when(!inline_refs, |header| {
                header.child(
                    div()
                        .debug_selector(|| "history_ref_header_cell".into())
                        .w(col_branch)
                        .flex_none()
                        .min_w(px(0.0))
                        .px(cell_pad)
                        .overflow_hidden()
                        .child(crate::i18n::tr("Branches")),
                )
            })
            .when(show_graph, |header| {
                header.child(
                    div()
                        .debug_selector(|| "history_graph_header_cell".into())
                        .w(self.history_col_graph)
                        .flex_none()
                        .px(cell_pad)
                        .overflow_hidden()
                        .child(crate::i18n::format!("Branch graph", "分支图")),
                )
            })
            .child(self.history_message_header(cell_pad, cx))
            .when(show_author, |header| {
                header.child(
                    div()
                        .debug_selector(|| "history_author_header_cell".into())
                        .w(col_author)
                        .flex_none()
                        .pl(handle_half + cell_pad)
                        .pr(cell_pad)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(crate::i18n::tr("Author")),
                )
            })
            .when(show_date, |header| {
                header.child(
                    div()
                        .w(col_date)
                        .flex_none()
                        .flex()
                        .justify_end()
                        .px(cell_pad)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(crate::i18n::tr("DATE")),
                )
            })
            .when(show_sha, |header| {
                header.child(
                    div()
                        .w(col_sha)
                        .flex_none()
                        .flex()
                        .justify_end()
                        .px(cell_pad)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child("SHA"),
                )
            })
    }

    fn history_message_header(&self, padding: Pixels, cx: &gpui::Context<Self>) -> gpui::Div {
        let theme = AppTheme::current(cx);
        let repo_id = self.active_repo_id();
        let failed = self
            .active_repo()
            .is_some_and(|repo| repo.history_state.indexed.error.is_some());
        div().flex_1().min_w(px(0.0)).flex().px(padding).items_center().whitespace_nowrap().overflow_hidden()
            .debug_selector(|| "history_message_header_cell".into())
            .child(div().flex_none().child(crate::i18n::format!("Commit message", "提交说明")))
            .when_some(self.history_message_label(cx), |cell, label| cell.child(div()
                .flex_1().min_w(px(0.0)).truncate().font_weight(FontWeight::NORMAL)
                .text_size(theme.design_text(14.0)).id("history_index_status").child(format!(" · {label}"))
                .when(failed, |label| label.control_interaction(components::InteractionStyle::link(theme), components::InteractionState::default())
                    .on_activate(false, components::ControlActivation::Action, cx.listener(move |this, _, _, _| {
                        if let Some(repo_id) = repo_id { this.store.dispatch(Msg::IndexedHistory(gitcomet_state::indexed_history::IndexedHistoryMsg::Retry { repo_id })); }
                    })))))
    }

    fn history_column_resize_handle(
        &self,
        id: &'static str,
        handle: HistoryColResizeHandle,
        cx: &gpui::Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = AppTheme::current(cx);
        let handle_w = self.ui_scale().px(HISTORY_COL_HANDLE_PX);
        let ui_scale_percent = self.ui_scale_percent;
        let active_col_resize = self.history_col_resize;

        let dragging = active_col_resize.is_some_and(|state| state.handle == handle);
        div()
            .id(id)
            .debug_selector(move || id.to_string())
            .group(id)
            .absolute()
            .w(handle_w)
            .top_0()
            .bottom_0()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(components::resize_grip(
                theme,
                ui_scale_percent,
                id,
                components::ResizeGripAxis::Vertical,
                dragging,
                Some(theme.colors.stroke.subtle),
            ))
            .on_resize_drag(handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _w, cx| {
                    cx.stop_propagation();
                    crate::press_gesture::claim_press(cx);
                    crate::text_selection_owner::preserve(cx);
                    let available_width = this.history_content_width;
                    let drag_layout = super::HistoryColumnDragLayout {
                        show_graph: this.history_show_graph,
                        show_author: this.history_show_author,
                        show_date: this.history_show_date,
                        show_sha: this.history_show_sha,
                        branch_w: this.history_ref_column_width(),
                        graph_w: this.history_col_graph,
                        author_w: this.history_col_author,
                        date_w: this.history_col_date,
                        sha_w: this.history_col_sha,
                    };
                    this.history_col_resize = Some(super::history_column_resize_state(
                        handle,
                        e.position.x,
                        available_width,
                        drag_layout,
                        this.ui_scale(),
                    ));
                    cx.notify();
                }),
            )
            .on_drag_move(cx.listener(
                move |this, e: &gpui::DragMoveEvent<HistoryColResizeHandle>, _w, cx| {
                    let Some(mut state) = this.history_col_resize else {
                        return;
                    };
                    if state.handle != *e.drag(cx) {
                        return;
                    }

                    let available_width = this.history_content_width;
                    let next = super::history_column_drag_clamped_width_for_state(
                        &mut state,
                        e.event.position.x,
                        available_width,
                        this.ui_scale_percent,
                    );
                    let width = this.history_column_width_mut(state.handle);
                    let changed = *width != next;
                    if changed {
                        *width = next;
                        this.sync_history_column_design_widths_from_pixels();
                    }
                    this.history_col_resize = Some(state);
                    if changed {
                        cx.notify();
                    }
                },
            ))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.history_col_resize = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| {
                    this.history_col_resize = None;
                    cx.notify();
                }),
            )
    }
}
