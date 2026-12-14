//! Application-owned static prose. Runtime errors, paths and user content use
//! the general UI-kit constructors and never pass through these translations.

use crate::{i18n::tr, theme::AppTheme};
use gpui::{Div, SharedString};

pub fn app_empty_state(theme: AppTheme, title: &'static str, message: &'static str) -> Div {
    gitcomet_ui_kit::components::empty_state(theme, tr(title), tr(message))
}

pub fn edit_label(dirty: bool) -> SharedString {
    if dirty {
        format!("{} •", tr("Edit")).into()
    } else {
        tr("Edit").into()
    }
}
