use super::*;
use gitcomet_core::text_format::{TextFormat, encode};

#[gpui::test]
async fn chinese_files_keep_encoding_bom_and_line_endings_through_preview_and_save(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = open_window(cx);
    let renderer = cx.update(|_, app| view.read(app).diff_renderer.clone());
    let directory = tempfile::tempdir().unwrap();
    let workdir = directory.path().join("中文 工作空间");
    std::fs::create_dir(&workdir).unwrap();
    for (index, (label, bom, extra)) in [
        ("utf-8", false, "😀"),
        ("utf-8", true, "😀"),
        ("gbk", false, "审批"),
        ("gb18030", false, "𠮷😀"),
    ]
    .into_iter()
    .enumerate()
    {
        let encoding = TextEncoding::from_label(label).unwrap();
        let format = TextFormat { encoding, bom };
        for (ending, eol) in [("LF", "\n"), ("CRLF", "\r\n")] {
            let path = format!("配置[审批]-{index}-{ending}.txt");
            let source = format!("审批配置=中文{eol}扩展字符={extra}{eol}");
            let original = encode(&source, format).unwrap().into_owned();
            std::fs::write(workdir.join(&path), &original).unwrap();
            let state = |edit| {
                file_state_for_path(
                    RepoId(9791),
                    &workdir,
                    &path,
                    edit,
                    Loadable::NotLoaded,
                    (!encoding.is_utf8()).then_some(encoding),
                )
            };
            show(cx, &view, state(false), false);
            cx.update(|_, app| {
                let pane = renderer.read(app);
                assert_eq!(pane.worktree_preview_text.as_ref(), source);
                assert_eq!(pane.worktree_preview_text_format.unwrap().format, format);
            });
            assert_eq!(std::fs::read(workdir.join(&path)).unwrap(), original);
            show(cx, &view, state(true), true);
            let edited = source.replacen("中文", "中文已更新", 1);
            cx.update(|_, app| {
                renderer.update(app, |pane, cx| {
                    assert_eq!(pane.file_editor_input.read(cx).text(), source);
                    assert_eq!(pane.file_editor_text_format().unwrap().format, format);
                    assert!(!pane.file_editor_input.read(cx).is_read_only());
                    let start = source.find("中文").unwrap();
                    pane.file_editor_input.update(cx, |input, cx| {
                        input.replace_utf8_range(start..start + "中文".len(), "中文已更新", cx);
                    });
                    pane.on_file_editor_edited(cx);
                    assert!(pane.save_file_editor_buffer(cx));
                });
            });
            finish_editor_saves(&view, cx);
            assert_eq!(
                std::fs::read(workdir.join(&path)).unwrap(),
                encode(&edited, format).unwrap().as_ref(),
                "{label} BOM={bom} {ending}: saving must retain the original format"
            );
            cx.update(|_, app| {
                assert!(!renderer.read(app).file_editor_is_dirty());
            });
        }
    }
}

#[gpui::test]
async fn gbk_emoji_save_refuses_to_change_bytes_until_utf8_is_selected(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = open_window(cx);
    let renderer = cx.update(|_, app| view.read(app).diff_renderer.clone());
    let directory = tempfile::tempdir().unwrap();
    let encoding = TextEncoding::from_label("gbk").unwrap();
    let original = encode(
        "审批=中文\r\n",
        TextFormat {
            encoding,
            bom: false,
        },
    )
    .unwrap()
    .into_owned();
    std::fs::write(directory.path().join(FILE), &original).unwrap();
    show(
        cx,
        &view,
        file_state(
            RepoId(9792),
            directory.path(),
            true,
            Loadable::NotLoaded,
            Some(encoding),
        ),
        true,
    );
    cx.update(|_, app| {
        renderer.update(app, |pane, cx| {
            pane.file_editor_input.update(cx, |input, cx| {
                input.replace_utf8_range(0..0, "😀", cx);
            });
            pane.on_file_editor_edited(cx);
            assert!(!pane.save_file_editor_buffer(cx));
            assert!(pane.file_editor_is_dirty());
        });
    });
    cx.run_until_parked();
    assert_eq!(
        std::fs::read(directory.path().join(FILE)).unwrap(),
        original
    );
    cx.update(|_, app| {
        let notices = view.read(app).toast_host.read(app).error_notices();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].1.message.contains("GBK"));
        assert!(notices[0].1.message.contains("😀"));
        assert!(notices[0].1.actions.iter().any(|action| matches!(
            action,
            crate::view::ErrorAction::RevealInEditor {
                line: 1,
                column: 1,
                ch: '😀',
                ..
            }
        )));
        renderer.update(app, |pane, cx| {
            pane.set_save_text_format(TextFormat::UTF_8, cx);
            assert!(pane.save_file_editor_buffer(cx));
        });
    });
    finish_editor_saves(&view, cx);
    assert_eq!(
        std::fs::read(directory.path().join(FILE)).unwrap(),
        "😀审批=中文\r\n".as_bytes()
    );
}
