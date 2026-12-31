//! The window: tabs in the title bar and the active document below.

mod compare;
mod disk;
mod find;
mod preview;
mod session;
mod settings;
mod status_bar;
mod tabs;
mod tools;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, InputEvent};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Rope, RopeExt as _, Sizable as _, TitleBar, WindowExt as _,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncWindowContext, Bounds, ContentMask, Context, EntityId, ExternalPaths,
    Focusable as _, PathPromptOptions, Pixels, PromptButton, PromptLevel, SharedString, Task,
    WeakEntity, Window, canvas, div, fill, point, px, size, transparent_black,
};
use memocho_core::encoding::{Encoding, UTF_8};
use memocho_core::{
    DecodeError, Format, LineRisk, LoadError, OnDisk, SaveError, Session, Settings, Stamp,
    Tab as StoredTab, line_risk,
};

use crate::actions::{self, *};
use crate::document::{Document, new_editor, next_key};
use crate::encodings;
use crate::preferences::{self, Preferences};
use crate::strings::{fill_in, strings};
use crate::watch::Watcher;
use crate::{platform, recent, windows};
use gpui_kit::base::input::{Replace, Search};

pub struct Workspace {
    /// Never empty.
    documents: Vec<Document>,
    active: usize,
    /// Whether the user is being asked about unsaved changes.
    asking: bool,
    title: SharedString,
    watcher: Option<Watcher>,
    find: find::FindBar,
    go_to_line: Option<tools::GoToLineBar>,
    rename: Option<tabs::RenameBar>,
    compare: Option<compare::Compare>,
    settings: Option<settings::Screen>,
    /// The settings that the documents follow by now.
    applied: Settings,
    /// A look at the open files is on its way.
    checking: bool,
    /// Where to keep the open tabs. `None` until the previous ones are back.
    session: Option<Arc<Session>>,
    session_turn: u64,
    /// What the last session saved had, with the keys of its texts.
    session_saved: Option<(usize, Vec<StoredTab<u64>>)>,
    session_failing: bool,
}

/// A document about to get its tab.
#[derive(Default)]
struct Opened {
    path: Option<PathBuf>,
    text: String,
    format: Format,
    stamp: Option<Stamp>,
}

