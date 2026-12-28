//! The images of a note.
//!
//! `TextView` treats every image URL as a web address, so the preview brings its own
//! resolver. Only image files directly in the note's images folder load from disk; every
//! other `file:` URL a note may contain (`file:///etc/passwd`, `file://host/share/x.png`,
//! which would make Windows authenticate to that host) is refused without touching the file
//! system.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::nonpoison::Mutex;

use floret_core::storage::{IMAGES_DIR_NAME, MAX_IMAGE_BYTES, is_safe_image_file_name};
use floret_core::url::{percent_decode, percent_encode};
use gpui_kit::{Image, ImageCacheError, ImageFormat, ImageSource, SharedUri};

/// Larger files in the images folder are not shown: the store never writes
/// them, so one is not a pasted image.
const MAX_PREVIEW_IMAGE_BYTES: u64 = MAX_IMAGE_BYTES;

/// The file name of an `images/<file>` destination (optionally `./`-prefixed
/// or `<…>`-wrapped, percent-encoded, with a query or fragment), if it is a
/// plain image file name directly inside the images folder.
pub(super) fn local_image_name(raw: &str) -> Option<String> {
    let raw = raw
        .strip_prefix('<')
        .and_then(|inner| inner.strip_suffix('>'))
        .unwrap_or(raw);
    let raw = raw.trim_prefix("./");
    let rest = raw.strip_prefix(IMAGES_DIR_NAME)?.strip_prefix('/')?;
    image_name_in_url_path(rest)
}

/// The image file name a URL path segment encodes (percent-encoded, maybe
/// followed by a query or fragment), if it is safe to join onto the images
/// folder: one component, no traversal, an image extension, no device name
/// (see [`is_safe_image_file_name`]).
fn image_name_in_url_path(rest: &str) -> Option<String> {
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let name = percent_decode(rest)?;
    is_safe_image_file_name(&name).then_some(name)
}

/// `file:` URL of an absolute path. Backslashes become `/`, and everything
/// except unreserved characters, `/` and `:` is percent-encoded, so the URL
/// never ends a Markdown destination or an HTML attribute early.
pub(super) fn path_to_file_url(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let start = if normalized.starts_with("//") {
        "file:" // UNC: //server/share → file://server/share
    } else if normalized.starts_with('/') {
        "file://"
    } else {
        "file:///" // Drive path: C:/… → file:///C:/…
    };
    format!("{start}{}", percent_encode(&normalized, "/:"))
}

/// Whether `url` uses the `file:` scheme (in any letter case).
fn is_file_url(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

/// `data:` images decoded once per prepared note, so frames don't decode
/// (and re-upload) the same bytes again.
#[derive(Clone, Default)]
pub(super) struct DecodedImages(Arc<Mutex<HashMap<String, Arc<Image>>>>);

impl DecodedImages {
    fn get(&self, url: &str) -> Option<Arc<Image>> {
        let mut cache = self.0.lock();
        if let Some(image) = cache.get(url) {
            return Some(Arc::clone(image));
        }
        let image = Arc::new(decode_data_url(url)?);
        cache.insert(url.to_owned(), Arc::clone(&image));
        Some(image)
    }
}

/// The images of one prepared note that may load from disk, looked up once
/// per file name (the resolver runs on every frame).
#[derive(Clone)]
pub(super) struct LocalImages {
    images_dir: PathBuf,
    /// `file:` URL of `images_dir` with a trailing `/`, exactly as
    /// [`super::prepare`] writes it.
    url_prefix: Arc<str>,
    found: Arc<Mutex<HashMap<String, Option<PathBuf>>>>,
}

impl LocalImages {
    pub fn new(images_dir: PathBuf) -> Self {
        let url_prefix = images_url_prefix(&images_dir);
        Self {
            images_dir,
            url_prefix: url_prefix.into(),
            found: Arc::default(),
        }
    }

    fn resolve(&self, url: &str) -> Option<PathBuf> {
        let name = local_image_name_in(&self.url_prefix, url)?;
        let mut found = self.found.lock();
        found
            .entry(name)
            .or_insert_with_key(|name| {
                existing_image_file(self.images_dir.join(name), MAX_PREVIEW_IMAGE_BYTES)
            })
            .clone()
    }
}

/// The `file:` URL prefix of every image in `images_dir`.
fn images_url_prefix(images_dir: &Path) -> String {
    let mut prefix = path_to_file_url(&images_dir.to_string_lossy());
    prefix.push('/');
    prefix
}

/// The image file name `url` refers to inside the images folder whose URL
/// prefix is `url_prefix`: either a URL under that prefix, as rewritten by
/// [`super::prepare`], or a leftover `images/…` path. No I/O.
fn local_image_name_in(url_prefix: &str, url: &str) -> Option<String> {
    match url.strip_prefix(url_prefix) {
        Some(rest) => image_name_in_url_path(rest),
        None => local_image_name(url),
    }
}

/// `path` if it is a regular file (not a link, directory or device) of at
/// most `max_bytes`.
fn existing_image_file(path: PathBuf, max_bytes: u64) -> Option<PathBuf> {
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    (metadata.is_file() && metadata.len() <= max_bytes).then_some(path)
}

/// The file a preview may load for `url`, if any: see [`LocalImages`].
#[cfg(test)]
fn resolve_local_image(images_dir: &Path, url: &str, max_bytes: u64) -> Option<PathBuf> {
    let name = local_image_name_in(&images_url_prefix(images_dir), url)?;
    existing_image_file(images_dir.join(name), max_bytes)
}

/// Resolves the URLs of a prepared note: images in its images folder load
/// from disk, `data:` URLs decode inline, every other `file:` URL fails to
/// load, and anything else goes to GPUI's default loader.
pub(super) fn image_resolver(
    local: LocalImages,
    decoded: DecodedImages,
) -> impl Fn(&SharedUri) -> ImageSource + Send + Sync + 'static {
    move |uri| {
        let url: &str = uri.as_ref();
        if url.starts_with("data:") {
            if let Some(image) = decoded.get(url) {
                return ImageSource::from(image);
            }
        } else if let Some(path) = local.resolve(url) {
            return ImageSource::from(path);
        } else if is_file_url(url) {
            // Never a path: a UNC host would receive the user's Windows
            // credentials, and a device or huge file would hang the loader.
            return refused_image();
        }
        ImageSource::from(uri.clone())
    }
}

