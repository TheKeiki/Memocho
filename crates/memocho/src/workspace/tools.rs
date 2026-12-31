//! Commands on lines and words, and finding one's way around the text.

use std::ops::Range;

use gpui_kit::component::RopeExt as _;
use gpui_kit::component::input::{Escape, Input, InputState, Position};
use gpui_kit::{Entity, Subscription};
use memocho_core::Edit;
use url::form_urlencoded::byte_serialize;

use super::*;
use crate::clock;

pub(super) struct GoToLineBar {
    input: Entity<InputState>,
    _events: Subscription,
}

impl Workspace {
    /// Runs `change` on the lines of the selection. The keys of these commands
    /// mean other things in the search fields, so there they are let through.
    fn edit_lines(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&str, Range<usize>) -> Option<Edit>,
    ) {
        let editor = self.active().editor.clone();
        if !editor.read(cx).focus_handle(cx).is_focused(window) {
            cx.propagate();
            return;
        }
        editor.update(cx, |editor, cx| {
            let text = editor.text();
            let selection = editor.selected_range();
            let row = |offset| text.offset_to_point(offset).row;
            let start = text.line_start_offset(row(selection.start));
            let last = row(selection.end);
            let end = if last + 1 < text.lines_len() {
                text.line_start_offset(last + 1) - 1
            } else {
                text.len()
            };
            let lines = text.slice(start..end).to_string();
            let local = selection.start - start..selection.end - start;
            let Some(edit) = change(&lines, local) else {
                return;
            };
            let place = |range: Range<usize>| start + range.start..start + range.end;
            editor.set_selected_range(place(edit.range), cx);
            editor.replace(edit.text, window, cx);
            editor.set_selected_range(place(edit.selection), cx);
        });
    }

    pub(super) fn on_duplicate(&mut self, _: &Duplicate, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_lines(w, cx, |lines, selection| {
            Some(memocho_core::duplicate(lines, selection))
        });
    }

    pub(super) fn on_join(&mut self, _: &Join, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_lines(window, cx, memocho_core::join);
    }

    pub(super) fn on_move_words_left(
        &mut self,
        _: &MoveWordsLeft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_lines(window, cx, |lines, selection| {
            memocho_core::move_words(lines, selection, false)
        });
    }

    pub(super) fn on_move_words_right(
        &mut self,
        _: &MoveWordsRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_lines(window, cx, |lines, selection| {
            memocho_core::move_words(lines, selection, true)
        });
    }

    pub(super) fn on_insert_date_time(
        &mut self,
        _: &InsertDateTime,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shows_text() {
            let editor = self.active().editor.clone();
            editor.update(cx, |editor, cx| editor.replace(clock::now(), window, cx));
        }
    }

    // Finding

    pub(super) fn on_find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.find(true, cx);
    }

    pub(super) fn on_find_previous(
        &mut self,
        _: &FindPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find(false, cx);
    }

    pub(super) fn on_search_web(&mut self, _: &SearchWeb, _: &mut Window, cx: &mut Context<Self>) {
        /// Servers reject much longer addresses.
        const MAX_CHARACTERS: usize = 1000;
        let selected = self.active().editor.read(cx).selected_text().to_string();
        let words: String = selected.trim().chars().take(MAX_CHARACTERS).collect();
        if self.shows_text() && !words.is_empty() {
            let words: String = byte_serialize(words.as_bytes()).collect();
            let template = preferences::settings(cx).search_template();
            cx.open_url(&template.trim().replace("%s", &words));
        }
    }

    /// Selects the next match of the last search, also with the bar closed.
    pub(super) fn find(&mut self, next: bool, cx: &mut Context<Self>) {
        if !self.shows_text() {
            return;
        }
        self.apply_search(cx);
        let editor = self.active().editor.clone();
        editor.update(cx, |editor, cx| {
            let found = if next {
                editor.next_search_match(cx)
            } else {
                editor.previous_search_match(cx)
            };
            if let Some(range) = found {
                editor.set_selected_range(range, cx);
            }
        });
    }

    pub(super) fn on_go_to_line(
        &mut self,
        _: &GoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compare = None;
        self.settings = None;
        let editor = self.active().editor.clone();
        self.close_find(cx);
        let lines = editor.read(cx).text().lines_len();
        let current = editor.read(cx).cursor_position().line + 1;
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(fill_in(strings().line_number, lines))
                .default_value(current.to_string())
        });
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && let Some(line) = this.valid_line(&input.read(cx).value(), cx)
            {
                this.close_go_to_line(window, cx);
                let editor = this.active().editor.clone();
                editor.update(cx, |editor, cx| {
                    editor.set_cursor_position(Position::new(line, 0), window, cx);
                });
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.go_to_line = Some(GoToLineBar {
            input,
            _events: events,
        });
        cx.notify();
    }

    /// Counted from zero.
    fn valid_line(&self, value: &str, cx: &gpui_kit::App) -> Option<u32> {
        let lines = self.active().editor.read(cx).text().lines_len();
        let line: u32 = value.trim().parse().ok()?;
        (1..=lines).contains(&(line as usize)).then(|| line - 1)
    }

    fn close_go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_line = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn render_go_to_line(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let input = &self.go_to_line.as_ref()?.input;
        let value = input.read(cx).value();
        let invalid = !value.is_empty() && self.valid_line(&value, cx).is_none();
        let theme = cx.theme();
        let lines = self.active().editor.read(cx).text().lines_len();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap_2()
                .px_3()
                .py_2()
                .bg(theme.popover)
                .border_b_1()
                .border_color(theme.border)
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.close_go_to_line(window, cx);
                }))
                .child(
                    div().w(px(120.)).child(
                        Input::new(input)
                            .small()
                            .focus_bordered(false)
                            .when(invalid, |input| input.border_color(theme.danger)),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(fill_in(strings().line_number, lines)),
                )
                .child(
                    Button::new("close-go-to-line")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Close)
                        .tooltip(strings().close)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_go_to_line(window, cx);
                        })),
                ),
        )
    }
}
