//! Embedded pictures and folder images (v0.4, the Artwork Manager).
//!
//! Picture writes are one more kind of tag edit ([`tag_writer::Edit::Pictures`]):
//! a [`PictureAction`] ("make this image the front cover", "remove the back
//! covers", "shrink pictures above 1000 px") is turned into the complete list
//! of pictures the file's tag should hold ([`resolve`]) once the tag writer
//! knows which tag it writes into, then written and checked like any other
//! edit: the read-back must hold exactly those pictures, and every other tag
//! value and the audio must be unchanged.
//!
//! Images are referred to by their art cache name (`<hash>.jpg`): every
//! picture of a file, the folder images and images a module imports (a file
//! the user picked, the clipboard, a dropped file) are copied into the cache
//! first, so a module never handles paths.
//!
//! Folder images ([`save_folder_image`]) are a separate kind of library write:
//! a temporary file in the folder renamed into place; an image that would be
//! replaced (or would keep winning over the new one) goes to the recycle bin.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lofty::picture::{Picture, PictureType};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::library::art::{self, ArtCache, ImageInfo};
use crate::library::db::{self, FolderArt};
use crate::library::favorites::FavoriteTag;
use crate::library::scanner;
use crate::state::AppState;

/// Largest picture Pulsar embeds or imports.
pub const MAX_PICTURE_BYTES: usize = 16 * 1024 * 1024;

/// Largest image a module can hand over for import (before conversion).
pub const MAX_IMPORT_BYTES: usize = 32 * 1024 * 1024;

/// Picture types by API name, in ID3v2 order.
pub const PICTURE_TYPES: &[(&str, PictureType)] = &[
    ("other", PictureType::Other),
    ("icon", PictureType::Icon),
    ("other-icon", PictureType::OtherIcon),
    ("front", PictureType::CoverFront),
    ("back", PictureType::CoverBack),
    ("leaflet", PictureType::Leaflet),
    ("media", PictureType::Media),
    ("lead-artist", PictureType::LeadArtist),
    ("artist", PictureType::Artist),
    ("conductor", PictureType::Conductor),
    ("band", PictureType::Band),
    ("composer", PictureType::Composer),
    ("lyricist", PictureType::Lyricist),
    ("recording-location", PictureType::RecordingLocation),
    ("during-recording", PictureType::DuringRecording),
    ("during-performance", PictureType::DuringPerformance),
    ("screen-capture", PictureType::ScreenCapture),
    ("bright-fish", PictureType::BrightFish),
    ("illustration", PictureType::Illustration),
    ("band-logo", PictureType::BandLogo),
    ("publisher-logo", PictureType::PublisherLogo),
];

pub fn type_name(t: PictureType) -> &'static str {
    PICTURE_TYPES.iter().find(|(_, p)| *p == t).map_or("other", |(n, _)| n)
}

pub fn parse_type(name: &str) -> Result<PictureType, String> {
    PICTURE_TYPES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, t)| *t)
        .ok_or_else(|| format!("\"{name}\" is not a picture type (front, back, artist, …)"))
}

/// One picture of a tag, to write or as read.
#[derive(Debug, Clone)]
pub struct NewPicture {
    pub pic_type: PictureType,
    pub mime: String,
    pub description: String,
    pub data: Arc<Vec<u8>>,
}

impl NewPicture {
    fn from_lofty(p: &Picture) -> Self {
        Self {
            pic_type: p.pic_type(),
            mime: p.mime_type().map(|m| m.as_str().to_string()).unwrap_or_default(),
            description: p.description().unwrap_or_default().to_string(),
            data: Arc::new(p.data().to_vec()),
        }
    }

    /// Whether this is the image stored in the cache under `name`.
    fn is_image(&self, name: &str) -> bool {
        let hex = blake3::hash(&self.data).to_hex();
        name.split_once('.').is_some_and(|(h, _)| h == &hex.as_str()[..32])
    }
}

