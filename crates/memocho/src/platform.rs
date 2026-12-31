//! Platform-specific window choices.

use std::path::PathBuf;

use gpui_kit::{App, WindowBackgroundAppearance};

/// Opacity of the window tint when `--tint` is not given.
///
/// macOS blurs what is behind the window. GNOME 50 offers applications no
/// blur, and plain transparency hurts reading, so Linux defaults to opaque.
pub fn default_tint() -> f32 {
    if cfg!(target_os = "macos") { 0.75 } else { 1.0 }
}

pub fn window_background(tint: f32) -> WindowBackgroundAppearance {
    if tint >= 1.0 {
        WindowBackgroundAppearance::Opaque
    } else {
        // GPUI falls back to plain transparency where there is no blur.
        WindowBackgroundAppearance::Blurred
    }
}

/// The menu goes on the side opposite the window buttons.
#[cfg(target_os = "linux")]
pub fn menu_on_the_left(cx: &App) -> bool {
    use gpui_kit::{WindowButton, WindowButtonLayout};
    let layout = cx
        .button_layout()
        .unwrap_or_else(WindowButtonLayout::linux_default);
    !layout.left.contains(&Some(WindowButton::Close))
}

#[cfg(target_os = "macos")]
pub fn menu_on_the_left(_: &App) -> bool {
    false
}

/// Where the open tabs are kept between launches.
pub fn session_folder(app_id: &str) -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    if cfg!(target_os = "macos") {
        return Some(
            home.join("Library/Application Support")
                .join(app_id)
                .join("session"),
        );
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| home.join(".local/state"));
    Some(state.join("memocho/session"))
}