impl Opened {
    /// A new document, as the settings want them.
    fn blank(cx: &App) -> Self {
        Self {
            format: preferences::settings(cx).format(),
            ..Self::default()
        }
    }
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close_window(window, cx))
                .unwrap_or(true)
        });
        let mut workspace = Self {
            documents: Vec::new(),
            active: 0,
            asking: false,
            title: SharedString::default(),
            watcher: None,
            find: find::FindBar::new(window, cx),
            go_to_line: None,
            rename: None,
            compare: None,
            settings: None,
            applied: preferences::settings(cx).clone(),
            checking: false,
            session: None,
            session_turn: 0,
            session_saved: None,
            session_failing: false,
        };
        workspace.add_document(Opened::blank(cx), window, cx);
        cx.observe_global_in::<Preferences>(window, Self::apply_settings)
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                windows::activated(window.window_handle(), cx);
                this.check_disk(window, cx);
                preferences::refresh_accent(cx);
            }
        })
        .detach();
        workspace
    }

    fn active(&self) -> &Document {
        &self.documents[self.active]
    }

    /// Whether the text is on show and not something in its place.
    fn shows_text(&self) -> bool {
        self.compare.is_none() && self.settings.is_none()
    }

    fn text_size(&self, cx: &App) -> Pixels {
        px(preferences::settings(cx).font_size * self.active().zoom as f32 / 100.)
    }

    /// Just one empty document.
    pub fn is_blank(&self, cx: &App) -> bool {
        self.documents.len() == 1 && self.documents[0].is_blank(cx)
    }

    fn index_of(&self, id: EntityId) -> Option<usize> {
        self.documents.iter().position(|d| d.id() == id)
    }

    fn document_mut(&mut self, id: EntityId) -> Option<&mut Document> {
        self.documents.iter_mut().find(|d| d.id() == id)
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.documents.get(self.active);
        if let Some(editor) = previous.map(|document| document.editor.clone()) {
            editor.update(cx, |editor, cx| editor.close_search(cx));
        }
        self.active = index.min(self.documents.len() - 1);
        self.go_to_line = None;
        self.rename = None;
        self.compare = None;
        self.settings = None;
        self.active()
            .editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        if self.find.open {
            self.apply_search(cx);
        }
        cx.notify();
    }

    fn add_document(&mut self, opened: Opened, window: &mut Window, cx: &mut Context<Self>) {
        let Opened {
            path,
            text,
            format,
            stamp,
        } = opened;
        let replaces_blank =
            path.is_some() && self.documents.len() == 1 && self.documents[0].is_blank(cx);
        let editor = cx.new(|cx| new_editor(text, window, cx));
        let changes = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(document) = this.document_mut(editor.entity_id())
            {
                document.text_key = next_key();
                document.refresh_dirty(cx);
                this.refresh_preview(editor.entity_id(), cx);
                cx.notify();
            }
        });
        // The status bar follows the cursor.
        let moves = cx.observe(&editor, |_, _, cx| cx.notify());
        let key = next_key();
        let mut document = Document {
            saved: editor.read(cx).text().clone(),
            editor,
            path,
            format,
            saved_format: format,
            stamp,
            on_disk: OnDisk::Same(stamp),
            text_key: key,
            saved_key: key,
            dirty: false,
            wrap: preferences::settings(cx).word_wrap,
            zoom: 100,
            gap: None,
            saving: None,
            preview: None,
            writing: false,
            _changes: [changes, moves],
        };
        let line_numbers = preferences::settings(cx).line_numbers;
        document.show_line_numbers(line_numbers, window, cx);
        if replaces_blank {
            self.documents.clear();
        }
        self.documents.push(document);
        self.activate(self.documents.len() - 1, window, cx);
        self.update_watcher();
    }

    fn remove(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.documents.remove(index);
        if self.documents.is_empty() {
            self.add_document(Opened::blank(cx), window, cx);
        } else {
            let active = self.active - usize::from(self.active > index);
            self.activate(active, window, cx);
        }
        self.update_watcher();
    }

    fn reorder(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let active = self.active().id();
        let document = self.documents.remove(from);
        self.documents.insert(to, document);
        self.active = self.index_of(active).unwrap_or(0);
        cx.notify();
    }

    // Opening

    /// Opens every path in order; a missing one becomes a new document with that name.
    pub fn open_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            for path in paths {
                open_path(&this, path, cx).await.ok();
            }
        })
    }

    /// Shows the tab that already has this file, if any.
    pub fn activate_open(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.index_of_path(path) else {
            return false;
        };
        self.activate(index, window, cx);
        let message = fill_in(strings().already_open, self.active().name());
        window.push_notification(message, cx);
        true
    }

    pub fn index_of_path(&self, path: &Path) -> Option<usize> {
        let path = memocho_core::resolve(path).ok()?;
        self.documents.iter().position(|document| {
            document
                .path
                .as_deref()
                .and_then(|other| memocho_core::resolve(other).ok())
                .is_some_and(|other| other == path)
        })
    }

    // Saving

    /// Resolves to whether the document ended up on disk.
    fn save(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let format = self.document_mut(id).map(|document| document.format);
        match format {
            Some(format) => self.save_in(id, format, window, cx),
            None => Task::ready(false),
        }
    }

    fn save_in(
        &mut self,
        id: EntityId,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        match self.document_mut(id).map(|document| document.path.clone()) {
            Some(Some(path)) => self.write(id, path, format, window, cx),
            Some(None) => self.save_as(id, format, window, cx),
            None => Task::ready(false),
        }
    }

    fn save_as(
        &mut self,
        id: EntityId,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(document) = self.document_mut(id) else {
            return Task::ready(false);
        };
        let folder = document
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_owned)
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| "/".into());
        let choice = cx.prompt_for_new_path(&folder, Some(&document.name()));
        cx.spawn_in(window, async move |this, cx| {
            let path = match choice.await {
                Ok(Ok(Some(path))) => path,
                Ok(Err(error)) => {
                    let detail = format!("{error:#}");
                    show_error(cx, strings().cannot_save, Path::new(""), &detail).await;
                    return false;
                }
                _ => return false,
            };
            let taken = this.update_in(cx, |this, window, cx| {
                this.index_of_path(&path)
                    .is_some_and(|index| this.documents[index].id() != id)
                    || windows::with_file(&path, Some(window.window_handle()), cx).is_some()
            });
            if taken.unwrap_or(true) {
                let s = strings();
                show_error(cx, s.cannot_save, &path, s.already_open_elsewhere).await;
                return false;
            }
            match this.update_in(cx, |this, window, cx| {
                this.write(id, path, format, window, cx)
            }) {
                Ok(write) => write.await,
                Err(_) => false,
            }
        })
    }

    fn write(
        &mut self,
        id: EntityId,
        path: PathBuf,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(document) = self.document_mut(id) else {
            return Task::ready(false);
        };
        let previous = document.saving.take();
        let saving = cx
            .spawn_in(window, async move |this, cx| {
                // Two saves at once could leave the older text on disk.
                if let Some(previous) = previous {
                    previous.await;
                }
                let saved = write_document(&this, id, path, format, cx).await;
                this.update(cx, |this, cx| {
                    if let Some(document) = this.document_mut(id) {
                        document.writing = false;
                    }
                    this.update_watcher();
                    cx.notify();
                })
                .ok();
                saved.unwrap_or(false)
            })
            .shared();
        document.saving = Some(saving.clone());
        cx.background_spawn(saving)
    }

    fn save_many(
        &mut self,
        ids: Vec<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        cx.spawn_in(window, async move |this, cx| {
            for id in ids {
                let save = this.update_in(cx, |this, window, cx| {
                    // A document without a file is about to ask for a name.
                    if let Some(index) = this.index_of(id)
                        && this.documents[index].path.is_none()
                    {
                        this.activate(index, window, cx);
                    }
                    this.save(id, window, cx)
                });
                let saved = match save {
                    Ok(save) => save.await,
                    Err(_) => false,
                };
                if !saved {
                    return false;
                }
            }
            true
        })
    }

    fn dirty_ids(&self) -> Vec<EntityId> {
        let dirty = self.documents.iter().filter(|d| d.dirty);
        dirty.map(Document::id).collect()
    }

    // Closing

    fn close(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        if !self.documents[index].dirty {
            // Closing an empty document would only make another one.
            if self.documents.len() > 1 || !self.documents[0].is_blank(cx) {
                self.remove(id, window, cx);
            }
            return;
        }
        self.activate(index, window, cx);
        self.ask_then(vec![id], window, cx, move |this, window, cx| {
            this.remove(id, window, cx);
        });
    }

    /// Asks once about all the ones with changes.
    fn close_tabs(&mut self, ids: Vec<EntityId>, window: &mut Window, cx: &mut Context<Self>) {
        if let [only] = ids[..] {
            self.close(only, window, cx);
            return;
        }
        let mut dirty = self.dirty_ids();
        dirty.retain(|id| ids.contains(id));
        let close = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let active = this.active().id();
            for id in ids {
                this.remove(id, window, cx);
            }
            if let Some(index) = this.index_of(active) {
                this.activate(index, window, cx);
            }
        };
        if dirty.is_empty() {
            close(self, window, cx);
        } else {
            if let [only] = dirty[..] {
                let index = self.index_of(only).unwrap_or(0);
                self.activate(index, window, cx);
            }
            self.ask_then(dirty, window, cx, close);
        }
    }

    fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // If everything will be back next time, there is nothing to ask.
        let comes_back = windows::comes_back(window.window_handle(), cx);
        if comes_back && self.save_session_now(cx) {
            return true;
        }
        let dirty = self.dirty_ids();
        match dirty[..] {
            [] => {
                if !comes_back {
                    self.drop_session();
                }
                return true;
            }
            [only] => {
                let index = self.index_of(only).unwrap_or(0);
                self.activate(index, window, cx);
            }
            _ => {}
        }
        window.activate_window();
        self.ask_then(dirty, window, cx, move |this, window, _| {
            if !comes_back {
                this.drop_session();
            }
            window.remove_window();
        });
        false
    }

    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close_window(window, cx) {
            window.remove_window();
        }
    }

    /// Asks what to do with these unsaved documents and runs `proceed` unless
    /// the user cancels or something could not be saved.
    fn ask_then(
        &mut self,
        dirty: Vec<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
        proceed: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.asking {
            return;
        }
        self.asking = true;
        let s = strings();
        let (message, detail, save, discard) = if dirty.len() == 1 {
            let message = fill_in(s.ask_save, self.active().name());
            (message, s.ask_save_detail.into(), s.save, s.dont_save)
        } else {
            let names: Vec<_> = self
                .documents
                .iter()
                .filter(|d| dirty.contains(&d.id()))
                .map(|d| d.name().to_string())
                .collect();
            let message = fill_in(s.ask_save_many, dirty.len());
            (message, names.join("\n"), s.save_all, s.discard)
        };
        let answers = [
            PromptButton::ok(save),
            PromptButton::new(discard),
            PromptButton::cancel(s.cancel),
        ];
        let answer = window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let go_on = match answer.await {
                Ok(0) => {
                    let save =
                        this.update_in(cx, |this, window, cx| this.save_many(dirty, window, cx));
                    match save {
                        Ok(save) => save.await,
                        Err(_) => false,
                    }
                }
                Ok(1) => true,
                _ => false,
            };
            this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if go_on {
                    proceed(this, window, cx);
                } else {
                    windows::keep_running(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // Commands

    fn on_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.add_document(Opened::blank(cx), window, cx);
    }

    fn on_open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        let choice = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| match choice.await {
            Ok(Ok(Some(paths))) => {
                for path in paths {
                    open_path(&this, path, cx).await.ok();
                }
            }
            Ok(Err(error)) => {
                let detail = format!("{error:#}");
                show_error(cx, strings().cannot_open, Path::new(""), &detail).await;
            }
            _ => {}
        })
        .detach();
    }

    fn on_open_recent(
        &mut self,
        OpenRecent(path): &OpenRecent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let looked = path.clone();
            // Opening a missing file would make a new one with that name.
            let exists = cx.background_spawn(async move { looked.try_exists() });
            if matches!(exists.await, Ok(false)) {
                return cx.update(|window, cx| {
                    recent::remove(&path, cx);
                    let message = fill_in(strings().recent_missing, file_name(&path));
                    window.push_notification(message, cx);
                });
            }
            open_path(&this, path, cx).await
        })
        .detach();
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(self.active().id(), window, cx).detach();
    }

    fn on_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        let document = self.active();
        self.save_as(document.id(), document.format, window, cx)
            .detach();
    }

    fn on_save_all(&mut self, _: &SaveAll, window: &mut Window, cx: &mut Context<Self>) {
        self.save_many(self.dirty_ids(), window, cx).detach();
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.close(self.active().id(), window, cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.activate((self.active + 1) % self.documents.len(), window, cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.documents.len();
        self.activate((self.active + count - 1) % count, window, cx);
    }

    fn on_go_to_tab(&mut self, tab: &GoToTab, window: &mut Window, cx: &mut Context<Self>) {
        if tab.0 < self.documents.len() {
            self.activate(tab.0, window, cx);
        }
    }

    fn on_toggle_wrap(&mut self, _: &ToggleWrap, window: &mut Window, cx: &mut Context<Self>) {
        let document = &mut self.documents[self.active];
        document.wrap = !document.wrap;
        let wrap = document.wrap;
        document
            .editor
            .update(cx, |editor, cx| editor.set_soft_wrap(wrap, window, cx));
        cx.notify();
    }

    fn zoom(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.documents[self.active].zoom_by(steps);
        cx.notify();
    }

    fn on_zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.documents[self.active].zoom = 100;
        cx.notify();
    }

    // Drawing

    fn update_title(&mut self, window: &mut Window) {
        let document = &self.documents[self.active];
        let title: SharedString = format!("{} — Memocho", document.name()).into();
        window.set_window_edited(self.documents.iter().any(|d| d.dirty));
        if self.title != title {
            window.set_window_title(&title);
            window.set_document_path(document.path.as_deref());
            self.title = title;
        }
    }

    /// A band across the window, under the editor and its line numbers.
    fn render_current_line(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if !preferences::settings(cx).highlight_line {
            return None;
        }
        let editor = self.active().editor.clone();
        let color = cx.theme().foreground.opacity(0.06);
        // Painting comes after all the layout, so the editor already knows
        // where its lines are in this frame.
        let paint = move |area: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut App| {
            let editor = editor.read(cx);
            let row = editor.text().offset_to_point(editor.cursor()).row;
            if let Some(row) = editor.row_bounds(row) {
                let band = Bounds::new(
                    point(area.origin.x, row.origin.y),
                    size(area.size.width, row.size.height),
                );
                window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                    window.paint_quad(fill(band, color));
                });
            }
        };
        Some(canvas(|_, _, _| {}, paint).absolute().size_full())
    }

    fn render_menu(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let document = self.active();
        let state = actions::MenuState {
            wrap: document.wrap,
            changed: document.dirty,
            selected: !document.editor.read(cx).selected_range().is_empty(),
            full_screen: window.is_fullscreen(),
            preview: document.is_markdown().then_some(document.preview.is_some()),
        };
        let focus = self.active().editor.read(cx).focus_handle(cx);
        Button::new("menu")
            .ghost()
            .small()
            .icon(IconName::Menu)
            .tooltip(strings().menu)
            .dropdown_menu(move |menu, window, cx| {
                actions::hamburger(menu.action_context(focus.clone()), state, window, cx)
            })
    }

    fn render_tab(&self, index: usize, cx: &mut Context<Self>) -> Tab {
        let document = &self.documents[index];
        let id = document.id();
        let dirty = document.dirty;
        let close = Button::new(("close", index))
            .ghost()
            .xsmall()
            .icon(IconName::Close)
            .tooltip(strings().close_tab)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close(id, window, cx);
            }));
        // Unsaved changes show a dot that turns into the close button under the pointer.
        let suffix = div()
            .group("close")
            .relative()
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .mr_1()
            .when(dirty, |this| {
                this.child(
                    div()
                        .absolute()
                        .size(px(8.))
                        .rounded_full()
                        .bg(cx.theme().foreground)
                        .group_hover("close", |dot| dot.opacity(0.)),
                )
            })
            .child(
                div()
                    .when(dirty, |this| {
                        this.opacity(0.).group_hover("close", |x| x.opacity(1.))
                    })
                    .child(close),
            );
        Tab::new().label(document.name()).suffix(suffix)
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let menu_of = this.clone();
        let tabs: Vec<_> = (0..self.documents.len())
            .map(|index| self.render_tab(index, cx))
            .collect();
        TabBar::new("tabs")
            .max_width(px(240.))
            .selected_index(self.active)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                this.activate(*index, window, cx);
            }))
            .context_menu(move |index, menu, _, cx| Self::tab_menu(&menu_of, index, menu, cx))
            .on_reorder(move |from, to, _, cx| {
                this.update(cx, |this, cx| this.reorder(from, to, cx)).ok();
            })
            .children(tabs)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_title(window);
        self.close_old_compare(window, cx);
        let new_tab = Button::new("new-tab")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .tooltip(strings().new_tab)
            .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)));
        let menu = self.render_menu(window, cx).into_any_element();
        let (left, right): (Option<AnyElement>, _) = if platform::menu_on_the_left(cx) {
            (Some(menu), None)
        } else {
            (None, Some(menu))
        };
        let bar = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            // The kit moves everything to the right in full screen, for no
            // reason here.
            .when(cfg!(target_os = "linux") && window.is_fullscreen(), |bar| {
                bar.ml(gpui_kit::rems(-0.75))
            })
            .children(left)
            .child(div().min_w_0().child(self.render_tabs(cx)))
            .child(new_tab)
            .child(div().flex_1())
            .children(right.map(|menu| div().pr_2().child(menu)));
        let document = self.active();
        let editor = Editor::new(&document.editor)
            .appearance(false)
            .bordered(false)
            .text_size(self.text_size(cx))
            .context_menu({
                let editor = document.editor.clone();
                move |menu, _, cx| actions::text_menu(menu, editor.read(cx))
            })
            .size_full();
        let editor = div()
            .relative()
            .size_full()
            .children(self.render_current_line(cx))
            .child(editor)
            .into_any_element();
        let content = match (&self.settings, &self.compare) {
            (Some(screen), _) => self.render_settings(screen, cx),
            (None, Some(compare)) => self.render_compare(compare, cx),
            (None, None) => self.render_with_preview(editor, cx),
        };
        let status_bar = preferences::settings(cx).status_bar;

        div()
            .key_context(actions::CONTEXT)
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                windows::open(Vec::new(), cx).detach();
            }))
            .on_action(cx.listener(|_, _: &ToggleFullScreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(Self::on_rename))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_open_recent))
            .on_action(cx.listener(|_, _: &ClearRecent, _, cx| recent::clear(cx)))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_action(cx.listener(Self::on_save_all))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(Self::on_find))
            .on_action(cx.listener(Self::on_replace))
            .on_action(cx.listener(Self::on_find_next))
            .on_action(cx.listener(Self::on_find_previous))
            .on_action(cx.listener(Self::on_go_to_line))
            .on_action(cx.listener(Self::on_duplicate))
            .on_action(cx.listener(Self::on_join))
            .on_action(cx.listener(Self::on_move_words_left))
            .on_action(cx.listener(Self::on_move_words_right))
            .on_action(cx.listener(Self::on_insert_date_time))
            .on_action(cx.listener(Self::on_toggle_compare))
            .on_action(cx.listener(Self::on_toggle_preview))
            .on_action(cx.listener(Self::on_search_web))
            .on_action(cx.listener(Self::on_toggle_settings))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_go_to_tab))
            .on_action(cx.listener(Self::on_toggle_wrap))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(-1, cx)))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(|_, _: &Quit, _, cx| windows::quit(cx)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.open_paths(paths.paths().to_vec(), window, cx).detach();
            }))
            .size_full()
            .flex()
            .flex_col()
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new()
                    .bg(transparent_black())
                    .on_close_window(
                        cx.listener(|this, _, window, cx| this.close_window(window, cx)),
                    )
                    .child(bar),
            )
            .children(self.render_go_to_line(cx))
            .children(self.render_rename(cx))
            .children(self.render_find(cx))
            .child(div().flex_1().min_h_0().child(content))
            .when(status_bar, |this| this.child(self.render_status_bar(cx)))
    }
}

