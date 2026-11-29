//! Copies of library tracks in folders outside the library (v0.4, Sync).
//!
//! Until v0.4 Pulsar wrote only to music files in the library (tags) and its
//! own data folder. Sync writes elsewhere, so everything here is confined:
//!
//! - **Roots.** A module can only write under a *destination root*: a folder
//!   the user picked in a folder dialog ([`pick_root`]), stored per module in
//!   the config. A root can't be inside a watched folder or Pulsar's data
//!   folder, or contain one.
//! - **Paths.** Modules pass paths relative to a root; every component is
//!   checked ([`check_rel`]): no `..`, no absolute paths, no characters or
//!   names Windows/FAT/exFAT refuse, at most 255 characters per component and
//!   260 for the whole path.
//! - **Ownership.** A state file in the root (`.pulsar-sync/state.json`)
//!   records each file Pulsar wrote, per profile: the source file, its size
//!   and modification time, a hash of the settings it was made with, and the
//!   copy's own size and time. A sync only writes files that are new or whose
//!   source or settings changed, and only deletes files the state file says
//!   it wrote (and that are still as it wrote them). A file it didn't write
//!   is never replaced or deleted: it is a conflict in the plan.
//! - **Conversion** runs ffmpeg (found through the module's setting, not
//!   bundled) with arguments built here from preset names or the checked
//!   fields of a [`CustomFormat`], never from text a module passes; only an
//!   executable named `ffmpeg` is run.
//! - **Tags** of a copy are changed with the tag writer's checked edit
//!   ([`tag_writer::edit_into`]): the copy is edited into a second file, read
//!   back and compared, so audio and other tags are verified exactly as for
//!   library writes.
//!
//! A sync is one backend job: copies and conversions run on several threads
//! (CPU cores − 1 by default), the state file is saved every few files so an
//! interrupted sync resumes where it stopped.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::config::ExportRoot;
use crate::error::{AppError, AppResult};
use crate::library::db;
use crate::library::pictures::PictureAction;
use crate::library::scanner;
use crate::library::tag_writer::{self, Edit, LyricsText, Outcome, PictureEdit};
use crate::modules::jobs::JobContext;
use crate::state::AppState;

/// The folder in a root that holds the state file.
pub const STATE_DIR: &str = ".pulsar-sync";
const STATE_FILE: &str = "state.json";
const STATE_VERSION: u32 = 1;
/// Marks the temporary files of a copy being made.
const PART_MARK: &str = ".pulsar-part";
/// Longest path Windows tools handle without long-path support.
pub(crate) const MAX_PATH_CHARS: usize = 259;
/// Most destination roots one module keeps.
const MAX_ROOTS: usize = 32;

// ---------------------------------------------------------------------------
// Roots
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRoot {
    pub id: String,
    pub path: String,
    /// The folder exists now (a removable drive may be unplugged).
    pub available: bool,
}

/// Path text for comparing: Windows ignores letter case, Linux doesn't.
fn fold_case(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_string()
    }
}

pub(crate) fn root_id(path: &str) -> String {
    blake3::hash(fold_case(path).as_bytes()).to_hex()[..16].to_string()
}

fn api_root(r: &ExportRoot) -> ApiRoot {
    ApiRoot { id: r.id.clone(), path: r.path.clone(), available: Path::new(&r.path).is_dir() }
}

/// Path components, for comparing folders.
fn components(path: &Path) -> Vec<String> {
    path.components().map(|c| fold_case(&c.as_os_str().to_string_lossy())).collect()
}

pub(crate) fn inside(path: &Path, parent: &Path) -> bool {
    let (p, q) = (components(path), components(parent));
    p.len() >= q.len() && p[..q.len()] == q[..]
}

/// Why `path` can't be a destination root, if it can't.
fn check_root(state: &AppState, path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("the destination must be an absolute folder path".into());
    }
    let watched = state.config.read().library.watched_folders.clone();
    for w in &watched {
        let w = Path::new(w);
        if inside(path, w) {
            return Err(format!("{} is inside the watched folder {}; copies there would be added to the library", path.display(), w.display()));
        }
        if inside(w, path) {
            return Err(format!("{} contains the watched folder {}", path.display(), w.display()));
        }
    }
    if inside(path, &state.data_dir) || inside(&state.data_dir, path) {
        return Err("the destination can't be Pulsar's own data folder".into());
    }
    let playlists = state.playlist_root();
    if inside(path, &playlists) || inside(&playlists, path) {
        return Err("the destination can't be Pulsar's playlist folder".into());
    }
    Ok(())
}

/// `export.pickRoot`: the user picks a folder; it becomes one of the
/// module's destination roots. Null when cancelled.
pub fn pick_root(app: &AppHandle, module_id: &str, title: Option<&str>) -> AppResult<Option<ApiRoot>> {
    use tauri_plugin_dialog::DialogExt;
    let state = app.state::<AppState>();
    let mut dialog = app.dialog().file();
    dialog = dialog.set_title(title.filter(|t| !t.trim().is_empty()).unwrap_or("Choose a destination folder"));
    let Some(picked) = dialog.blocking_pick_folder() else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| AppError::Other(e.to_string()))?;
    if !path.is_dir() {
        return Err(AppError::Other(format!("{} is not a folder", path.display())));
    }
    check_root(&state, &path).map_err(AppError::Other)?;
    let path_str = path.to_string_lossy().into_owned();
    let root = ExportRoot { id: root_id(&path_str), path: path_str };
    let added = state.config.update(|c| {
        let list = c.modules.export_roots.entry(module_id.to_string()).or_default();
        if !list.iter().any(|r| r.id == root.id) {
            if list.len() >= MAX_ROOTS {
                return Err(format!("a module can keep at most {MAX_ROOTS} destination folders; forget one first"));
            }
            list.push(root.clone());
        }
        Ok(())
    });
    added.map_err(AppError::Other)?;
    log::info!("module \"{module_id}\" may write to {} (picked by the user)", root.path);
    Ok(Some(api_root(&root)))
}

pub fn roots(state: &AppState, module_id: &str) -> Vec<ApiRoot> {
    state.config.read().modules.export_roots.get(module_id).map(|l| l.iter().map(api_root).collect()).unwrap_or_default()
}

/// Stop allowing writes to a root (its files stay).
pub fn forget_root(state: &AppState, module_id: &str, id: &str) -> bool {
    state.config.update(|c| {
        let Some(list) = c.modules.export_roots.get_mut(module_id) else { return false };
        let before = list.len();
        list.retain(|r| r.id != id);
        let removed = list.len() != before;
        if list.is_empty() {
            c.modules.export_roots.remove(module_id);
        }
        removed
    })
}

/// The folder of one of the module's roots, checked again (watched folders
/// may have changed since it was picked).
pub(crate) fn root_path(state: &AppState, module_id: &str, id: &str) -> AppResult<PathBuf> {
    let path = state
        .config
        .read()
        .modules
        .export_roots
        .get(module_id)
        .and_then(|l| l.iter().find(|r| r.id == id))
        .map(|r| PathBuf::from(&r.path))
        .ok_or_else(|| AppError::Other("unknown destination folder; choose it again".into()))?;
    if !path.is_dir() {
        return Err(AppError::Other(format!("{} isn't available (is the drive connected?)", path.display())));
    }
    check_root(state, &path).map_err(AppError::Other)?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The components of a path relative to a root, or why it isn't allowed.
/// Separators are `/` (a `\` is accepted too).
pub fn check_rel(rel: &str) -> Result<Vec<String>, String> {
    let parts: Vec<&str> = rel.split(['/', '\\']).collect();
    if parts.is_empty() || rel.trim().is_empty() {
        return Err("empty path".into());
    }
    let mut out = Vec::with_capacity(parts.len());
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            return Err(format!("\"{rel}\" has an empty folder name"));
        }
        if *part == "." || *part == ".." {
            return Err(format!("\"{rel}\" leaves the destination folder"));
        }
        if let Some(c) = part.chars().find(|c| "<>:\"|?*".contains(*c) || c.is_control()) {
            return Err(format!("\"{part}\" contains \"{}\", which Windows doesn't allow in names", c.escape_default()));
        }
        if part.ends_with('.') || part.ends_with(' ') || part.starts_with(' ') {
            return Err(format!("\"{part}\" starts with a space or ends with a dot or space"));
        }
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        if RESERVED_NAMES.contains(&stem.as_str()) {
            return Err(format!("\"{part}\" is a reserved name on Windows"));
        }
        if part.chars().count() > 255 {
            return Err(format!("\"{}…\" is longer than 255 characters", part.chars().take(40).collect::<String>()));
        }
        if i == 0 && part.eq_ignore_ascii_case(STATE_DIR) {
            return Err(format!("{STATE_DIR} is Pulsar's own folder"));
        }
        if part.contains(PART_MARK) {
            return Err(format!("\"{part}\" looks like one of Pulsar's temporary files"));
        }
        out.push(part.to_string());
    }
    Ok(out)
}

