//! Images in a note: they are pasted, picked as files or dropped, and end up in the store.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use floret_core::storage::{IMAGE_EXTENSIONS, MAX_IMAGE_BYTES};
use gpui_kit::{ClipboardEntry, ClipboardItem, Context, ExternalPaths, ImageFormat, Window};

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
        if let Some(reference) = self.store_image(bytes, ext, cx) {
            self.insert_text(&reference, window, cx);
        }
    }

    /// Stores image bytes and returns a Markdown reference to them.
    fn store_image(&self, bytes: &[u8], ext: &str, cx: &mut Context<Self>) -> Option<String> {
        let path = self
            .app
            .update(cx, |state, cx| state.save_pasted_image(bytes, ext, cx))?;
        Some(format!("![]({path})"))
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
                    self.insert_image_files(&images, window, cx);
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

    /// Inserts images, each of them in a line of its own.
    fn insert_image_files(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let references: Vec<_> = paths
            .iter()
            .filter_map(|path| self.store_image_file(path, cx))
            .collect();
        if !references.is_empty() {
            self.insert_text(&references.join("\n"), window, cx);
        }
    }

    fn store_image_file(&self, path: &Path, cx: &mut Context<Self>) -> Option<String> {
        let ext = image_extension(path)?;
        // The store refuses larger images anyway; refuse before loading one.
        match floret_core::storage::read_bounded(path, "image", MAX_IMAGE_BYTES) {
            Ok(bytes) => self.store_image(&bytes, &ext, cx),
            Err(error) => {
                self.toast_image_error(&error, cx);
                None
            }
        }
    }

    pub(super) fn pick_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = image_open_dialog(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(files) = dialog.pick_files().await else {
                return;
            };
            let paths: Vec<_> = files.iter().map(|file| file.path().to_path_buf()).collect();
            this.update_in(cx, |this, window, cx| {
                this.insert_image_files(&paths, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Files are dropped on the text: images go to that place in it.
    pub(super) fn on_files_dropped(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        self.editor.state.update(cx, |editor, cx| {
            let (at, _) = editor.index_for_mouse_position(position);
            editor.set_selected_range(at..at, cx);
        });
        self.take_files(files.paths(), window, cx);
    }

    /// Inserts the images among `files`, and has every other one become a note of its own.
    pub fn take_files(&mut self, files: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let has_note = self.note_id.is_some();
        let (images, others): (Vec<_>, Vec<_>) = files
            .iter()
            .cloned()
            .partition(|path| has_note && image_extension(path).is_some());
        self.insert_image_files(&images, window, cx);
        if !others.is_empty() {
            crate::commands::open_files(others, cx);
        }
    }

    /// Goes to the end of the text, for what is added while nobody sees where the cursor is.
    pub fn go_to_end(&self, cx: &mut Context<Self>) {
        self.editor.state.update(cx, |editor, cx| {
            let end = editor.value().len();
            editor.set_selected_range(end..end, cx);
        });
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
