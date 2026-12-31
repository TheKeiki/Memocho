//! One open document: its editor and what is known about its file.

use std::path::{Path, PathBuf};

use futures::future::Shared;
use gpui_kit::component::Rope;
use gpui_kit::component::input::{EditorState, TabSize};
use gpui_kit::{App, Context, Entity, EntityId, SharedString, Subscription, Task, Window};
use memocho_core::Format;

use crate::strings::strings;

const MIN_ZOOM: u32 = 10;
const MAX_ZOOM: u32 = 500;

pub struct Document {
    pub editor: Entity<EditorState>,
    pub path: Option<PathBuf>,
    pub format: Format,
    /// The text as it is on disk. Cloning a rope shares its contents.
    pub saved: Rope,
    pub dirty: bool,
    pub wrap: bool,
    pub zoom: u32,
    /// The latest save, so that the next one waits for it.
    pub saving: Option<Shared<Task<bool>>>,
    pub _changes: Subscription,
}

impl Document {
    pub fn id(&self) -> EntityId {
        self.editor.entity_id()
    }

    pub fn name(&self) -> SharedString {
        match self.path.as_deref().and_then(Path::file_name) {
            Some(name) => name.to_string_lossy().into_owned().into(),
            None => strings().untitled.into(),
        }
    }

    pub fn refresh_dirty(&mut self, cx: &App) {
        self.dirty = *self.editor.read(cx).text() != self.saved;
    }

    /// Whether opening a file may take this document's place.
    pub fn is_blank(&self, cx: &App) -> bool {
        self.path.is_none() && !self.dirty && self.editor.read(cx).text().len() == 0
    }

    pub fn zoom_by(&mut self, steps: i32) {
        let zoom = self.zoom.saturating_add_signed(steps * 10);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

/// A plain-text editor: none of GPUI Kit's helpers for code.
pub fn new_editor(text: String, window: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
    let mut editor = EditorState::new(window, cx)
        .default_value(text)
        .tab_size(TabSize {
            tab_size: 4,
            hard_tabs: true,
        })
        .auto_close(false)
        .indent_guides(false)
        .folding(false)
        // The gutter needs an opaque fill to hide text scrolled under it, which
        // would show as a band over the tint.
        .line_number(false);
    editor.set_soft_wrap(false, window, cx);
    editor
}
