//! The settings, in the place of the text.

use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::group_box::GroupBoxVariant;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::setting::{
    NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, SettingsState,
};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Selectable as _, setting};
use gpui_kit::{Anchor, App, Axis, Entity, FocusHandle, Hsla, Subscription, rgb};
use memocho_core::{
    Accent, Indent, Language, LineEnding, NewEncoding, SearchEngine, Theme, is_search_template,
};

use super::*;
use crate::document::tab_size;
use crate::preferences::{ICON_BLUE, change, settings};

/// Named by `Strings::colors`, in this order.
const COLORS: [u32; 8] = [
    ICON_BLUE, 0x2190A4, 0x3A944A, 0xC88800, 0xED5B00, 0xE62D42, 0xD56199, 0x9141AC,
];

type Fonts = SelectState<SearchableVec<SharedString>>;

pub(super) struct Screen {
    state: Entity<SettingsState>,
    fonts: Entity<Fonts>,
    color: Entity<ColorPickerState>,
    opacity: Entity<SliderState>,
    focus: FocusHandle,
    _events: [Subscription; 3],
}

impl Screen {
    fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let mut names = cx.text_system().all_font_names();
        // Those with a dot are the system's own, and `@` is for vertical text.
        names.retain(|name| !name.starts_with(['.', '@']));
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        let default = SharedString::from(strings().font_default);
        let names: Vec<_> = [default.clone()]
            .into_iter()
            .chain(names.into_iter().map(SharedString::from))
            .collect();
        let fonts = cx.new(|cx| {
            SelectState::new(SearchableVec::new(names), None, window, cx).searchable(true)
        });
        let color = cx.new(|cx| ColorPickerState::new(window, cx));
        let opacity = cx.new(|_| SliderState::new().min(30.).max(100.).step(5.));
        let events = [
            cx.subscribe(&fonts, move |_, _, event: &SelectEvent<_>, cx| {
                let SelectEvent::Confirm(name) = event;
                let name = name.clone().filter(|name| *name != default);
                change(cx, |s| s.font = name.map(|name| name.to_string()));
            }),
            cx.subscribe(&color, |_, _, event, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    let color = u32::from(color.to_rgb()) >> 8;
                    change(cx, |s| s.accent = Accent::Color(color));
                }
            }),
            cx.subscribe(&opacity, |_, _, event, cx| {
                if let SliderEvent::Change(value) = event {
                    let opacity = value.end() / 100.;
                    change(cx, |s| s.opacity = Some(opacity));
                }
            }),
        ];
        let screen = Self {
            state: cx.new(|cx| SettingsState::new(window, cx)),
            fonts,
            color,
            opacity,
            focus: cx.focus_handle(),
            _events: events,
        };
        screen.sync(window, cx);
        screen
    }

    #[cfg(test)]
    pub(super) fn state(&self) -> Entity<SettingsState> {
        self.state.clone()
    }

    /// Shows the current settings in the controls that keep their own value.
    fn sync(&self, window: &mut Window, cx: &mut App) {
        let font = settings(cx).font.clone();
        let font = font.map_or(strings().font_default.into(), SharedString::from);
        let accent: Hsla = rgb(preferences::accent(cx)).into();
        let tint = (preferences::tint(cx) * 100.).round();
        self.fonts.update(cx, |fonts, cx| {
            if fonts.selected_value() != Some(&font) {
                fonts.set_selected_value(&font, window, cx);
            }
        });
        self.color.update(cx, |color, cx| {
            if color.value() != Some(accent) {
                color.set_value(accent, window, cx);
            }
        });
        self.opacity.update(cx, |opacity, cx| {
            if opacity.value().end() != tint {
                opacity.set_value(tint, window, cx);
            }
        });
    }
}