/// What a `library.writePictures` call does to each file's embedded pictures.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PictureAction {
    /// Embed `image` as a picture of `type` (default front cover), replacing
    /// the pictures of that type, or every picture with `replace_all`. A front
    /// cover goes first.
    Set {
        image: String,
        #[serde(default = "front", rename = "type")]
        pic_type: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        replace_all: bool,
    },
    /// Remove the pictures of `types` or with the content of `images`; every
    /// picture when neither is given.
    Remove {
        #[serde(default)]
        types: Option<Vec<String>>,
        #[serde(default)]
        images: Option<Vec<String>>,
    },
    /// Give a picture `type`: the one with the content of `image`, else the
    /// one shown as the cover (the front cover, else the first picture). A new
    /// front cover turns other front covers into "other".
    SetType {
        #[serde(default)]
        image: Option<String>,
        #[serde(rename = "type")]
        pic_type: String,
    },
    /// Re-encode pictures whose longest side is above `max_size` px as JPEG
    /// at `quality` (1–100), fitted into `max_size` (only those with the
    /// content of `images`, when given).
    Resize {
        max_size: u32,
        quality: u8,
        #[serde(default)]
        images: Option<Vec<String>>,
    },
}

fn front() -> String {
    "front".into()
}

impl PictureAction {
    /// Check the arguments (types, sizes, that images are in the cache).
    pub fn check(&self, cache: &ArtCache) -> Result<(), String> {
        let image_ok = |name: &str| -> Result<(), String> {
            match cache.path_of(name) {
                Some(p) if p.exists() => Ok(()),
                _ => Err(format!("\"{name}\" isn't an image Pulsar knows (import it first)")),
            }
        };
        match self {
            PictureAction::Set { image, pic_type, description, .. } => {
                parse_type(pic_type)?;
                image_ok(image)?;
                if !matches!(art::mime_type(image), "image/jpeg" | "image/png") {
                    return Err("embedded pictures must be JPEG or PNG images".into());
                }
                if description.contains('\0') || description.chars().count() > 200 {
                    return Err("descriptions are limited to 200 characters without NUL".into());
                }
                let size = std::fs::metadata(cache.path_of(image).unwrap_or_default()).map(|m| m.len()).unwrap_or(0);
                if size as usize > MAX_PICTURE_BYTES {
                    return Err("the image is larger than 16 MB; resize it first".into());
                }
            }
            PictureAction::Remove { types, .. } => {
                for t in types.iter().flatten() {
                    parse_type(t)?;
                }
            }
            PictureAction::SetType { image, pic_type } => {
                parse_type(pic_type)?;
                if let Some(image) = image {
                    if !art::is_cache_name(image) {
                        return Err(format!("\"{image}\" isn't an image name"));
                    }
                }
            }
            PictureAction::Resize { max_size, quality, .. } => {
                if !(16..=10_000).contains(max_size) {
                    return Err("the maximum size must be between 16 and 10000 px".into());
                }
                if !(1..=100).contains(quality) {
                    return Err("the JPEG quality must be between 1 and 100".into());
                }
            }
        }
        Ok(())
    }

    /// For logs: "set the front cover", "removed every picture".
    pub fn describe(&self) -> String {
        match self {
            PictureAction::Set { pic_type, replace_all: true, .. } => format!("replaced every picture with a {} picture", label(pic_type)),
            PictureAction::Set { pic_type, .. } => format!("set the {} picture", label(pic_type)),
            PictureAction::Remove { types: None, images: None } => "removed every embedded picture".into(),
            PictureAction::Remove { .. } => "removed embedded pictures".into(),
            PictureAction::SetType { pic_type, .. } => format!("set a picture's type to {}", label(pic_type)),
            PictureAction::Resize { max_size, quality, .. } => format!("resized pictures to {max_size} px (JPEG quality {quality})"),
        }
    }
}

fn label(type_name: &str) -> String {
    match type_name {
        "front" => "front cover".into(),
        "back" => "back cover".into(),
        t => t.replace('-', " "),
    }
}