async fn open_path(
    this: &WeakEntity<Workspace>,
    path: PathBuf,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<()> {
    let s = strings();
    let path = std::path::absolute(&path).unwrap_or(path);
    if this.update_in(cx, |this, window, cx| this.activate_open(&path, window, cx))? {
        cx.update(|_, cx| recent::add(path, cx))?;
        return Ok(());
    }
    // Or in another window.
    if cx.update(|window, cx| {
        let elsewhere = windows::show_open(&path, Some(window.window_handle()), cx);
        if elsewhere {
            recent::add(path.clone(), cx);
        }
        elsewhere
    })? {
        return Ok(());
    }

    let opened = match load(path.clone(), None, cx).await {
        Ok((opened, LineRisk::None)) => opened,
        Ok((_, LineRisk::Freezes)) => {
            show_error(cx, s.cannot_open, &path, s.freezing_lines).await;
            return Ok(());
        }
        Ok((opened, LineRisk::Slow)) => {
            let answers = [
                PromptButton::ok(s.open_anyway),
                PromptButton::cancel(s.cancel),
            ];
            let message = fill_in(s.slow_lines, file_name(&path));
            let detail = s.slow_lines_detail;
            if ask(cx, PromptLevel::Info, &message, detail, &answers).await != Some(0) {
                return Ok(());
            }
            opened
        }
        Err(LoadError::Io(error)) if is_new_file(&error, &path) => Opened {
            path: Some(path.clone()),
            ..cx.update(|_, cx| Opened::blank(cx))?
        },
        Err(error) => {
            show_error(cx, s.cannot_open, &path, &describe_load(&error)).await;
            return Ok(());
        }
    };
    this.update_in(cx, |this, window, cx| {
        // Opened by another request while this one was loading?
        let exists = opened.stamp.is_some();
        if !this.activate_open(&path, window, cx) {
            this.add_document(opened, window, cx);
        }
        if exists {
            recent::add(path, cx);
        }
    })
}

/// Reads away from the main thread.
async fn load(
    path: PathBuf,
    encoding: Option<&'static Encoding>,
    cx: &mut AsyncWindowContext,
) -> Result<(Opened, LineRisk), LoadError> {
    cx.background_spawn(async move {
        let loaded = memocho_core::load(&path, encoding)?;
        let risk = line_risk(&loaded.text);
        let opened = Opened {
            path: Some(path),
            text: loaded.text,
            format: loaded.format,
            stamp: Some(loaded.stamp),
        };
        Ok((opened, risk))
    })
    .await
}

fn is_new_file(error: &io::Error, path: &Path) -> bool {
    error.kind() == io::ErrorKind::NotFound && path.parent().is_some_and(Path::is_dir)
}

async fn write_document(
    this: &WeakEntity<Workspace>,
    id: EntityId,
    path: PathBuf,
    mut format: Format,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<bool> {
    let s = strings();
    if disk::has_changed(this, id, &path, cx).await? {
        let answers = [
            PromptButton::ok(s.overwrite),
            PromptButton::cancel(s.cancel),
        ];
        let message = fill_in(s.ask_overwrite, file_name(&path));
        let detail = s.ask_overwrite_detail;
        if ask(cx, PromptLevel::Warning, &message, detail, &answers).await != Some(0) {
            return Ok(false);
        }
    }
    loop {
        let snapshot = this.update(cx, |this, cx| {
            let document = this.document_mut(id)?;
            document.writing = true;
            let text: Rope = document.editor.read(cx).text().clone();
            Some((text, document.text_key, document.format))
        })?;
        let Some((text, key, format_before)) = snapshot else {
            return Ok(false);
        };
        let (target, contents) = (path.clone(), text.clone());
        let result = cx
            .background_spawn(
                async move { memocho_core::save(&target, &contents.to_string(), format) },
            )
            .await;
        match result {
            Ok(stamp) => {
                return this.update(cx, |this, cx| {
                    if let Some(document) = this.document_mut(id) {
                        // Not on every save, which would shuffle the list.
                        if document.stamp.is_none() || document.path.as_ref() != Some(&path) {
                            recent::add(path.clone(), cx);
                        }
                        document.path = Some(path);
                        if document.format == format_before {
                            document.format = format;
                        }
                        document.set_saved(text, key, format, stamp, cx);
                    }
                    true
                });
            }
            Err(SaveError::Unencodable(character)) => {
                let answers = [
                    PromptButton::ok(s.save_as_utf8),
                    PromptButton::cancel(s.cancel),
                ];
                let message = fill_in(s.unencodable, character);
                let message = fill_in(&message, encodings::name_of(format));
                let detail = s.unencodable_detail;
                if ask(cx, PromptLevel::Warning, &message, detail, &answers).await != Some(0) {
                    return Ok(false);
                }
                format.encoding = UTF_8;
                format.bom = false;
            }
            Err(SaveError::Io { source, recovery }) => {
                let mut detail = describe(&source);
                if let Some(recovery) = recovery {
                    detail = format!("{detail}\n{}\n{}", s.recovery, recovery.display());
                }
                show_error(cx, s.cannot_save, &path, &detail).await;
                return Ok(false);
            }
        }
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn describe_load(error: &LoadError) -> String {
    let s = strings();
    match error {
        LoadError::Io(error) => describe(error),
        LoadError::NotAFile | LoadError::Text(DecodeError::Binary) => s.not_a_file.into(),
        LoadError::Text(DecodeError::Malformed) => s.malformed.into(),
    }
}

fn describe(error: &io::Error) -> String {
    let s = strings();
    match error.kind() {
        io::ErrorKind::NotFound => s.not_found.into(),
        io::ErrorKind::PermissionDenied => s.no_permission.into(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => s.disk_full.into(),
        io::ErrorKind::ReadOnlyFilesystem => s.read_only_disk.into(),
        _ => error.to_string(),
    }
}

/// Resolves to the position of the answer.
async fn ask(
    cx: &mut AsyncWindowContext,
    level: PromptLevel,
    message: &str,
    detail: &str,
    answers: &[PromptButton],
) -> Option<usize> {
    let answer = cx.update(|window, cx| window.prompt(level, message, Some(detail), answers, cx));
    answer.ok()?.await.ok()
}

/// Waits until the user has read it.
async fn show_error(cx: &mut AsyncWindowContext, title: &str, path: &Path, detail: &str) {
    let message = fill_in(title, file_name(path));
    let answers = [PromptButton::ok(strings().accept)];
    ask(cx, PromptLevel::Critical, &message, detail, &answers).await;
}

#[cfg(test)]
mod tests;
