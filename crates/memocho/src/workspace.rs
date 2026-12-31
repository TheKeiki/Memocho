//! The window: tabs in the title bar and the active document below.

use std::io;
use std::path::{Path, PathBuf};

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, InputEvent};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Rope, Sizable as _, TitleBar, WindowExt as _,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AsyncWindowContext, Context, EntityId, ExternalPaths, Focusable as _,
    PathPromptOptions, PromptButton, PromptLevel, SharedString, Task, WeakEntity, Window, div, px,
    transparent_black,
};
use memocho_core::{Format, LineRisk, LoadError, SaveError, line_risk};

use crate::actions::{self, *};
use crate::document::{Document, new_editor};
use crate::platform;
use crate::strings::{fill_in, strings};

const FONT_SIZE: f32 = 14.0;

pub struct Workspace {
    /// Never empty.
    documents: Vec<Document>,
    active: usize,
    /// Whether the user is being asked about unsaved changes.
    asking: bool,
    title: SharedString,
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
        };
        workspace.add_document(None, String::new(), Format::default(), window, cx);
        workspace
    }

    fn active(&self) -> &Document {
        &self.documents[self.active]
    }

    fn index_of(&self, id: EntityId) -> Option<usize> {
        self.documents.iter().position(|d| d.id() == id)
    }

    fn document_mut(&mut self, id: EntityId) -> Option<&mut Document> {
        self.documents.iter_mut().find(|d| d.id() == id)
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.active = index.min(self.documents.len() - 1);
        self.active()
            .editor
            .update(cx, |editor, cx| editor.focus(window, cx));
        cx.notify();
    }

    fn add_document(
        &mut self,
        path: Option<PathBuf>,
        text: String,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let replaces_blank =
            path.is_some() && self.documents.len() == 1 && self.documents[0].is_blank(cx);
        let editor = cx.new(|cx| new_editor(text, window, cx));
        let changes = cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(document) = this.document_mut(editor.entity_id())
            {
                document.refresh_dirty(cx);
                cx.notify();
            }
        });
        let document = Document {
            saved: editor.read(cx).text().clone(),
            editor,
            path,
            format,
            dirty: false,
            wrap: false,
            zoom: 100,
            saving: None,
            _changes: changes,
        };
        if replaces_blank {
            self.documents.clear();
        }
        self.documents.push(document);
        self.activate(self.documents.len() - 1, window, cx);
    }

    fn remove(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.index_of(id) else {
            return;
        };
        self.documents.remove(index);
        if self.documents.is_empty() {
            self.add_document(None, String::new(), Format::default(), window, cx);
        } else {
            let active = self.active - usize::from(self.active > index);
            self.activate(active, window, cx);
        }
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
    fn activate_open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.index_of_path(path) else {
            return false;
        };
        self.activate(index, window, cx);
        let message = fill_in(strings().already_open, self.active().name());
        window.push_notification(message, cx);
        true
    }

    fn index_of_path(&self, path: &Path) -> Option<usize> {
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
        match self.document_mut(id).map(|document| document.path.clone()) {
            Some(Some(path)) => self.write(id, path, window, cx),
            Some(None) => self.save_as(id, window, cx),
            None => Task::ready(false),
        }
    }

    fn save_as(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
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
            let taken = this.read_with(cx, |this, _| {
                this.index_of_path(&path)
                    .is_some_and(|index| this.documents[index].id() != id)
            });
            if taken.unwrap_or(true) {
                let s = strings();
                show_error(cx, s.cannot_save, &path, s.already_open_elsewhere).await;
                return false;
            }
            match this.update_in(cx, |this, window, cx| this.write(id, path, window, cx)) {
                Ok(write) => write.await,
                Err(_) => false,
            }
        })
    }

    fn write(
        &mut self,
        id: EntityId,
        path: PathBuf,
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
                write_document(&this, id, path, cx).await.unwrap_or(false)
            })
            .shared();
        document.saving = Some(saving.clone());
        cx.background_spawn(saving)
    }

    fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let ids = self.dirty_ids();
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

    fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let dirty = self.dirty_ids();
        match dirty[..] {
            [] => return true,
            [only] => {
                let index = self.index_of(only).unwrap_or(0);
                self.activate(index, window, cx);
            }
            _ => {}
        }
        self.ask_then(dirty, window, cx, |_, window, _| window.remove_window());
        false
    }

    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                .filter(|d| d.dirty)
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
        let only = (dirty.len() == 1).then(|| dirty[0]);
        cx.spawn_in(window, async move |this, cx| {
            let go_on = match answer.await {
                Ok(0) => {
                    let save = this.update_in(cx, |this, window, cx| match only {
                        Some(id) => this.save(id, window, cx),
                        None => this.save_all(window, cx),
                    });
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
                }
            })
            .ok();
        })
        .detach();
    }

    // Commands

    fn on_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.add_document(None, String::new(), Format::default(), window, cx);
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

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(self.active().id(), window, cx).detach();
    }

    fn on_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as(self.active().id(), window, cx).detach();
    }

    fn on_save_all(&mut self, _: &SaveAll, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all(window, cx).detach();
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

    fn render_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let wrap = self.active().wrap;
        let focus = self.active().editor.read(cx).focus_handle(cx);
        Button::new("menu")
            .ghost()
            .small()
            .icon(IconName::Menu)
            .tooltip(strings().menu)
            .dropdown_menu(move |menu, _, _| {
                actions::hamburger(menu.action_context(focus.clone()), wrap)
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
        let tabs: Vec<_> = (0..self.documents.len())
            .map(|index| self.render_tab(index, cx))
            .collect();
        TabBar::new("tabs")
            .max_width(px(240.))
            .selected_index(self.active)
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                this.activate(*index, window, cx);
            }))
            .on_reorder(move |from, to, _, cx| {
                this.update(cx, |this, cx| this.reorder(from, to, cx)).ok();
            })
            .children(tabs)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_title(window);
        let new_tab = Button::new("new-tab")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .tooltip(strings().new_tab)
            .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)));
        let menu = self.render_menu(cx).into_any_element();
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
            .children(left)
            .child(div().min_w_0().child(self.render_tabs(cx)))
            .child(new_tab)
            .child(div().flex_1())
            .children(right.map(|menu| div().pr_2().child(menu)));
        let document = self.active();
        let editor = Editor::new(&document.editor)
            .appearance(false)
            .bordered(false)
            .text_size(px(FONT_SIZE * document.zoom as f32 / 100.))
            .size_full();

        div()
            .key_context(actions::CONTEXT)
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_action(cx.listener(Self::on_save_all))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_go_to_tab))
            .on_action(cx.listener(Self::on_toggle_wrap))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(-1, cx)))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.close_window(window, cx)))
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
            .child(div().flex_1().min_h_0().child(editor))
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
        return Ok(());
    }

    let source = path.clone();
    let loaded = cx
        .background_spawn(async move {
            memocho_core::load(&source).map(|(text, format)| {
                let risk = line_risk(&text);
                (text, format, risk)
            })
        })
        .await;
    let (text, format) = match loaded {
        Ok((_, _, LineRisk::Freezes)) => {
            show_error(cx, s.cannot_open, &path, s.freezing_lines).await;
            return Ok(());
        }
        Ok((text, format, LineRisk::Slow)) => {
            let answers = [
                PromptButton::ok(s.open_anyway),
                PromptButton::cancel(s.cancel),
            ];
            let message = fill_in(s.slow_lines, file_name(&path));
            let answer = cx.update(|window, cx| {
                let detail = Some(s.slow_lines_detail);
                window.prompt(PromptLevel::Info, &message, detail, &answers, cx)
            })?;
            if answer.await != Ok(0) {
                return Ok(());
            }
            (text, format)
        }
        Ok((text, format, LineRisk::None)) => (text, format),
        Err(LoadError::Io(error)) if is_new_file(&error, &path) => {
            (String::new(), Format::default())
        }
        Err(error) => {
            let detail = match &error {
                LoadError::Io(error) => describe(error),
                LoadError::NotAFile => s.not_a_file.into(),
                LoadError::NotUtf8 => s.not_utf8.into(),
            };
            show_error(cx, s.cannot_open, &path, &detail).await;
            return Ok(());
        }
    };
    this.update_in(cx, |this, window, cx| {
        // Opened by another request while this one was loading?
        if !this.activate_open(&path, window, cx) {
            this.add_document(Some(path), text, format, window, cx);
        }
    })
}

