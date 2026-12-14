use super::{WorkspaceManagerView, components};
use gitcomet_state::session::{WorkspaceContextText, WorkspaceId};
use gitcomet_ui_kit::TextInputChanged;
use gpui::{AppContext as _, Entity, Window};

mod layout;
#[cfg(test)]
mod tests;

pub(super) struct State {
    pub(super) open: bool,
    workspace: Option<WorkspaceId>,
    expected: Option<WorkspaceContextText>,
    name: Entity<components::TextInput>,
    content: Entity<components::TextInput>,
    notice: Option<String>,
    deleting: Option<WorkspaceContextText>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl State {
    pub(super) fn new(window: &mut Window, cx: &mut gpui::Context<WorkspaceManagerView>) -> Self {
        let space = crate::workspaces::workspace_for_window(cx, window.window_handle().window_id());
        let expected = space
            .as_ref()
            .and_then(|space| space.contexts.first())
            .cloned();
        let name = cx.new(|cx| {
            let mut input = components::TextInput::new(
                components::TextInputOptions {
                    placeholder: "上下文名称".into(),
                    ..Default::default()
                },
                window,
                cx,
            );
            input.set_text(
                expected
                    .as_ref()
                    .map(|text| text.name.clone())
                    .unwrap_or_default(),
                cx,
            );
            input
        });
        let content = cx.new(|cx| {
            let mut input = components::TextInput::new(
                components::TextInputOptions {
                    placeholder: "填写该工作空间的说明、环境信息或其他文本…".into(),
                    multiline: true,
                    soft_wrap: true,
                    min_lines: 8,
                    ..Default::default()
                },
                window,
                cx,
            );
            input.set_scrollable(gpui::ScrollHandle::new(), 260.0, cx);
            input.set_text(
                expected
                    .as_ref()
                    .map(|text| text.content.clone())
                    .unwrap_or_default(),
                cx,
            );
            input
        });
        let subscriptions = vec![
            cx.subscribe(&name, |this, _, _: &TextInputChanged, cx| {
                this.context_input_changed(cx)
            }),
            cx.subscribe(&content, |this, _, _: &TextInputChanged, cx| {
                this.context_input_changed(cx)
            }),
        ];
        Self {
            open: false,
            workspace: space.map(|space| space.id),
            expected,
            name,
            content,
            notice: None,
            deleting: None,
            _subscriptions: subscriptions,
        }
    }
}

impl WorkspaceManagerView {
    pub(super) fn reconcile_contexts(&mut self, cx: &mut gpui::Context<Self>) {
        let space = self.current(cx);
        let id = space.as_ref().map(|space| space.id);
        let selected = self.contexts.expected.as_ref().map(|text| text.id);
        let current = space
            .as_ref()
            .and_then(|space| space.contexts.iter().find(|text| Some(text.id) == selected))
            .cloned();
        if self.contexts.workspace != id || (self.contexts.expected.is_none() || current.is_none())
        {
            let first = space
                .as_ref()
                .and_then(|space| space.contexts.first())
                .cloned();
            if self.contexts.workspace != id || self.contexts.expected != first {
                self.load_context(id, first, cx);
            }
        } else if current != self.contexts.expected {
            let clean = self.contexts.expected.as_ref().is_some_and(|text| {
                self.contexts.name.read(cx).text() == text.name
                    && self.contexts.content.read(cx).text() == text.content
            });
            if clean {
                self.load_context(id, current, cx);
            } else {
                self.contexts.notice =
                    Some("这条文本已在其他位置修改，请先复制你的内容，再重新载入。".into());
            }
        }
    }

    fn load_context(
        &mut self,
        workspace: Option<WorkspaceId>,
        text: Option<WorkspaceContextText>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.contexts.workspace = workspace;
        self.contexts.expected = text.clone();
        self.contexts.deleting = None;
        self.contexts.notice = None;
        self.contexts.name.update(cx, |input, cx| {
            input.set_text(
                text.as_ref()
                    .map(|text| text.name.clone())
                    .unwrap_or_default(),
                cx,
            )
        });
        self.contexts.content.update(cx, |input, cx| {
            input.set_text(text.map(|text| text.content).unwrap_or_default(), cx)
        });
    }

    fn context_input_changed(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(space) = self.current(cx) else {
            return;
        };
        if self.contexts.workspace != Some(space.id) {
            self.reconcile_contexts(cx);
            return;
        }
        let Some(expected) = self.contexts.expected.clone() else {
            return;
        };
        let name = self.contexts.name.read(cx).text().trim().to_owned();
        let content = self.contexts.content.read(cx).text().to_owned();
        if name == expected.name && content == expected.content {
            return;
        }
        match crate::workspaces::update_workspace_context(cx, space.id, &expected, &name, &content)
        {
            Ok(updated) => {
                self.contexts.expected = Some(updated);
                self.contexts.notice = None;
            }
            Err(error) => self.contexts.notice = Some(error),
        }
        cx.notify();
    }

    fn create_context(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let Some(space) = self.current(cx) else {
            return;
        };
        match crate::workspaces::create_workspace_context(cx, space.id) {
            Ok(text) => {
                self.load_context(Some(space.id), Some(text), cx);
                window.focus(&self.contexts.name.read(cx).focus_handle(), cx);
            }
            Err(error) => self.contexts.notice = Some(error),
        }
        cx.notify();
    }

    fn select_context(&mut self, selected: &WorkspaceContextText, cx: &mut gpui::Context<Self>) {
        let id = selected.id;
        if self
            .contexts
            .expected
            .as_ref()
            .is_some_and(|text| text.id == id)
        {
            return;
        }
        let Some(space) = self.current(cx) else {
            return;
        };
        let text = space.contexts.iter().find(|text| text.id == id).cloned();
        if text.is_some() {
            self.load_context(Some(space.id), text, cx);
        }
        cx.notify();
    }

    fn delete_context(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(space) = self.current(cx) else {
            return;
        };
        if self.contexts.workspace != Some(space.id) {
            return;
        }
        let Some(expected) = self.contexts.deleting.clone() else {
            return;
        };
        match crate::workspaces::delete_workspace_context(cx, space.id, &expected) {
            Ok(()) => {
                let next = self
                    .current(cx)
                    .and_then(|space| space.contexts.first().cloned());
                self.load_context(Some(space.id), next, cx);
            }
            Err(error) => {
                self.contexts.deleting = None;
                self.contexts.notice = Some(error);
            }
        }
        cx.notify();
    }
}
