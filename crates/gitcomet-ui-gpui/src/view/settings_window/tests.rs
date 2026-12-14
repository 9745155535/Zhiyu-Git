use super::*;

fn reveal_settings_control(
    view: &Entity<SettingsWindowView>,
    cx: &mut gpui::VisualTestContext,
    selector: &'static str,
) {
    let target = cx.debug_bounds(selector).expect(selector);
    let viewport = cx
        .debug_bounds("settings_window_scroll")
        .expect("settings viewport");
    let delta = if target.bottom() > viewport.bottom() {
        target.bottom() - viewport.bottom() + px(12.0)
    } else if target.top() < viewport.top() {
        target.top() - viewport.top() - px(12.0)
    } else {
        px(0.0)
    };
    if delta != px(0.0) {
        view.update(cx, |settings, cx| {
            let offset = settings.settings_window_scroll.offset();
            settings
                .settings_window_scroll
                .set_offset(point(offset.x, offset.y - delta));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, app| {
            let _ = window.draw(app);
        });
    }
    let target = cx.debug_bounds(selector).expect(selector);
    assert!(
        target.top() >= viewport.top() && target.bottom() <= viewport.bottom(),
        "{selector} must be exposed before interacting"
    );
}
use crate::view::test_support::TestBackend;
use gitcomet_core::process::{GitExecutableAvailability, GitExecutablePreference, GitRuntimeState};
use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn wait_for_store(
    cx: &mut gpui::VisualTestContext,
    store: &AppStore,
    description: &str,
    ready: impl Fn(&AppState) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        // GPUI can be idle while the store's separate worker is still running.
        cx.run_until_parked();
        if ready(&store.snapshot()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

mod appearance;
mod automatic_fetch;
mod chrome_and_layout;
mod executables;
mod extensions;
mod hidden_refs;
mod keymap;
mod large_file_tools_lifecycle;
mod preferences;
mod restoration;
mod terminal;
mod v3_layout;
mod workspaces;

fn unique_session_file(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gitcomet-settings-window-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create settings session temp dir");
    dir.join("session.json")
}