fn is_new_file(error: &io::Error, path: &Path) -> bool {
    error.kind() == io::ErrorKind::NotFound && path.parent().is_some_and(Path::is_dir)
}

async fn write_document(
    this: &WeakEntity<Workspace>,
    id: EntityId,
    path: PathBuf,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<bool> {
    let snapshot = this.update(cx, |this, cx| {
        let document = this.document_mut(id)?;
        let text: Rope = document.editor.read(cx).text().clone();
        Some((text, document.format))
    })?;
    let Some((text, format)) = snapshot else {
        return Ok(false);
    };
    let (target, contents) = (path.clone(), text.clone());
    let result = cx
        .background_spawn(async move { memocho_core::save(&target, &contents.to_string(), format) })
        .await;
    match result {
        Ok(()) => this.update(cx, |this, cx| {
            if let Some(document) = this.document_mut(id) {
                document.path = Some(path);
                document.saved = text;
                document.refresh_dirty(cx);
                cx.notify();
            }
            true
        }),
        Err(SaveError { source, recovery }) => {
            let mut detail = describe(&source);
            if let Some(recovery) = recovery {
                detail = format!("{detail}\n{}\n{}", strings().recovery, recovery.display());
            }
            show_error(cx, strings().cannot_save, &path, &detail).await;
            Ok(false)
        }
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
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

/// Waits until the user has read it.
async fn show_error(cx: &mut AsyncWindowContext, title: &str, path: &Path, detail: &str) {
    let message = fill_in(title, file_name(path));
    let answers = [PromptButton::ok(strings().accept)];
    let shown = cx.update(|window, cx| {
        window.prompt(PromptLevel::Critical, &message, Some(detail), &answers, cx)
    });
    if let Ok(answer) = shown {
        answer.await.ok();
    }
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;
