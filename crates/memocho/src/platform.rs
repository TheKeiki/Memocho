//! Platform-specific window choices.

use std::path::{Path, PathBuf};

use gpui_kit::{App, WindowBackgroundAppearance};

/// Whether the system can blur what is behind the window.
///
/// It could be asked of the compositor, but GPUI does not tell and no GNOME up
/// to 50 has it.
pub const HAS_BLUR: bool = cfg!(target_os = "macos");

/// Opacity of the window tint when none was chosen.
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
    Some(folder(app_id, "XDG_STATE_HOME", ".local/state")?.join("session"))
}

pub fn recent_file(app_id: &str) -> Option<PathBuf> {
    Some(folder(app_id, "XDG_STATE_HOME", ".local/state")?.join("recent.json"))
}

pub fn settings_file(app_id: &str) -> Option<PathBuf> {
    Some(folder(app_id, "XDG_CONFIG_HOME", ".config")?.join("settings.json"))
}

/// With `~` for the home folder.
pub fn short_path(path: &Path) -> PathBuf {
    std::env::home_dir()
        .and_then(|home| Some(Path::new("~").join(path.strip_prefix(home).ok()?)))
        .unwrap_or_else(|| path.to_owned())
}

fn folder(app_id: &str, variable: &str, default: &str) -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support").join(app_id));
    }
    let base = std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| home.join(default));
    Some(base.join("memocho"))
}

/// The accent color of the desktop, as 0xRRGGBB.
#[cfg(target_os = "linux")]
pub async fn system_accent() -> Option<u32> {
    use ashpd::desktop::settings::Settings;
    let color = Settings::new().await.ok()?.accent_color().await.ok()?;
    let parts = [color.red(), color.green(), color.blue()];
    // Outside this range there is no preference.
    parts.iter().all(|part| (0. ..=1.).contains(part)).then(|| {
        let byte = |part: f64| (part * 255.).round() as u32;
        parts
            .into_iter()
            .fold(0, |color, part| color << 8 | byte(part))
    })
}

#[cfg(target_os = "macos")]
pub async fn system_accent() -> Option<u32> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleAccentColor"])
        .output()
        .ok()?;
    // Without the setting it is "Multicolor", where each app has its own.
    if !output.status.success() {
        return None;
    }
    macos_accent(str::from_utf8(&output.stdout).ok()?)
}

#[cfg(any(target_os = "macos", test))]
fn macos_accent(setting: &str) -> Option<u32> {
    Some(match setting.trim().parse::<i32>().ok()? {
        -1 => 0x8C8C8C,
        0 => 0xFF5257,
        1 => 0xF7821B,
        2 => 0xFFC600,
        3 => 0x62BA46,
        4 => 0x007AFF,
        5 => 0xA550A7,
        6 => 0xF74F9E,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_accent_of_macos() {
        assert_eq!(macos_accent("-1\n"), Some(0x8C8C8C));
        assert_eq!(macos_accent("5\n"), Some(0xA550A7));
        assert_eq!(macos_accent("?"), None);
    }
}
