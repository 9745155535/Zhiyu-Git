use super::Preview;
use crate::{
    theme::AppTheme,
    view::{GitCometTooltipExt as _, components, panes::DetailsPaneView},
};
use gpui::{AnyElement, div, prelude::*, px};

impl DetailsPaneView {
    pub(in crate::view) fn commit_file_preview_section(
        &self,
        cx: &mut gpui::Context<Self>,
    ) -> AnyElement {
        let theme = AppTheme::current(cx);
        let scale = self.ui_scale();
        let current = self.commit_preview.current.as_ref();
        let label = current
            .and_then(|preview| preview.request.target.file_path())
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        let filename = current
            .and_then(|preview| preview.request.target.file_path())
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let mut header = div()
            .flex_none()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .gap(scale.px(8.0))
            .px(scale.px(10.0))
            .min_h(scale.px(38.0))
            .bg(theme.colors.surface.chrome)
            .border_b_1()
            .border_color(theme.colors.stroke.subtle)
            .child(
                div()
                    .id("commit_preview_file_label")
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(theme.design_text(17.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(if label.is_empty() {
                        crate::i18n::format!("File preview", "文件预览")
                    } else {
                        filename.unwrap_or_else(|| label.clone())
                    })
                    .gitcomet_tooltip(theme, label.into()),
            );
        if let Some(preview) = current {
            let request = preview.request.clone();
            header = header.child(
                components::Button::new("commit_preview_open_full", "")
                    .start_slot(crate::view::svg_icon(
                        "icons/open_external.svg",
                        theme.colors.foreground.secondary,
                        scale.px(16.0),
                    ))
                    .style(components::ButtonStyle::Transparent)
                    .on_click(theme, cx, move |this, _, window, cx| {
                        if this.preview_request_is_current(&request, cx) {
                            this.open_commit_file_full_diff(
                                request.repo_id,
                                request.target.clone(),
                                window,
                                cx,
                            );
                        }
                    })
                    .gitcomet_tooltip(
                        theme,
                        crate::i18n::format!("Open full diff", "打开完整 Diff").into(),
                    ),
            );
        }
        let body = match current {
            Some(Preview {
                pane: Some(pane), ..
            }) => div()
                .flex_1()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .child(pane.view())
                .into_any_element(),
            Some(Preview {
                error: Some(error),
                request,
                ..
            }) => {
                let request = request.clone();
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .p_2()
                    .child(error.clone())
                    .child(
                        components::Button::new(
                            "commit_preview_retry",
                            crate::i18n::format!("Retry", "重试"),
                        )
                        .on_click(theme, cx, move |this, _, _, cx| {
                            if this.preview_request_is_current(&request, cx) {
                                this.preview_commit_file(
                                    request.repo_id,
                                    request.target.clone(),
                                    cx,
                                );
                            }
                        }),
                    )
                    .into_any_element()
            }
            Some(_) => div()
                .p_2()
                .child(crate::i18n::format!(
                    "Loading file diff…",
                    "正在加载文件差异…"
                ))
                .into_any_element(),
            None => div()
                .p_2()
                .text_color(theme.colors.foreground.secondary)
                .child(crate::i18n::format!(
                    "Select a commit file to preview its read-only diff.",
                    "选择提交文件，在此查看只读差异。"
                ))
                .into_any_element(),
        };
        div()
            .id("commit_file_preview")
            .debug_selector(|| "commit_file_preview".to_owned())
            .w_full()
            .min_w(px(0.0))
            .flex_1()
            .min_h(scale.px(140.0))
            .flex()
            .flex_col()
            .border_1()
            .border_color(theme.colors.stroke.subtle)
            .rounded(scale.px(6.0))
            .overflow_hidden()
            .child(header)
            .child(body)
            .into_any_element()
    }
}
