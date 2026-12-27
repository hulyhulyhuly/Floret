//! Images in a note: they are pasted, or picked as files, and end up in the store.

use std::io::Cursor;
use std::path::Path;

use floret_core::storage::{IMAGE_EXTENSIONS, MAX_IMAGE_BYTES};
use gpui_kit::{ClipboardEntry, ClipboardItem, Context, ImageFormat, Window};

use super::NoteEditorPane;
use crate::actions::{InsertImage, PasteImage};
use crate::text::{AppText, tr_app, tr_app_fmt};
use crate::views::widgets::image_open_dialog;

impl NoteEditorPane {
    pub(super) fn on_insert_image(
        &mut self,
        _: &InsertImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.note_id.is_some() {
            self.pick_image(window, cx);
        }
    }

    /// Stores image bytes and inserts a Markdown reference to them.
    fn insert_image(
        &mut self,
        bytes: &[u8],
        ext: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.note_id.is_none() {
            return;
        }
        let saved = self
            .app
            .update(cx, |state, cx| state.save_pasted_image(bytes, ext, cx));
        if let Some(path) = saved {
            self.insert_text(&format!("![]({path})"), window, cx);
        }
    }

    /// The editor's paste hook: images (or copied image files) become note
    /// images; anything else pastes as text.
    ///
    /// A clipboard may hold text and a bitmap of the same thing: Excel and
    /// Word add a picture of the copied cells or words. Text therefore wins,
    /// unless it is only a link, which is what a browser's "Copy image" may
    /// put beside the picture (its HTML is not exposed by GPUI). What GPUI
    /// exposes differs: Windows gives both; macOS and Wayland already drop the
    /// bitmap when there is text; X11 drops the text, so it is read from the
    /// OS clipboard here. `Ctrl/Cmd+Shift+V` still takes the image.
    pub(super) fn handle_paste(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_bitmap = item
            .entries()
            .iter()
            .any(|entry| matches!(entry, ClipboardEntry::Image(_)));
        if has_bitmap && self.note_id.is_some() {
            // Not `item.text()`, which also renders copied files as text.
            let exposed = item.entries().iter().find_map(|entry| match entry {
                ClipboardEntry::String(string) => Some(string.text().clone()),
                _ => None,
            });
            match exposed {
                // The input's own paste inserts it.
                Some(text) if text_outranks_bitmap(&text) => return false,
                Some(_) => {}
                None => {
                    if let Some(text) = os_clipboard_text().filter(|t| text_outranks_bitmap(t)) {
                        self.insert_text(&text, window, cx);
                        return true;
                    }
                }
            }
        }
        self.paste_images(item, window, cx)
    }

