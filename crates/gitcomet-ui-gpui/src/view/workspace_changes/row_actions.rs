//! Status badges for area-aware file rows; writes retain their menu guards.
use crate::{theme::AppTheme, ui_scale::UiScale};
use gitcomet_core::domain::FileStatusKind;
use gpui::{AnyElement, div, prelude::*};

pub(super) fn status_badge(kind: FileStatusKind, theme: AppTheme, scale: UiScale) -> AnyElement {
    let (label, colour) = match kind {
        FileStatusKind::Added => (
            crate::i18n::format!("Added", "新增"),
            theme.colors.status.success,
        ),
        FileStatusKind::Untracked => (
            crate::i18n::format!("Untracked", "未跟踪"),
            theme.colors.status.success,
        ),
        FileStatusKind::Modified => (
            crate::i18n::format!("Modified", "修改"),
            theme.colors.status.info,
        ),
        FileStatusKind::Deleted => (
            crate::i18n::format!("Deleted", "删除"),
            theme.colors.status.danger,
        ),
        FileStatusKind::Renamed => (
            crate::i18n::format!("Renamed", "重命名"),
            theme.colors.status.warning,
        ),
        FileStatusKind::Conflicted => (
            crate::i18n::format!("Conflict", "冲突"),
            theme.colors.status.danger,
        ),
    };
    div()
        .flex_none()
        .px(scale.px(7.0))
        .py(scale.px(3.0))
        .rounded(scale.px(4.0))
        .text_size(scale.design_text(14.0))
        .text_color(colour.foreground)
        .bg(colour.background)
        .child(label)
        .into_any_element()
}