pub(crate) fn join(root: &Path, parts: &[String]) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in parts {
        p.push(part);
    }
    p
}

/// `to` (components, from the root) relative to the folder `from_dir`, with `/`.
fn relative(from_dir: &[String], to: &[String]) -> String {
    relative_with(from_dir, to, cfg!(windows))
}

/// `fold`: names that differ only by letter case are one folder. Without it, a
/// FAT/exFAT destination still resolves the longer path to the right file.
fn relative_with(from_dir: &[String], to: &[String], fold: bool) -> String {
    let common = from_dir.iter().zip(to).take_while(|(a, b)| if fold { a.eq_ignore_ascii_case(b) } else { a == b }).count();
    let mut out: Vec<String> = vec!["..".to_string(); from_dir.len() - common];
    out.extend(to[common..].iter().cloned());
    out.join("/")
}

/// A playlist's prefix, or why it can't be used: each entry is one line.
fn check_prefix(prefix: &str) -> Result<&str, String> {
    if prefix.chars().any(char::is_control) {
        return Err("the playlist path prefix can't contain line breaks or control characters".into());
    }
    Ok(prefix.trim())
}

/// A playlist entry: relative to the playlist's folder, or with a prefix the
/// track's path from the root after it, without its first `cut` folders (the
/// file name always stays). Joined with `/`, unless the prefix only uses `\`.
/// `cut` needs a prefix: a relative entry must lead to the file.
fn playlist_entry(prefix: &str, cut: usize, dir: &[String], to: &[String]) -> String {
    if prefix.is_empty() {
        return relative(dir, to);
    }
    let sep = if prefix.contains('\\') && !prefix.contains('/') { "\\" } else { "/" };
    let kept = &to[cut.min(to.len().saturating_sub(1))..];
    format!("{}{sep}{}", prefix.trim_end_matches(['/', '\\']), kept.join(sep))
}

// ---------------------------------------------------------------------------
// Formats
// ---------------------------------------------------------------------------

pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    /// `None`: the source's own extension (copy).
    pub ext: Option<&'static str>,
    pub encoder: Option<&'static str>,
    args: &'static [&'static str],
    /// For size estimates.
    pub kbps: u32,
}

pub const PRESETS: &[Preset] = &[
    Preset { id: "copy", label: "Copy as-is", ext: None, encoder: None, args: &[], kbps: 0 },
    Preset { id: "mp3-v0", label: "MP3 V0 (~245 kbit/s VBR)", ext: Some("mp3"), encoder: Some("libmp3lame"), args: &["-c:a", "libmp3lame", "-q:a", "0", "-id3v2_version", "3", "-write_id3v1", "0"], kbps: 245 },
    Preset { id: "mp3-v2", label: "MP3 V2 (~190 kbit/s VBR)", ext: Some("mp3"), encoder: Some("libmp3lame"), args: &["-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3", "-write_id3v1", "0"], kbps: 190 },
    Preset { id: "mp3-320", label: "MP3 320 kbit/s", ext: Some("mp3"), encoder: Some("libmp3lame"), args: &["-c:a", "libmp3lame", "-b:a", "320k", "-id3v2_version", "3", "-write_id3v1", "0"], kbps: 320 },
    Preset { id: "aac-256", label: "AAC 256 kbit/s (M4A)", ext: Some("m4a"), encoder: Some("aac"), args: &["-c:a", "aac", "-b:a", "256k"], kbps: 256 },
    Preset { id: "aac-128", label: "AAC 128 kbit/s (M4A)", ext: Some("m4a"), encoder: Some("aac"), args: &["-c:a", "aac", "-b:a", "128k"], kbps: 128 },
    Preset { id: "opus-160", label: "Opus 160 kbit/s", ext: Some("opus"), encoder: Some("libopus"), args: &["-c:a", "libopus", "-b:a", "160k"], kbps: 160 },
    Preset { id: "opus-96", label: "Opus 96 kbit/s", ext: Some("opus"), encoder: Some("libopus"), args: &["-c:a", "libopus", "-b:a", "96k"], kbps: 96 },
];

fn preset(id: &str) -> Result<&'static Preset, String> {
    PRESETS.iter().find(|p| p.id == id).ok_or_else(|| format!("\"{id}\" is not a format preset"))
}

/// The recipe's `format` when it uses `Recipe::custom`.
pub const CUSTOM_FORMAT: &str = "custom";

/// A format described by fields rather than a preset. Every field is checked
/// against [`ENCODERS`] before it becomes an ffmpeg argument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomFormat {
    /// An [`Encoder`] id: `mp3`, `aac`, `opus`, `vorbis`, `flac`, `alac`.
    pub encoder: String,
    /// `cbr`, `vbr` or `lossless`.
    pub mode: String,
    /// kbit/s (`cbr`, and `vbr` for Opus) or a quality level (`vbr`); unused for `lossless`.
    #[serde(default)]
    pub value: f32,
    /// Hz; null keeps the source's.
    #[serde(default)]
    pub sample_rate: Option<u32>,
    /// 1 or 2; null keeps the source's.
    #[serde(default)]
    pub channels: Option<u8>,
}

/// One way an encoder can be set up.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncoderMode {
    pub mode: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    pub unit: &'static str,
}

/// The encoders a custom format can use.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Encoder {
    pub id: &'static str,
    pub label: &'static str,
    pub extension: &'static str,
    /// The ffmpeg encoder it needs (`export.checkFfmpeg` says whether it exists).
    pub encoder: &'static str,
    pub modes: &'static [EncoderMode],
    pub sample_rates: &'static [u32],
    /// Added after the codec, for the tags the copy gets.
    #[serde(skip)]
    extra: &'static [&'static str],
}

const LOSSLESS: EncoderMode = EncoderMode { mode: "lossless", label: "Lossless", min: 0.0, max: 0.0, step: 0.0, default: 0.0, unit: "" };
const fn cbr(min: f32, max: f32, default: f32) -> EncoderMode {
    EncoderMode { mode: "cbr", label: "Constant bitrate", min, max, step: 1.0, default, unit: "kbit/s" }
}
const MP3_RATES: &[u32] = &[8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000];
const OPUS_RATES: &[u32] = &[8000, 12000, 16000, 24000, 48000];
const ANY_RATES: &[u32] = &[8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 88200, 96000, 176400, 192000];

pub const ENCODERS: &[Encoder] = &[
    Encoder {
        id: "mp3",
        label: "MP3",
        extension: "mp3",
        encoder: "libmp3lame",
        modes: &[cbr(32.0, 320.0, 192.0), EncoderMode { mode: "vbr", label: "Variable (V0 best to V9)", min: 0.0, max: 9.0, step: 1.0, default: 2.0, unit: "V" }],
        sample_rates: MP3_RATES,
        extra: &["-id3v2_version", "3", "-write_id3v1", "0"],
    },
    Encoder { id: "aac", label: "AAC (M4A)", extension: "m4a", encoder: "aac", modes: &[cbr(32.0, 512.0, 192.0)], sample_rates: ANY_RATES, extra: &[] },
    Encoder {
        id: "opus",
        label: "Opus",
        extension: "opus",
        encoder: "libopus",
        modes: &[EncoderMode { mode: "vbr", label: "Variable bitrate", min: 6.0, max: 510.0, step: 1.0, default: 128.0, unit: "kbit/s" }, cbr(6.0, 510.0, 128.0)],
        sample_rates: OPUS_RATES,
        extra: &[],
    },
    Encoder {
        id: "vorbis",
        label: "Ogg Vorbis",
        extension: "ogg",
        encoder: "libvorbis",
        modes: &[EncoderMode { mode: "vbr", label: "Variable (quality -1 to 10)", min: -1.0, max: 10.0, step: 1.0, default: 5.0, unit: "quality" }, cbr(45.0, 500.0, 160.0)],
        sample_rates: ANY_RATES,
        extra: &[],
    },
    Encoder { id: "flac", label: "FLAC", extension: "flac", encoder: "flac", modes: &[LOSSLESS], sample_rates: ANY_RATES, extra: &[] },
    Encoder { id: "alac", label: "ALAC (M4A)", extension: "m4a", encoder: "alac", modes: &[LOSSLESS], sample_rates: ANY_RATES, extra: &[] },
];

