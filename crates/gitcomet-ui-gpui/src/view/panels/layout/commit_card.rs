//! Commit metadata: separate author, SHA and branch-reference rows, with
//! timestamps, parents and other references in an expandable secondary block.

use super::*;
use crate::theme::with_alpha;
use crate::view::branch_sidebar::BranchMenuTarget;
use gitcomet_core::domain::CommitDetails;
use std::cell::Cell;
use std::rc::Rc;

const MAX_REF_PILLS: usize = 4;
const CHIP_HEIGHT_PX: f32 = 22.0;
/// The narrowest a ref badge gets before it wraps: badges pack onto a line
/// at this width, then share what the line has left up to their whole names.
const REF_PILL_MIN_WIDTH_PX: f32 = 100.0;

// A badge's parts. The styles use these, and so does the natural width a
// badge grows to, which flex layout cannot read off the content itself.
const REF_LABEL_PAD_X: gpui::Rems = gpui::rems(0.5);
const REF_LABEL_GAP_PX: f32 = 6.0;
const REF_ICON_PX: f32 = 14.0;
const REF_TEXT_PX: f32 = 14.0;
const CHIP_BORDER_PX: f32 = 1.0;
const CHIP_DIVIDER_PX: f32 = 1.0;
const CHIP_CHEVRON_PAD_X: gpui::Rems = gpui::rems(0.25);
const CHIP_CHEVRON_ICON_PX: f32 = 12.0;

#[derive(Clone, Copy)]
enum ShaChip {
    /// Washed when the history find query matched the SHA.
    Commit {
        find_matched: bool,
    },
    Parent {
        number: usize,
    },
}

impl ShaChip {
    fn id(self) -> SharedString {
        match self {
            Self::Commit { .. } => "commit_card_sha".into(),
            Self::Parent { number: 1 } => "commit_card_parent".into(),
            Self::Parent { number } => format!("commit_card_parent_{number}").into(),
        }
    }

    fn menu_id(self) -> SharedString {
        match self {
            Self::Commit { .. } => "commit_card_sha_menu".into(),
            Self::Parent { number: 1 } => "commit_card_parent_menu".into(),
            Self::Parent { number } => format!("commit_card_parent_menu_{number}").into(),
        }
    }

    fn tooltip(self) -> SharedString {
        match self {
            Self::Commit { .. } => crate::i18n::format!("Copy commit SHA", "复制提交编号").into(),
            Self::Parent { number: 1 } => {
                crate::i18n::format!("Go to parent commit", "前往父提交").into()
            }
            Self::Parent { number } => {
                crate::i18n::format!("Go to parent {number}", "前往父提交 {number}").into()
            }
        }
    }

    fn icon(self) -> Option<&'static str> {
        match self {
            Self::Commit { .. } => Some("icons/copy.svg"),
            Self::Parent { .. } => None,
        }
    }

    fn washed(self) -> bool {
        matches!(self, Self::Commit { find_matched: true })
    }
}

enum RefPillKind {
    /// Opens the sidebar's branch menu from its chevron.
    Branch(BranchMenuTarget),
    Tag(String),
    /// The listed stash this commit is; its chevron opens the stash menu.
    Stash {
        index: usize,
        message: String,
    },
}

struct RefPill {
    kind: RefPillKind,
    /// The checked-out branch, tinted like the sidebar's HEAD row.
    is_head: bool,
}

/// What a chip's chevron opens, anchored under the whole chip. `invoker`
/// also names the chevron element.
struct ChipMenu {
    invoker: SharedString,
    kind: PopoverKind,
    tooltip: SharedString,
    enabled: bool,
}

