//! Keeping the open tabs between launches.

use std::time::Duration;

use gpui_kit::App;
use memocho_core::{Recovered, Text};

use super::*;

const INTERVAL: Duration = Duration::from_secs(7);

/// With each text and its key.
type Tabs = Vec<StoredTab<(u64, Rope)>>;

impl Workspace {
    /// Brings back the previous tabs and keeps the session up to date from then on.
    pub fn restore(
        &mut self,
        session: Session,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.on_app_quit(|this, cx| {
            this.save_session_now(cx);
            async {}
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            restore(&this, session, cx).await.ok();
        })
    }

    fn keep_session(&mut self, session: Arc<Session>, window: &Window, cx: &mut Context<Self>) {
        self.session = Some(session);
        if !preferences::settings(cx).recovery {
            self.forget_session(cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let saved = this.update(cx, |this, cx| this.save_session(cx));
                let Ok(saved) = saved else {
                    break;
                };
                let saved = saved.await;
                let told = this.update_in(cx, |this, window, cx| {
                    if !saved {
                        this.session_saved = None;
                        if !this.session_failing {
                            window.push_notification(strings().session_not_saved, cx);
                        }
                    }
                    this.session_failing = !saved;
                });
                if told.is_err() {
                    break;
                }
                cx.background_executor().timer(INTERVAL).await;
            }
        })
        .detach();
    }

    /// Empties what is stored; the tabs that are open stay open.
    pub(super) fn forget_session(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.session.clone() {
            self.session_saved = None;
            self.session_turn += 1;
            let turn = self.session_turn;
            cx.background_spawn(async move { write_session(&session, turn, 0, Vec::new()) })
                .detach();
        }
    }

    /// The window closes for good: nothing in it comes back.
    pub(super) fn drop_session(&mut self) {
        if let Some(session) = self.session.take()
            && let Err(error) = session.remove()
        {
            eprintln!("memocho: {error}");
        }
    }

    /// The tabs to save, unless nothing changed since the last time.
    fn session_changes(&mut self, cx: &App) -> Option<(u64, usize, Tabs)> {
        let tabs: Vec<_> = self.documents.iter().map(|d| d.to_tab(cx)).collect();
        let keys = tabs.iter().cloned().map(|tab| tab.map_texts(|t| t.0));
        let current = Some((self.active, keys.collect()));
        if current == self.session_saved {
            return None;
        }
        self.session_saved = current;
        self.session_turn += 1;
        Some((self.session_turn, self.active, tabs))
    }

    /// Resolves to whether the session is safe.
    fn save_session(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let Some(session) = self.session.clone() else {
            return Task::ready(true);
        };
        if !preferences::settings(cx).recovery {
            return Task::ready(true);
        }
        let Some((turn, active, tabs)) = self.session_changes(cx) else {
            return Task::ready(true);
        };
        cx.background_spawn(async move { write_session(&session, turn, active, tabs) })
    }

    /// The same, before the program ends. False too when there is no
    /// session, or the user does not want one.
    pub(super) fn save_session_now(&mut self, cx: &App) -> bool {
        let Some(session) = self.session.clone() else {
            return false;
        };
        if !preferences::settings(cx).recovery {
            return false;
        }
        // A save may still be on its way in the background, and could fail.
        self.session_saved = None;
        match self.session_changes(cx) {
            Some((turn, active, tabs)) => write_session(&session, turn, active, tabs),
            None => true,
        }
    }
}

fn write_session(session: &Session, turn: u64, active: usize, tabs: Tabs) -> bool {
    let to_text = |(key, rope): (u64, Rope)| Text {
        key,
        read: Box::new(move || rope.to_string()),
    };
    let tabs: Vec<_> = tabs.into_iter().map(|tab| tab.map_texts(to_text)).collect();
    match session.save(turn, active, &tabs) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("memocho: {error}");
            false
        }
    }
}

