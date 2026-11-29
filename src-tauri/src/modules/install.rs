//! "Install from zip…" (Settings → General → Modules).
//!
//! Two steps, so the user sees what a zip holds before anything in the modules
//! folder changes:
//!
//! 1. [`stage`] reads the zip and unpacks it into
//!    `<modules>/.installing/<token>/<id>/`. Every entry is checked first: a
//!    path that would land outside the module's folder (`..`, a root or drive,
//!    a link) refuses the whole zip, and so does more than [`MAX_TOTAL_BYTES`]
//!    of content. The staged folder is then validated like any installed module
//!    ([`super::load_module`]); a broken or too-new module is refused here.
//! 2. [`commit`] moves the staged folder into `<modules>/<id>/`. A module
//!    already there is sent to the recycle bin first (only when the user agreed
//!    to replace it). The module's data folder is separate and stays.
//!
//! `module.toml` may be at the top of the zip or inside a single top folder
//! (GitHub's "Download ZIP" adds `<repo>-<branch>/`). The installed folder is
//! named after the manifest's `id`, never after the zip.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::{is_valid_id, load_module, safe_relative, ModuleInfo, ModuleStatus, MANIFEST, RESERVED_IDS};
use crate::config::BUILTIN_MODULES;
use crate::error::{AppError, AppResult};

/// Folder inside the modules folder that holds staged installs. Discovery
/// skips folders whose name starts with `.`.
pub const STAGING_DIR: &str = ".installing";

/// Most content a module zip may unpack to.
pub const MAX_TOTAL_BYTES: u64 = 100 * 1024 * 1024;

/// Most entries (files and folders) a module zip may hold.
const MAX_ENTRIES: usize = 10_000;

/// Entries that archivers add and that are never part of a module.
fn is_junk(path: &str) -> bool {
    path.starts_with("__MACOSX/")
        || path.rsplit('/').next().is_some_and(|name| name == ".DS_Store" || name == "Thumbs.db")
}

/// What the user is asked to confirm.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipPreview {
    /// Hands the staged folder to [`commit`] or [`cancel`].
    pub token: String,
    /// The module in the zip, validated.
    pub module: ModuleInfo,
    /// The module of the same id that is installed now, if any (official or
    /// in the user's folder).
    pub installed: Option<ModuleInfo>,
}

/// Raw manifest fields needed before unpacking.
#[derive(Deserialize)]
struct ManifestId {
    id: Option<String>,
}

/// One zip entry, checked: its path inside the module folder.
struct Entry {
    index: usize,
    relative: PathBuf,
    is_dir: bool,
}

fn staging_root(modules_dir: &Path) -> PathBuf {
    modules_dir.join(STAGING_DIR)
}

fn new_token() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

/// A token from [`stage`]: hex digits and `-` only, so it can't name a path
/// outside the staging folder.
fn token_folder(modules_dir: &Path, token: &str) -> AppResult<PathBuf> {
    if token.is_empty() || token.len() > 64 || !token.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(AppError::Other("unknown install".into()));
    }
    Ok(staging_root(modules_dir).join(token))
}

/// Remove every staged install (at startup: one left behind by a crash).
pub fn clear_staging(modules_dir: &Path) {
    let root = staging_root(modules_dir);
    if root.exists() {
        if let Err(e) = fs::remove_dir_all(&root) {
            log::warn!("could not remove {}: {e}", root.display());
        }
    }
}

/// The path of a zip entry inside the zip, or why it isn't acceptable.
fn entry_path(name: &str) -> Result<String, String> {
    let unified = name.replace('\\', "/");
    if unified.starts_with('/') || unified.contains(':') || unified.split('/').any(|p| p == ".." || p == ".") {
        return Err(format!("the zip holds a path that leads outside its folder: {name}"));
    }
    Ok(unified.trim_end_matches('/').to_string())
}