/// The complete list of pictures a tag holds after `action`, given what it
/// holds now. `typed` is false for MP4, whose pictures have no type (all read
/// as "other"; the first one is the cover). `image` is the content of the
/// action's image ([`PictureAction::Set`]).
pub fn resolve(action: &PictureAction, current: &[Picture], typed: bool, image: Option<&Arc<Vec<u8>>>) -> Result<Vec<NewPicture>, String> {
    let mut list: Vec<NewPicture> = current.iter().map(NewPicture::from_lofty).collect();
    // The picture shown as the cover: the first front cover, else the first.
    let cover_index = |list: &[NewPicture]| -> Option<usize> {
        let front = typed.then(|| list.iter().position(|p| p.pic_type == PictureType::CoverFront)).flatten();
        front.or((!list.is_empty()).then_some(0))
    };
    match action {
        PictureAction::Set { image: name, pic_type, description, replace_all } => {
            let t = parse_type(pic_type)?;
            let data = image.ok_or("the image wasn't loaded")?;
            let new = NewPicture {
                pic_type: if typed { t } else { PictureType::Other },
                mime: art::mime_type(name).to_string(),
                description: if typed { description.clone() } else { String::new() },
                data: data.clone(),
            };
            if *replace_all {
                list.clear();
            } else if typed {
                list.retain(|p| p.pic_type != t);
            } else if t == PictureType::CoverFront && !list.is_empty() {
                list.remove(0);
            }
            if t == PictureType::CoverFront {
                list.insert(0, new);
            } else {
                list.push(new);
            }
        }
        PictureAction::Remove { types, images } => {
            if types.is_none() && images.is_none() {
                list.clear();
            } else {
                let types: Vec<PictureType> = types.iter().flatten().map(|t| parse_type(t)).collect::<Result<_, _>>()?;
                let keep: Vec<NewPicture> = list
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        let by_type = types.iter().any(|t| {
                            if typed {
                                p.pic_type == *t
                            } else {
                                // MP4: "front" is the first picture, "other" any.
                                (*t == PictureType::CoverFront && *i == 0) || *t == PictureType::Other
                            }
                        });
                        let by_image = images.iter().flatten().any(|name| p.is_image(name));
                        !(by_type || by_image)
                    })
                    .map(|(_, p)| p.clone())
                    .collect();
                list = keep;
            }
        }
        PictureAction::SetType { image, pic_type } => {
            if !typed {
                return Ok(list); // nothing to change: MP4 pictures have no type
            }
            let t = parse_type(pic_type)?;
            let target = match image {
                Some(name) => list.iter().position(|p| p.is_image(name)),
                None => cover_index(&list),
            };
            if let Some(i) = target {
                if t == PictureType::CoverFront {
                    for (j, p) in list.iter_mut().enumerate() {
                        if j != i && p.pic_type == PictureType::CoverFront {
                            p.pic_type = PictureType::Other;
                        }
                    }
                }
                list[i].pic_type = t;
            }
        }
        PictureAction::Resize { max_size, quality, images } => {
            for p in list.iter_mut() {
                if images.as_ref().is_some_and(|names| !names.iter().any(|n| p.is_image(n))) {
                    continue;
                }
                if let Some(data) = resize_cached(&p.data, *max_size, *quality)? {
                    p.data = data;
                    p.mime = "image/jpeg".into();
                }
            }
        }
    }
    Ok(list)
}

// ---------------------------------------------------------------------------
// Image processing
// ---------------------------------------------------------------------------

/// `data` re-encoded as JPEG at `quality`, fitted into `max_size` × `max_size`
/// px; `None` when the image already fits (it is left as it is).
pub fn resize_jpeg(data: &[u8], max_size: u32, quality: u8) -> Result<Option<Vec<u8>>, String> {
    let reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| format!("the image can't be read: {e}"))?;
    if w.max(h) <= max_size {
        return Ok(None);
    }
    let img = image::load_from_memory(data).map_err(|e| format!("the image can't be decoded: {e}"))?;
    let resized = img.resize(max_size, max_size, image::imageops::FilterType::Lanczos3);
    encode_jpeg(&resized, quality).map(Some)
}

fn encode_jpeg(img: &image::DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
        .encode_image(&rgb)
        .map_err(|e| format!("the image can't be encoded: {e}"))?;
    Ok(out)
}

