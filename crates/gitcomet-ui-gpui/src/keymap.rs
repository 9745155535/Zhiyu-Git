//! The active scheme stays fixed until restart; preferences may select the next one.
use crate::kit::components::Shortcut;
use gpui::{App, Global};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Keymap {
    #[default]
    Original,
    Idea,
}

impl Global for Keymap {}

impl Keymap {
    pub(crate) fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("idea") => Self::Idea,
            _ => Self::Original,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Idea => "idea",
        }
    }

    pub(crate) fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    pub(crate) fn shortcut(self, command: &str, original: Shortcut) -> Shortcut {
        self.keys(command).map_or(original, |keys| {
            keys.first()
                .map_or(Shortcut::None, |keys| Shortcut::Keystrokes(keys))
        })
    }

    /// `None` inherits the original binding; an empty slice removes it.
    pub(crate) fn keys(self, command: &str) -> Option<&'static [&'static str]> {
        if self != Self::Idea {
            return None;
        }
        match command {
            "workspace-commit" => Some(&["ctrl-k", "alt-0"]),
            "workspace-log" => Some(&["alt-9"]),
            "workspace-update" => Some(&["ctrl-t"]),
            "workspace-push" => Some(&["ctrl-shift-k"]),
            "command-palette" => Some(&["ctrl-shift-a"]),
            "open-settings" => Some(&["ctrl-alt-s"]),
            "stage-all" => Some(&[]),
            "open-remote-in-browser" => Some(&[]),
            _ => None,
        }
    }
}