/// Read and check every entry; returns the module id, the checked entries
/// (relative to the module folder) and the prefix of the module inside the zip.
fn plan<R: Read + std::io::Seek>(archive: &mut zip::ZipArchive<R>) -> AppResult<(String, Vec<Entry>)> {
    if archive.len() > MAX_ENTRIES {
        return Err(AppError::Other(format!("the zip holds more than {MAX_ENTRIES} files")));
    }
    let mut paths = Vec::with_capacity(archive.len());
    let mut declared: u64 = 0;
    for i in 0..archive.len() {
        let file = archive.by_index_raw(i).map_err(zip_error)?;
        let name = file.name().map_err(zip_error)?;
        let path = entry_path(&name).map_err(AppError::Other)?;
        if path.is_empty() || is_junk(&path) || is_junk(&format!("{path}/")) {
            continue;
        }
        if file.is_symlink() {
            return Err(AppError::Other(format!("the zip holds a link, which modules can't contain: {path}")));
        }
        declared = declared.saturating_add(file.size());
        paths.push((i, path, file.is_dir()));
    }
    if declared > MAX_TOTAL_BYTES {
        return Err(AppError::Other("the zip unpacks to more than 100 MB".into()));
    }

    // module.toml at the top, or in the single top folder.
    let prefix = if paths.iter().any(|(_, p, d)| !d && p == MANIFEST) {
        String::new()
    } else {
        let tops: std::collections::BTreeSet<&str> =
            paths.iter().map(|(_, p, _)| p.split('/').next().unwrap_or("")).collect();
        let only_top = (tops.len() == 1).then(|| tops.into_iter().next().unwrap_or(""));
        match only_top {
            Some(top) if paths.iter().any(|(_, p, d)| !d && *p == format!("{top}/{MANIFEST}")) => format!("{top}/"),
            _ => {
                return Err(AppError::Other(format!(
                    "the zip has no {MANIFEST} at its top or in a single folder, so it isn't a Pulsar module"
                )))
            }
        }
    };

    let manifest_index = paths
        .iter()
        .find(|(_, p, d)| !d && *p == format!("{prefix}{MANIFEST}"))
        .map(|(i, _, _)| *i)
        .ok_or_else(|| AppError::Other(format!("{MANIFEST} is missing")))?;
    let mut text = String::new();
    archive
        .by_index(manifest_index)
        .map_err(zip_error)?
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .map_err(|e| AppError::Other(format!("{MANIFEST} can't be read: {e}")))?;
    let id = toml::from_str::<ManifestId>(&text)
        .map_err(|e| AppError::Other(format!("{MANIFEST} is invalid: {}", e.message())))?
        .id
        .unwrap_or_default();
    if !is_valid_id(&id) {
        return Err(AppError::Other(format!(
            "the manifest id \"{id}\" isn't a valid module id (lower-case letters, digits and '-', starting with a letter)"
        )));
    }
    if BUILTIN_MODULES.contains(&id.as_str()) || RESERVED_IDS.contains(&id.as_str()) {
        return Err(AppError::Other(format!("\"{id}\" is reserved for Pulsar")));
    }

    let mut entries = Vec::new();
    for (index, path, is_dir) in paths {
        let Some(inside) = path.strip_prefix(&prefix) else {
            continue; // only possible for the top folder itself
        };
        if inside.is_empty() {
            continue;
        }
        let relative = safe_relative(inside).map_err(AppError::Other)?;
        entries.push(Entry { index, relative, is_dir });
    }
    Ok((id, entries))
}

fn zip_error(e: zip::result::ZipError) -> AppError {
    AppError::Other(format!("the zip can't be read: {e}"))
}