impl Workspace {
    pub(super) fn on_toggle_settings(
        &mut self,
        _: &ToggleSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_some() {
            self.close_settings(window, cx);
            return;
        }
        self.go_to_line = None;
        self.compare = None;
        let screen = Screen::new(window, cx);
        screen.focus.focus(window, cx);
        self.settings = Some(screen);
        cx.notify();
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Brings the open documents up to date with the settings.
    pub(super) fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let new = settings(cx).clone();
        let old = std::mem::replace(&mut self.applied, new.clone());
        for document in &mut self.documents {
            // A choice made for one document lasts until the setting changes.
            if old.word_wrap != new.word_wrap {
                document.wrap = new.word_wrap;
            }
            let wrap = document.wrap;
            document.editor.update(cx, |editor, cx| {
                editor.set_soft_wrap(wrap, window, cx);
                editor.set_tab_size(tab_size(&new), cx);
            });
            document.show_line_numbers(new.line_numbers, window, cx);
            if old.format() != new.format() && document.is_blank(cx) {
                document.format = new.format();
                document.saved_format = new.format();
            }
        }
        if old.recovery != new.recovery {
            self.session_saved = None;
            if !new.recovery {
                self.forget_session(cx);
            }
        }
        if let Some(screen) = &self.settings {
            if old.language == new.language {
                screen.sync(window, cx);
            } else {
                // Some controls keep the words they were made with.
                let page = screen.state.read(cx).selected_index();
                let screen = Screen::new(window, cx);
                screen
                    .state
                    .update(cx, |state, cx| state.set_selected_index(page, cx));
                screen.focus.focus(window, cx);
                self.settings = Some(screen);
            }
        }
        cx.notify();
    }

    pub(super) fn render_settings(&self, screen: &Screen, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .track_focus(&screen.focus)
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_settings(window, cx);
                    }
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(px(32.))
                    .pl_3()
                    .pr_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(strings().settings)
                    .child(
                        Button::new("close-settings")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip(strings().close)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_settings(window, cx);
                            })),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    setting::Settings::new("settings")
                        .state(&screen.state)
                        .searchable(false)
                        .sidebar_width(px(180.))
                        .sidebar_size_range(px(140.)..px(260.))
                        .with_group_variant(GroupBoxVariant::Outline)
                        .pages([
                            appearance(screen),
                            editor(screen),
                            files(),
                            general(settings(cx)),
                        ]),
                ),
            )
            .into_any_element()
    }
}

fn appearance(screen: &Screen) -> SettingPage {
    let s = strings();
    let color = screen.color.clone();
    let slider = screen.opacity.clone();
    let opacity = SettingField::<SharedString>::render(move |_, _, cx| {
        let value = (preferences::tint(cx) * 100.).round();
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .w(px(160.))
                    .child(Slider::new(&slider).disabled(!platform::HAS_BLUR)),
            )
            .child(
                div()
                    .w(px(48.))
                    .flex_none()
                    .text_sm()
                    .text_right()
                    .whitespace_nowrap()
                    .child(format!("{value} %")),
            )
    })
    .on_reset(
        |cx| settings(cx).opacity.is_some(),
        |_, cx| change(cx, |s| s.opacity = None),
    );
    SettingPage::new(s.appearance)
        .icon(IconName::Palette)
        .group(
            SettingGroup::new().items([
                SettingItem::new(
                    s.theme,
                    choice(
                        [
                            (Theme::System, s.theme_system.into()),
                            (Theme::Light, s.theme_light.into()),
                            (Theme::Dark, s.theme_dark.into()),
                        ],
                        |s| s.theme,
                        |s, theme| s.theme = theme,
                    ),
                ),
                SettingItem::new(
                    s.accent,
                    SettingField::<SharedString>::render(move |_, _, cx| {
                        render_accents(&color, cx)
                    })
                    .on_reset(
                        |cx| settings(cx).accent != Accent::System,
                        |_, cx| change(cx, |s| s.accent = Accent::System),
                    ),
                )
                .description(s.accent_detail)
                .layout(Axis::Vertical),
                SettingItem::new(s.opacity, opacity).description(if platform::HAS_BLUR {
                    s.opacity_detail
                } else {
                    s.opacity_missing
                }),
                SettingItem::new(
                    s.language_label,
                    choice(
                        [
                            (Language::System, s.language_system.into()),
                            (Language::Spanish, "Español".into()),
                            (Language::English, "English".into()),
                        ],
                        |s| s.language,
                        |s, language| s.language = language,
                    ),
                ),
            ]),
        )
}

