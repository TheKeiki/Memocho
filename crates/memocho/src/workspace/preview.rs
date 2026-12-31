//! Markdown beside its source. Nothing is ever fetched from the network.

use std::sync::Arc as StdArc;
use std::time::Duration;

use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::text::TextView;
use gpui_kit::{ImageCacheError, ImageSource};
use url::Url;

use super::*;
use crate::document::Preview;

/// Typing goes on this long before the preview follows.
const DELAY: Duration = Duration::from_millis(200);

/// Every frame costs more with a longer text: about 30 ms at this size, which
/// is as far as scrolling stays usable.
pub(super) const MAX_BYTES: usize = 512 * 1024;

#[derive(Debug, PartialEq)]
enum Target {
    Web(String),
    File(PathBuf),
    Unknown,
}

/// What an address in the file at `document` stands for.
fn target(address: &str, document: &Path) -> Target {
    let Some(base) = Url::from_file_path(document).ok() else {
        return Target::Unknown;
    };
    match base.join(address) {
        Ok(url) if matches!(url.scheme(), "http" | "https" | "mailto") => Target::Web(url.into()),
        // A place in the same document, or a file on another computer.
        Ok(url) if url.path() == base.path() || url.host().is_some() => Target::Unknown,
        Ok(url) if url.scheme() == "file" => match url.to_file_path() {
            Ok(path) => Target::File(path),
            Err(()) => Target::Unknown,
        },
        _ => Target::Unknown,
    }
}

/// Local images only; any other shows its alternative text.
fn image(address: &str, document: &Path) -> ImageSource {
    match target(address, document) {
        Target::File(path) => path.into(),
        _ => ImageSource::Custom(StdArc::new(|_, _| {
            Some(Err(ImageCacheError::Asset("not a local image".into())))
        })),
    }
}

impl Workspace {
    pub(super) fn on_toggle_preview(
        &mut self,
        _: &TogglePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compare = None;
        self.settings = None;
        let document = &mut self.documents[self.active];
        let too_large = document.editor.read(cx).text().len() > MAX_BYTES;
        if document.is_markdown() && document.preview.is_none() && too_large {
            window.push_notification(strings().preview_too_large, cx);
            return;
        }
        document.preview = if document.is_markdown() && document.preview.is_none() {
            Some(Preview {
                text: document.editor.read(cx).text().to_string().into(),
                key: document.text_key,
            })
        } else {
            None
        };
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn refresh_preview(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(document) = self.document_mut(id) else {
            return;
        };
        if document.preview.is_none() {
            return;
        }
        if document.editor.read(cx).text().len() > MAX_BYTES {
            document.preview = None;
            return;
        }
        let key = document.text_key;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DELAY).await;
            let text = this.update(cx, |this, cx| {
                let document = this.document_mut(id)?;
                // Otherwise there is a later change, with its own turn.
                let is_last = document.text_key == key && document.preview.is_some();
                is_last.then(|| document.editor.read(cx).text().clone())
            });
            let Ok(Some(text)) = text else {
                return;
            };
            let text = cx.background_spawn(async move { text.to_string() }).await;
            this.update(cx, |this, cx| {
                if let Some(document) = this.document_mut(id)
                    && document.text_key == key
                    && let Some(preview) = &mut document.preview
                {
                    preview.text = text.into();
                    preview.key = key;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_with_preview(&self, editor: AnyElement, cx: &Context<Self>) -> AnyElement {
        let document = self.active();
        let (Some(preview), Some(path)) = (&document.preview, &document.path) else {
            return editor;
        };
        let id = document.id();
        let (for_images, for_links) = (path.clone(), path.clone());
        let this = cx.weak_entity();
        let markdown = TextView::markdown(("preview", id), preview.text.clone())
            .selectable(true)
            .scrollable(true)
            .image_source(move |address| image(address, &for_images))
            .on_link_click(
                move |address, _, window, cx| match target(address, &for_links) {
                    Target::Web(address) => cx.open_url(&address),
                    Target::File(path) => {
                        this.update(cx, |this, cx| {
                            this.open_paths(vec![path], window, cx).detach();
                        })
                        .ok();
                    }
                    Target::Unknown => {}
                },
            )
            .text_size(self.text_size(cx))
            .size_full();
        h_resizable(("split", id))
            .child(resizable_panel().child(editor))
            .child(resizable_panel().child(div().size_full().px_4().py_2().child(markdown)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_in_a_document() {
        let document = Path::new("/a/ñ/léeme.md");
        let target = |address| target(address, document);
        let file = |path: &str| Target::File(path.into());
        assert_eq!(target("img/foto%201.png"), file("/a/ñ/img/foto 1.png"));
        assert_eq!(target("../otro.md#parte"), file("/a/otro.md"));
        assert_eq!(
            target("https://a.mx/x"),
            Target::Web("https://a.mx/x".into())
        );
        for unknown in [
            "#parte",
            "//host/x.png",
            "file://host/x",
            "javascript:1",
            "ftp://a/b",
        ] {
            assert_eq!(target(unknown), Target::Unknown, "{unknown}");
        }
    }

    #[test]
    fn only_local_images_are_read() {
        let document = Path::new("/a/b.md");
        assert!(matches!(image("c.png", document), ImageSource::Resource(_)));
        for address in ["https://a.mx/c.png", "//a.mx/c.png", "http:c.png"] {
            assert!(matches!(image(address, document), ImageSource::Custom(_)));
        }
    }
}
