//! What can be done to a tab: its menu, and giving its file another name.

use gpui_kit::component::input::{Escape, Input, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{ClipboardItem, Entity, Subscription};

use super::*;

pub(super) struct RenameBar {
    id: EntityId,
    input: Entity<InputState>,
    problem: Option<SharedString>,
    _events: Subscription,
}

impl Workspace {
    /// The menu of the tab at `index`.
    pub(super) fn tab_menu(
        this: &WeakEntity<Self>,
        index: usize,
        menu: PopupMenu,
        cx: &App,
    ) -> PopupMenu {
        let s = strings();
        let Some(workspace) = this.upgrade() else {
            return menu;
        };
        let workspace = workspace.read(cx);
        let Some(document) = workspace.documents.get(index) else {
            return menu;
        };
        let id = document.id();
        let ids = |keep: &dyn Fn(usize, &Document) -> bool| -> Vec<EntityId> {
            let documents = workspace.documents.iter().enumerate();
            let kept = documents.filter(|(position, document)| keep(*position, document));
            kept.map(|(_, document)| document.id()).collect()
        };
        let close = |label: &'static str, ids: Vec<EntityId>| {
            let this = this.clone();
            PopupMenuItem::new(label)
                .disabled(ids.is_empty())
                .on_click(move |_, window, cx| {
                    let ids = ids.clone();
                    this.update(cx, |this, cx| this.close_tabs(ids, window, cx))
                        .ok();
                })
        };
        let path = document.path.clone();
        let copied = path.clone();
        let shown = path.clone();
        let renamed = this.clone();
        menu.item(close(s.close, vec![id]))
            .item(close(s.close_others, ids(&|position, _| position != index)))
            .item(close(s.close_right, ids(&|position, _| position > index)))
            .item(close(s.close_saved, ids(&|_, document| !document.dirty)))
            .separator()
            .item(
                PopupMenuItem::new(s.copy_path)
                    .disabled(path.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(path) = &copied {
                            let path = path.display().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(path));
                        }
                    }),
            )
            .item(
                PopupMenuItem::new(s.open_folder)
                    .disabled(path.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(path) = &shown {
                            cx.reveal_path(path);
                        }
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new(s.rename_item)
                    .disabled(path.is_none())
                    .on_click(move |_, window, cx| {
                        renamed
                            .update(cx, |this, cx| {
                                if let Some(index) = this.index_of(id) {
                                    this.activate(index, window, cx);
                                    this.on_rename(&Rename, window, cx);
                                }
                            })
                            .ok();
                    }),
            )
    }

    pub(super) fn on_rename(&mut self, _: &Rename, window: &mut Window, cx: &mut Context<Self>) {
        let document = self.active();
        let id = document.id();
        // Without a file, the name is chosen when saving.
        let Some(path) = &document.path else {
            return;
        };
        let name = file_name(path);
        // The extension is rarely what changes.
        let stem = path
            .file_stem()
            .map_or(0, |stem| stem.to_string_lossy().len());
        self.close_find(cx);
        self.go_to_line = None;
        self.compare = None;
        self.settings = None;
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..stem, cx);
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                if let Some(bar) = &mut this.rename {
                    bar.problem = None;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.rename(window, cx),
            _ => {}
        });
        self.rename = Some(RenameBar {
            id,
            input,
            problem: None,
            _events: events,
        });
        cx.notify();
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = &self.rename else {
            return;
        };
        let (id, name) = (bar.id, bar.input.read(cx).value());
        match self.try_rename(id, name.trim(), window, cx) {
            Ok(()) => self.close_rename(window, cx),
            Err(problem) => {
                if let Some(bar) = &mut self.rename {
                    bar.problem = Some(problem.into());
                }
                cx.notify();
            }
        }
    }

    pub(super) fn try_rename(
        &mut self,
        id: EntityId,
        name: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let s = strings();
        if matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
            return Err(s.invalid_name.into());
        }
        let Some(document) = self.document_mut(id) else {
            return Ok(());
        };
        let Some(from) = document.path.clone() else {
            return Ok(());
        };
        let to = from.with_file_name(name);
        if to == from {
            return Ok(());
        }
        // A save on its way would bring the old name back.
        if document.writing {
            return Err(s.still_saving.into());
        }
        let on_disk = document.stamp.is_some();
        // Two names that differ in case can be the same file on macOS.
        let taken = self
            .index_of_path(&to)
            .is_some_and(|i| self.documents[i].id() != id)
            || windows::with_file(&to, Some(window.window_handle()), cx).is_some();
        if taken {
            return Err(s.already_open_elsewhere.into());
        }
        // Right here and not in the background, so that nothing can be saved
        // with the old name meanwhile.
        match memocho_core::rename(&from, &to) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(s.name_taken.into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && !on_disk => {
                if to.symlink_metadata().is_ok() {
                    return Err(s.name_taken.into());
                }
            }
            Err(error) => return Err(describe(&error)),
        }
        if let Some(document) = self.document_mut(id) {
            document.path = Some(to.clone());
            if !document.is_markdown() {
                document.preview = None;
            }
        }
        if on_disk {
            recent::remove(&from, cx);
            recent::add(to, cx);
        }
        self.update_watcher();
        cx.notify();
        Ok(())
    }

    fn close_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rename = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn render_rename(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let bar = self.rename.as_ref().filter(|_| self.shows_text())?;
        let theme = cx.theme();
        let (hint, color) = match &bar.problem {
            Some(problem) => (problem.clone(), theme.danger),
            None => (strings().rename_hint.into(), theme.muted_foreground),
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap_2()
                .px_3()
                .py_2()
                .bg(theme.popover)
                .border_b_1()
                .border_color(theme.border)
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.close_rename(window, cx);
                }))
                .child(
                    div().w(px(280.)).min_w(px(120.)).child(
                        Input::new(&bar.input)
                            .focus_bordered(false)
                            .when(bar.problem.is_some(), |input| {
                                input.border_color(theme.danger)
                            }),
                    ),
                )
                .child(div().min_w_0().text_sm().text_color(color).child(hint))
                .child(
                    Button::new("close-rename")
                        .ghost()
                        .icon(IconName::Close)
                        .tooltip(strings().close)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_rename(window, cx);
                        })),
                ),
        )
    }
}
