//! The user's settings while the program runs, and the look that follows them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::{Colorize as _, Theme, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Global, Hsla, Task, Window, black, rgb, transparent_black, white};
use memocho_core::{Accent, Settings};

use crate::strings::{self, fill_in, strings};
use crate::{actions, platform};

/// The middle of the icon's gradient.
pub const ICON_BLUE: u32 = 0x2580CC;
/// Dragging a slider changes the settings many times a second.
const SAVE_DELAY: Duration = Duration::from_millis(300);

pub struct Preferences {
    settings: Settings,
    /// `None` if they are not to be kept.
    path: Option<PathBuf>,
    /// From the command line; it wins over the settings.
    tint: Option<f32>,
    system_accent: Option<u32>,
    saving: Option<Task<()>>,
    /// What to tell the user as soon as there is a window.
    notice: Option<String>,
}

impl Global for Preferences {}

/// Reads the settings. Everything else needs this first.
pub fn install(path: Option<PathBuf>, tint: Option<f32>, cx: &mut App) {
    let mut preferences = Preferences {
        settings: Settings::default(),
        path: None,
        tint,
        system_accent: None,
        saving: None,
        notice: None,
    };
    if let Some(path) = path {
        match Settings::load(&path) {
            Ok((settings, damaged)) => {
                preferences.settings = settings;
                preferences.path = Some(path);
                strings::set_language(preferences.settings.language);
                preferences.notice =
                    damaged.map(|aside| fill_in(strings().settings_damaged, aside.display()));
            }
            // Saving could replace settings that are fine.
            Err(error) => {
                eprintln!("memocho: {}: {error}", path.display());
                preferences.notice = Some(strings().settings_unreadable.into());
            }
        }
    }
    cx.set_global(preferences);
    apply_language(cx);
    cx.on_app_quit(|cx| {
        if cx.global_mut::<Preferences>().saving.take().is_some() {
            save(cx);
        }
        async {}
    })
    .detach();
    refresh_accent(cx);
}

pub fn settings(cx: &App) -> &Settings {
    &cx.global::<Preferences>().settings
}

/// Everything that shows the settings follows, and they are saved.
pub fn change(cx: &mut App, edit: impl FnOnce(&mut Settings)) {
    let mut changed = settings(cx).clone();
    edit(&mut changed);
    if changed == *settings(cx) {
        return;
    }
    let language = changed.language != settings(cx).language;
    let saving = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        cx.update(|cx| {
            save(cx);
            cx.global_mut::<Preferences>().saving = None;
        });
    });
    let preferences = cx.global_mut::<Preferences>();
    preferences.settings = changed;
    preferences.saving = Some(saving);
    if language {
        strings::set_language(preferences.settings.language);
        apply_language(cx);
    }
    apply_everywhere(cx);
}

fn save(cx: &mut App) {
    let preferences = cx.global::<Preferences>();
    let Some(path) = &preferences.path else {
        return;
    };
    if let Err(error) = preferences.settings.save(path) {
        eprintln!("memocho: {}: {error}", path.display());
        for window in cx.windows() {
            window
                .update(cx, |_, window, cx| {
                    window.push_notification(strings().settings_not_saved, cx);
                })
                .ok();
        }
    }
}

/// Tells what went wrong when the settings were read, once.
pub fn show_notice(window: &mut Window, cx: &mut App) {
    if let Some(notice) = cx.global_mut::<Preferences>().notice.take() {
        window.push_notification(notice, cx);
    }
}

fn apply_language(cx: &mut App) {
    gpui_kit::component::set_locale(strings().language);
    actions::set_menu_bar(cx);
}

/// Asks the desktop for its accent color, which may have changed.
pub fn refresh_accent(cx: &mut App) {
    let accent = cx.background_spawn(platform::system_accent());
    cx.spawn(async move |cx| {
        let accent = accent.await;
        cx.update(|cx| {
            if cx.global::<Preferences>().system_accent != accent {
                cx.global_mut::<Preferences>().system_accent = accent;
                apply_everywhere(cx);
            }
        });
    })
    .detach();
}

/// 0xRRGGBB.
pub fn accent(cx: &App) -> u32 {
    let preferences = cx.global::<Preferences>();
    match preferences.settings.accent {
        Accent::Color(color) => color,
        Accent::System => preferences.system_accent.unwrap_or(ICON_BLUE),
    }
}

/// Opacity of the window.
pub fn tint(cx: &App) -> f32 {
    let preferences = cx.global::<Preferences>();
    let chosen = preferences.settings.opacity;
    let chosen = chosen.filter(|_| platform::HAS_BLUR);
    let tint = preferences.tint.or(chosen);
    tint.unwrap_or_else(platform::default_tint)
}

/// The editor's font, if it is still installed: GPUI panics without it.
fn font(cx: &App) -> Option<String> {
    let font = settings(cx).font.clone()?;
    cx.text_system()
        .all_font_names()
        .contains(&font)
        .then_some(font)
}

fn apply_everywhere(cx: &mut App) {
    // The window whose event brought us here cannot be updated until later.
    cx.defer(|cx| {
        for window in cx.windows() {
            window.update(cx, |_, window, cx| apply(window, cx)).ok();
        }
    });
}

/// Leaves a single tinted surface, with the accent color on it.
///
/// GPUI Kit's window root always paints the theme background, so the tint has
/// to live there; every surface above it must be see-through.
pub fn apply(window: &mut Window, cx: &mut App) {
    use gpui_kit::component::ThemeMode;
    let mode = match settings(cx).theme {
        memocho_core::Theme::System => window.appearance().into(),
        memocho_core::Theme::Light => ThemeMode::Light,
        memocho_core::Theme::Dark => ThemeMode::Dark,
    };
    let (tint, font) = (tint(cx), font(cx));
    let accent: Hsla = rgb(accent(cx)).into();
    window.set_background_appearance(platform::window_background(tint));
    Theme::change(mode, Some(window), cx);
    Theme::update(cx, |theme| {
        theme.highlight_theme = Arc::new(plain(&theme.highlight_theme));
        theme.background = theme.background.opacity(tint);
        theme.title_bar = transparent_black();
        theme.tab_bar = transparent_black();
        theme.tab_active = theme.foreground.opacity(0.08);
        theme.sidebar = transparent_black();
        theme.primary = accent;
        theme.primary_hover = accent.lighten(0.08);
        theme.primary_active = accent.darken(0.08);
        theme.primary_foreground = readable_on(accent);
        theme.slider_bar = accent;
        theme.slider_thumb = white();
        theme.switch_thumb = white();
        theme.ring = accent;
        theme.selection = accent.opacity(0.3);
        if let Some(font) = font {
            theme.mono_font_family = font.into();
        }
    });
}

/// The gutter must let the tint through, and the current line is ours to
/// paint: the kit only does it next to line numbers and short of the edge.
fn plain(theme: &HighlightTheme) -> HighlightTheme {
    let mut theme = theme.clone();
    theme.style.editor_gutter_background = Some(transparent_black());
    theme.style.editor_active_line = None;
    theme
}

/// White, unless black is much easier to read.
fn readable_on(color: Hsla) -> Hsla {
    let color = color.to_rgb();
    let linear = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let light = 0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b);
    // Contrast of at least 3 with white, as WCAG asks of large text and icons.
    if light < 0.3 { white() } else { black() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_on_the_accent_can_be_read() {
        let on = |color| readable_on(rgb(color).into());
        assert_eq!(on(ICON_BLUE), white());
        assert_eq!(on(0x9141AC), white());
        assert_eq!(on(0xFFC600), black());
    }
}
