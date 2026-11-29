//! Album artwork cache.
//!
//! Pictures are copied out of the music files (embedded art) and out of image
//! files next to them (folder art) into `<data dir>/Pulsar/art/`, one file per
//! distinct image, named after a hash of its bytes: `<blake3, 32 hex>.<ext>`.
//! An album whose 12 tracks embed the same cover is stored once. The database
//! stores that file name (`tracks.art_hash`, `folder_art.hash`) and the UI
//! loads it through the `art://` protocol (see `lib.rs`), so images never
//! travel over IPC.
//!
//! The cache can always be rebuilt from the music files: Force rescan clears it,
//! and every scan deletes files no track refers to any more, except images a
//! module is working with this session ([`ArtCache::pin`]: every picture of a
//! file, images imported for the Artwork Manager).

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

/// Extensions accepted as folder art, in order of preference.
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];

/// Ignore image files larger than this (not artwork; avoids reading huge files).
const MAX_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// What a module learns about a cached image.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    /// The cache file name; the frontend turns it into an `art://` URL.
    pub image: String,
    pub mime: &'static str,
    /// Pixels; 0 when the header can't be read.
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ArtCache {
    dir: PathBuf,
    /// Image sizes by cache name (names are content hashes, so they never change).
    sizes: Arc<Mutex<HashMap<String, (u32, u32, u64)>>>,
    /// Names [`ArtCache::retain`] keeps although nothing refers to them.
    pinned: Arc<Mutex<HashSet<String>>>,
}

impl ArtCache {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, sizes: Default::default(), pinned: Default::default() }
    }

    #[cfg(test)]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Store an image and return its cache file name. `None` when the bytes
    /// aren't a recognized image format.
    pub fn store(&self, data: &[u8]) -> std::io::Result<Option<String>> {
        let Some(ext) = sniff(data) else {
            return Ok(None);
        };
        let hash = blake3::hash(data).to_hex();
        let name = format!("{}.{ext}", &hash.as_str()[..32]);
        let path = self.dir.join(&name);
        if !path.exists() {
            std::fs::create_dir_all(&self.dir)?;
            // Write under a unique temporary name, then rename: scanner threads
            // may store the same image concurrently.
            let tmp = self.dir.join(format!(
                "{name}.{}-{:?}.tmp",
                std::process::id(),
                std::thread::current().id()
            ));
            {
                let mut f = std::fs::File::create(&tmp)?;
                f.write_all(data)?;
            }
            if let Err(e) = std::fs::rename(&tmp, &path) {
                let _ = std::fs::remove_file(&tmp);
                if !path.exists() {
                    return Err(e);
                }
            }
        }
        Ok(Some(name))
    }

    /// Store an image file (folder art).
    pub fn store_file(&self, path: &Path) -> std::io::Result<Option<String>> {
        if std::fs::metadata(path)?.len() > MAX_IMAGE_BYTES {
            return Ok(None);
        }
        self.store(&std::fs::read(path)?)
    }

    /// Path of a cached image, if `name` is a cache file name (never a path
    /// outside the cache).
    pub fn path_of(&self, name: &str) -> Option<PathBuf> {
        is_cache_name(name).then(|| self.dir.join(name))
    }

    /// Keep `name` until Pulsar quits even if no track refers to it.
    pub fn pin(&self, name: &str) {
        self.pinned.lock().unwrap_or_else(|p| p.into_inner()).insert(name.to_string());
    }

    /// The bytes of a cached image.
    pub fn read(&self, name: &str) -> std::io::Result<Vec<u8>> {
        let path = self
            .path_of(name)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("\"{name}\" isn't an artwork image")))?;
        std::fs::read(path)
    }

    /// Format, pixel size and file size of a cached image; `None` when it
    /// isn't in the cache. Only the image header is decoded.
    pub fn info(&self, name: &str) -> Option<ImageInfo> {
        let path = self.path_of(name)?;
        let cached = self.sizes.lock().unwrap_or_else(|p| p.into_inner()).get(name).copied();
        let (width, height, bytes) = match cached {
            Some(size) => size,
            None => {
                let bytes = std::fs::metadata(&path).ok()?.len();
                let (width, height) = image::ImageReader::open(&path)
                    .ok()
                    .and_then(|r| r.with_guessed_format().ok())
                    .and_then(|r| r.into_dimensions().ok())
                    .unwrap_or((0, 0));
                self.sizes.lock().unwrap_or_else(|p| p.into_inner()).insert(name.to_string(), (width, height, bytes));
                (width, height, bytes)
            }
        };
        Some(ImageInfo { image: name.to_string(), mime: mime_type(name), width, height, bytes })
    }

    /// Delete every cached image (Force rescan), pinned ones included.
    pub fn clear(&self) {
        self.pinned.lock().unwrap_or_else(|p| p.into_inner()).clear();
        self.retain(&HashSet::new());
    }

    /// Delete cached images that aren't in `keep` or pinned (and stale
    /// temporary files).
    pub fn retain(&self, keep: &HashSet<String>) -> usize {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return 0;
        };
        let pinned = self.pinned.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut removed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = is_cache_name(&name) || name.ends_with(".tmp");
            if ours && !keep.contains(&name) && !pinned.contains(&name) && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
        removed
    }
}