/// What a copy is converted with: ffmpeg's arguments and what follows from them.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    label: String,
    /// `None` keeps the source's extension (a plain copy).
    pub(crate) ext: Option<&'static str>,
    pub(crate) encoder: Option<&'static str>,
    args: Vec<String>,
    /// For size estimates; 0 = about the size of the source.
    kbps: u32,
}

impl Format {
    pub(crate) fn of(recipe: &Recipe) -> Result<Format, String> {
        if recipe.format == CUSTOM_FORMAT {
            return recipe.custom.as_ref().ok_or("this custom format has no settings")?.build();
        }
        let p = preset(&recipe.format)?;
        Ok(Format { label: p.label.to_string(), ext: p.ext, encoder: p.encoder, args: p.args.iter().map(|a| a.to_string()).collect(), kbps: p.kbps })
    }
}

impl CustomFormat {
    /// Check every field and build ffmpeg's arguments from them.
    pub fn build(&self) -> Result<Format, String> {
        let enc = ENCODERS.iter().find(|e| e.id == self.encoder).ok_or_else(|| format!("\"{}\" is not a known encoder", self.encoder))?;
        let mode = enc
            .modes
            .iter()
            .find(|m| m.mode == self.mode)
            .ok_or_else(|| format!("{} doesn't have the mode \"{}\"", enc.label, self.mode))?;
        if mode.mode != "lossless" && !(self.value.is_finite() && self.value >= mode.min && self.value <= mode.max) {
            return Err(format!("{} {}: the value must be from {} to {}", enc.label, mode.label, mode.min, mode.max));
        }
        let mut args: Vec<String> = vec!["-c:a".into(), enc.encoder.into()];
        let mut push = |a: &str, b: String| {
            args.push(a.into());
            args.push(b);
        };
        // A whole number is enough for every encoder here.
        let value = self.value.round() as i32;
        let mut kbps = value.max(0) as u32;
        match (enc.id, mode.mode) {
            (_, "lossless") => kbps = 0,
            ("opus", m) => {
                push("-b:a", format!("{value}k"));
                push("-vbr", if m == "cbr" { "off".into() } else { "on".into() });
            }
            (_, "cbr") => push("-b:a", format!("{value}k")),
            ("mp3", _) => {
                push("-q:a", value.to_string());
                kbps = [245u32, 225, 190, 175, 165, 130, 115, 100, 85, 65][value.clamp(0, 9) as usize];
            }
            (_, _) => {
                push("-q:a", value.to_string());
                kbps = [64u32, 80, 96, 112, 128, 160, 192, 224, 256, 320, 500][value.clamp(0, 10) as usize];
            }
        }
        if let Some(rate) = self.sample_rate {
            if !enc.sample_rates.contains(&rate) {
                return Err(format!("{} can't use a sample rate of {rate} Hz", enc.label));
            }
            push("-ar", rate.to_string());
        }
        if let Some(channels) = self.channels {
            if !(1..=2).contains(&channels) {
                return Err("channels must be 1 (mono) or 2 (stereo)".into());
            }
            push("-ac", channels.to_string());
        }
        args.extend(enc.extra.iter().map(|a| a.to_string()));
        Ok(Format { label: enc.label.to_string(), ext: Some(enc.extension), encoder: Some(enc.encoder), args, kbps })
    }
}

/// `export.formatInfo`: what a custom format does, for showing it read-only.
pub fn format_info(custom: &CustomFormat) -> Result<Value, String> {
    let f = custom.build()?;
    let ext = f.ext.unwrap_or("");
    Ok(json!({
        "extension": ext,
        "encoder": f.encoder,
        "kbps": f.kbps,
        "command": format!("ffmpeg -i <source> -map 0:a:0 -map_metadata 0 -vn {} <copy>.{ext}", f.args.join(" ")),
    }))
}

/// The ffmpeg executable at `path`: only a file named `ffmpeg(.exe)` is run.
fn ffmpeg_exe(path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path.trim().trim_matches('"'));
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    if name != "ffmpeg.exe" && name != "ffmpeg" {
        return Err("set the path to ffmpeg.exe in the module's settings".into());
    }
    if !p.is_file() {
        return Err(format!("ffmpeg wasn't found at {}", p.display()));
    }
    Ok(p)
}

fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// `export.checkFfmpeg`: the version line and which preset encoders exist.
pub fn check_ffmpeg(path: &str) -> Result<Value, String> {
    let exe = ffmpeg_exe(path)?;
    let version = command(&exe).arg("-version").output().map_err(|e| format!("ffmpeg can't be started: {e}"))?;
    let first = String::from_utf8_lossy(&version.stdout).lines().next().unwrap_or("").to_string();
    let encoders = command(&exe).args(["-hide_banner", "-encoders"]).output().map_err(|e| e.to_string())?;
    let list = String::from_utf8_lossy(&encoders.stdout).to_string();
    let has = |name: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
    let encoders: serde_json::Map<String, Value> =
        ENCODERS.iter().map(|e| (e.encoder.to_string(), json!(has(e.encoder)))).collect();
    Ok(json!({ "version": first, "encoders": encoders }))
}