/// An image source that fails to load (the view shows its fallback).
fn refused_image() -> ImageSource {
    ImageSource::Custom(Arc::new(|_, _| {
        Some(Err(ImageCacheError::Asset(
            "only images in the note's images folder load from disk".into(),
        )))
    }))
}

/// Decodes `data:image/<type>[;base64],<data>`.
fn decode_data_url(url: &str) -> Option<Image> {
    let (header, data) = url.strip_prefix("data:")?.split_once(',')?;
    let mut params = header.split(';');
    let mime = params.next()?.trim();
    let base64 = params.any(|param| param.trim().eq_ignore_ascii_case("base64"));
    let format = ImageFormat::from_mime_type(mime)?;
    let bytes = if base64 {
        decode_base64(data)?
    } else {
        percent_decode(data)?.into_bytes()
    };
    Some(Image::from_bytes(format, bytes))
}

/// Standard or URL-safe base64; whitespace and padding are ignored.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        Some(u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        }))
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for byte in text.bytes() {
        if byte.is_ascii_whitespace() || byte == b'=' {
            continue;
        }
        buffer = (buffer << 6) | value(byte)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_urls_encode_every_path_form() {
        assert_eq!(
            path_to_file_url(r"C:\notes\images\x.png"),
            "file:///C:/notes/images/x.png"
        );
        assert_eq!(
            path_to_file_url("/home/ann/images/a b(1).png"),
            "file:///home/ann/images/a%20b%281%29.png"
        );
        assert_eq!(
            path_to_file_url("//server/share/x.png"),
            "file://server/share/x.png"
        );
        assert!(is_file_url("FILE:///x.png") && is_file_url("file:x"));
        assert!(!is_file_url("https://example.com/x.png") && !is_file_url("fil"));
    }

    /// A data folder with `images/cat.png` (and some decoys) in a temp dir.
    struct ImageFixture {
        _root: tempfile::TempDir,
        images: PathBuf,
    }

    impl ImageFixture {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("temp dir");
            let images = root.path().join("data").join(IMAGES_DIR_NAME);
            std::fs::create_dir_all(images.join("folder.png")).expect("images dir");
            std::fs::write(images.join("cat.png"), b"\x89PNG").expect("image");
            std::fs::write(images.join("notes.txt"), b"text").expect("non-image");
            // A sibling folder whose URL starts like the images folder's.
            let evil = root.path().join("data").join("images-evil");
            std::fs::create_dir_all(&evil).expect("sibling dir");
            std::fs::write(evil.join("x.png"), b"\x89PNG").expect("sibling image");
            std::fs::write(root.path().join("data").join("outside.png"), b"\x89PNG")
                .expect("outside image");
            Self {
                _root: root,
                images,
            }
        }

        fn url(&self, name: &str) -> String {
            format!("{}{name}", images_url_prefix(&self.images))
        }

        fn resolve(&self, url: &str) -> Option<PathBuf> {
            resolve_local_image(&self.images, url, MAX_PREVIEW_IMAGE_BYTES)
        }
    }

    #[test]
    fn rewritten_images_resolve_to_files_in_the_images_folder() {
        let fixture = ImageFixture::new();
        let expected = Some(fixture.images.join("cat.png"));
        // The URL that is written into what is shown of a note.
        let path = fixture.images.join("cat.png");
        let url = path_to_file_url(&path.to_string_lossy());
        assert_eq!(fixture.resolve(&url), expected);
        assert_eq!(fixture.resolve(&fixture.url("cat.png?v=2#top")), expected);
        // Leftover relative references get the same checks.
        assert_eq!(fixture.resolve("images/cat.png"), expected);
        assert_eq!(fixture.resolve("./images/cat.png"), expected);
    }

    #[test]
    fn other_file_urls_never_become_paths() {
        let fixture = ImageFixture::new();
        for url in [
            // A UNC host would receive the user's Windows credentials.
            "file://attacker.example/share/x.png".to_owned(),
            "file:////attacker.example/share/x.png".to_owned(),
            "file:///etc/passwd".to_owned(),
            "file:///C:/Windows/win.ini".to_owned(),
            "file:///dev/zero".to_owned(),
            // Traversal out of the images folder, plain and encoded.
            fixture.url("../outside.png"),
            fixture.url("%2E%2E/outside.png"),
            fixture.url("..%2Foutside.png"),
            fixture.url("..%5Coutside.png"),
            fixture.url("sub/cat.png"),
            "images/../outside.png".to_owned(),
            // A sibling folder sharing the prefix minus the separator.
            path_to_file_url(
                &fixture
                    .images
                    .with_file_name("images-evil")
                    .join("x.png")
                    .to_string_lossy(),
            ),
            // The folder itself, a directory, a non-image, a device name,
            // a missing file.
            fixture.url(""),
            fixture.url("folder.png"),
            fixture.url("notes.txt"),
            fixture.url("NUL.png"),
            fixture.url("missing.png"),
        ] {
            assert_eq!(fixture.resolve(&url), None, "{url}");
        }
    }

    #[test]
    fn oversized_images_are_not_loaded() {
        let fixture = ImageFixture::new();
        let url = fixture.url("cat.png");
        assert!(resolve_local_image(&fixture.images, &url, 4).is_some());
        assert_eq!(resolve_local_image(&fixture.images, &url, 3), None);
    }

    #[cfg(unix)]
    #[test]
    fn links_in_the_images_folder_are_not_followed() {
        let fixture = ImageFixture::new();
        std::os::unix::fs::symlink("/etc/passwd", fixture.images.join("link.png"))
            .expect("symlink");
        assert_eq!(fixture.resolve(&fixture.url("link.png")), None);
    }

    #[test]
    fn the_resolver_refuses_foreign_file_urls_without_a_path() {
        let fixture = ImageFixture::new();
        let resolver = image_resolver(
            LocalImages::new(fixture.images.clone()),
            DecodedImages::default(),
        );
        let resolve = |url: &str| resolver(&SharedUri::from(url.to_owned()));
        // `ImageSource` cannot be printed, so `assert_matches!` is not possible.
        assert!(matches!(
            resolve(&fixture.url("cat.png")),
            ImageSource::Resource(gpui_kit::Resource::Path(path)) if *path == *fixture.images.join("cat.png")
        ));
        for url in ["file://attacker.example/share/x.png", "FILE:///etc/passwd"] {
            let source = resolve(url);
            assert!(
                matches!(source, ImageSource::Custom(_)),
                "{url} must not load"
            );
        }
        assert!(matches!(
            resolve("https://example.com/x.png"),
            ImageSource::Resource(gpui_kit::Resource::Uri(_))
        ));
    }

    #[test]
    fn decodes_data_urls() {
        assert_eq!(decode_base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(decode_base64("aGVs bG8").as_deref(), Some(&b"hello"[..]));
        assert!(decode_base64("a*b").is_none());
        let image = decode_data_url("data:image/png;base64,iVBORw0KGgo=").expect("png");
        assert_eq!(image.format, ImageFormat::Png);
        assert!(decode_data_url("data:text/plain,hi").is_none());
    }
}
