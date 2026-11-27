// PLACEHOLDER — replaced by the diff-view implementer.
use gpui::{App, Context, FocusHandle, Focusable, IntoElement, Render, Window, div};

pub struct DiffView {
    focus: FocusHandle,
}

impl DiffView {
    pub fn new(_title: String, _diff_text: String, cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle() }
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