fn render_accents(picker: &Entity<ColorPickerState>, cx: &App) -> impl IntoElement + use<> {
    let s = strings();
    let current = settings(cx).accent;
    let custom = matches!(current, Accent::Color(color) if !COLORS.contains(&color));
    let ring = cx.theme().foreground;
    let swatches = COLORS.into_iter().zip(s.colors).map(|(color, name)| {
        // The ring stays apart from the color, and its place is always there.
        div()
            .id(name)
            .size(px(26.))
            .p(px(2.))
            .border_2()
            .rounded_full()
            .border_color(if current == Accent::Color(color) {
                ring
            } else {
                transparent_black()
            })
            .cursor_pointer()
            .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
            .on_click(move |_, _, cx| change(cx, |s| s.accent = Accent::Color(color)))
            .child(div().size_full().rounded_full().bg(rgb(color)))
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            Button::new("system-accent")
                .small()
                .outline()
                .selected(current == Accent::System)
                .label(s.accent_system)
                .on_click(|_, _, cx| change(cx, |s| s.accent = Accent::System)),
        )
        .children(swatches)
        .child(
            ColorPicker::new(picker)
                .small()
                .when(!custom, |picker| picker.icon(IconName::Plus))
                .anchor(Anchor::TopRight)
                .accessibility_label(s.accent_custom)
                .featured_colors(COLORS.map(|color| rgb(color).into()).to_vec()),
        )
}

fn editor(screen: &Screen) -> SettingPage {
    let s = strings();
    let fonts = screen.fonts.clone();
    let font = SettingField::<SharedString>::render(move |_, _, _| {
        div()
            .w(px(220.))
            .child(Select::new(&fonts).search_placeholder(strings().font_search))
    })
    .on_reset(
        |cx| settings(cx).font.is_some(),
        |_, cx| change(cx, |s| s.font = None),
    );
    let size = NumberFieldOptions {
        min: 6.,
        max: 72.,
        step: 1.,
    };
    let indents = [
        Indent::Tab,
        Indent::Spaces(2),
        Indent::Spaces(4),
        Indent::Spaces(8),
    ];
    let indents = indents.map(|indent| match indent {
        Indent::Tab => (indent, s.indent_tab.into()),
        Indent::Spaces(count) => (indent, fill_in(s.indent_spaces, count).into()),
    });
    SettingPage::new(s.editor)
        .icon(IconName::ALargeSmall)
        .groups([
            SettingGroup::new().items([
                SettingItem::new(s.font, font),
                SettingItem::new(
                    s.font_size,
                    SettingField::number_input(
                        size,
                        |cx| settings(cx).font_size.into(),
                        |size, cx| change(cx, |s| s.font_size = size as f32),
                    )
                    .default_value(Settings::default().font_size),
                ),
            ]),
            SettingGroup::new().items([
                SettingItem::new(
                    s.word_wrap,
                    switch(|s| s.word_wrap, |s, on| s.word_wrap = on),
                )
                .description(s.wrap_detail),
                SettingItem::new(
                    s.line_numbers,
                    switch(|s| s.line_numbers, |s, on| s.line_numbers = on),
                ),
                SettingItem::new(
                    s.highlight_line,
                    switch(|s| s.highlight_line, |s, on| s.highlight_line = on),
                ),
                SettingItem::new(
                    s.indent,
                    choice(indents, |s| s.indent, |s, indent| s.indent = indent),
                ),
            ]),
        ])
}

fn files() -> SettingPage {
    let s = strings();
    let encodings = NewEncoding::ALL.map(|encoding| {
        let (name, bom) = encoding.parts();
        (encoding, encodings::name(name, bom).into())
    });
    SettingPage::new(s.files).icon(IconName::File).groups([
        SettingGroup::new().items([
            SettingItem::new(
                s.line_ending,
                choice(
                    [
                        (LineEnding::Lf, s.lf.into()),
                        (LineEnding::CrLf, s.crlf.into()),
                        (LineEnding::Cr, s.cr.into()),
                    ],
                    |s| s.line_ending,
                    |s, line_ending| s.line_ending = line_ending,
                ),
            )
            .description(s.new_files),
            SettingItem::new(
                s.encoding,
                choice(
                    encodings,
                    |s| s.encoding,
                    |s, encoding| s.encoding = encoding,
                ),
            )
            .description(s.new_files),
        ]),
        SettingGroup::new().item(
            SettingItem::new(
                s.recovery_label,
                switch(|s| s.recovery, |s, on| s.recovery = on),
            )
            .description(s.recovery_detail),
        ),
    ])
}

fn general(current: &Settings) -> SettingPage {
    let s = strings();
    let mut search = vec![
        SettingItem::new(
            s.search_engine,
            choice(
                [
                    (SearchEngine::DuckDuckGo, "DuckDuckGo".into()),
                    (SearchEngine::Google, "Google".into()),
                    (SearchEngine::Bing, "Bing".into()),
                    (SearchEngine::Custom, s.search_custom.into()),
                ],
                |s| s.search_engine,
                |s, engine| s.search_engine = engine,
            ),
        )
        .description(s.search_engine_detail),
    ];
    if current.search_engine == SearchEngine::Custom {
        let address = &current.search_url;
        let wrong = !address.is_empty() && !is_search_template(address);
        search.push(
            SettingItem::new(
                s.search_url,
                SettingField::input(
                    |cx| settings(cx).search_url.clone().into(),
                    |address, cx| change(cx, |s| s.search_url = address.to_string()),
                ),
            )
            .description(if wrong {
                s.search_url_invalid
            } else {
                s.search_url_detail
            })
            .layout(Axis::Vertical),
        );
    }
    SettingPage::new(s.general)
        .icon(IconName::Settings2)
        .groups([
            SettingGroup::new().item(SettingItem::new(
                s.status_bar,
                switch(|s| s.status_bar, |s, on| s.status_bar = on),
            )),
            SettingGroup::new().item(
                SettingItem::new(
                    s.always_new_window,
                    switch(|s| s.new_window, |s, on| s.new_window = on),
                )
                .description(s.always_new_window_detail),
            ),
            SettingGroup::new().items(search),
        ])
}

fn switch(get: fn(&Settings) -> bool, set: fn(&mut Settings, bool)) -> SettingField<bool> {
    SettingField::switch(
        move |cx| get(settings(cx)),
        move |on, cx| change(cx, |s| set(s, on)),
    )
    .default_value(get(&Settings::default()))
}

/// A list to choose from. The options go by their position.
fn choice<T: Copy + PartialEq + 'static, const N: usize>(
    options: [(T, SharedString); N],
    get: fn(&Settings) -> T,
    set: fn(&mut Settings, T),
) -> SettingField<SharedString> {
    let values = options.each_ref().map(|(value, _)| *value);
    let key = move |value: T| -> SharedString {
        let position = values.iter().position(|other| *other == value);
        position.map_or(SharedString::default(), |n| n.to_string().into())
    };
    let options = options.into_iter().enumerate();
    SettingField::dropdown(
        options
            .map(|(n, (_, name))| (n.to_string().into(), name))
            .collect(),
        move |cx| key(get(settings(cx))),
        move |chosen, cx| {
            if let Some(value) = chosen.parse().ok().and_then(|n: usize| values.get(n)) {
                change(cx, |s| set(s, *value));
            }
        },
    )
    .default_value(key(get(&Settings::default())))
}