fn convert(exe: &Path, src: &Path, out: &Path, format: &Format) -> Result<(), String> {
    let output = command(exe)
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(src)
        .args(["-map", "0:a:0", "-map_metadata", "0", "-vn"])
        .args(&format.args)
        .arg("-y")
        .arg(out)
        .output()
        .map_err(|e| format!("ffmpeg can't be started: {e}"))?;
    if !output.status.success() || !out.is_file() {
        let _ = fs::remove_file(out);
        let err = String::from_utf8_lossy(&output.stderr);
        let last: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).rev().take(2).collect();
        return Err(format!("ffmpeg failed: {}", last.into_iter().rev().collect::<Vec<_>>().join(" ")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Requests and the state file
// ---------------------------------------------------------------------------

/// How a copy is made. Its hash is stored with the copy: changing any of it
/// makes the next sync write the file again.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipe {
    #[serde(default = "copy_preset")]
    pub format: String,
    /// The settings when `format` is [`CUSTOM_FORMAT`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomFormat>,
    /// Fields to change on the copy (as `library.writeTags`; `[]` removes).
    #[serde(default)]
    pub tags: BTreeMap<String, Vec<String>>,
    #[serde(default = "yes")]
    pub lyrics: bool,
    #[serde(default)]
    pub artwork: ArtRecipe,
}

fn copy_preset() -> String {
    "copy".into()
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ArtRecipe {
    #[default]
    Keep,
    Strip,
    /// Embedded pictures above `max_size` px re-encoded as JPEG.
    Resize { max_size: u32, quality: u8 },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncItem {
    pub track_id: i64,
    /// Relative to the root, without the extension (added from the format).
    pub path: String,
    pub recipe: Recipe,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlaylist {
    /// Relative to the root, without `.m3u8`.
    pub path: String,
    pub title: String,
    /// Tracks of `items`; others are left out.
    pub track_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub root_id: String,
    /// Several profiles may share a root; each owns only its own files.
    pub profile_id: String,
    pub items: Vec<SyncItem>,
    #[serde(default)]
    pub playlists: Vec<SyncPlaylist>,
    /// Put before each playlist entry, for a player that needs its own paths
    /// (`/storage/emulated/0/Music/`). Empty: entries relative to the playlist.
    #[serde(default)]
    pub playlist_prefix: String,
    /// With a prefix: leave out this many folders from the front of each
    /// track's path (a player whose top folder differs). Ignored without one.
    #[serde(default)]
    pub playlist_cut: u32,
    /// Full re-sync: write every selected track again, even when nothing
    /// changed. Files Pulsar didn't write stay protected.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StateFile {
    version: u32,
    profiles: BTreeMap<String, ProfileState>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileState {
    /// Unix ms of the last sync that finished.
    #[serde(default)]
    last_sync: Option<i64>,
    /// Relative path as written → what it was made from.
    files: BTreeMap<String, FileState>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileState {
    /// The library file it was made from ("" for a playlist).
    source: String,
    source_size: i64,
    source_mtime: i64,
    recipe: String,
    size: i64,
    mtime: i64,
}

fn state_path(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(STATE_FILE)
}

fn load_state(root: &Path) -> AppResult<StateFile> {
    let path = state_path(root);
    match fs::read_to_string(&path) {
        Ok(text) => {
            let st: StateFile = serde_json::from_str(&text).map_err(|e| {
                AppError::Other(format!("{} can't be read ({e}); Pulsar won't change files there until it is fixed or removed", path.display()))
            })?;
            if st.version > STATE_VERSION {
                return Err(AppError::Other(format!("{} was written by a newer Pulsar", path.display())));
            }
            Ok(st)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(StateFile { version: STATE_VERSION, ..Default::default() }),
        Err(e) => Err(AppError::Other(format!("{} can't be read: {e}", path.display()))),
    }
}

fn save_state(root: &Path, st: &StateFile) -> AppResult<()> {
    let dir = root.join(STATE_DIR);
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{STATE_FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(st).map_err(|e| AppError::Other(e.to_string()))?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, state_path(root))?;
    Ok(())
}

fn stamp(meta: &fs::Metadata) -> (i64, i64) {
    (meta.len() as i64, scanner::mtime_ms(meta))
}

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanEntry {
    pub track_id: Option<i64>,
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    pub path: String,
    pub track_ids: Vec<i64>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub add: Vec<PlanEntry>,
    pub update: Vec<PlanEntry>,
    /// Files this profile wrote that are no longer selected.
    pub remove: Vec<String>,
    /// Items that won't be written, with the reason.
    pub conflicts: Vec<Conflict>,
    pub unchanged: usize,
    /// This profile has never written to the root.
    pub first_sync: bool,
    /// Estimated bytes written (adds and updates).
    pub bytes: u64,
    /// Bytes of the files to remove.
    pub bytes_removed: u64,
    pub last_sync: Option<i64>,
    /// The first entry of the first playlist that has any, as it will be written.
    pub playlist_example: Option<String>,
}

enum WorkKind {
    Track { track_id: i64, source: PathBuf, format: Format, recipe: Recipe },
    Playlist { content: String },
}

struct Work {
    kind: WorkKind,
    /// As written in the state file.
    rel: String,
    parts: Vec<String>,
    source_stamp: (i64, i64),
    recipe_hash: String,
}

struct Planned {
    plan: Plan,
    work: Vec<Work>,
    root: PathBuf,
    state: StateFile,
}

fn recipe_hash(recipe: &Recipe, format: &Format) -> String {
    let text = format!("1|{}|{}", serde_json::to_string(recipe).unwrap_or_default(), format.args.join(" "));
    blake3::hash(text.as_bytes()).to_hex()[..16].to_string()
}

fn plan(state: &AppState, module_id: &str, req: &SyncRequest) -> AppResult<Planned> {
    state.ensure_db()?;
    // A scan changes the library under the selection (a Force rescan empties
    // it first), which would plan to delete every synced file.
    if state.scanner.is_running() {
        return Err(AppError::Other("Pulsar is scanning the library. Try again when the scan has finished.".into()));
    }
    if req.profile_id.trim().is_empty() || req.profile_id.len() > 64 {
        return Err(AppError::Other("invalid profile id".into()));
    }
    let root = root_path(state, module_id, &req.root_id)?;
    let st = load_state(&root)?;
    let mine = st.profiles.get(&req.profile_id).cloned().unwrap_or_default();
    // Every path a profile owns, lower-case → (profile, path as written).
    let mut owned: HashMap<String, (String, String)> = HashMap::new();
    for (profile, ps) in &st.profiles {
        for rel in ps.files.keys() {
            owned.insert(rel.to_lowercase(), (profile.clone(), rel.clone()));
        }
    }
    let root_chars = root.to_string_lossy().chars().count();

    let conn = state.db.open()?;
    let ids: Vec<i64> = req.items.iter().map(|i| i.track_id).collect();
    let paths = db::get_track_paths(&conn, &ids)?;

    let mut out = Plan { first_sync: mine.files.is_empty(), last_sync: mine.last_sync, ..Default::default() };
    // Candidates by lower-case path, to find two items landing on one path.
    let mut candidates: Vec<Work> = Vec::new();
    let mut by_path: HashMap<String, Vec<usize>> = HashMap::new();
    let add_candidate = |w: Work, by_path: &mut HashMap<String, Vec<usize>>, candidates: &mut Vec<Work>| {
        by_path.entry(w.rel.to_lowercase()).or_default().push(candidates.len());
        candidates.push(w);
    };
    for item in &req.items {
        let conflict = |path: String, reason: String| Conflict { path, track_ids: vec![item.track_id], reason };
        let Some(source) = paths.get(&item.track_id) else {
            out.conflicts.push(conflict(item.path.clone(), "the track is no longer in the library".into()));
            continue;
        };
        let source = PathBuf::from(source);
        let format = match Format::of(&item.recipe) {
            Ok(f) => f,
            Err(e) => {
                out.conflicts.push(conflict(item.path.clone(), e));
                continue;
            }
        };
        let ext = match format.ext {
            Some(e) => e.to_string(),
            None => source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase(),
        };
        let rel = format!("{}.{ext}", item.path.trim_end_matches(['/', '\\']));
        let parts = match check_rel(&rel) {
            Ok(p) => p,
            Err(e) => {
                out.conflicts.push(conflict(rel, e));
                continue;
            }
        };
        let rel = parts.join("/");
        if root_chars + 1 + rel.chars().count() > MAX_PATH_CHARS {
            out.conflicts.push(conflict(rel, "the full path is longer than 260 characters".into()));
            continue;
        }
        let source_stamp = match fs::metadata(&source) {
            Ok(m) => stamp(&m),
            Err(e) => {
                out.conflicts.push(conflict(rel, format!("the source file can't be read: {e}")));
                continue;
            }
        };
        let w = Work {
            recipe_hash: recipe_hash(&item.recipe, &format),
            kind: WorkKind::Track { track_id: item.track_id, source, format, recipe: item.recipe.clone() },
            rel,
            parts,
            source_stamp,
        };
        add_candidate(w, &mut by_path, &mut candidates);
    }

    // Two items on one path (Windows and FAT/exFAT ignore letter case).
    let mut dropped: HashSet<usize> = HashSet::new();
    for idx in by_path.values().filter(|v| v.len() > 1) {
        let track_ids: Vec<i64> = idx
            .iter()
            .filter_map(|&i| match &candidates[i].kind {
                WorkKind::Track { track_id, .. } => Some(*track_id),
                WorkKind::Playlist { .. } => None,
            })
            .collect();
        out.conflicts.push(Conflict {
            path: candidates[idx[0]].rel.clone(),
            track_ids,
            reason: format!("{} tracks would be written to this path; change the path template", idx.len()),
        });
        dropped.extend(idx.iter().copied());
    }

    // Playlists: entries are the tracks that will be at the destination.
    let placed: HashMap<i64, Vec<String>> = candidates
        .iter()
        .enumerate()
        .filter(|(i, _)| !dropped.contains(i))
        .filter_map(|(_, w)| match &w.kind {
            WorkKind::Track { track_id, .. } => Some((*track_id, w.parts.clone())),
            WorkKind::Playlist { .. } => None,
        })
        .collect();
    let prefix = check_prefix(&req.playlist_prefix).map_err(AppError::Other)?;
    for pl in &req.playlists {
        let rel = format!("{}.m3u8", pl.path.trim_end_matches(['/', '\\']));
        let parts = match check_rel(&rel) {
            Ok(p) => p,
            Err(e) => {
                out.conflicts.push(Conflict { path: rel, track_ids: Vec::new(), reason: e });
                continue;
            }
        };
        let dir = &parts[..parts.len() - 1];
        let mut content = format!("#EXTM3U\n#PLAYLIST:{}\n", pl.title.replace(['\r', '\n'], " "));
        for id in &pl.track_ids {
            if let Some(to) = placed.get(id) {
                let entry = playlist_entry(prefix, req.playlist_cut as usize, dir, to);
                content.push_str(&entry);
                content.push('\n');
                out.playlist_example.get_or_insert(entry);
            }
        }
        let w = Work {
            recipe_hash: blake3::hash(content.as_bytes()).to_hex()[..16].to_string(),
            kind: WorkKind::Playlist { content },
            rel: parts.join("/"),
            parts,
            source_stamp: (0, 0),
        };
        if by_path.contains_key(&w.rel.to_lowercase()) {
            out.conflicts.push(Conflict { path: w.rel.clone(), track_ids: Vec::new(), reason: "a track is written to this path".into() });
            continue;
        }
        add_candidate(w, &mut by_path, &mut candidates);
    }

    // Compare with the state file and the destination.
    let mine_lower: HashMap<String, (&String, &FileState)> = mine.files.iter().map(|(k, v)| (k.to_lowercase(), (k, v))).collect();
    let mut work = Vec::new();
    let mut wanted: HashSet<String> = HashSet::new();
    for (i, w) in candidates.into_iter().enumerate() {
        if dropped.contains(&i) {
            continue;
        }
        let key = w.rel.to_lowercase();
        let abs = join(&root, &w.parts);
        let track_id = match &w.kind {
            WorkKind::Track { track_id, .. } => Some(*track_id),
            WorkKind::Playlist { .. } => None,
        };
        let on_disk = fs::metadata(&abs).ok().filter(|m| m.is_file()).map(|m| stamp(&m));
        let estimate = |w: &Work| -> u64 {
            match &w.kind {
                WorkKind::Track { format, track_id, .. } if format.kbps > 0 => {
                    let ms: i64 = conn
                        .query_row("SELECT COALESCE(duration_ms, 0) FROM tracks WHERE id = ?1", [track_id], |r| r.get(0))
                        .unwrap_or(0);
                    (ms.max(0) as u64) * format.kbps as u64 / 8
                }
                WorkKind::Track { .. } => w.source_stamp.0.max(0) as u64,
                WorkKind::Playlist { content } => content.len() as u64,
            }
        };
        match mine_lower.get(&key) {
            Some((written_as, fs_state)) => {
                if foreign_at_new_case(cfg!(windows), written_as, &w.rel, on_disk, (fs_state.size, fs_state.mtime)) {
                    out.conflicts.push(Conflict {
                        path: w.rel.clone(),
                        track_ids: track_id.into_iter().collect(),
                        reason: "a file Pulsar didn't write is in the way; it is left alone".into(),
                    });
                    wanted.insert(key); // the copy under the old spelling stays
                    continue;
                }
                let reason = if req.force && matches!(w.kind, WorkKind::Track { .. }) {
                    Some("full re-sync")
                } else if fs_state.recipe != w.recipe_hash {
                    Some("settings changed")
                } else if matches!(w.kind, WorkKind::Track { .. }) && (fs_state.source_size, fs_state.source_mtime) != w.source_stamp {
                    Some("source changed")
                } else if on_disk.is_none() {
                    Some("missing at the destination")
                } else if on_disk != Some((fs_state.size, fs_state.mtime)) {
                    Some("changed at the destination")
                } else {
                    None
                };
                match reason {
                    Some(r) => {
                        out.bytes += estimate(&w);
                        out.update.push(PlanEntry { track_id, path: w.rel.clone(), reason: r.into() });
                        work.push(w);
                    }
                    None => out.unchanged += 1,
                }
            }
            None => {
                if let Some((profile, _)) = owned.get(&key).filter(|(p, _)| *p != req.profile_id) {
                    out.conflicts.push(Conflict {
                        path: w.rel.clone(),
                        track_ids: track_id.into_iter().collect(),
                        reason: format!("another sync profile ({profile}) wrote this file"),
                    });
                    continue;
                }
                if on_disk.is_some() {
                    out.conflicts.push(Conflict {
                        path: w.rel.clone(),
                        track_ids: track_id.into_iter().collect(),
                        reason: "a file Pulsar didn't write is in the way; it is left alone".into(),
                    });
                    continue;
                }
                out.bytes += estimate(&w);
                out.add.push(PlanEntry { track_id, path: w.rel.clone(), reason: "new".into() });
                work.push(w);
            }
        }
        wanted.insert(key);
    }
    for (rel, fs_state) in &mine.files {
        if !wanted.contains(&rel.to_lowercase()) {
            out.bytes_removed += fs_state.size.max(0) as u64;
            out.remove.push(rel.clone());
        }
    }
    Ok(Planned { plan: out, work, root, state: st })
}

/// The state file holds this path in another letter case, and what is at the
/// new spelling isn't the file Pulsar wrote. On Linux that can be another file,
/// and writing would replace it. `fold`: this OS ignores letter case.
fn foreign_at_new_case(fold: bool, written_as: &str, rel: &str, on_disk: Option<(i64, i64)>, written: (i64, i64)) -> bool {
    !fold && written_as != rel && on_disk.is_some_and(|found| found != written)
}

/// `export.plan`: what a sync would do, without writing anything.
pub fn preview(state: &AppState, module_id: &str, req: &SyncRequest) -> AppResult<Plan> {
    Ok(plan(state, module_id, req)?.plan)
}

// ---------------------------------------------------------------------------
// The sync
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOptions {
    /// Delete the files this profile wrote that are no longer selected.
    #[serde(default)]
    pub allow_removals: bool,
    /// Path of ffmpeg.exe (needed when an item converts).
    #[serde(default)]
    pub ffmpeg: Option<String>,
    /// Parallel copies/conversions; 0 = CPU cores − 1.
    #[serde(default)]
    pub threads: usize,
}

/// ffmpeg when one of `formats` converts, checked to have their encoders.
pub(crate) fn ffmpeg_for(formats: &[&Format], path: Option<&str>) -> Result<Option<PathBuf>, String> {
    if !formats.iter().any(|f| f.encoder.is_some()) {
        return Ok(None);
    }
    let exe = ffmpeg_exe(path.unwrap_or(""))?;
    let check = check_ffmpeg(&exe.to_string_lossy())?;
    for f in formats {
        if let Some(enc) = f.encoder {
            if check["encoders"][enc] != json!(true) {
                return Err(format!("this ffmpeg has no {enc} encoder, needed for {}", f.label));
            }
        }
    }
    Ok(Some(exe))
}

/// Parallel conversions: `0` means CPU cores − 1.
pub(crate) fn thread_count(wanted: usize) -> usize {
    match wanted {
        0 => std::thread::available_parallelism().map(|n| n.get().saturating_sub(1)).unwrap_or(1).max(1),
        n => n.min(32),
    }
}

/// `export.sync` (a job): write what [`preview`] lists, then remove the
/// profile's files that are no longer selected (with `allow_removals`).
pub fn sync(job: &mut JobContext, app: &AppHandle, module_id: &str, req: SyncRequest, opts: SyncOptions) -> AppResult<Value> {
    let state = app.state::<AppState>();
    let Planned { plan, work, root, state: mut st } = plan(&state, module_id, &req)?;
    let formats: Vec<&Format> = work
        .iter()
        .filter_map(|w| match &w.kind {
            WorkKind::Track { format, .. } => Some(format),
            WorkKind::Playlist { .. } => None,
        })
        .collect();
    let ffmpeg = ffmpeg_for(&formats, opts.ffmpeg.as_deref()).map_err(AppError::Other)?;
    let threads = thread_count(opts.threads);
    let removals = if opts.allow_removals { plan.remove.clone() } else { Vec::new() };
    let total = (work.len() + removals.len()) as u64;
    let profile = req.profile_id.clone();
    log::info!(
        "sync \"{profile}\" to {}: {} to write, {} to remove, {} conflicts, {threads} threads",
        root.display(),
        work.len(),
        removals.len(),
        plan.conflicts.len()
    );

    let mut failed: Vec<Value> = plan
        .conflicts
        .iter()
        .map(|c| json!({ "path": c.path, "reason": c.reason }))
        .collect();
    let mut written = 0usize;
    let mut done = 0u64;
    let next = AtomicUsize::new(0);
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<(usize, Result<FileState, String>)>();
    std::thread::scope(|scope| -> AppResult<()> {
        for _ in 0..threads.min(work.len().max(1)) {
            let tx = tx.clone();
            let (work, root, next, stop, ffmpeg) = (&work, &root, &next, stop.clone(), ffmpeg.as_deref());
            scope.spawn(move || loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(w) = work.get(i) else { break };
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(w, root, ffmpeg)))
                    .unwrap_or_else(|_| Err("internal error while writing this file".into()));
                if tx.send((i, r)).is_err() {
                    break;
                }
            });
        }
        drop(tx);
        let mut since_save = 0;
        for (i, result) in rx {
            done += 1;
            let w = &work[i];
            match result {
                Ok(fs_state) => {
                    let files = &mut st.profiles.entry(profile.clone()).or_default().files;
                    files.retain(|k, _| !k.eq_ignore_ascii_case(&w.rel));
                    files.insert(w.rel.clone(), fs_state);
                    written += 1;
                    since_save += 1;
                }
                Err(reason) => {
                    log::warn!("sync: {}: {reason}", w.rel);
                    failed.push(json!({ "path": w.rel, "reason": reason }));
                }
            }
            job.progress(done, Some(total), Some(w.rel.clone()));
            if job.cancelled() {
                stop.store(true, Ordering::Relaxed);
            }
            // Save now and then, so an interrupted sync knows what it wrote.
            if since_save >= 20 {
                since_save = 0;
                if let Err(e) = save_state(&root, &st) {
                    log::warn!("sync: the state file can't be saved: {e}");
                }
            }
        }
        Ok(())
    })?;
    save_state(&root, &st)?;

    // Removals: only files this profile wrote, and only if they are still as written.
    let mut removed = 0usize;
    let mut kept: Vec<Value> = Vec::new();
    if !job.cancelled() {
        let files = &mut st.profiles.entry(profile.clone()).or_default().files;
        for rel in &removals {
            done += 1;
            job.progress(done, Some(total), Some(format!("Removing {rel}")));
            let Some(fs_state) = files.get(rel).cloned() else { continue };
            let Ok(parts) = check_rel(rel) else {
                files.remove(rel);
                continue;
            };
            let abs = join(&root, &parts);
            match fs::metadata(&abs) {
                Err(_) => {
                    files.remove(rel); // already gone
                }
                Ok(m) if stamp(&m) != (fs_state.size, fs_state.mtime) => {
                    // Changed since Pulsar wrote it: not Pulsar's any more.
                    files.remove(rel);
                    kept.push(json!({ "path": rel, "reason": "changed at the destination since Pulsar wrote it; left in place" }));
                }
                Ok(_) => match fs::remove_file(&abs) {
                    Ok(()) => {
                        files.remove(rel);
                        removed += 1;
                        remove_empty_dirs(&root, &parts);
                    }
                    Err(e) => failed.push(json!({ "path": rel, "reason": format!("can't be deleted: {e}") })),
                },
            }
            if job.cancelled() {
                break;
            }
        }
    }
    let ps = st.profiles.entry(profile.clone()).or_default();
    if !job.cancelled() {
        ps.last_sync = Some(db::unix_now() * 1000);
    }
    if ps.files.is_empty() && ps.last_sync.is_none() {
        st.profiles.remove(&profile);
    }
    save_state(&root, &st)?;
    job.progress(total, Some(total), None);
    log::info!("sync \"{profile}\": {written} written, {removed} removed, {} failed", failed.len());
    Ok(json!({
        "written": written,
        "removed": removed,
        "removalsSkipped": plan.remove.len().saturating_sub(removals.len()),
        "kept": kept,
        "failed": failed,
        "cancelled": job.cancelled(),
    }))
}

/// Remove the folders of a deleted file that are now empty, up to the root.
fn remove_empty_dirs(root: &Path, parts: &[String]) {
    for n in (1..parts.len()).rev() {
        if fs::remove_dir(join(root, &parts[..n])).is_err() {
            break; // not empty (or not ours to judge)
        }
    }
}

/// Make one file at the destination; returns what the state file records.
fn make(w: &Work, root: &Path, ffmpeg: Option<&Path>) -> Result<FileState, String> {
    let abs = join(root, &w.parts);
    let dir = abs.parent().ok_or("no folder")?.to_path_buf();
    fs::create_dir_all(&dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    let name = abs.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let part = |n: u8| dir.join(format!(".{stem}{PART_MARK}{n}.{ext}"));
    let (a, b) = (part(1), part(2));
    let _ = fs::remove_file(&a);
    let _ = fs::remove_file(&b);
    let result = (|| -> Result<(PathBuf, String), String> {
        match &w.kind {
            WorkKind::Playlist { content } => {
                fs::write(&a, content.as_bytes()).map_err(|e| e.to_string())?;
                Ok((a.clone(), String::new()))
            }
            WorkKind::Track { source, format, recipe, .. } => {
                Ok((build_copy(source, format, recipe, ffmpeg, &a, &b)?, source.to_string_lossy().into_owned()))
            }
        }
    })();
    let (made, source) = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = fs::remove_file(&a);
            let _ = fs::remove_file(&b);
            return Err(e);
        }
    };
    // The plan only lets an existing file here be one this profile wrote.
    if abs.exists() {
        if let Err(e) = fs::remove_file(&abs) {
            let _ = fs::remove_file(&made);
            return Err(format!("can't replace the old copy: {e}"));
        }
    }
    if let Err(e) = fs::rename(&made, &abs) {
        let _ = fs::remove_file(&made);
        return Err(format!("can't save {}: {e}", abs.display()));
    }
    let meta = fs::metadata(&abs).map_err(|e| e.to_string())?;
    let (size, mtime) = stamp(&meta);
    Ok(FileState {
        source,
        source_size: w.source_stamp.0,
        source_mtime: w.source_stamp.1,
        recipe: w.recipe_hash.clone(),
        size,
        mtime,
    })
}

/// Make a copy of `source` with `format` and `recipe`, using the temporary
/// files `a` and `b` (which must have the copy's extension). Returns the one
/// that holds the result; the other is gone. Audio and the other tags are
/// checked by the tag writer on every edit.
pub(crate) fn build_copy(source: &Path, format: &Format, recipe: &Recipe, ffmpeg: Option<&Path>, a: &Path, b: &Path) -> Result<PathBuf, String> {
    let converted = format.encoder.is_some();
    if converted {
        convert(ffmpeg.ok_or("ffmpeg is needed for this format")?, source, a, format)?;
    } else {
        fs::copy(source, a).map_err(|e| format!("can't copy: {e}"))?;
        // A read-only source gives a read-only copy, which can't be edited.
        if let Ok(meta) = fs::metadata(a) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
                let _ = fs::set_permissions(a, perms);
            }
        }
    }
    let mut cur = a.to_path_buf();
    for edit in edits(source, recipe, converted, format)? {
        let next = if cur == a { b.to_path_buf() } else { a.to_path_buf() };
        match tag_writer::edit_into(&cur, &next, &edit) {
            Ok(Outcome::Unchanged) => {}
            Ok(Outcome::Written) => {
                let _ = fs::remove_file(&cur);
                cur = next;
            }
            Err(e) => return Err(format!("{}: {e}", edit.describe())),
        }
    }
    Ok(cur)
}

/// The tag edits a copy gets, in order.
fn edits(source: &Path, recipe: &Recipe, converted: bool, format: &Format) -> Result<Vec<Edit>, String> {
    let mut out = Vec::new();
    if converted {
        // ffmpeg carries the text tags over; lyrics and pictures are written
        // from the source by Pulsar (ffmpeg drops synchronized lyrics and
        // can't put pictures into every format).
        let snapshot = scanner::snapshot_file(source, None)?;
        if recipe.lyrics {
            let mut lyrics: Vec<LyricsText> = tag_writer::lyrics_of(&snapshot);
            if format.ext != Some("mp3") {
                // One lyrics text outside ID3v2: the synchronized one if any.
                lyrics.sort_by_key(|l| !l.synced);
                lyrics.truncate(1);
            }
            out.push(Edit::Lyrics(lyrics));
        }
        if !matches!(recipe.artwork, ArtRecipe::Strip) {
            let mut pics = tag_writer::pictures_of(source)?;
            if format.ext == Some("m4a") {
                pics.retain(|p| matches!(crate::library::art::sniff(&p.data), Some("jpg" | "png" | "gif" | "bmp")));
            }
            if !pics.is_empty() {
                out.push(Edit::Pictures(PictureEdit::List(pics)));
            }
        }
    }
    if !recipe.lyrics {
        out.push(Edit::Lyrics(Vec::new()));
    }
    match &recipe.artwork {
        ArtRecipe::Keep => {}
        ArtRecipe::Strip => out.push(Edit::Pictures(PictureEdit::Action {
            action: PictureAction::Remove { types: None, images: None },
            image: None,
        })),
        ArtRecipe::Resize { max_size, quality } => out.push(Edit::Pictures(PictureEdit::Action {
            action: PictureAction::Resize { max_size: *max_size, quality: *quality, images: None },
            image: None,
        })),
    }
    if !recipe.tags.is_empty() {
        out.push(Edit::Fields(recipe.tags.clone()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_are_checked() {
        assert_eq!(check_rel("Artist/Album/01 Title.mp3").unwrap().len(), 3);
        assert!(check_rel("Artist\\Album\\x.mp3").is_ok());
        for bad in ["../x.mp3", "a//b.mp3", "a/./b.mp3", "C:/x.mp3", "/x.mp3", "a/b?.mp3", "a/b. /c.mp3", "CON/x.mp3", "a/nul.txt", ".pulsar-sync/x", "a/ b.mp3", "a/x.pulsar-part1.mp3"] {
            assert!(check_rel(bad).is_err(), "{bad}");
        }
        assert!(check_rel(&"x".repeat(256)).is_err());
    }

    #[test]
    fn playlist_entries_are_relative() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(relative(&s(&[]), &s(&["A", "B", "t.mp3"])), "A/B/t.mp3");
        assert_eq!(relative(&s(&["Playlists"]), &s(&["A", "t.mp3"])), "../A/t.mp3");
        assert_eq!(relative(&s(&["a"]), &s(&["a", "t.mp3"])), "t.mp3");

        // `a` and `A` are one folder on Windows and two on Linux.
        assert_eq!(relative_with(&s(&["a"]), &s(&["A", "t.mp3"]), true), "t.mp3");
        assert_eq!(relative_with(&s(&["a"]), &s(&["A", "t.mp3"]), false), "../A/t.mp3");
        let this_os = if cfg!(windows) { "t.mp3" } else { "../A/t.mp3" };
        assert_eq!(relative(&s(&["a"]), &s(&["A", "t.mp3"])), this_os);
    }

    #[test]
    fn a_new_letter_case_keeps_a_file_pulsar_did_not_write() {
        let written = (10, 100);
        // Linux: the state file says `song.mp3`, and `Song.mp3` is another file.
        assert!(foreign_at_new_case(false, "song.mp3", "Song.mp3", Some((20, 200)), written));
        // Windows: one file, as Pulsar's sync has always treated it.
        assert!(!foreign_at_new_case(true, "song.mp3", "Song.mp3", Some((20, 200)), written));
        // FAT/exFAT on Linux: the new spelling reaches the file Pulsar wrote.
        assert!(!foreign_at_new_case(false, "song.mp3", "Song.mp3", Some(written), written));
        // Nothing in the way, or the spelling the state file already has.
        assert!(!foreign_at_new_case(false, "song.mp3", "Song.mp3", None, written));
        assert!(!foreign_at_new_case(false, "Song.mp3", "Song.mp3", Some((20, 200)), written));
    }

    #[test]
    fn a_prefix_replaces_the_relative_path() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (dir, to) = (s(&["Playlists"]), s(&["Artist", "Album", "01 Title.mp3"]));
        assert_eq!(playlist_entry("", 0, &dir, &to), "../Artist/Album/01 Title.mp3", "no prefix: as before");
        // From the destination folder, not from the playlist's folder.
        let phone = "/storage/emulated/0/Music/Artist/Album/01 Title.mp3";
        assert_eq!(playlist_entry("/storage/emulated/0/Music/", 0, &dir, &to), phone);
        assert_eq!(playlist_entry("/storage/emulated/0/Music", 0, &dir, &to), phone, "one separator either way");
        assert_eq!(playlist_entry("/storage/emulated/0/Music///", 0, &dir, &to), phone);
        assert_eq!(playlist_entry("D:\\Music\\", 0, &dir, &to), "D:\\Music\\Artist\\Album\\01 Title.mp3", "only backslashes");
        assert_eq!(playlist_entry("D:\\Music/Phone", 0, &dir, &to), "D:\\Music/Phone/Artist/Album/01 Title.mp3", "mixed: forward slashes");
        assert_eq!(playlist_entry("/", 0, &dir, &to), "/Artist/Album/01 Title.mp3");

        // Folders cut from the front of the track's path, then the prefix put on.
        let deep = s(&["Top", "Album", "Artist - Title.mp3"]);
        assert_eq!(playlist_entry("prefix/to/", 1, &dir, &deep), "prefix/to/Album/Artist - Title.mp3");
        assert_eq!(playlist_entry("prefix/to", 2, &dir, &deep), "prefix/to/Artist - Title.mp3");
        assert_eq!(playlist_entry("D:\\Music\\", 1, &dir, &deep), "D:\\Music\\Album\\Artist - Title.mp3");
        assert_eq!(playlist_entry("/sd/", 3, &dir, &deep), "/sd/Artist - Title.mp3", "the file name always stays");
        assert_eq!(playlist_entry("/sd/", 99, &dir, &deep), "/sd/Artist - Title.mp3");
        assert_eq!(playlist_entry("", 1, &dir, &deep), "../Top/Album/Artist - Title.mp3", "no prefix: nothing cut");

        assert_eq!(check_prefix("  /sd/Music/ ").unwrap(), "/sd/Music/");
        assert_eq!(check_prefix("").unwrap(), "");
        assert!(check_prefix("/sd\n../evil.mp3").is_err(), "a line break would add an entry");
        assert!(check_prefix("/sd\r").is_err());
    }

    #[test]
    fn folders_inside_each_other() {
        // Forward slashes: a backslash only separates on Windows, and these run on both.
        assert!(inside(Path::new("D:/Music/Sub"), Path::new("D:/Music")));
        assert!(inside(Path::new("D:/Music"), Path::new("D:/Music")));
        assert!(!inside(Path::new("D:/Musical"), Path::new("D:/Music")));
    }

    #[test]
    fn letter_case_only_separates_folders_on_linux() {
        assert_eq!(inside(Path::new("D:/Music/Sub"), Path::new("d:/music")), cfg!(windows));
        assert_eq!(inside(Path::new("/srv/music/phone"), Path::new("/srv/Music")), cfg!(windows));
        assert_eq!(root_id("/srv/Music") == root_id("/srv/music"), cfg!(windows));
        assert_ne!(root_id("/srv/Music"), root_id("/srv/Other"));
    }

    fn scratch_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsar-export-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("test-fixtures/tag-writer").join(name)
    }

    /// One item, as the plan would make it (`rel` with the extension).
    fn work(source: PathBuf, rel: &str, recipe: Recipe) -> Work {
        let format = Format::of(&recipe).unwrap();
        let parts = check_rel(rel).unwrap();
        Work {
            recipe_hash: recipe_hash(&recipe, &format),
            source_stamp: stamp(&fs::metadata(&source).unwrap()),
            kind: WorkKind::Track { track_id: 1, source, format, recipe },
            rel: parts.join("/"),
            parts,
        }
    }

    fn values(path: &Path, key: &str) -> Vec<String> {
        scanner::snapshot_file(path, None)
            .unwrap()
            .tags
            .into_iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
            .collect()
    }

    #[test]
    fn copies_get_their_tag_changes() {
        let root = scratch_root("copy");
        let recipe = Recipe {
            format: "copy".into(),
            custom: None,
            tags: BTreeMap::from([
                ("album".to_string(), vec!["Phone Album".to_string()]),
                ("track_number".to_string(), vec!["4".to_string()]),
            ]),
            lyrics: false,
            artwork: ArtRecipe::Strip,
        };
        let w = work(fixture("flac.flac"), "Artist/Album/04 Song.flac", recipe);
        let state = make(&w, &root, None).unwrap();
        let out = root.join("Artist").join("Album").join("04 Song.flac");
        assert_eq!((state.size, state.mtime), stamp(&fs::metadata(&out).unwrap()));
        assert_eq!(values(&out, "ALBUM"), vec!["Phone Album"]);
        assert_eq!(values(&out, "TRACKNUMBER"), vec!["4"]);
        assert!(scanner::snapshot_file(&out, None).unwrap().pictures.is_empty(), "artwork stripped");
        assert_eq!(values(&fixture("flac.flac"), "ALBUM"), vec!["Tests"], "the source is untouched");
        // No temporary files are left.
        let names: Vec<String> = fs::read_dir(out.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["04 Song.flac"]);
        remove_empty_dirs(&root, &["Artist".into(), "Album".into(), "04 Song.flac".into()]);
        assert!(out.parent().unwrap().exists(), "not empty: kept");
        let _ = fs::remove_dir_all(&root);
    }

    /// ffmpeg from `PULSAR_FFMPEG` or the usual install folders; the test is
    /// skipped without it.
    fn test_ffmpeg() -> Option<PathBuf> {
        let candidates = [
            std::env::var("PULSAR_FFMPEG").unwrap_or_default(),
            r"D:\Program Files\ffmpeg\bin\ffmpeg.exe".to_string(),
            r"C:\Program Files\ffmpeg\bin\ffmpeg.exe".to_string(),
        ];
        candidates.iter().find_map(|c| ffmpeg_exe(c).ok())
    }

    #[test]
    fn conversions_keep_tags_and_pictures() {
        let Some(ffmpeg) = test_ffmpeg() else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let root = scratch_root("convert");
        for (format, ext, album_key) in [("opus-96", "opus", "ALBUM"), ("mp3-v2", "mp3", "TALB"), ("aac-128", "m4a", "©alb")] {
            let recipe = Recipe { format: format.into(), custom: None, tags: BTreeMap::new(), lyrics: true, artwork: ArtRecipe::Keep };
            let w = work(fixture("flac.flac"), &format!("Out/song-{format}.{ext}"), recipe);
            make(&w, &root, Some(&ffmpeg)).unwrap_or_else(|e| panic!("{format}: {e}"));
            let out = root.join("Out").join(format!("song-{format}.{ext}"));
            assert_eq!(values(&out, album_key), vec!["Tests"], "{format}: ffmpeg carries tags over");
            let pics = scanner::snapshot_file(&out, None).unwrap().pictures;
            assert_eq!(pics.len(), 1, "{format}: the source's picture is written by Pulsar");
        }
        let _ = fs::remove_dir_all(&root);
    }

    fn custom(encoder: &str, mode: &str, value: f32) -> CustomFormat {
        CustomFormat { encoder: encoder.into(), mode: mode.into(), value, sample_rate: None, channels: None }
    }

    #[test]
    fn custom_formats_are_checked_and_become_arguments() {
        let f = CustomFormat { sample_rate: Some(44100), channels: Some(2), ..custom("mp3", "cbr", 256.0) }.build().unwrap();
        assert_eq!(f.ext, Some("mp3"));
        assert_eq!(f.encoder, Some("libmp3lame"));
        assert_eq!(f.args.join(" "), "-c:a libmp3lame -b:a 256k -ar 44100 -ac 2 -id3v2_version 3 -write_id3v1 0");
        assert_eq!(custom("mp3", "vbr", 2.0).build().unwrap().args[2..4], ["-q:a", "2"]);
        assert_eq!(custom("opus", "vbr", 128.0).build().unwrap().args.join(" "), "-c:a libopus -b:a 128k -vbr on");
        assert_eq!(custom("opus", "cbr", 128.0).build().unwrap().args.join(" "), "-c:a libopus -b:a 128k -vbr off");
        assert_eq!(custom("vorbis", "vbr", -1.0).build().unwrap().args.join(" "), "-c:a libvorbis -q:a -1");
        assert_eq!(custom("flac", "lossless", 0.0).build().unwrap().ext, Some("flac"));
        assert_eq!(custom("alac", "lossless", 0.0).build().unwrap().ext, Some("m4a"));

        assert!(custom("wav", "lossless", 0.0).build().is_err(), "not on the allow-list");
        assert!(custom("-y; rm", "cbr", 128.0).build().is_err());
        assert!(custom("mp3", "lossless", 0.0).build().is_err(), "not a mode of this encoder");
        assert!(custom("aac", "vbr", 2.0).build().is_err());
        assert!(custom("mp3", "cbr", 321.0).build().is_err(), "above the range");
        assert!(custom("mp3", "cbr", f32::NAN).build().is_err());
        assert!(CustomFormat { sample_rate: Some(96000), ..custom("mp3", "cbr", 128.0) }.build().is_err());
        assert!(CustomFormat { sample_rate: Some(44100), ..custom("opus", "vbr", 128.0) }.build().is_err());
        assert!(CustomFormat { channels: Some(6), ..custom("flac", "lossless", 0.0) }.build().is_err());

        // A custom recipe needs its settings; other recipes hash as before custom formats existed.
        let recipe = |format: &str, custom: Option<CustomFormat>| Recipe { format: format.into(), custom, tags: BTreeMap::new(), lyrics: true, artwork: ArtRecipe::Keep };
        assert!(Format::of(&recipe("custom", None)).is_err());
        let plain = recipe("copy", None);
        assert!(!serde_json::to_string(&plain).unwrap().contains("custom"));
        // Changing a custom format changes the hash, so the tracks are written again.
        let a = recipe("custom", Some(custom("mp3", "cbr", 128.0)));
        let b = recipe("custom", Some(custom("mp3", "cbr", 192.0)));
        assert_ne!(recipe_hash(&a, &Format::of(&a).unwrap()), recipe_hash(&b, &Format::of(&b).unwrap()));
    }

    #[test]
    fn every_encoder_mode_default_is_valid() {
        for e in ENCODERS {
            for m in e.modes {
                custom(e.id, m.mode, m.default).build().unwrap_or_else(|err| panic!("{} {}: {err}", e.id, m.mode));
            }
        }
    }

    #[test]
    fn custom_conversions_run() {
        let Some(ffmpeg) = test_ffmpeg() else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let root = scratch_root("custom");
        for (spec, ext, album_key) in [
            (custom("vorbis", "vbr", 3.0), "ogg", "ALBUM"),
            (custom("flac", "lossless", 0.0), "flac", "ALBUM"),
            (custom("alac", "lossless", 0.0), "m4a", "\u{a9}alb"),
            (CustomFormat { sample_rate: Some(22050), channels: Some(1), ..custom("mp3", "cbr", 64.0) }, "mp3", "TALB"),
        ] {
            let name = format!("{}-{}", spec.encoder, spec.mode);
            let recipe = Recipe { format: CUSTOM_FORMAT.into(), custom: Some(spec), tags: BTreeMap::new(), lyrics: true, artwork: ArtRecipe::Keep };
            let w = work(fixture("mp3v23.mp3"), &format!("Out/{name}.{ext}"), recipe);
            make(&w, &root, Some(&ffmpeg)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(values(&root.join("Out").join(format!("{name}.{ext}")), album_key), vec!["Tests"], "{name}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn only_ffmpeg_runs() {
        assert!(ffmpeg_exe("C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(ffmpeg_exe("").is_err());
    }
}
