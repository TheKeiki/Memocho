//! One open document: its editor and what is known about its file.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use futures::future::Shared;
use gpui_kit::base::input::{GutterColumn, GutterDecorationCollection};
use gpui_kit::component::Rope;
use gpui_kit::component::input::{EditorState, TabSize};
use gpui_kit::{App, Context, Entity, EntityId, SharedString, Subscription, Task, Window, px};
use memocho_core::{Format, Indent, OnDisk, Settings, Stamp, Tab};

use crate::preferences;
use crate::strings::strings;

const MIN_ZOOM: u32 = 10;
const MAX_ZOOM: u32 = 500;

pub struct Document {
    pub editor: Entity<EditorState>,
    pub path: Option<PathBuf>,
    pub format: Format,
    pub saved_format: Format,
    /// The file that `saved` came from. `None` if there was none.
    pub stamp: Option<Stamp>,
    pub on_disk: OnDisk,
    /// Name the current text and the saved one; equal keys mean equal texts.
    pub text_key: u64,
    pub saved_key: u64,
    /// The text as it is on disk. Cloning a rope shares its contents.
    pub saved: Rope,
    pub dirty: bool,
    pub wrap: bool,
    pub zoom: u32,
    /// Empty: it only makes room between the line numbers and the text.
    pub gap: Option<GutterDecorationCollection>,
    /// The latest save, so that the next one waits for it.
    pub saving: Option<Shared<Task<bool>>>,
    /// The Markdown on show beside the editor.
    pub preview: Option<Preview>,
    /// Our own program is changing the file right now.
    pub writing: bool,
    pub _changes: [Subscription; 2],
}

/// Text for the preview, a little behind the editor's.
pub struct Preview {
    pub text: SharedString,
    pub key: u64,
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

    pub fn show_line_numbers(&mut self, show: bool, window: &mut Window, cx: &mut App) {
        if let Some(gap) = self.gap.take_if(|_| !show) {
            gap.dispose(cx);
        }
        let gap = &mut self.gap;
        self.editor.update(cx, |editor, cx| {
            editor.set_line_number(show, window, cx);
            if show && gap.is_none() {
                *gap = Some(editor.create_gutter_decorations_collection(Vec::new(), cx));
            }
        });
    }

    pub fn is_markdown(&self) -> bool {
        let extension = self.path.as_deref().and_then(Path::extension);
        extension.is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
    }

    pub fn refresh_dirty(&mut self, cx: &App) {
        // The format of a document without a file is only a choice for later.
        let reformatted = self.path.is_some() && self.format != self.saved_format;
        self.dirty = reformatted || *self.editor.read(cx).text() != self.saved;
    }

    /// The text on disk is now this one.
    pub fn set_saved(&mut self, text: Rope, key: u64, format: Format, stamp: Stamp, cx: &App) {
        self.saved = text;
        self.saved_key = key;
        self.saved_format = format;
        self.stamp = Some(stamp);
        self.on_disk = OnDisk::Same(self.stamp);
        self.refresh_dirty(cx);
    }

    /// Everything needed to bring the tab back in another launch.
    pub fn to_tab(&self, cx: &App) -> Tab<(u64, Rope)> {
        let editor = self.editor.read(cx);
        let selection = editor.selected_range();
        Tab {
            path: self.path.clone(),
            format: self.format,
            saved_format: self.saved_format,
            stamp: self.stamp,
            selection: (selection.start, selection.end),
            scroll: (editor.scroll_offset().x.into(), editor.scroll_y_f64()),
            wrap: self.wrap,
            zoom: self.zoom,
            texts: self.dirty.then(|| {
                let current = (self.text_key, editor.text().clone());
                ((self.saved_key, self.saved.clone()), current)
            }),
        }
    }

    /// Whether opening a file may take this document's place.
    pub fn is_blank(&self, cx: &App) -> bool {
        self.path.is_none() && !self.dirty && self.editor.read(cx).text().len() == 0
    }

    pub fn zoom_by(&mut self, steps: i32) {
        self.set_zoom(self.zoom.saturating_add_signed(steps * 10));
    }

    pub fn set_zoom(&mut self, zoom: u32) {
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

pub fn next_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A plain-text editor: none of GPUI Kit's helpers for code.
pub fn new_editor(text: String, window: &mut Window, cx: &mut Context<EditorState>) -> EditorState {
    let settings = preferences::settings(cx).clone();
    let mut editor = EditorState::new(window, cx)
        .default_value(text)
        .tab_size(tab_size(&settings))
        .auto_close(false)
        .indent_guides(false)
        .folding(false)
        // Find has its own bar.
        .searchable(false)
        .line_number(false)
        .gutter_decorations_width(px(4.))
        .gutter_order([GutterColumn::Decorations, GutterColumn::LineNumbers]);
    editor.set_soft_wrap(settings.word_wrap, window, cx);
    editor
}

pub fn tab_size(settings: &Settings) -> TabSize {
    match settings.indent {
        Indent::Tab => TabSize {
            tab_size: 4,
            hard_tabs: true,
        },
        Indent::Spaces(count) => TabSize {
            tab_size: count.into(),
            hard_tabs: false,
        },
    }
}