/// `<32 lowercase hex>.<image extension>`.
pub fn is_cache_name(name: &str) -> bool {
    let Some((hash, ext)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 32
        && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && ["jpg", "png", "gif", "webp", "bmp"].contains(&ext)
}

/// Image format (cache extension) from the first bytes.
pub fn sniff(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("webp")
    } else if data.starts_with(b"BM") && data.len() > 26 {
        Some("bmp")
    } else {
        None
    }
}

/// MIME type of a cache file name.
pub fn mime_type(name: &str) -> &'static str {
    match name.rsplit('.').next() {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "application/octet-stream",
    }
}

/// Rank of an image file as folder art: lower is better. `None` when its name
/// isn't one of `names` (compared without extension, case-insensitively) or
/// its extension isn't an image.
pub fn folder_art_rank(file_name: &str, names: &[String]) -> Option<(usize, usize)> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    let ext_rank = IMAGE_EXTENSIONS
        .iter()
        .position(|e| e.eq_ignore_ascii_case(ext))?;
    let name_rank = names.iter().position(|n| n.eq_ignore_ascii_case(stem))?;
    Some((name_rank, ext_rank))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn temp_cache(tag: &str) -> ArtCache {
        let dir = std::env::temp_dir().join(format!("pulsar-art-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        ArtCache::new(dir)
    }

    #[test]
    fn identical_images_are_stored_once() {
        let cache = temp_cache("dedup");
        let a = cache.store(PNG).unwrap().unwrap();
        let b = cache.store(PNG).unwrap().unwrap();
        assert_eq!(a, b);
        assert!(a.ends_with(".png"));
        assert!(cache.path_of(&a).unwrap().exists());
        assert_eq!(std::fs::read_dir(cache.dir()).unwrap().count(), 1);

        assert_eq!(cache.store(b"not an image").unwrap(), None);

        assert_eq!(cache.retain(&HashSet::from([a.clone()])), 0);
        cache.pin(&a);
        assert_eq!(cache.retain(&HashSet::new()), 0, "pinned");
        cache.clear();
        assert!(!cache.path_of(&a).unwrap().exists());
        let _ = std::fs::remove_dir_all(cache.dir());
    }

    #[test]
    fn cache_names_cannot_escape_the_cache() {
        let cache = temp_cache("names");
        assert!(cache.path_of("../library.db").is_none());
        assert!(cache.path_of("0123456789abcdef0123456789abcdef.exe").is_none());
        assert!(cache.path_of("0123456789abcdef0123456789abcdef.jpg").is_some());
    }

    #[test]
    fn folder_art_ranking() {
        let names: Vec<String> = vec!["cover".into(), "folder".into()];
        assert_eq!(folder_art_rank("Cover.JPG", &names), Some((0, 0)));
        assert_eq!(folder_art_rank("folder.png", &names), Some((1, 2)));
        assert_eq!(folder_art_rank("cover.txt", &names), None);
        assert_eq!(folder_art_rank("back.jpg", &names), None);
        assert!(folder_art_rank("cover.jpg", &names) < folder_art_rank("cover.png", &names));
    }
}
