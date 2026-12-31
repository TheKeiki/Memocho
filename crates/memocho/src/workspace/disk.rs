//! What other programs do to the open files.

use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;

use super::*;

/// How long to wait for a burst of changes to finish.
const SETTLE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy)]
pub(super) enum ReadAs {
    /// As it was, or detected again if that no longer works.
    Before,
    Detect,
    Encoding(&'static Encoding),
}

impl Workspace {
    /// Starts to hear about changes. Without this, files are still checked
    /// when the window becomes active and before saving.
    pub fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, mut changes) = mpsc::unbounded();
        match Watcher::new(sender) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => eprintln!("memocho: {error}"),
        }
        self.update_watcher();
        cx.spawn_in(window, async move |this, cx| {
            while changes.next().await.is_some() {
                let checked = this.update_in(cx, |this, window, cx| this.check_disk(window, cx));
                if checked.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn update_watcher(&mut self) {
        let Some(watcher) = &mut self.watcher else {
            return;
        };
        let paths = self.documents.iter().filter_map(|d| d.path.as_deref());
        let files: Vec<_> = paths
            .filter_map(|path| memocho_core::resolve(path).ok())
            .collect();
        watcher.set_files(&files);
    }

    pub(super) fn check_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let ids = this.update(cx, |this, _| {
                // From here on, another change needs another look.
                this.checking = false;
                let idle = this.documents.iter().filter(|d| !d.writing);
                idle.map(Document::id).collect::<Vec<_>>()
            });
            for id in ids.unwrap_or_default() {
                check_document(&this, id, cx).await.ok();
            }
        })
        .detach();
    }

    pub(super) fn on_reload(&mut self, _: &Reload, window: &mut Window, cx: &mut Context<Self>) {
        self.reload(self.active().id(), ReadAs::Before, window, cx);
    }

    /// Reads the file again. The previous text can be undone back.
    pub(super) fn reload(
        &mut self,
        id: EntityId,
        read_as: ReadAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            reload(&this, id, read_as, cx).await.ok();
        })
        .detach();
    }

    /// Puts back the text that is on disk, as one more edit.
    pub(super) fn revert(&mut self, id: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(document) = self.document_mut(id) else {
            return;
        };
        document.format = document.saved_format;
        let saved = document.saved.clone();
        replace_text(document, saved.to_string(), window, cx);
        document.text_key = document.saved_key;
        document.refresh_dirty(cx);
        cx.notify();
    }
}

/// Keeps the cursor and the scroll where they were, as far as possible.
fn replace_text(
    document: &Document,
    text: String,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    document.editor.update(cx, |editor, cx| {
        let selection = editor.selected_range();
        let scroll = editor.scroll_offset();
        editor.replace_all(text, window, cx);
        editor.set_selected_range(selection, cx);
        editor.set_scroll_offset(scroll, cx);
    });
}

async fn check_document(
    this: &WeakEntity<Workspace>,
    id: EntityId,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<Option<OnDisk>> {
    let known = this.update(cx, |this, _| {
        let document = this.document_mut(id)?;
        let path = document.path.clone()?;
        let saved = document.saved.clone();
        Some((path, document.stamp, saved, document.saved_format))
    })?;
    let Some((path, stamp, saved, format)) = known else {
        return Ok(None);
    };
    let on_disk = cx
        .background_spawn(
            async move { memocho_core::check(&path, stamp, || saved.to_string(), format) },
        )
        .await;
    this.update(cx, |this, cx| {
        let document = this.document_mut(id)?;
        // Saved or reloaded meanwhile: what was seen is already old.
        if document.writing || document.stamp != stamp {
            return None;
        }
        if let OnDisk::Same(stamp) = on_disk {
            document.stamp = stamp;
        }
        if document.on_disk != on_disk {
            document.on_disk = on_disk;
            cx.notify();
        }
        Some(on_disk)
    })
}

/// Whether saving to `path` would destroy someone else's changes.
pub(super) async fn has_changed(
    this: &WeakEntity<Workspace>,
    id: EntityId,
    path: &Path,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<bool> {
    let own = this.update(cx, |this, _| {
        let document = this.document_mut(id);
        document.is_some_and(|document| document.path.as_deref() == Some(path))
    })?;
    // Any other path was just chosen in a dialog that asks by itself.
    Ok(own && check_document(this, id, cx).await? == Some(OnDisk::Changed))
}

async fn reload(
    this: &WeakEntity<Workspace>,
    id: EntityId,
    read_as: ReadAs,
    cx: &mut AsyncWindowContext,
) -> gpui_kit::Result<()> {
    let s = strings();
    let known = this.update(cx, |this, _| {
        let document = this.document_mut(id)?;
        Some((document.path.clone()?, document.dirty, document.format))
    })?;
    let Some((path, dirty, format)) = known else {
        return Ok(());
    };
    if dirty {
        let answers = [
            PromptButton::ok(s.discard_and_reload),
            PromptButton::cancel(s.cancel),
        ];
        let message = fill_in(s.ask_reload, file_name(&path));
        let detail = s.ask_reload_detail;
        if ask(cx, PromptLevel::Warning, &message, detail, &answers).await != Some(0) {
            return Ok(());
        }
    }
    let encoding = match read_as {
        ReadAs::Before => Some(format.encoding),
        ReadAs::Detect => None,
        ReadAs::Encoding(encoding) => Some(encoding),
    };
    let mut loaded = load(path.clone(), encoding, cx).await;
    if matches!(
        (&loaded, read_as),
        (Err(LoadError::Text(_)), ReadAs::Before)
    ) {
        loaded = load(path.clone(), None, cx).await;
    }
    let detail = match loaded {
        Ok((_, LineRisk::Freezes)) => s.freezing_lines.into(),
        Ok((opened, _)) => {
            return this.update_in(cx, |this, window, cx| {
                let Some(document) = this.document_mut(id) else {
                    return;
                };
                document.format = opened.format;
                replace_text(document, opened.text, window, cx);
                document.text_key = next_key();
                let text = document.editor.read(cx).text().clone();
                if let Some(stamp) = opened.stamp {
                    document.set_saved(text, document.text_key, opened.format, stamp, cx);
                }
                cx.notify();
            });
        }
        Err(error) => describe_load(&error),
    };
    show_error(cx, s.cannot_open, &path, &detail).await;
    Ok(())
}
