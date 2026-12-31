//! Platform-specific window choices.

use gpui_kit::WindowBackgroundAppearance;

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