impl DetailsPaneView {
    /// Refs that point at `commit`: its stash entry, then local branches,
    /// remote branches and tags.
    fn commit_ref_pills(&self, commit: &CommitId) -> Vec<RefPill> {
        let Some(repo) = self.active_repo() else {
            return Vec::new();
        };
        let mut pills = Vec::new();
        if let Some(stash) = self.listed_stash(commit) {
            pills.push(RefPill {
                kind: RefPillKind::Stash {
                    index: stash.index,
                    message: stash.message.to_string(),
                },
                is_head: false,
            });
        }
        let head = match &repo.head_branch {
            Loadable::Ready(head) => Some(head.as_str()),
            _ => None,
        };
        if let Loadable::Ready(branches) = &repo.branches {
            pills.extend(
                branches
                    .iter()
                    .filter(|branch| &branch.target == commit)
                    .map(|branch| RefPill {
                        is_head: head == Some(branch.name.as_str()),
                        kind: RefPillKind::Branch(BranchMenuTarget::local(&branch.name)),
                    }),
            );
        }
        if let Loadable::Ready(branches) = &repo.remote_branches {
            pills.extend(
                branches
                    .iter()
                    .filter(|branch| &branch.target == commit)
                    .map(|branch| RefPill {
                        kind: RefPillKind::Branch(BranchMenuTarget::remote(
                            &branch.remote,
                            &branch.name,
                        )),
                        is_head: false,
                    }),
            );
        }
        if let Loadable::Ready(tags) = &repo.tags {
            pills.extend(
                tags.iter()
                    .filter(|tag| &tag.target == commit)
                    .map(|tag| RefPill {
                        kind: RefPillKind::Tag(tag.name.clone()),
                        is_head: false,
                    }),
            );
        }
        pills
    }

    /// A short SHA whose body runs the chip's click and whose chevron opens
    /// the commit menu under the whole chip. While the card still shows the
    /// previous selection (`!current`) only copying stays live.
    fn commit_card_sha_chip(
        &self,
        chip: ShaChip,
        repo_id: RepoId,
        commit_id: CommitId,
        current: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let theme = AppTheme::current(cx);
        let body_enabled = current || matches!(chip, ShaChip::Commit { .. });
        let ui_scale = self.ui_scale();
        let menu_id = chip.menu_id();

        let body = div()
            .id(chip.id())
            .debug_selector(move || chip.id().to_string())
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .h_full()
            .font_family(crate::view::UI_MONOSPACE_FONT_FAMILY)
            .text_size(theme.design_text(17.0))
            .control_interaction(
                components::InteractionStyle::new(theme),
                components::InteractionState::default().disabled(!body_enabled),
            )
            .child(crate::view::caches::short_commit_sha(commit_id.as_ref()).to_owned())
            .when_some(chip.icon(), |d, icon| {
                d.child(svg_icon(
                    icon,
                    theme.colors.foreground.secondary,
                    ui_scale.px(12.0),
                ))
            })
            .on_activate(
                !body_enabled,
                components::ControlActivation::Action,
                cx.listener({
                    let commit_id = commit_id.clone();
                    move |this, e: &ClickEvent, _w, cx| {
                        if !e.standard_click() {
                            return;
                        }
                        match chip {
                            ShaChip::Commit { .. } => this.copy_commit_sha(commit_id.clone(), cx),
                            ShaChip::Parent { .. } => {
                                this.reveal_commit_in_history(repo_id, commit_id.clone(), cx)
                            }
                        }
                    }
                }),
            )
            .gitcomet_tooltip(theme, chip.tooltip());

        let menu = ChipMenu {
            invoker: menu_id,
            kind: PopoverKind::CommitShaLinkMenu {
                repo_id,
                commit_id: commit_id.clone(),
                edit_message: matches!(chip, ShaChip::Commit { .. }),
            },
            tooltip: crate::i18n::format!("Commit actions", "提交操作").into(),
            enabled: current,
        };
        let bg = if chip.washed() {
            with_alpha(theme.colors.accent.foreground, 0.18)
        } else {
            theme.colors.surface.raised
        };
        self.commit_card_chip(body, bg, menu, cx)
            .when(chip.washed(), |d| {
                d.debug_selector(|| "commit_card_sha_find_wash".to_string())
            })
    }