/// The same picture is usually embedded in every track of an album: keep the
/// last few results so each is resized once.
fn resize_cached(data: &Arc<Vec<u8>>, max_size: u32, quality: u8) -> Result<Option<Arc<Vec<u8>>>, String> {
    type Key = ([u8; 32], u32, u8);
    static RECENT: Mutex<VecDeque<(Key, Option<Arc<Vec<u8>>>)>> = Mutex::new(VecDeque::new());
    let key = (*blake3::hash(data).as_bytes(), max_size, quality);
    if let Some((_, out)) = RECENT.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(k, _)| *k == key) {
        return Ok(out.clone());
    }
    let out = resize_jpeg(data, max_size, quality)?.map(Arc::new);
    let mut recent = RECENT.lock().unwrap_or_else(|p| p.into_inner());
    if recent.len() >= 4 {
        recent.pop_front();
    }
    recent.push_back((key, out.clone()));
    Ok(out)
}

/// Store an image a module hands over (file, clipboard, drop) in the cache
/// and pin it. JPEG and PNG are kept as they are; WebP, GIF and BMP become
/// PNG, so every imported image can be embedded in any format.
pub fn import(cache: &ArtCache, data: &[u8]) -> Result<ImageInfo, String> {
    if data.len() > MAX_IMPORT_BYTES {
        return Err("the image is larger than 32 MB".into());
    }
    let data = match art::sniff(data) {
        Some("jpg" | "png") => data.to_vec(),
        Some(_) => {
            let img = image::load_from_memory(data).map_err(|e| format!("the image can't be decoded: {e}"))?;
            let mut out = Vec::new();
            img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
            out
        }
        None => return Err("not a supported image (JPEG, PNG, WebP, GIF or BMP)".into()),
    };
    store_pinned(cache, &data)
}

/// Store bytes known to be an image and pin them.
pub fn store_pinned(cache: &ArtCache, data: &[u8]) -> Result<ImageInfo, String> {
    let name = cache
        .store(data)
        .map_err(|e| format!("could not store the image: {e}"))?
        .ok_or("not a supported image")?;
    cache.pin(&name);
    cache.info(&name).ok_or_else(|| "the image went missing from the cache".into())
}

