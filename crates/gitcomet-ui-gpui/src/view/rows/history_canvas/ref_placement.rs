//! Inline refs share the graph cell when it is visible, leaving the subject's
//! column intact. Hidden graphs retain the existing inline-message fallback.
use super::{
    HistoryBranchNamesMode, history_inline_refs_max_width, history_message_after_inline_refs,
};
use gpui::{Bounds, Pixels, point, px, size};

pub(super) struct RefPlacement {
    pub(super) content: Bounds<Pixels>,
    message_inline: bool,
}

pub(super) struct GraphRefCell {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) node: Option<Bounds<Pixels>>,
    pub(super) author_hover: Option<Bounds<Pixels>>,
}

impl RefPlacement {
    pub(super) fn message_bounds(
        &self,
        summary: Bounds<Pixels>,
        width: Pixels,
        gap: Pixels,
    ) -> Bounds<Pixels> {
        if self.message_inline {
            history_message_after_inline_refs(summary, width, gap)
        } else {
            summary
        }
    }
}

pub(super) fn place_refs(
    mode: HistoryBranchNamesMode,
    graph: Option<GraphRefCell>,
    summary: Bounds<Pixels>,
    separate: Bounds<Pixels>,
    padding: Pixels,
    gap: Pixels,
) -> RefPlacement {
    if mode == HistoryBranchNamesMode::SeparateColumn {
        return RefPlacement {
            content: separate,
            message_inline: false,
        };
    }
    let Some(GraphRefCell {
        bounds: graph,
        node,
        author_hover,
    }) = graph
    else {
        return RefPlacement {
            content: Bounds::new(
                summary.origin,
                size(
                    history_inline_refs_max_width(summary.size.width, gap),
                    summary.size.height,
                ),
            ),
            message_inline: true,
        };
    };
    let padding = padding
        .max(px(0.0))
        .min(graph.size.width.max(px(0.0)) * 0.5);
    let right = graph.right() - padding;
    // Reserve the expanded author-node target as well as the painted node, so
    // a collapsed dot's ref marker cannot also answer the author tooltip.
    let occupied = node
        .into_iter()
        .chain(author_hover)
        .map(|bounds| bounds.right())
        .fold(graph.left() + padding, |right, next| right.max(next));
    let left = (occupied + gap * 2.0).max(graph.left()).min(right);
    RefPlacement {
        content: Bounds::new(
            point(left, graph.top()),
            size((right - left).max(px(0.0)), graph.size.height),
        ),
        message_inline: false,
    }
}