/// Unpack `zip` into a staging folder and validate it. Nothing outside
/// `<modules>/.installing` changes.
pub fn stage(modules_dir: &Path, zip_path: &Path, installed: Option<ModuleInfo>) -> AppResult<ZipPreview> {
    let file = fs::File::open(zip_path)
        .map_err(|e| AppError::Other(format!("{} can't be opened: {e}", zip_path.display())))?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(zip_error)?;
    let (id, entries) = plan(&mut archive)?;
    if installed.as_ref().is_some_and(|m| m.id != id) {
        return Err(AppError::Other("internal error: installed module id mismatch".into()));
    }

    let token = new_token();
    let token_dir = token_folder(modules_dir, &token)?;
    let folder = token_dir.join(&id);
    let result = (|| -> AppResult<ModuleInfo> {
        fs::create_dir_all(&folder)?;
        let mut written: u64 = 0;
        for entry in &entries {
            let target = folder.join(&entry.relative);
            if entry.is_dir {
                fs::create_dir_all(&target)?;
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut source = archive.by_index(entry.index).map_err(zip_error)?;
            let mut out = fs::File::create(&target)?;
            // Count what is really unpacked; the sizes in the zip's directory
            // can lie.
            let budget = MAX_TOTAL_BYTES - written;
            let copied = std::io::copy(&mut (&mut source).take(budget + 1), &mut out)
                .map_err(|e| AppError::Other(format!("{} can't be unpacked: {e}", entry.relative.display())))?;
            out.flush()?;
            written += copied;
            if written > MAX_TOTAL_BYTES {
                return Err(AppError::Other("the zip unpacks to more than 100 MB".into()));
            }
        }
        let module = load_module(&folder);
        match module.status {
            ModuleStatus::Ok => Ok(module),
            ModuleStatus::Incompatible => Err(AppError::Other(format!(
                "{} can't run here: {}; update Pulsar first",
                module.name,
                module.error.clone().unwrap_or_default()
            ))),
            ModuleStatus::Error => Err(AppError::Other(format!(
                "{} can't be loaded: {}",
                module.name,
                module.error.clone().unwrap_or_default()
            ))),
        }
    })();
    match result {
        Ok(module) => {
            log::info!("staged module \"{id}\" {} from {}", module.version, zip_path.display());
            Ok(ZipPreview { token, module, installed })
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&token_dir);
            Err(e)
        }
    }
}

/// The staged module of `token`: its folder and id.
fn staged(modules_dir: &Path, token: &str) -> AppResult<(PathBuf, String)> {
    let token_dir = token_folder(modules_dir, token)?;
    let mut ids = fs::read_dir(&token_dir)
        .map_err(|_| AppError::Other("this install has expired; choose the zip again".into()))?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned());
    let id = ids.next().ok_or_else(|| AppError::Other("this install has expired; choose the zip again".into()))?;
    Ok((token_dir.join(&id), id))
}

/// Move a staged module into the modules folder. `replace` must be true when a
/// module of that id is already in the user's folder; that folder goes to the
/// recycle bin. Returns the module id.
pub fn commit(modules_dir: &Path, token: &str, replace: bool) -> AppResult<String> {
    let (folder, id) = staged(modules_dir, token)?;
    let target = modules_dir.join(&id);
    if target.exists() {
        if !replace {
            return Err(AppError::Other(format!("a module \"{id}\" is already installed")));
        }
        trash::delete(&target)
            .map_err(|e| AppError::Other(format!("the installed copy of \"{id}\" can't be moved to the recycle bin: {e}")))?;
        log::info!("module \"{id}\": previous copy moved to the recycle bin");
    }
    fs::rename(&folder, &target)
        .map_err(|e| AppError::Other(format!("\"{id}\" can't be moved into the modules folder: {e}")))?;
    let _ = fs::remove_dir_all(token_folder(modules_dir, token)?);
    log::info!("installed module \"{id}\" into {}", target.display());
    Ok(id)
}