/// `images.resize`: a copy of a cached image fitted into `max_size` as JPEG
/// (the image itself when it already fits).
pub fn resize_image(cache: &ArtCache, name: &str, max_size: u32, quality: u8) -> Result<ImageInfo, String> {
    PictureAction::Resize { max_size, quality, images: None }.check(cache)?;
    let data = cache.read(name).map_err(|e| format!("could not read the image: {e}"))?;
    match resize_jpeg(&data, max_size, quality)? {
        Some(out) => store_pinned(cache, &out),
        None => cache.info(name).ok_or_else(|| "the image went missing from the cache".into()),
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// One embedded picture, as `library.getPictures` returns it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiPicture {
    #[serde(rename = "type")]
    pub pic_type: &'static str,
    pub description: String,
    #[serde(flatten)]
    pub info: ImageInfo,
}

/// A folder image, as `library.getPictures` returns it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiFolderImage {
    pub path: String,
    #[serde(flatten)]
    pub info: ImageInfo,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTrackPictures {
    pub track_id: i64,
    /// Every embedded picture of every tag, in file order.
    pub pictures: Vec<ApiPicture>,
    /// The image the library uses as the folder image of the track's folder.
    pub folder_image: Option<ApiFolderImage>,
    /// Why the file couldn't be read (its pictures are then empty).
    pub error: Option<String>,
}

/// `library.getPictures`: every embedded picture (copied into the cache and
/// pinned, so their URLs stay valid this session) and the folder image.
pub fn get_pictures(state: &AppState, ids: &[i64]) -> AppResult<Vec<ApiTrackPictures>> {
    state.ensure_db()?;
    let conn = state.db.open()?;
    let folders = db::load_folder_art(&conn)?;
    let mut out = Vec::new();
    for &id in ids {
        let Some(track) = db::get_track_file(&conn, id)? else { continue };
        let mut entry = ApiTrackPictures { track_id: id, pictures: Vec::new(), folder_image: None, error: None };
        match scanner::file_pictures(Path::new(&track.path)) {
            Ok(list) => {
                for p in list.iter().map(|(_, p)| p) {
                    match store_pinned(&state.art, p.data()) {
                        Ok(info) => entry.pictures.push(ApiPicture {
                            pic_type: type_name(p.pic_type()),
                            description: p.description().unwrap_or_default().to_string(),
                            info,
                        }),
                        Err(e) => entry.error = Some(format!("a picture can't be shown: {e}")),
                    }
                }
            }
            Err(e) => entry.error = Some(e),
        }
        if let Some(row) = folders.get(db::track_dir(&track.path)) {
            if let Some(info) = state.art.info(&row.hash) {
                entry.folder_image = Some(ApiFolderImage { path: row.path.clone(), info });
            }
        }
        out.push(entry);
    }
    Ok(out)
}

/// Per track: the embedded cover and the folder image (cache names), for an
/// overview of the whole library (`library.getArtSources`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiArtSources {
    pub track_id: i64,
    pub embedded: Option<String>,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiArtOverview {
    pub tracks: Vec<ApiArtSources>,
    /// Every image named in `tracks`.
    pub images: HashMap<String, ImageInfo>,
}

pub fn art_overview(state: &AppState, ids: Option<&[i64]>) -> AppResult<ApiArtOverview> {
    state.ensure_db()?;
    let conn = state.db.open()?;
    let folders = db::load_folder_art(&conn)?;
    let wanted: Option<HashSet<i64>> = ids.map(|ids| ids.iter().copied().collect());
    let mut stmt = conn.prepare("SELECT id, path, art_hash FROM tracks ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
    let mut tracks = Vec::new();
    let mut images = HashMap::new();
    for row in rows {
        let (id, path, embedded) = row?;
        if wanted.as_ref().is_some_and(|w| !w.contains(&id)) {
            continue;
        }
        let folder = folders.get(db::track_dir(&path)).map(|f| f.hash.clone());
        for name in embedded.iter().chain(folder.iter()) {
            if !images.contains_key(name) {
                if let Some(info) = state.art.info(name) {
                    images.insert(name.clone(), info);
                }
            }
        }
        tracks.push(ApiArtSources { track_id: id, embedded, folder });
    }
    Ok(ApiArtOverview { tracks, images })
}

// ---------------------------------------------------------------------------
// Folder images
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderImageResult {
    /// Images written.
    pub written: Vec<String>,
    /// Files moved to the recycle bin.
    pub recycled: Vec<String>,
    /// Without `replace`: folders where an image would be replaced or would
    /// keep being used instead (nothing was written there); the file that is
    /// in the way.
    pub existing: Vec<String>,
    /// `[folder, reason]`.
    pub failed: Vec<(String, String)>,
    /// Tracks whose artwork changed.
    pub updated: Vec<i64>,
}

/// Write `image` as the folder image of every folder holding one of the
/// tracks: `<first folder image name>.<jpg|png>` (Settings › Library ›
/// Artwork). Folders where an image would be replaced or would still win
/// over the new one are listed in `existing` and left alone unless `replace`
/// is set; then those files go to the recycle bin first.
pub fn save_folder_image(app: &AppHandle, ids: &[i64], image: &str, replace: bool) -> AppResult<FolderImageResult> {
    let state = app.state::<AppState>();
    state.ensure_db()?;
    let ext = match art::mime_type(image) {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => return Err(AppError::Other("folder images must be JPEG or PNG images".into())),
    };
    let data = state.art.read(image).map_err(|e| AppError::Other(format!("could not read the image: {e}")))?;
    let (names, art_sources, favorite) = {
        let config = state.config.read();
        (
            config.library.art_file_names.clone(),
            config.library.art_sources.clone(),
            FavoriteTag::from_config(&config.library.favorites),
        )
    };
    let stem = names.first().cloned().unwrap_or_else(|| "cover".into());
    let file_name = format!("{stem}.{ext}");
    let new_rank = art::folder_art_rank(&file_name, &names);

    let _writers = crate::library::tag_writer::lock_writers();
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library; try again when the scan finishes".into()));
    }
    let library = state.scanner.lock_library();
    let conn = state.db.open()?;
    let mut rows = db::load_folder_art(&conn)?;

    // Folders in the order of the tracks.
    let mut dirs: Vec<String> = Vec::new();
    for &id in ids {
        if let Some(track) = db::get_track_file(&conn, id)? {
            let dir = db::track_dir(&track.path).to_string();
            if !dir.is_empty() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    let mut result = FolderImageResult::default();
    let mut changed_dirs = Vec::new();
    for dir in dirs {
        let target = Path::new(&dir).join(&file_name);
        // In the way: the file itself, and a current folder image that ranks
        // ahead of the new name (it would still be used).
        let mut in_way: Vec<PathBuf> = Vec::new();
        in_way.extend(existing_files(&target));
        if let Some(row) = rows.get(&dir) {
            let current = PathBuf::from(&row.path);
            let current_rank = current.file_name().and_then(|n| n.to_str()).and_then(|n| art::folder_art_rank(n, &names));
            let wins = match (current_rank, new_rank) {
                (Some(c), Some(n)) => c < n,
                _ => false,
            };
            if wins && current.exists() && !in_way.iter().any(|p| same_path(p, &current)) {
                in_way.push(current);
            }
        }
        if let [only] = in_way.as_slice() {
            if same_path(only, &target) && std::fs::read(only).is_ok_and(|b| b == data) {
                continue; // the same image is already there
            }
        }
        if !in_way.is_empty() && !replace {
            result.existing.extend(in_way.iter().map(|p| p.to_string_lossy().into_owned()));
            continue;
        }
        match write_folder_image(&target, &data, &in_way) {
            Ok(recycled) => {
                result.recycled.extend(recycled);
                result.written.push(target.to_string_lossy().into_owned());
                let meta = std::fs::metadata(&target)?;
                let row = FolderArt {
                    path: target.to_string_lossy().into_owned(),
                    size: meta.len() as i64,
                    mtime: scanner::mtime_ms(&meta),
                    hash: image.to_string(),
                };
                db::set_folder_art(&conn, &dir, &row)?;
                rows.insert(dir.clone(), row);
                changed_dirs.push(dir);
            }
            Err(e) => result.failed.push((dir, e)),
        }
    }

    // Tracks in the changed folders get their new artwork.
    let mut summaries = Vec::new();
    if !changed_dirs.is_empty() {
        let mut stmt = conn.prepare("SELECT id, path FROM tracks")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, path) = row?;
            if changed_dirs.iter().any(|d| d == db::track_dir(&path)) {
                if let Some(s) = db::get_track_summary(&conn, id, &art_sources)? {
                    summaries.push(s);
                }
            }
        }
        db::mark_favorites(&conn, &mut summaries, favorite.as_ref())?;
    }
    drop(library);
    result.updated = summaries.iter().map(|s| s.id).collect();
    for path in &result.written {
        log::info!("folder image written: {path}");
    }
    if !summaries.is_empty() {
        let _ = app.emit("library:tracks_upserted", &summaries);
    }
    Ok(result)
}

/// `target` as it exists on disk (any letter case). A case-sensitive file system
/// can hold several; each must go to the recycle bin or the rename replaces it.
fn existing_files(target: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name().and_then(|n| n.to_str())) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|e| e.path())
        .collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Temporary file next to `target`, files in the way to the recycle bin,
