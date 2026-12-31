//! Question boxes for Linux, where Wayland has none. macOS uses its own.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, PromptButton, PromptHandle,
    PromptLevel, PromptResponse, RenderablePromptHandle, SharedString, Window, black, div, px,
};

struct PromptView {
    message: SharedString,
    detail: Option<SharedString>,
    answers: Vec<PromptButton>,
    focus: FocusHandle,
}

pub fn install(cx: &mut App) {
    if cfg!(target_os = "macos") {
        return;
    }
    cx.set_prompt_builder(build);
}

fn build(
    _: PromptLevel,
    message: &str,
    detail: Option<&str>,
    answers: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| PromptView {
        message: message.to_owned().into(),
        detail: detail.map(|detail| detail.to_owned().into()),
        answers: answers.to_vec(),
        focus: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

impl PromptView {
    /// Enter picks the first answer and Escape the one that cancels.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let answer = match event.keystroke.key.as_str() {
            // With a button focused, Enter belongs to that button.
            "enter" if self.focus.is_focused(window) => Some(0),
            "escape" => self
                .answers
                .iter()
                .position(|answer| matches!(answer, PromptButton::Cancel(_)))
                .or((self.answers.len() == 1).then_some(0)),
            _ => None,
        };
        if let Some(answer) = answer {
            cx.stop_propagation();
            cx.emit(PromptResponse(answer));
        }
    }
}

impl EventEmitter<PromptResponse> for PromptView {}

impl Focusable for PromptView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PromptView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // The default answer goes last, at the right edge, as GNOME does.
        let buttons = self
            .answers
            .iter()
            .enumerate()
            .rev()
            .map(|(index, answer)| {
                Button::new(index)
                    .label(answer.label().clone())
                    .when(index == 0, |button| button.primary())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(index))))
            });
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.4))
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w(px(440.))
                    .p_5()
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.))
                    .shadow_lg()
                    .child(div().font_semibold().child(self.message.clone()))
                    .children(self.detail.clone().map(|detail| {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(detail)
                    }))
                    .child(div().flex().justify_end().gap_2().pt_3().children(buttons)),
            )
    }
}