    /// A bordered chip: `body`, a divider and a chevron that opens `menu`
    /// under the whole chip.
    fn commit_card_chip(
        &self,
        body: impl IntoElement,
        bg: gpui::Rgba,
        menu: ChipMenu,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let theme = AppTheme::current(cx);
        let ui_scale = self.ui_scale();
        let ChipMenu {
            invoker,
            kind,
            tooltip,
            enabled,
        } = menu;
        let open = self
            .active_context_menu_invoker
            .as_ref()
            .is_some_and(|active| active == &invoker);
        let chip_bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let chevron = div()
            .id(invoker.clone())
            .debug_selector({
                let invoker = invoker.clone();
                move || invoker.to_string()
            })
            .flex()
            .items_center()
            .justify_center()
            .px(CHIP_CHEVRON_PAD_X)
            .h_full()
            .control_interaction(
                components::InteractionStyle::new(theme),
                components::InteractionState::default()
                    .open(open)
                    .disabled(!enabled),
            )
            .child(svg_icon(
                "icons/chevron_down.svg",
                if open {
                    theme.colors.accent.foreground
                } else {
                    theme.colors.foreground.secondary
                },
                ui_scale.px(CHIP_CHEVRON_ICON_PX),
            ))
            .on_activate(
                !enabled,
                components::ControlActivation::Action,
                cx.listener({
                    let chip_bounds = Rc::clone(&chip_bounds);
                    move |this, e: &ClickEvent, window, cx| {
                        let Some(bounds) = chip_bounds.get().filter(|_| e.standard_click()) else {
                            return;
                        };
                        this.open_popover_for_bounds(
                            kind.clone().invoked_by(invoker.clone()),
                            bounds,
                            window,
                            cx,
                        );
                    }
                }),
            )
            .gitcomet_tooltip(theme, tooltip);

        div()
            .flex_none()
            .on_children_prepainted(move |children, _window, _cx| {
                chip_bounds.set(children.first().copied());
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w(px(0.0))
                    .max_w_full()
                    .h(ui_scale.design_text(CHIP_HEIGHT_PX + 4.0))
                    .rounded(px(theme.radii.control))
                    .border(px(CHIP_BORDER_PX))
                    .border_color(theme.colors.stroke.default)
                    .bg(bg)
                    .overflow_hidden()
                    .text_color(theme.colors.foreground.primary)
                    .child(body)
                    .child(
                        div()
                            .flex_none()
                            .w(px(CHIP_DIVIDER_PX))
                            .h_full()
                            .bg(theme.colors.stroke.default),
                    )
                    .child(chevron.flex_none()),
            )
    }

    /// What [`Self::commit_card_chip`] adds around its body: the border, the
    /// divider and the chevron.
    fn commit_card_chip_chrome_width(&self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        px(CHIP_BORDER_PX) * 2.0
            + px(CHIP_DIVIDER_PX)
            + CHIP_CHEVRON_PAD_X.to_pixels(rem) * 2.0
            + self.ui_scale().px(CHIP_CHEVRON_ICON_PX)
    }

    /// A ref with the sidebar's icon and colours and the HEAD tint. A branch
    /// is a chip whose chevron opens the sidebar's branch menu; a tag is a
    /// plain pill.
    ///
    /// Badges pack onto a line at [`REF_PILL_MIN_WIDTH_PX`], so as many share
    /// it as fit, and then grow into the space the line has left, each up to
    /// its whole name. A name that still does not fit keeps the part after
    /// its last `/`, as the history graph's ref chips do, and shows in full
    /// in a tooltip.
    fn commit_card_ref_pill(
        &self,
        pill: RefPill,
        repo_id: RepoId,
        current: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let theme = AppTheme::current(cx);
        let ui_scale = self.ui_scale();
        let secondary = theme.colors.foreground.secondary;
        let (icon, label_color) = match &pill.kind {
            RefPillKind::Branch(BranchMenuTarget::Local { .. }) => {
                ("icons/git_branch.svg", theme.colors.foreground.primary)
            }
            RefPillKind::Branch(BranchMenuTarget::Remote { .. }) => {
                ("icons/git_branch.svg", secondary)
            }
            RefPillKind::Tag(_) => ("icons/tag.svg", secondary),
            RefPillKind::Stash { .. } => (
                crate::view::icons::STASH_ICON_PATH,
                theme.colors.foreground.primary,
            ),
        };
        let icon_color = if pill.is_head {
            theme.colors.accent.foreground
        } else {
            secondary
        };
        let head_tint = with_alpha(
            theme.colors.accent.foreground,
            if theme.is_dark { 0.18 } else { 0.12 },
        );
        let name: SharedString = match &pill.kind {
            RefPillKind::Branch(target) => target.display_name(),
            RefPillKind::Tag(name) => name.clone(),
            // The chevron's menu names which stash; the pill says what it is.
            RefPillKind::Stash { .. } => crate::i18n::tr("Stash").to_owned(),
        }
        .into();
        let font = crate::font_preferences::current_ui_font(cx);
        let font_family = font.family.clone();
        let text_size = theme.ui_text(REF_TEXT_PX);
        let text_width = {
            let font_size = text_size.to_pixels(window.rem_size());
            let run = gpui::TextRun {
                len: name.len(),
                font,
                ..Default::default()
            };
            window
                .text_system()
                .shape_line(name.clone(), font_size, &[run])
                .width
        };
        let label_width = REF_LABEL_PAD_X.to_pixels(window.rem_size()) * 2.0
            + ui_scale.px(REF_ICON_PX)
            + px(REF_LABEL_GAP_PX)
            + text_width;
        // Basis and minimum at the packing width; grown at most to the whole
        // name, with a pixel to spare so rounding never cuts its last glyph.
        let badge_selector = format!("commit_card_ref_badge_{name}");
        let sized = move |badge: Div, natural: Pixels| {
            let natural = natural.ceil() + px(1.0);
            let packed = natural.min(ui_scale.px(REF_PILL_MIN_WIDTH_PX));
            badge
                .debug_selector(move || badge_selector)
                .flex_grow(1.0)
                .flex_shrink(1.0)
                .flex_basis(packed)
                .min_w(packed)
                .max_w(natural)
        };
        let label = div()
            .debug_selector({
                let name = name.clone();
                move || format!("commit_card_ref_{name}")
            })
            .flex()
            .items_center()
            .gap(px(REF_LABEL_GAP_PX))
            .min_w(px(0.0))
            .px(REF_LABEL_PAD_X)
            .h_full()
            .text_size(text_size)
            .text_color(label_color)
            .whitespace_nowrap()
            .child(svg_icon(icon, icon_color, ui_scale.px(REF_ICON_PX)))
            .child(
                components::TruncatedText::new(name.clone(), text_size)
                    .profile(components::TextTruncationProfile::RefLeaf)
                    .font_family(font_family)
                    .id(SharedString::from(format!("commit_card_ref_label_{name}")))
                    // Explicit: the line is shaped in a deferred closure that
                    // never sees the label's `.text_color`.
                    .text_color(label_color)
                    .flex(components::TruncatedTextFlex::Shrink)
                    .full_text_tooltip(self.tooltip_host.clone())
                    .render(cx),
            );
        let menu = match pill.kind {
            RefPillKind::Branch(target) => ChipMenu {
                invoker: format!("commit_card_ref_menu_{}", target.display_name()).into(),
                kind: PopoverKind::BranchMenu { repo_id, target },
                tooltip: crate::i18n::format!("Branch actions", "分支操作").into(),
                enabled: current,
            },
            RefPillKind::Stash { index, message } => ChipMenu {
                invoker: format!("commit_card_stash_menu_{index}").into(),
                kind: PopoverKind::StashMenu {
                    repo_id,
                    index,
                    message,
                },
                tooltip: crate::i18n::format!("Stash actions", "储藏操作").into(),
                enabled: current,
            },
            RefPillKind::Tag(_) => {
                return sized(label, label_width)
                    .h(ui_scale.design_text(CHIP_HEIGHT_PX + 4.0))
                    .rounded(px(theme.radii.row))
                    .when(pill.is_head, |d| d.bg(head_tint));
            }
        };
        let bg = if pill.is_head {
            head_tint
        } else {
            theme.colors.surface.raised
        };
        // Unlike the SHA chips, a ref chip narrows below its whole name;
        // its label gives way and the chevron stays whole.
        let natural = label_width + self.commit_card_chip_chrome_width(window);
        sized(self.commit_card_chip(label, bg, menu, cx), natural)
    }

    fn commit_metadata_row(
        &self,
        id: &'static str,
        icon: &'static str,
        label: SharedString,
        value: impl IntoElement,
        theme: AppTheme,
    ) -> Stateful<Div> {
        let scale = self.ui_scale();
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .flex()
            .items_start()
            .min_h(scale.design_text(35.0))
            .gap(scale.px(12.0))
            .min_w(px(0.0))
            .child(
                div()
                    .flex_none()
                    .h(scale.design_text(35.0))
                    .flex()
                    .items_center()
                    .child(svg_icon(
                        icon,
                        theme.colors.foreground.secondary,
                        scale.px(20.0),
                    )),
            )
            .child(
                div()
                    .flex_none()
                    .h(scale.design_text(35.0))
                    .flex()
                    .items_center()
                    .text_size(theme.design_text(16.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(label),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(scale.design_text(35.0))
                    .flex()
                    .items_center()
                    .text_size(theme.design_text(17.0))
                    .child(value),
            )
    }

    fn commit_card_author_row(
        &self,
        details: &CommitDetails,
        signature: Option<&gitcomet_core::domain::CommitSignature>,
        name_matches: &[std::ops::Range<usize>],
        theme: AppTheme,
    ) -> Stateful<Div> {
        let name = commit_details_author_display_name(details).to_owned();
        let mut highlights = name_matches
            .iter()
            .map(|range| {
                (
                    range.clone(),
                    crate::view::rows::query_highlight_style(theme),
                )
            })
            .collect::<crate::view::commit_message_text::TextHighlights>();
        crate::text_runs::sanitize_highlights(&name, &mut highlights);
        let tooltip = if details.author_email.is_empty() {
            name.clone()
        } else {
            format!("{name} <{}>", details.author_email)
        };
        let value = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w(px(0.0))
            .w_full()
            .child(
                div()
                    .id("commit_card_author_value")
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .unicode_bidi(gpui::UnicodeBidi::Plaintext)
                    .child(gpui::StyledText::new(name.clone()).with_highlights(highlights))
                    .gitcomet_tooltip(theme, tooltip.into()),
            )
            .when_some(signature, |value, signature| {
                value.child(commit_details_signature_badge(theme, signature))
            });
        self.commit_metadata_row(
            "commit_card_author",
            "icons/git_commit.svg",
            crate::i18n::format!("Author:", "作者：").into(),
            value,
            theme,
        )
    }

    fn commit_card_refs_row(
        &self,
        branches: Vec<RefPill>,
        repo_id: RepoId,
        current: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let theme = AppTheme::current(cx);
        let mut value = div()
            .debug_selector(|| "commit_card_branch_values".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .w_full()
            .min_w(px(0.0))
            .py(self.ui_scale().px(5.0));
        let hidden = branches.len().saturating_sub(MAX_REF_PILLS);
        if branches.is_empty() {
            let loaded = self.active_repo().is_some_and(|repo| {
                matches!(&repo.branches, Loadable::Ready(_))
                    && matches!(&repo.remote_branches, Loadable::Ready(_))
            });
            value = value.child(
                div()
                    .text_size(theme.design_text(14.0))
                    .text_color(theme.colors.foreground.secondary)
                    .child(if loaded {
                        crate::i18n::format!(
                            "No branch points directly at this commit",
                            "无分支直接指向此提交"
                        )
                    } else {
                        crate::i18n::format!(
                            "Branch references are not available yet",
                            "分支引用尚未就绪"
                        )
                    }),
            );
        }
        for pill in branches.into_iter().take(MAX_REF_PILLS) {
            value = value.child(self.commit_card_ref_pill(pill, repo_id, current, window, cx));
        }
        if hidden > 0 {
            value = value.child(format!("+{hidden}"));
        }
        self.commit_metadata_row(
            "commit_card_branches",
            "icons/git_branch.svg",
            crate::i18n::format!("Branches:", "分支：").into(),
            value,
            theme,
        )
    }

    fn commit_card_more_toggle(
        &self,
        repo_id: RepoId,
        commit_id: CommitId,
        expanded: bool,
        current: bool,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let theme = AppTheme::current(cx);
        div()
            .id("commit_card_more")
            .debug_selector(|| "commit_card_more".to_owned())
            .flex()
            .items_center()
            .gap(self.ui_scale().px(6.0))
            .min_h(self.ui_scale().design_text(26.0))
            .text_size(theme.design_text(14.0))
            .text_color(theme.colors.foreground.secondary)
            .tab_index(0)
            .control_interaction(
                components::InteractionStyle::new(theme),
                components::InteractionState::default().disabled(!current),
            )
            .child(svg_icon(
                if expanded {
                    "icons/chevron_down.svg"
                } else {
                    "icons/chevron_right.svg"
                },
                theme.colors.foreground.secondary,
                self.ui_scale().px(12.0),
            ))
            .child(if expanded {
                crate::i18n::format!("Less commit information", "收起提交信息")
            } else {
                crate::i18n::format!("More commit information", "更多提交信息")
            })
            .on_activate(
                !current,
                components::ControlActivation::Action,
                cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.standard_click()
                        && this.active_repo().is_some_and(|repo| {
                            repo.id == repo_id
                                && repo.history_state.selected_commit.as_ref() == Some(&commit_id)
                        })
                    {
                        this.commit_metadata_expanded =
                            (!expanded).then(|| (repo_id, commit_id.clone()));
                        cx.notify();
                    }
                }),
            )
    }

    fn commit_card_secondary_information(
        &self,
        details: &CommitDetails,
        other_refs: Vec<RefPill>,
        repo_id: RepoId,
        current: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Div {
        let theme = AppTheme::current(cx);
        let mut parents = div().flex().flex_wrap().items_center().gap_2();
        if details.parent_ids.is_empty() {
            parents = parents.child(crate::i18n::tr("none (root commit)"));
        }
        for (index, parent) in details.parent_ids.iter().enumerate() {
            parents = parents.child(self.commit_card_sha_chip(
                ShaChip::Parent { number: index + 1 },
                repo_id,
                parent.clone(),
                current,
                cx,
            ));
        }
        let mut result = div()
            .debug_selector(|| "commit_card_secondary_information".to_owned())
            .flex()
            .flex_col()
            .gap_1()
            .w_full()
            .min_w(px(0.0))
            .child(
                self.commit_metadata_row(
                    "commit_card_timestamp",
                    "icons/git_commit.svg",
                    crate::i18n::format!("Commit time:", "提交时间：").into(),
                    div()
                        .text_size(theme.design_text(14.0))
                        .child(self.commit_details_date_display(details)),
                    theme,
                ),
            )
            .child(
                self.commit_metadata_row(
                    "commit_card_parents",
                    "icons/git_commit.svg",
                    if details.parent_ids.len() > 1 {
                        crate::i18n::format!("Parents:", "父提交：")
                    } else {
                        crate::i18n::format!("Parent:", "父提交：")
                    }
                    .into(),
                    parents,
                    theme,
                ),
            );
        if details.authored_at_unix != 0 {
            result = result.child(self.commit_metadata_row(
                "commit_card_authored_time",
                "icons/git_commit.svg",
                crate::i18n::format!("Authored:", "编写时间：").into(),
                div().text_size(theme.design_text(14.0)).child(
                    crate::view::date_time::format_relative_time(
                        details.authored_at_unix,
                        std::time::SystemTime::now(),
                    ),
                ),
                theme,
            ));
        }
        if !other_refs.is_empty() {
            let hidden = other_refs.len().saturating_sub(MAX_REF_PILLS);
            let mut refs = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .w_full()
                .min_w(px(0.0));
            for pill in other_refs.into_iter().take(MAX_REF_PILLS) {
                refs = refs.child(self.commit_card_ref_pill(pill, repo_id, current, window, cx));
            }
            if hidden > 0 {
                refs = refs.child(format!("+{hidden}"));
            }
            result = result.child(self.commit_metadata_row(
                "commit_card_other_refs",
                "icons/tag.svg",
                crate::i18n::format!("Other refs:", "其他引用：").into(),
                refs,
                theme,
            ));
        }
        result
    }

    pub(super) fn commit_details_card(
        &mut self,
        details: &CommitDetails,
        signature: Option<&gitcomet_core::domain::CommitSignature>,
        name_matches: &[std::ops::Range<usize>],
        sha_matched: bool,
        repo_id: RepoId,
        current: bool,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<Div> {
        let theme = AppTheme::current(cx);
        let expanded = self
            .commit_metadata_expanded
            .as_ref()
            .is_some_and(|(repo, commit)| *repo == repo_id && commit == &details.id);
        let (branches, other_refs) = self
            .commit_ref_pills(&details.id)
            .into_iter()
            .partition(|pill| matches!(&pill.kind, RefPillKind::Branch(_)));
        let sha = self.commit_card_sha_chip(
            ShaChip::Commit {
                find_matched: sha_matched,
            },
            repo_id,
            details.id.clone(),
            current,
            cx,
        );
        let author = self.commit_card_author_row(details, signature, name_matches, theme);
        let refs = self.commit_card_refs_row(branches, repo_id, current, window, cx);
        let extra = expanded.then(|| {
            self.commit_card_secondary_information(
                details, other_refs, repo_id, current, window, cx,
            )
        });
        div()
            .id("commit_details_card")
            .debug_selector(|| "commit_details_card".to_owned())
            .flex()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .pb(self.ui_scale().px(10.0))
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(author)
            .child(self.commit_metadata_row(
                "commit_card_commit",
                "icons/code.svg",
                crate::i18n::format!("Commit:", "提交：").into(),
                sha,
                theme,
            ))
            .child(refs)
            .child(self.commit_card_more_toggle(repo_id, details.id.clone(), expanded, current, cx))
            .when_some(extra, |card, extra| card.child(extra))
    }
}