/// then the rename. Returns the recycled paths.
fn write_folder_image(target: &Path, data: &[u8], in_way: &[PathBuf]) -> Result<Vec<String>, String> {
    let dir = target.parent().ok_or("no folder")?;
    let tmp = dir.join(format!(
        "{}.pulsar-tmp",
        target.file_name().and_then(|n| n.to_str()).unwrap_or("cover")
    ));
    std::fs::write(&tmp, data).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
    let mut recycled = Vec::new();
    for p in in_way {
        if let Err(e) = trash::delete(p) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("could not move {} to the recycle bin: {e}", p.display()));
        }
        recycled.push(p.to_string_lossy().into_owned());
    }
    if let Err(e) = std::fs::rename(&tmp, target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not save {}: {e}", target.display()));
    }
    Ok(recycled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])));
        encode_jpeg(&img, 90).unwrap()
    }

    fn pic(t: PictureType, data: Vec<u8>) -> Picture {
        Picture::new_unchecked(t, Some(lofty::picture::MimeType::Jpeg), None, data)
    }

    fn temp_cache(tag: &str) -> ArtCache {
        let dir = std::env::temp_dir().join(format!("pulsar-pictures-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        ArtCache::new(dir)
    }

    #[test]
    fn every_spelling_of_a_folder_image_is_in_the_way() {
        let dir = std::env::temp_dir().join(format!("pulsar-pictures-test-spellings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cover.jpg"), b"one").unwrap();
        std::fs::write(dir.join("cover.jpg"), b"two").unwrap();
        std::fs::write(dir.join("other.jpg"), b"three").unwrap();
        // Three files on a case-sensitive file system, two on Windows or FAT/exFAT.
        let spellings = std::fs::read_dir(&dir).unwrap().count() - 1;
        assert_eq!(existing_files(&dir.join("cover.jpg")).len(), spellings);
        assert_eq!(existing_files(&dir.join("COVER.JPG")).len(), spellings);
        assert!(existing_files(&dir.join("missing.jpg")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn actions_resolve_to_picture_lists() {
        let cache = temp_cache("resolve");
        let cover = store_pinned(&cache, &jpeg(40, 40)).unwrap();
        let data = Arc::new(cache.read(&cover.image).unwrap());
        let img = Some(&data);
        let old_front = jpeg(10, 10);
        let back = jpeg(12, 12);
        let current = vec![pic(PictureType::CoverFront, old_front.clone()), pic(PictureType::CoverBack, back.clone())];
        let set = |replace_all| PictureAction::Set { image: cover.image.clone(), pic_type: "front".into(), description: String::new(), replace_all };

        let list = resolve(&set(false), &current, true, img).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].pic_type, PictureType::CoverFront);
        assert!(list[0].is_image(&cover.image));
        assert_eq!(list[1].pic_type, PictureType::CoverBack);
        assert_eq!(resolve(&set(true), &current, true, img).unwrap().len(), 1);

        // MP4: no types, the first picture is the cover.
        let mp4 = vec![pic(PictureType::Other, old_front.clone()), pic(PictureType::Other, back.clone())];
        let list = resolve(&set(false), &mp4, false, img).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].is_image(&cover.image));
        assert_eq!(*list[1].data, back);

        let remove_back = PictureAction::Remove { types: Some(vec!["back".into()]), images: None };
        assert_eq!(resolve(&remove_back, &current, true, img).unwrap().len(), 1);
        let remove_all = PictureAction::Remove { types: None, images: None };
        assert!(resolve(&remove_all, &current, true, img).unwrap().is_empty());

        let others = vec![pic(PictureType::Other, old_front.clone()), pic(PictureType::CoverBack, back.clone())];
        let to_front = PictureAction::SetType { image: None, pic_type: "front".into() };
        let list = resolve(&to_front, &others, true, img).unwrap();
        assert_eq!(list[0].pic_type, PictureType::CoverFront);
        assert_eq!(list[1].pic_type, PictureType::CoverBack);

        let big = vec![pic(PictureType::CoverFront, jpeg(1200, 600))];
        let shrink = PictureAction::Resize { max_size: 500, quality: 85, images: None };
        let list = resolve(&shrink, &big, true, img).unwrap();
        let decoded = image::load_from_memory(&list[0].data).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (500, 250));
        let small = vec![pic(PictureType::CoverFront, jpeg(300, 300))];
        assert_eq!(*resolve(&shrink, &small, true, img).unwrap()[0].data, *small[0].data());
    }

    #[test]
    fn imports_convert_to_embeddable_formats() {
        let cache = temp_cache("import");
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(64, 48, image::Rgba([1, 2, 3, 255])));
        let mut bmp = Vec::new();
        img.write_to(&mut Cursor::new(&mut bmp), image::ImageFormat::Bmp).unwrap();
        let info = import(&cache, &bmp).unwrap();
        assert_eq!((info.mime, info.width, info.height), ("image/png", 64, 48));
        assert!(import(&cache, b"not an image").is_err());
        let resized = resize_image(&cache, &info.image, 32, 80).unwrap();
        assert_eq!((resized.mime, resized.width, resized.height), ("image/jpeg", 32, 24));
        assert_eq!(resize_image(&cache, &info.image, 100, 80).unwrap().image, info.image);
        let _ = std::fs::remove_dir_all(cache.path_of(&info.image).unwrap().parent().unwrap());
    }
}
