use super::SettingsWindowView;
use crate::i18n::tr;
use crate::keymap::Keymap;
use crate::theme::AppTheme;
use crate::view::components;
use gpui::{Stateful, div, prelude::*};

impl SettingsWindowView {
    pub(super) fn keymap_rows(
        &self,
        card: Stateful<gpui::Div>,
        theme: AppTheme,
        cx: &mut gpui::Context<Self>,
    ) -> Stateful<gpui::Div> {
        let choices = div()
            .min_w(gpui::px(0.0))
            .flex()
            .flex_wrap()
            .gap_2()
            .children(
                [
                    (Keymap::Original, "settings_keymap_original", "Original"),
                    (Keymap::Idea, "settings_keymap_idea", "IDEA (Windows)"),
                ]
                .into_iter()
                .map(|(scheme, id, label)| {
                    components::Button::new(id, tr(label))
                        .style(if self.ui_keymap == scheme {
                            components::ButtonStyle::Filled
                        } else {
                            components::ButtonStyle::Outlined
                        })
                        .on_click(theme, cx, move |this, _, _, cx| {
                            this.ui_keymap = scheme;
                            this.persist_preferences(cx);
                            cx.notify();
                        })
                }),
            );
        card.child(self.preference_choice_row(
            "settings_window_keymap_row",
            "Keymap",
            "Restart to apply the keymap change.",
            choices,
            theme,
        ))
    }
}
