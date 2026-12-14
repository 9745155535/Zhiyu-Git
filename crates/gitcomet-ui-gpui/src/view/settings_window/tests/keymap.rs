use super::SettingsWindowView;
use crate::keymap::Keymap;

#[gpui::test]
fn idea_keymap_preference_selects_next_launch_without_changing_active_bindings(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|app| app.set_global(Keymap::Original));
    let (settings, cx) = cx.add_window_view(SettingsWindowView::new);
    crate::test_support::refresh_and_draw(cx);
    for (id, scheme) in [
        ("settings_keymap_idea", Keymap::Idea),
        ("settings_keymap_original", Keymap::Original),
    ] {
        let bounds = cx.debug_bounds(id).expect("visible scheme choice");
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        crate::test_support::refresh_and_draw(cx);
        cx.update(|_, app| {
            assert_eq!(settings.read(app).ui_keymap, scheme);
            assert_eq!(
                settings
                    .read(app)
                    .preference_settings()
                    .ui_keymap
                    .as_deref(),
                Some(scheme.key())
            );
            assert_eq!(
                Keymap::current(app),
                Keymap::Original,
                "active bindings change only on restart"
            );
        });
    }
}
