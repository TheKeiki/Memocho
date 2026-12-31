//! Platform-specific window choices.

use gpui_kit::WindowBackgroundAppearance;

/// macOS always blurs what is behind the window. GNOME 50 cannot, and asking
/// for it there would leave plain transparency, so Linux stays opaque.
pub fn window_background() -> WindowBackgroundAppearance {
    if cfg!(target_os = "macos") {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// Opacity of the surfaces painted over the window background.
pub fn surface_opacity() -> f32 {
    if cfg!(target_os = "macos") { 0.75 } else { 1.0 }
}
