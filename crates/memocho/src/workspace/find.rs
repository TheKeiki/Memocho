//! The bar to find and replace. GPUI Kit has one, but it cannot take another
//! search mode, so this one drives the same search from outside.

use gpui_kit::component::button::ButtonCustomVariant;
use gpui_kit::component::input::{Enter, Escape, IndentInline, Input, InputState, OutdentInline};
use gpui_kit::component::{Disableable as _, Icon, Selectable as _};
use gpui_kit::{ClickEvent, Entity, Subscription};
use memocho_core::SearchMode;

use super::*;

/// The same search for all the tabs.
pub(super) struct FindBar {
    pub open: bool,
    pub replacing: bool,
    pub mode: SearchMode,
    match_case: bool,
    whole_word: bool,
    pub query: Entity<InputState>,
    pub replacement: Entity<InputState>,
    _events: Subscription,
}

impl FindBar {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        let replacement = cx.new(|cx| InputState::new(window, cx));
        let events = cx.subscribe(&query, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.apply_search(cx);
            }
        });
        Self {
            open: false,
            replacing: false,
            mode: SearchMode::Normal,
            match_case: false,
            whole_word: false,
            query,
            replacement,
            _events: events,
        }
    }
}

impl Workspace {
    pub(super) fn on_find(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(false, window, cx);
    }

    pub(super) fn on_replace(&mut self, _: &Replace, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(true, window, cx);
    }

