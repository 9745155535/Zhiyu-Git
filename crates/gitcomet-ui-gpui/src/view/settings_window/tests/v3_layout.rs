use super::*;

#[gpui::test]
fn settings_v3_keeps_navigation_and_heading_fixed_while_content_scrolls(
    cx: &mut gpui::TestAppContext,
) {
    let (settings, cx) = cx.add_window_view(SettingsWindowView::new);
    cx.simulate_resize(size(px(1400.0), px(760.0)));
    for percent in [100, 125, 150] {
        cx.update(|window, app| {
            app.set_global(crate::appearance::Appearance {
                ui_font_size_px: 20,
                ..Default::default()
            });
            settings.update(app, |view, cx| {
                view.apply_ui_scale_percent(percent, window, cx);
                view.select_category(SettingsCategory::General, cx);
            });
        });
        crate::test_support::refresh_and_draw(cx);
        let nav = cx.debug_bounds("settings_window_nav").unwrap();
        let header = cx.debug_bounds("settings_window_category_header").unwrap();
        let content = cx.debug_bounds("settings_window_content_pane").unwrap();
        assert!((nav.size.width - px(252.0 * percent as f32 / 100.0)).abs() <= px(1.0));
        assert!(content.top() >= header.bottom() - px(1.0));
        assert!(header.left() >= nav.right() - px(1.0));
        let before = cx.update(|_, app| settings.read(app).preference_settings());
        cx.update(|_, app| {
            settings.update(app, |view, cx| {
                assert!(view.settings_window_scroll.max_offset().y > px(0.0));
                let bottom = view.settings_window_scroll.max_offset().y;
                view.settings_window_scroll
                    .set_offset(point(px(0.0), -bottom));
                cx.notify();
            })
        });
        crate::test_support::refresh_and_draw(cx);
        assert_eq!(cx.debug_bounds("settings_window_nav"), Some(nav));
        assert_eq!(
            cx.debug_bounds("settings_window_category_header"),
            Some(header)
        );
        cx.update(|_, app| assert_eq!(settings.read(app).preference_settings(), before));
    }
}

#[gpui::test]
fn settings_v3_all_real_categories_render_without_changing_saved_preferences(
    cx: &mut gpui::TestAppContext,
) {
    let (settings, cx) = cx.add_window_view(SettingsWindowView::new);
    cx.simulate_resize(size(px(1280.0), px(900.0)));
    crate::test_support::refresh_and_draw(cx);
    let before = cx.update(|_, app| settings.read(app).preference_settings());
    assert_eq!(SettingsCategory::ALL.len(), 17);
    for category in SettingsCategory::ALL {
        assert!(
            category.matches_query(crate::i18n::tr(category.label())),
            "the visible category name remains searchable"
        );
        cx.update(|_, app| settings.update(app, |view, cx| view.select_category(*category, cx)));
        crate::test_support::refresh_and_draw(cx);
        assert!(
            cx.debug_bounds("settings_window_category_header").is_some(),
            "{category:?}"
        );
        assert!(
            cx.debug_bounds("settings_window_content_pane").is_some(),
            "{category:?}"
        );
        cx.update(|_, app| assert_eq!(settings.read(app).preference_settings(), before));
    }
}