async fn restore(
    this: &WeakEntity<Workspace>,
    session: Session,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<()> {
    let s = strings();
    let session = Arc::new(session);
    let reader = session.clone();
    let recovered = cx.background_spawn(async move { reader.restore() }).await;
    let Recovered {
        session: restored,
        damaged,
    } = match recovered {
        Ok(recovered) => recovered,
        // Without a session to keep, closing asks about unsaved changes and
        // whatever is in the folder stays there.
        Err(error) => {
            let answers = [PromptButton::ok(s.accept)];
            let detail = describe(&error);
            let level = PromptLevel::Critical;
            ask(cx, level, s.session_unreadable, &detail, &answers).await;
            return Ok(());
        }
    };

    let mut lost = Vec::new();
    let mut active = None;
    if let Some(restored) = restored {
        for (index, tab) in restored.tabs.into_iter().enumerate() {
            // An empty document without a name.
            if tab.path.is_none() && tab.texts.is_none() {
                continue;
            }
            let name = tab.path.as_deref().map(file_name);
            match restore_tab(this, tab, cx).await? {
                Some(id) if index == restored.active => active = Some(id),
                Some(_) => {}
                None => lost.extend(name),
            }
        }
    }
    this.update_in(cx, |this, window, cx| {
        if let Some(index) = active.and_then(|id| this.index_of(id)) {
            this.activate(index, window, cx);
        }
        if !lost.is_empty() {
            window.push_notification(fill_in(s.not_reopened, lost.join(", ")), cx);
        }
        this.keep_session(session, window, cx);
        this.check_disk(window, cx);
    })?;

    if let Some(folder) = damaged {
        let answers = [
            PromptButton::ok(s.open_session_folder),
            PromptButton::cancel(s.accept),
        ];
        let detail = format!("{}\n{}", s.session_damaged_detail, folder.display());
        let level = PromptLevel::Warning;
        if ask(cx, level, s.session_damaged, &detail, &answers).await == Some(0) {
            cx.update(|_, cx| cx.open_with_system(&folder))?;
        }
    }
    Ok(())
}

async fn restore_tab(
    this: &WeakEntity<Workspace>,
    mut tab: StoredTab<String>,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<Option<EntityId>> {
    let mut opened = Opened {
        path: tab.path.clone(),
        format: tab.saved_format,
        stamp: tab.stamp,
        ..Opened::default()
    };
    let mut current = None;
    match (tab.texts.take(), tab.path) {
        (Some((saved, text)), _) => {
            opened.text = saved;
            current = Some((text, tab.format));
        }
        // Without changes of its own, the tab shows what the file has now.
        (None, Some(path)) => {
            let mut loaded = load(path.clone(), Some(tab.format.encoding), cx).await;
            if matches!(loaded, Err(LoadError::Text(_))) {
                loaded = load(path.clone(), None, cx).await;
            }
            match loaded {
                Ok((_, LineRisk::Freezes)) => return Ok(None),
                Ok((loaded, _)) => opened = loaded,
                Err(LoadError::Io(error))
                    if tab.stamp.is_none() && error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Ok(None),
            }
        }
        (None, None) => return Ok(None),
    }
    this.update_in(cx, |this, window, cx| {
        // The blank document of a new window gives way even to unnamed ones.
        if this.documents.len() == 1 && this.documents[0].is_blank(cx) {
            this.documents.clear();
        }
        this.add_document(opened, window, cx);
        let document = &mut this.documents[this.active];
        if let Some((text, format)) = current {
            document.format = format;
            document.text_key = next_key();
            let editor = document.editor.clone();
            editor.update(cx, |editor, cx| editor.set_value(text, window, cx));
            document.refresh_dirty(cx);
        }
        document.wrap = tab.wrap;
        document.set_zoom(tab.zoom);
        document.editor.update(cx, |editor, cx| {
            editor.set_soft_wrap(tab.wrap, window, cx);
            editor.set_selected_range(tab.selection.0..tab.selection.1, cx);
            let x = px(tab.scroll.0);
            editor.set_scroll_offset(gpui_kit::point(x, px(tab.scroll.1 as f32)), cx);
        });
        Some(document.id())
    })
}