    /// Inserts the images `item` holds; `false` if it holds none.
    fn paste_images(
        &mut self,
        item: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.note_id.is_none() {
            return false;
        }
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    match storable_image(&image.bytes, image.format) {
                        Some((bytes, ext)) => self.insert_image(&bytes, ext, window, cx),
                        None => {
                            let reason = tr_app(cx, AppText::ImageFormatUnsupported);
                            self.toast_image_error(&reason, cx);
                        }
                    }
                    return true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    let images: Vec<_> = paths
                        .paths()
                        .iter()
                        .filter(|path| image_extension(path).is_some())
                        .cloned()
                        .collect();
                    if images.is_empty() {
                        continue;
                    }
                    for path in images {
                        self.insert_image_file(&path, window, cx);
                    }
                    return true;
                }
                ClipboardEntry::String(_) => {}
            }
        }
        false
    }

    /// `Ctrl/Cmd+Shift+V`: like pasting, but only images, and with a direct
    /// OS clipboard read for formats GPUI's clipboard does not surface.
    pub(super) fn on_paste_image(
        &mut self,
        _: &PasteImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = cx.read_from_clipboard()
            && self.paste_images(&item, window, cx)
        {
            return;
        }
        match os_clipboard_png() {
            Some(png) => self.insert_image(&png, "png", window, cx),
            None => {
                let message = tr_app(cx, AppText::NoImageOnClipboard);
                self.app
                    .update(cx, |state, cx| state.toast(message, false, cx));
            }
        }
    }

    fn insert_image_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ext) = image_extension(path) else {
            return;
        };
        // The store refuses larger images anyway; refuse before loading one.
        match floret_core::storage::read_bounded(path, "image", MAX_IMAGE_BYTES) {
            Ok(bytes) => self.insert_image(&bytes, &ext, window, cx),
            Err(error) => self.toast_image_error(&error, cx),
        }
    }

    pub(super) fn pick_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = image_open_dialog(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = dialog.pick_file().await else {
                return;
            };
            let path = file.path().to_path_buf();
            this.update_in(cx, |this, window, cx| {
                this.insert_image_file(&path, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn toast_image_error(&self, error: &dyn std::fmt::Display, cx: &mut Context<Self>) {
        let message = tr_app_fmt(cx, AppText::ImageSaveFailed, &[("error", error)]);
        self.app
            .update(cx, |state, cx| state.toast(message, true, cx));
    }
}

/// Bytes and extension the store accepts for a clipboard image; formats it
/// does not take (BMP, TIFF…) are converted to PNG.
fn storable_image(bytes: &[u8], format: ImageFormat) -> Option<(Vec<u8>, &'static str)> {
    let ext = format.extension();
    if IMAGE_EXTENSIONS.contains(&ext) {
        return Some((bytes.to_vec(), ext));
    }
    let decoded = image::load_from_memory(bytes).ok()?;
    encode_png(&decoded).map(|png| (png, "png"))
}

/// Whether clipboard `text` is what was copied, rather than the bitmap that
/// came with it: any text but blank text or a lone link.
fn text_outranks_bitmap(text: &str) -> bool {
    let text = text.trim();
    let is_link = !text.contains(char::is_whitespace)
        && ["http:", "https:", "data:", "blob:", "file:"]
            .iter()
            .any(|scheme| {
                text.get(..scheme.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
            });
    !text.is_empty() && !is_link
}

/// The OS clipboard's text with Unix line endings, for when GPUI surfaces
/// only the bitmap.
fn os_clipboard_text() -> Option<String> {
    let text = arboard::Clipboard::new().ok()?.get_text().ok()?;
    Some(text.replace("\r\n", "\n"))
}

/// The OS clipboard's bitmap as PNG, read directly (GPUI's clipboard only
/// surfaces some image formats on some platforms).
fn os_clipboard_png() -> Option<Vec<u8>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let bitmap = clipboard.get_image().ok()?;
    let rgba = image::RgbaImage::from_raw(
        u32::try_from(bitmap.width).ok()?,
        u32::try_from(bitmap.height).ok()?,
        bitmap.bytes.into_owned(),
    )?;
    encode_png(&image::DynamicImage::ImageRgba8(rgba))
}

fn encode_png(image: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The lowercase extension of an image file the store accepts.
fn image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    IMAGE_EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_extensions_are_filtered() {
        assert_eq!(
            image_extension(Path::new("a/B.PNG")).as_deref(),
            Some("png")
        );
        assert_eq!(image_extension(Path::new("a/b.txt")), None);
        assert_eq!(image_extension(Path::new("noext")), None);
    }

    #[test]
    fn copied_text_outranks_the_bitmap_beside_it() {
        for text in [
            "1\t2\n3\t4\n",
            "A sentence from a document.",
            "see https://example.com/cat.png",
            "https://example.com/a\nhttps://example.com/b",
            "Note:",
            "圖片",
        ] {
            assert!(text_outranks_bitmap(text), "{text:?}");
        }
        for text in [
            "",
            " \n\t",
            "https://example.com/cat.png",
            "HTTP://example.com/cat?size=2\n",
            "data:image/png;base64,AAAA",
            "blob:https://example.com/1234",
            "file:///tmp/cat.png",
        ] {
            assert!(!text_outranks_bitmap(text), "{text:?}");
        }
    }

    #[test]
    fn storable_formats_pass_through() {
        let (bytes, ext) = storable_image(b"\x89PNG", ImageFormat::Png).expect("png");
        assert_eq!((bytes.as_slice(), ext), (&b"\x89PNG"[..], "png"));
        assert_eq!(storable_image(b"not a bmp", ImageFormat::Bmp), None);
    }
}
