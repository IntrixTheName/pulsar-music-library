//! Manual playlists: extended M3U files in UTF-8 (`.m3u8`).
//!
//! ```text
//! #EXTM3U
//! #PLAYLIST:Road trip
//! #PULSAR-DESCRIPTION:Songs for the drive.\nSecond line.
//! #PULSAR-ALLOW-DUPLICATES:false
//! #EXTINF:215,Artist - Title
//! C:\Music\Artist\Album\01 Title.mp3
//! ```
//!
//! Entries are absolute file paths. Other players' playlists also work:
//! relative paths are resolved against the playlist's folder and `file://`
//! URLs are decoded; both are written back as absolute paths on the next save.
//! Unknown `#` lines are ignored (and dropped when Pulsar rewrites the file).

use std::path::{Component, Path, PathBuf};

pub const EXTENSION: &str = "m3u8";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualFile {
    /// `#PLAYLIST:`; `None` = use the file name.
    pub title: Option<String>,
    pub description: String,
    pub allow_duplicates: bool,
    /// Absolute paths, in playlist order.
    pub paths: Vec<String>,
}

impl Default for ManualFile {
    fn default() -> Self {
        Self {
            title: None,
            description: String::new(),
            allow_duplicates: true,
            paths: Vec::new(),
        }
    }
}

/// `\n` and `\\` escapes for one-line header values.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace("\r\n", "\n")
        .replace('\n', "\\n")
        .replace('\r', "\\n")
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Header values are single-line; titles additionally lose line breaks.
fn one_line(value: &str) -> String {
    value.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn parse(text: &str, playlist_dir: &Path) -> ManualFile {
    let mut file = ManualFile::default();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            if let Some(title) = rest.strip_prefix("PLAYLIST:") {
                let title = title.trim();
                if !title.is_empty() {
                    file.title = Some(title.to_string());
                }
            } else if let Some(desc) = rest.strip_prefix("PULSAR-DESCRIPTION:") {
                file.description = unescape(desc);
            } else if let Some(flag) = rest.strip_prefix("PULSAR-ALLOW-DUPLICATES:") {
                file.allow_duplicates = !flag.trim().eq_ignore_ascii_case("false");
            }
            continue;
        }
        file.paths.push(resolve_entry(line, playlist_dir));
    }
    file
}

/// An entry line as an absolute path (URLs other than `file://` are kept as-is).
fn resolve_entry(line: &str, playlist_dir: &Path) -> String {
    if let Some(path) = file_url_to_path(line) {
        return path;
    }
    if line.contains("://") {
        return line.to_string();
    }
    let path = Path::new(line);
    if path.is_absolute() || line.starts_with('\\') || line.starts_with('/') {
        line.to_string()
    } else {
        normalize(&playlist_dir.join(path)).to_string_lossy().into_owned()
    }
}

/// Remove `.` and `..` components without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// `file:///C:/Music/a%20b.mp3` → `C:\Music\a b.mp3` (Windows) or
/// `file:///home/x/a.mp3` → `/home/x/a.mp3`.
fn file_url_to_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest);
    if cfg!(windows) {
        // "/C:/x" → "C:\x"
        let trimmed = decoded.strip_prefix('/').unwrap_or(&decoded);
        Some(trimmed.replace('/', "\\"))
    } else {
        Some(decoded)
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One entry to write: its path and, when the track is in the library, the
/// `#EXTINF` information other players show before reading the file.
pub struct WriteEntry<'a> {
    pub path: &'a str,
    pub extinf: Option<(Option<i64>, String)>,
}

pub fn render(title: &str, description: &str, allow_duplicates: bool, entries: &[WriteEntry<'_>]) -> String {
    let mut out = String::from("#EXTM3U\n");
    out.push_str(&format!("#PLAYLIST:{}\n", one_line(title)));
    if !description.is_empty() {
        out.push_str(&format!("#PULSAR-DESCRIPTION:{}\n", escape(description)));
    }
    if !allow_duplicates {
        out.push_str("#PULSAR-ALLOW-DUPLICATES:false\n");
    }
    for e in entries {
        if let Some((secs, label)) = &e.extinf {
            out.push_str(&format!("#EXTINF:{},{}\n", secs.unwrap_or(-1), one_line(label)));
        }
        out.push_str(&one_line(e.path));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let entries = [
            WriteEntry { path: "/m/a.mp3", extinf: Some((Some(215), "A - T".into())) },
            WriteEntry { path: "/m/missing.mp3", extinf: None },
            WriteEntry { path: "/m/a.mp3", extinf: None },
        ];
        let text = render("Road\ntrip", "Line 1\nC:\\x", false, &entries);
        assert!(text.contains("#PLAYLIST:Road trip\n"));
        let back = parse(&text, Path::new("/pl"));
        assert_eq!(back.title.as_deref(), Some("Road trip"));
        assert_eq!(back.description, "Line 1\nC:\\x");
        assert!(!back.allow_duplicates);
        assert_eq!(back.paths, vec!["/m/a.mp3", "/m/missing.mp3", "/m/a.mp3"]);
    }

    #[test]
    fn foreign_playlists() {
        let dir = if cfg!(windows) { Path::new("C:\\pl\\sub") } else { Path::new("/pl/sub") };
        let text = "\u{feff}#EXTM3U\r\n#EXTINF:1,x\r\n../Music/a.mp3\r\nhttp://radio/stream\r\n";
        let f = parse(text, dir);
        assert_eq!(f.title, None);
        assert!(f.allow_duplicates);
        let expected = if cfg!(windows) { "C:\\pl\\Music\\a.mp3" } else { "/pl/Music/a.mp3" };
        assert_eq!(f.paths, vec![expected.to_string(), "http://radio/stream".to_string()]);
    }

    #[test]
    fn file_urls() {
        let url = if cfg!(windows) { "file:///C:/My%20Music/a.mp3" } else { "file:///home/x/My%20Music/a.mp3" };
        let expected = if cfg!(windows) { "C:\\My Music\\a.mp3" } else { "/home/x/My Music/a.mp3" };
        assert_eq!(file_url_to_path(url).as_deref(), Some(expected));
        assert_eq!(percent_decode("100%"), "100%");
    }
}
