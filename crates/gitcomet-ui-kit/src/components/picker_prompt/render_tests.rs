use super::{
    PickerPrompt, PickerPromptGeometry, PickerPromptItem, PickerPromptItemPart,
    picker_prompt_layout,
};
use crate::{
    TextInput, TextInputOptions,
    appearance::{Appearance, UiDensity},
    theme::AppTheme,
    ui_scale::UiScale,
};
use gpui::{Entity, ScrollHandle, prelude::*, px};
use std::rc::Rc;

struct PercentPicker {
    input: Entity<TextInput>,
    scroll: ScrollHandle,
    items: Rc<[PickerPromptItem]>,
    theme: AppTheme,
    percent: u32,
}

impl gpui::Render for PercentPicker {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let scale = UiScale::from_percent(self.percent);
        PickerPrompt::new(self.input.clone(), self.scroll.clone())
            .prebuilt_items(
                self.items.clone(),
                Rc::new(picker_prompt_layout(&self.items, "")),
            )
            .max_height(scale.px(180.0))
            // Real application callers pass a percentage, not an Appearance.
            // Geometry must still follow the theme used to paint the text.
            .render(self.theme, self.percent, cx, |_, _, _, _, _| {})
            .w(scale.px(600.0))
    }
}

fn items() -> Rc<[PickerPromptItem]> {
    let mut items = vec![
        PickerPromptItem::plain("plain row").section("Local"),
        PickerPromptItem::plain("detail row")
            .secondary_parts([PickerPromptItemPart::new("a committed description")])
            .section("Local"),
        PickerPromptItem::plain("row after a section boundary").section("Remote"),
    ];
    items.extend(
        (3..50).map(|index| PickerPromptItem::plain(format!("remote-{index}")).section("Remote")),
    );
    items.into()
}

#[gpui::test]
fn percent_callers_paint_the_themes_font_density_and_zoom_geometry(cx: &mut gpui::TestAppContext) {
    let items = items();
    let retained = items.clone();
    let (view, cx) = cx.add_window_view(|window, cx| PercentPicker {
        input: cx.new(|cx| {
            TextInput::new(
                TextInputOptions {
                    chromeless: true,
                    ..Default::default()
                },
                window,
                cx,
            )
        }),
        scroll: ScrollHandle::new(),
        items: retained,
        theme: AppTheme::gitcomet_dark(),
        percent: 100,
    });
    cx.simulate_resize(gpui::size(px(1200.0), px(900.0)));
    for font in [16, 24] {
        for density in UiDensity::ALL {
            for percent in [100, 125, 150] {
                let appearance = Appearance {
                    ui_font_size_px: font,
                    density,
                    ..Appearance::default()
                };
                let scale = UiScale::from_percent(percent).with_appearance(appearance);
                cx.update(|window, app| {
                    crate::ui_scale::apply_to_window(window, percent);
                    view.update(app, |view, cx| {
                        view.theme = AppTheme::gitcomet_dark().with_appearance(appearance);
                        view.percent = percent;
                        cx.notify();
                    });
                });
                crate::test_support::redraw(cx);
                let geometry =
                    PickerPromptGeometry::new(&items, &picker_prompt_layout(&items, ""), scale);
                let first = cx
                    .debug_bounds("picker_prompt_item_0")
                    .expect("first row is drawn");
                for (index, selector) in [
                    "picker_prompt_item_0",
                    "picker_prompt_item_1",
                    "picker_prompt_item_2",
                ]
                .into_iter()
                .enumerate()
                {
                    let bounds = cx
                        .debug_bounds(selector)
                        .expect("visible/overdraw row is drawn");
                    assert_eq!(
                        bounds.size.height,
                        geometry.row_height(index),
                        "row height at {font}px {density:?} {percent}% row {index}"
                    );
                    assert_eq!(
                        bounds.top() - first.top(),
                        geometry.row_top(index) - geometry.row_top(0),
                        "row and section stride at {font}px {density:?} {percent}% row {index}"
                    );
                }
                assert!(
                    cx.debug_bounds("picker_prompt_item_49").is_none(),
                    "the long list really uses geometry-based windowing"
                );
            }
        }
    }
}
