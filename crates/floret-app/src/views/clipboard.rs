//! What there is on the clipboard that can go into a note.
//!
//! A clipboard may hold text and a bitmap of the same thing: Excel and Word add a picture of
//! the copied cells or words. Text therefore wins, unless it is only a link, which is what a
//! browser's "Copy image" may put beside the picture (its HTML is not exposed by GPUI). What
//! GPUI exposes differs: Windows gives both; macOS and Wayland already drop the bitmap when
//! there is text; X11 drops the text, so it is read from the OS clipboard here.

use std::io::Cursor;
use std::path::PathBuf;

use floret_core::storage::IMAGE_EXTENSIONS;
use gpui_kit::{ClipboardEntry, ClipboardItem, ImageFormat};

/// What somebody has copied, to make a note of it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Copied {
    Text(String),
    /// The bytes and the extension of an image, as the store accepts them.
    Image(Vec<u8>, &'static str),
    /// An image that Floret cannot read.
    UnknownImage,
    Files(Vec<PathBuf>),
}

/// What `item` holds, or `None` for nothing that one could make a note of.
pub(crate) fn copied(item: &ClipboardItem) -> Option<Copied> {
    let entries = item.entries();
    let files = entries.iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(files) => Some(files.paths().to_vec()),
        _ => None,
    });
    if let Some(files) = files.filter(|files| !files.is_empty()) {
        return Some(Copied::Files(files));
    }
    if let Some(text) = text_over_bitmap(item) {
        return Some(Copied::Text(text));
    }
    let image = entries.iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(image),
        _ => None,
    });
    if let Some(image) = image {
        let stored = storable_image(&image.bytes, image.format);
        return Some(stored.map_or(Copied::UnknownImage, |(bytes, ext)| {
            Copied::Image(bytes, ext)
        }));
    }
    let text = exposed_text(item).filter(|text| !text.trim().is_empty())?;
    Some(Copied::Text(text))
}

/// The text that is meant by `item`, though it holds a bitmap as well.
pub(crate) fn text_over_bitmap(item: &ClipboardItem) -> Option<String> {
    let has_bitmap = item
        .entries()
        .iter()
        .any(|entry| matches!(entry, ClipboardEntry::Image(_)));
    if !has_bitmap {
        return None;
    }
    let text = exposed_text(item).or_else(os_clipboard_text);
    text.filter(|text| text_outranks_bitmap(text))
}

/// The text that GPUI knows of. Not `ClipboardItem::text`, which also renders copied files
/// as text.
pub(crate) fn exposed_text(item: &ClipboardItem) -> Option<String> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::String(string) => Some(string.text().clone()),
        _ => None,
    })
}

/// Bytes and extension the store accepts for a clipboard image; formats it
/// does not take (BMP, TIFF…) are converted to PNG.
pub(crate) fn storable_image(bytes: &[u8], format: ImageFormat) -> Option<(Vec<u8>, &'static str)> {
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

/// The clipboard as the OS has it. Tests get none, not even to read it: it is that of whoever
/// runs them, and may hold anything.
fn os_clipboard() -> Option<arboard::Clipboard> {
    if cfg!(test) {
        return None;
    }
    arboard::Clipboard::new().ok()
}

/// The OS clipboard's text with Unix line endings, for when GPUI surfaces
/// only the bitmap.
fn os_clipboard_text() -> Option<String> {
    let text = os_clipboard()?.get_text().ok()?;
    Some(text.replace("\r\n", "\n"))
}

/// The OS clipboard's bitmap as PNG, read directly (GPUI's clipboard only
/// surfaces some image formats on some platforms).
pub(crate) fn os_clipboard_png() -> Option<Vec<u8>> {
    let bitmap = os_clipboard()?.get_image().ok()?;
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

#[cfg(test)]
mod tests {
    use gpui_kit::{ClipboardString, ExternalPaths, Image};

    use super::*;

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

    #[test]
    fn a_note_can_be_made_of_what_was_copied() {
        let text = |text: &str| ClipboardEntry::String(ClipboardString::new(text.to_owned()));
        let image = |format| ClipboardEntry::Image(Image::from_bytes(format, b"bytes".to_vec()));
        let files = |paths: &[&str]| {
            let paths = paths.iter().map(PathBuf::from).collect();
            ClipboardEntry::ExternalPaths(ExternalPaths(paths))
        };
        let copied = |entries: Vec<ClipboardEntry>| copied(&ClipboardItem { entries });
        let png = || Some(Copied::Image(b"bytes".to_vec(), "png"));

        assert_eq!(copied(vec![text("a")]), Some(Copied::Text("a".into())));
        assert_eq!(copied(vec![text(" \n")]), None);
        assert_eq!(copied(vec![]), None);
        let cells = vec![text("1\t2"), image(ImageFormat::Png)];
        assert_eq!(copied(cells), Some(Copied::Text("1\t2".into())));
        let from_browser = vec![text("https://a.example/b.png"), image(ImageFormat::Png)];
        assert_eq!(copied(from_browser), png());
        let unknown = vec![text("https://a.example/b"), image(ImageFormat::Bmp)];
        assert_eq!(copied(unknown), Some(Copied::UnknownImage));
        assert_eq!(
            copied(vec![files(&["a.md"]), text("a.md")]),
            Some(Copied::Files(vec!["a.md".into()]))
        );
    }
}