    fn open_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        /// More than this is a piece of text to work on, not to look for.
        const MAX_SELECTED: usize = 1000;
        self.rename = None;
        self.go_to_line = None;
        self.compare = None;
        self.settings = None;
        let selected = self.active().editor.read(cx).selected_range();
        let find = &mut self.find;
        find.open = true;
        find.replacing = replacing;
        if !selected.is_empty() && selected.len() <= MAX_SELECTED {
            let selected = self.documents[self.active].editor.read(cx).selected_text();
            let selected = selected.to_string();
            // The field has one line: breaks and tabs only fit as escapes.
            if find.mode == SearchMode::Normal && selected.contains(['\n', '\r', '\t']) {
                find.mode = SearchMode::Extended;
            }
            let typed = find.mode.typed(&selected);
            find.query
                .update(cx, |query, cx| query.set_value(typed, window, cx));
        }
        find.query.update(cx, |query, cx| {
            query.focus(window, cx);
            query.select_all(window, cx);
        });
        self.apply_search(cx);
    }

    /// Hands the search over to the active document.
    pub(super) fn apply_search(&mut self, cx: &mut Context<Self>) {
        let find = &self.find;
        let document = self.active();
        let typed = find.query.read(cx).value();
        let query = find.mode.query(&typed, document.format.line_ending);
        let regex = find.mode == SearchMode::Regex;
        document.editor.clone().update(cx, |editor, cx| {
            editor.set_search_regex(regex, cx);
            editor.set_search_whole_word(find.whole_word, cx);
            editor.set_search_query(query, !find.match_case, cx);
            if !find.open {
                // Only the highlights go: the search can still go on.
                editor.close_search(cx);
            }
        });
        cx.notify();
    }

    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find.open = false;
        let editor = self.active().editor.clone();
        editor.update(cx, |editor, cx| editor.close_search(cx));
        cx.notify();
    }

    fn set_mode(&mut self, mode: SearchMode, cx: &mut Context<Self>) {
        self.find.mode = if self.find.mode == mode {
            SearchMode::Normal
        } else {
            mode
        };
        self.apply_search(cx);
    }

    pub(super) fn replace_matches(
        &mut self,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_search(cx);
        let document = self.active();
        let typed = self.find.replacement.read(cx).value();
        let line_ending = document.format.line_ending;
        let text = self.find.mode.replacement(&typed, line_ending);
        document.editor.clone().update(cx, |editor, cx| {
            if all {
                editor.replace_all_search_matches(&text, window, cx);
            } else {
                editor.replace_current_search_match(&text, window, cx);
            }
        });
    }

    fn switch_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = &self.find;
        if !find.replacing {
            return;
        }
        let in_query = find.query.read(cx).focus_handle(cx).is_focused(window);
        let next = if in_query {
            &find.replacement
        } else {
            &find.query
        };
        next.clone().update(cx, |field, cx| field.focus(window, cx));
    }

    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = &self.find;
        if !find.open || !self.shows_text() {
            return None;
        }
        let s = strings();
        let theme = cx.theme();
        let matcher = &self.active().editor.read(cx).search_session().matcher;
        let (found, invalid) = (!matcher.is_empty(), matcher.is_invalid());
        let status = if invalid {
            s.invalid_expression.into()
        } else {
            matcher.label()
        };

        // The kit's own mark for what is on can hardly be seen on black.
        let (light, dark) = (theme.foreground, theme.background.alpha(1.));
        let marked = ButtonCustomVariant::new(cx)
            .foreground(dark)
            .hover(light.opacity(0.85))
            .active(light.opacity(0.7));
        let inverted = theme.is_dark();
        let mark = move |button: Button, on: bool| {
            if on && inverted {
                button.custom(marked).bg(light).toggled(true)
            } else {
                button.ghost().selected(on).toggled(on)
            }
        };
        // These drawings are small for their size.
        let symbol = |name: IconName| Icon::new(name).size(px(20.));
        let option =
            |id: &'static str, on: bool| mark(Button::new(id).small().compact().w(px(32.)), on);
        let options = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                option("match-case", find.match_case)
                    .child(symbol(IconName::CaseSensitive))
                    .tooltip(s.match_case)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.match_case = !this.find.match_case;
                        this.apply_search(cx);
                    })),
            )
            .child(
                option("whole-word", find.whole_word)
                    .child(symbol(IconName::WholeWord))
                    .tooltip(s.whole_word)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.whole_word = !this.find.whole_word;
                        this.apply_search(cx);
                    })),
            )
            .child(
                option("extended", find.mode == SearchMode::Extended)
                    .label("\\n")
                    .tooltip_with_action(s.extended, &ToggleExtended, Some(actions::FIND))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_mode(SearchMode::Extended, cx);
                    })),
            )
            .child(
                option("regex", find.mode == SearchMode::Regex)
                    .child(symbol(IconName::Regex))
                    .tooltip_with_action(s.regex, &ToggleRegex, Some(actions::FIND))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_mode(SearchMode::Regex, cx);
                    })),
            );

        type Click = fn(&mut Workspace, &ClickEvent, &mut Window, &mut Context<Workspace>);
        let icon = |id: &'static str, icon, tooltip: &'static str, click: Click| {
            Button::new(id)
                .ghost()
                .icon(icon)
                .tooltip(tooltip)
                .on_click(cx.listener(click))
        };
        let toggle = icon(
            "replacing",
            IconName::Replace,
            s.replace_one,
            |this, _, window, cx| {
                this.find.replacing = !this.find.replacing;
                let field = if this.find.replacing {
                    &this.find.replacement
                } else {
                    &this.find.query
                };
                field
                    .clone()
                    .update(cx, |field, cx| field.focus(window, cx));
                cx.notify();
            },
        );
        let previous = icon(
            "previous-match",
            IconName::ChevronLeft,
            s.find_previous,
            |this, _, _, cx| this.find(false, cx),
        );
        let next = icon(
            "next-match",
            IconName::ChevronRight,
            s.find_next,
            |this, _, _, cx| this.find(true, cx),
        );
        let close = icon(
            "close-find",
            IconName::Close,
            s.close,
            |this, _, window, cx| {
                this.close_find(cx);
                this.focus_active(window, cx);
            },
        );
        let replace = |id: &'static str, label: &'static str, click: Click| {
            Button::new(id)
                .flex_grow_1()
                .label(label)
                .disabled(!found)
                .on_click(cx.listener(click))
        };

        // Both rows end in a column of the same width, so the fields line up.
        let row = || div().flex().flex_wrap().items_center().gap_2();
        let field = |state| Input::new(state).focus_bordered(false);
        let side = || row().flex_none().w(px(280.));
        let first = row()
            .child(
                div().flex_1().min_w(px(200.)).child(
                    field(&find.query)
                        .suffix(options)
                        .when(invalid, |input| input.border_color(theme.danger)),
                ),
            )
            .child(
                side()
                    .child(mark(toggle, find.replacing))
                    .child(previous.disabled(!found))
                    .child(next.disabled(!found))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .whitespace_nowrap()
                            .when(!found, |this| this.text_color(theme.muted_foreground))
                            .child(status),
                    )
                    .child(close),
            );
        let second = row()
            .child(
                div()
                    .flex_1()
                    .min_w(px(200.))
                    .child(field(&find.replacement)),
            )
            .child(
                side()
                    .child(replace(
                        "replace-one",
                        s.replace_one,
                        |this, _, window, cx| {
                            this.replace_matches(false, window, cx);
                        },
                    ))
                    .child(replace(
                        "replace-all",
                        s.replace_all,
                        |this, _, window, cx| {
                            this.replace_matches(true, window, cx);
                        },
                    )),
            );
        Some(
            div()
                .key_context(actions::FIND)
                .flex()
                .flex_none()
                .flex_col()
                .gap_2()
                .px_3()
                .py_2()
                .bg(theme.popover)
                .border_b_1()
                .border_color(theme.border)
                .on_action(cx.listener(|this, enter: &Enter, _, cx| this.find(!enter.shift, cx)))
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.close_find(cx);
                    this.focus_active(window, cx);
                }))
                .on_action(cx.listener(|this, _: &IndentInline, w, cx| this.switch_field(w, cx)))
                .on_action(cx.listener(|this, _: &OutdentInline, w, cx| this.switch_field(w, cx)))
                .on_action(cx.listener(|this, _: &ToggleExtended, _, cx| {
                    this.set_mode(SearchMode::Extended, cx);
                }))
                .on_action(cx.listener(|this, _: &ToggleRegex, _, cx| {
                    this.set_mode(SearchMode::Regex, cx);
                }))
                .child(first)
                .when(find.replacing, |this| this.child(second)),
        )
    }
}