/// Throw away a staged install (the user cancelled).
pub fn cancel(modules_dir: &Path, token: &str) -> AppResult<()> {
    let dir = token_folder(modules_dir, token)?;
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsar-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const MANIFEST_OK: &str = "id = \"hello\"\nname = \"Hello\"\nversion = \"1.0.0\"\napi = 1\n";

    /// Write a zip with `(name, content)` entries; a name ending in `/` is a folder.
    fn make_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in entries {
            if name.ends_with('/') {
                w.add_directory(*name, options).unwrap();
            } else {
                w.start_file(*name, options).unwrap();
                w.write_all(content).unwrap();
            }
        }
        w.finish().unwrap();
    }

    fn err(r: AppResult<ZipPreview>) -> String {
        match r {
            Ok(p) => panic!("expected an error, staged {}", p.module.id),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn flat_and_single_folder_zips_install() {
        let dir = temp_dir("layouts");
        let modules = dir.join("modules");
        fs::create_dir_all(&modules).unwrap();

        let flat = dir.join("flat.zip");
        make_zip(&flat, &[("module.toml", MANIFEST_OK.as_bytes()), ("main.js", b"export default {}"), ("lib/x.js", b"")]);
        let preview = stage(&modules, &flat, None).unwrap();
        assert_eq!(preview.module.id, "hello");
        assert_eq!(commit(&modules, &preview.token, false).unwrap(), "hello");
        assert!(modules.join("hello/lib/x.js").is_file());
        assert!(!staging_root(&modules).join(&preview.token).exists());

        // GitHub-style: one top folder with any name; junk from macOS ignored.
        let nested = dir.join("nested.zip");
        make_zip(
            &nested,
            &[
                ("hello-main/", b""),
                ("hello-main/module.toml", MANIFEST_OK.replace("1.0.0", "1.1.0").as_bytes()),
                ("hello-main/main.js", b""),
                ("__MACOSX/hello-main/._main.js", b""),
            ],
        );
        let preview = stage(&modules, &nested, None).unwrap();
        assert_eq!(preview.module.version, "1.1.0");
        // Already installed: refused without replace.
        assert!(commit(&modules, &preview.token, false).unwrap_err().to_string().contains("already installed"));
        cancel(&modules, &preview.token).unwrap();
        assert!(!staging_root(&modules).join(&preview.token).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsafe_or_invalid_zips_are_refused() {
        let dir = temp_dir("refused");
        let modules = dir.join("modules");
        fs::create_dir_all(&modules).unwrap();
        let zip = dir.join("x.zip");

        make_zip(&zip, &[("module.toml", MANIFEST_OK.as_bytes()), ("main.js", b""), ("../evil.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("outside"));
        make_zip(&zip, &[("module.toml", MANIFEST_OK.as_bytes()), ("main.js", b""), ("C:/evil.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("outside"));
        make_zip(&zip, &[("module.toml", MANIFEST_OK.as_bytes()), ("main.js", b""), ("/evil.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("outside"));
        make_zip(&zip, &[("a/module.toml", MANIFEST_OK.as_bytes()), ("b/main.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("no module.toml"));
        make_zip(&zip, &[("module.toml", b"id = \"Bad Id\"\nversion = \"1\"\napi = 1\n"), ("main.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("isn't a valid module id"));
        make_zip(&zip, &[("module.toml", b"id = \"library\"\nversion = \"1\"\napi = 1\n"), ("main.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("reserved"));
        make_zip(&zip, &[("module.toml", MANIFEST_OK.as_bytes())]);
        assert!(err(stage(&modules, &zip, None)).contains("main.js is missing"));
        make_zip(&zip, &[("module.toml", MANIFEST_OK.replace("api = 1", "api = 99").as_bytes()), ("main.js", b"")]);
        assert!(err(stage(&modules, &zip, None)).contains("update Pulsar"));
        {
            let mut w = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
            let options = SimpleFileOptions::default();
            w.start_file("module.toml", options).unwrap();
            w.write_all(MANIFEST_OK.as_bytes()).unwrap();
            w.start_file("main.js", options).unwrap();
            w.add_symlink("link.js", "../../outside.js", options).unwrap();
            w.finish().unwrap();
        }
        assert!(err(stage(&modules, &zip, None)).contains("link"));
        fs::write(&zip, b"not a zip").unwrap();
        assert!(err(stage(&modules, &zip, None)).contains("can't be read"));

        // Over the size cap: one highly compressible file.
        let big = vec![0u8; (MAX_TOTAL_BYTES + 1) as usize];
        make_zip(&zip, &[("module.toml", MANIFEST_OK.as_bytes()), ("main.js", b""), ("big.bin", &big)]);
        assert!(err(stage(&modules, &zip, None)).contains("100 MB"));

        // Nothing was left behind in the modules folder or staging.
        let left: Vec<_> = fs::read_dir(staging_root(&modules)).map(|r| r.flatten().count()).into_iter().collect();
        assert!(left.iter().all(|n| *n == 0));
        assert!(!modules.join("hello").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_cant_name_other_folders() {
        let dir = temp_dir("tokens");
        assert!(token_folder(&dir, "../x").is_err());
        assert!(token_folder(&dir, "").is_err());
        assert!(commit(&dir, "abc-1", false).unwrap_err().to_string().contains("expired"));
        let _ = fs::remove_dir_all(&dir);
    }
}
