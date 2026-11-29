//! Modules (v0.3): add-ons written in JavaScript that run inside Pulsar's
//! window and use the `pulsar` API (see docs/modules/api-reference.md).
//!
//! A module is a folder `<config dir>/Pulsar/modules/<id>/` holding a
//! `module.toml` manifest and ES-module JavaScript. Its files are served to the
//! WebView by the `module://` URI scheme ([`ModuleRegistry::resolve_file`]),
//! never anything outside the folder. Its data (settings and whatever it
//! stores) lives in `<data dir>/Pulsar/module-data/<id>/`, so updating or
//! removing the module folder keeps it.
//!
//! Modules run with full trust (like VS Code extensions): what they can change
//! is limited to what the API offers ([`api`]). There are no permission tiers.
//!
//! Official modules (v0.4) ship inside the installer in a read-only bundled
//! folder (`<resources>/modules`, built from `modules/` in the repository).
//! They are off by default and update with the app. A module with the same id
//! in the user's modules folder overrides the bundled one: a development copy,
//! or a zip from the Modules release. [`ModuleRegistry::revert_to_official`]
//! removes that copy again.

pub mod api;
pub mod install;
pub mod jobs;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::BUILTIN_MODULES;
use crate::error::{AppError, AppResult};

/// The module API version this build implements. A manifest asking for a
/// higher `api` is listed as "needs a newer Pulsar" and can't be enabled.
pub const API_VERSION: u32 = 1;

/// This build's version, compared with a manifest's `min_pulsar`. The API can
/// gain methods without a new `api` number, so `min_pulsar` is what keeps a
/// module that uses them off an older Pulsar.
pub const PULSAR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Manifest file name inside a module folder.
pub const MANIFEST: &str = "module.toml";

/// Settings file inside a module's data folder.
const SETTINGS_FILE: &str = "settings.json";

/// Longest module id, in characters.
const MAX_ID_CHARS: usize = 64;

/// Largest file a module may write or read through the data API.
const MAX_DATA_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// `module://<id>/@data/<path>` serves `<path>` from the module's data folder.
pub const DATA_URL_PREFIX: &str = "@data/";

/// Ids reserved for built-in views (and Settings).
const RESERVED_IDS: &[&str] = &["settings", "pulsar", "core", "queue"];

/// A module id: lower-case ASCII letters, digits and `-`, starting with a
/// letter, at most 64 characters (it is also the folder name).
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_CHARS
        && id.as_bytes()[0].is_ascii_lowercase()
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// One field of a module's settings page, declared in its manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingField {
    pub key: String,
    /// `boolean`, `number`, `text` or `choice`.
    #[serde(rename = "type")]
    pub kind: SettingKind,
    pub label: String,
    /// Help tip shown in the Settings view's right panel.
    #[serde(default)]
    pub help: String,
    /// Sub-section of the module's Settings group this field is listed under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Shown after a number box ("%", "s").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// `choice` fields: the values offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SettingOption>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Boolean,
    Number,
    Text,
    Choice,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingOption {
    pub value: String,
    pub label: String,
}

/// `module.toml` as written by the author (everything optional here, so a
/// broken manifest still produces a listing with a useful error).
#[derive(Debug, Default, Deserialize)]
struct RawManifest {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    description: Option<String>,
    api: Option<u32>,
    min_pulsar: Option<String>,
    main: Option<String>,
    #[serde(default)]
    settings: Vec<SettingField>,
}

/// Whether a module can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleStatus {
    /// The manifest is valid; the module can be enabled.
    Ok,
    /// The manifest or folder is broken (see `error`).
    Error,
    /// The module needs a newer module API or a newer Pulsar than this
    /// build (see `error`).
    Incompatible,
}

/// An installed module as listed in Settings → General → Modules.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub api: u32,
    /// The oldest Pulsar version the module runs on (`min_pulsar`; empty when
    /// the manifest doesn't say).
    pub min_pulsar: String,
    /// Entry point, relative to the module folder.
    pub main: String,
    /// Absolute path of the module folder.
    pub folder: String,
    pub settings: Vec<SettingField>,
    pub status: ModuleStatus,
    pub error: Option<String>,
    /// An official module from Pulsar's bundled folder.
    pub official: bool,
    /// A module in the user's folder that replaces the official module of the
    /// same id (a development copy, or a zip installed by hand).
    pub overrides_official: bool,
    /// With `overrides_official`: the version of the official module it
    /// replaces, so Settings can say when Pulsar's own copy is newer.
    pub official_version: Option<String>,
}

/// The installed modules and where they live.
#[derive(Clone)]
pub struct ModuleRegistry {
    /// `<config dir>/Pulsar/modules`.
    dir: PathBuf,
    /// The official modules shipped with Pulsar (read-only); `None` when the
    /// build has none.
    bundled_dir: Option<PathBuf>,
    /// `<data dir>/Pulsar/module-data`.
    data_dir: PathBuf,
    modules: Arc<RwLock<Vec<ModuleInfo>>>,
}

impl ModuleRegistry {
    pub fn new(dir: PathBuf, bundled_dir: Option<PathBuf>, data_dir: PathBuf) -> Self {
        let registry = Self { dir, bundled_dir, data_dir, modules: Arc::new(RwLock::new(Vec::new())) };
        // An install that was staged but never confirmed (Pulsar closed or crashed).
        install::clear_staging(&registry.dir);
        registry.reload();
        registry
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Re-read the modules folder ("Reload modules").
    pub fn reload(&self) -> Vec<ModuleInfo> {
        if let Err(e) = fs::create_dir_all(&self.dir) {
            log::warn!("could not create the modules folder {}: {e}", self.dir.display());
        }
        let found = discover_all(&self.dir, self.bundled_dir.as_deref());
        for m in &found {
            match m.status {
                ModuleStatus::Ok if m.official => log::info!("official module \"{}\" {} found", m.id, m.version),
                ModuleStatus::Ok if m.overrides_official => {
                    log::info!("module \"{}\" {} found (replaces the official module)", m.id, m.version)
                }
                ModuleStatus::Ok => log::info!("module \"{}\" {} found", m.id, m.version),
                _ => log::warn!(
                    "module folder \"{}\" can't be loaded: {}",
                    m.id,
                    m.error.as_deref().unwrap_or("needs a newer Pulsar")
                ),
            }
        }
        *self.modules.write().unwrap_or_else(|p| p.into_inner()) = found.clone();
        found
    }

    pub fn list(&self) -> Vec<ModuleInfo> {
        self.modules.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn get(&self, id: &str) -> Option<ModuleInfo> {
        self.modules
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .find(|m| m.id == id)
            .cloned()
    }

    /// A loadable module, or why it isn't one.
    pub fn loadable(&self, id: &str) -> AppResult<ModuleInfo> {
        let module = self
            .get(id)
            .ok_or_else(|| AppError::Other(format!("module \"{id}\" is not installed")))?;
        match module.status {
            ModuleStatus::Ok => Ok(module),
            ModuleStatus::Incompatible => Err(AppError::Other(format!(
                "module \"{id}\" can't run here: {}",
                module.error.unwrap_or_default()
            ))),
            ModuleStatus::Error => Err(AppError::Other(format!(
                "module \"{id}\" can't be loaded: {}",
                module.error.unwrap_or_default()
            ))),
        }
    }

    /// "Revert to bundled": send the user's copy of an official module to the
    /// recycle bin, so Pulsar's own copy is used again. The data folder stays.
    pub fn revert_to_official(&self, id: &str) -> AppResult<Vec<ModuleInfo>> {
        let module = self
            .get(id)
            .ok_or_else(|| AppError::Other(format!("module \"{id}\" is not installed")))?;
        if !module.overrides_official {
            return Err(AppError::Other(format!("module \"{id}\" doesn't replace an official module")));
        }
        let folder = self.dir.join(id);
        if !is_valid_id(id) || Path::new(&module.folder) != folder || !folder.is_dir() {
            return Err(AppError::Other(format!("the copy of \"{id}\" isn't in the modules folder")));
        }
        trash::delete(&folder)
            .map_err(|e| AppError::Other(format!("the copy of \"{id}\" can't be moved to the recycle bin: {e}")))?;
        log::info!("module \"{id}\" {}: user copy moved to the recycle bin; the official module is used again", module.version);
        Ok(self.reload())
    }

    /// The file served for `module://<id>/<path>`: inside a loadable module's
    /// folder only, or (`@data/<path>`) inside its data folder, e.g. a custom
    /// view the user put there. `None` for anything else (bad id, `..`, links
    /// leading out).
    pub fn resolve_file(&self, id: &str, path: &str) -> Option<PathBuf> {
        let module = self.loadable(id).ok()?;
        let (root, path) = match path.strip_prefix(DATA_URL_PREFIX) {
            Some(rest) => (self.data_folder(id).ok()?.canonicalize().ok()?, rest),
            None => (Path::new(&module.folder).canonicalize().ok()?, path),
        };
        let relative = safe_relative(path).ok()?;
        let full = root.join(relative).canonicalize().ok()?;
        (full.starts_with(&root) && full.is_file()).then_some(full)
    }

    /// `<data dir>/Pulsar/module-data/<id>` (created on demand).
    pub fn data_folder(&self, id: &str) -> AppResult<PathBuf> {
        if !is_valid_id(id) {
            return Err(AppError::Other(format!("\"{id}\" is not a module id")));
        }
        let folder = self.data_dir.join(id);
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    /// A file or folder inside a module's data folder.
    fn data_path(&self, id: &str, path: &str) -> AppResult<PathBuf> {
        let relative = safe_relative(path).map_err(AppError::Other)?;
        Ok(self.data_folder(id)?.join(relative))
    }

    // ---- Data folder --------------------------------------------------------

    pub fn read_text(&self, id: &str, path: &str) -> AppResult<Option<String>> {
        let file = self.data_path(id, path)?;
        match fs::metadata(&file) {
            Ok(meta) if meta.len() > MAX_DATA_FILE_BYTES => {
                return Err(AppError::Other(format!("{path} is larger than 64 MB")))
            }
            Ok(meta) if !meta.is_file() => return Err(AppError::Other(format!("{path} is a folder"))),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        Ok(Some(fs::read_to_string(file)?))
    }

    /// Replace a file atomically (temporary file + rename).
    pub fn write_text(&self, id: &str, path: &str, text: &str) -> AppResult<()> {
        check_size(text)?;
        let file = self.data_path(id, path)?;
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        write_atomic(&file, text.as_bytes())?;
        log::info!("module \"{id}\" wrote {}", file.display());
        Ok(())
    }

    pub fn append_text(&self, id: &str, path: &str, text: &str) -> AppResult<()> {
        check_size(text)?;
        let file = self.data_path(id, path)?;
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut handle = fs::OpenOptions::new().create(true).append(true).open(&file)?;
        handle.write_all(text.as_bytes())?;
        log::debug!("module \"{id}\" appended to {}", file.display());
        Ok(())
    }

    /// Entries of a folder in the data folder ("" = the data folder itself).
    pub fn list_data(&self, id: &str, path: &str) -> AppResult<Vec<DataEntry>> {
        let folder = if path.trim().is_empty() {
            self.data_folder(id)?
        } else {
            self.data_path(id, path)?
        };
        let mut entries = Vec::new();
        let read = match fs::read_dir(&folder) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
            Err(e) => return Err(e.into()),
        };
        for entry in read.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64);
            entries.push(DataEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_folder: meta.is_dir(),
                size: meta.len(),
                modified,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// Delete a file or an empty folder in the data folder.
    pub fn remove_data(&self, id: &str, path: &str) -> AppResult<bool> {
        let target = self.data_path(id, path)?;
        let result = match fs::metadata(&target) {
            Ok(meta) if meta.is_dir() => fs::remove_dir(&target),
            Ok(_) => fs::remove_file(&target),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        result?;
        log::info!("module \"{id}\" deleted {}", target.display());
        Ok(true)
    }

    // ---- Settings -----------------------------------------------------------

    /// The module's settings: manifest defaults overlaid with the saved values.
    pub fn settings(&self, id: &str) -> AppResult<BTreeMap<String, Value>> {
        let module = self.loadable(id)?;
        let mut values: BTreeMap<String, Value> = module
            .settings
            .iter()
            .filter_map(|f| f.default.clone().map(|d| (f.key.clone(), d)))
            .collect();
        if let Some(text) = self.read_text(id, SETTINGS_FILE)? {
            match serde_json::from_str::<BTreeMap<String, Value>>(&text) {
                Ok(saved) => values.extend(saved),
                Err(e) => log::warn!("module \"{id}\": {SETTINGS_FILE} is unreadable ({e}); using defaults"),
            }
        }
        Ok(values)
    }

    /// Save one setting. Declared fields are checked against their type;
    /// undeclared keys are the module's own business and stored as given.
    /// `null` removes the saved value (back to the default).
    pub fn set_setting(&self, id: &str, key: &str, value: Value) -> AppResult<Value> {
        let module = self.loadable(id)?;
        if key.is_empty() || key.len() > 128 {
            return Err(AppError::Other("setting keys are 1–128 characters".into()));
        }
        let value = match module.settings.iter().find(|f| f.key == key) {
            Some(field) if !value.is_null() => check_setting(field, value).map_err(AppError::Other)?,
            _ => value,
        };
        let mut saved: BTreeMap<String, Value> = self
            .read_text(id, SETTINGS_FILE)?
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if value.is_null() {
            saved.remove(key);
        } else {
            saved.insert(key.to_string(), value.clone());
        }
        let text = serde_json::to_string_pretty(&saved).map_err(|e| AppError::Other(e.to_string()))?;
        self.write_text(id, SETTINGS_FILE, &text)?;
        Ok(if value.is_null() {
            module.settings.iter().find(|f| f.key == key).and_then(|f| f.default.clone()).unwrap_or(Value::Null)
        } else {
            value
        })
    }
}

/// One entry of [`ModuleRegistry::list_data`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataEntry {
    pub name: String,
    pub is_folder: bool,
    pub size: u64,
    /// Unix ms.
    pub modified: Option<i64>,
}

fn check_size(text: &str) -> AppResult<()> {
    if text.len() as u64 > MAX_DATA_FILE_BYTES {
        return Err(AppError::Other("module data files are limited to 64 MB".into()));
    }
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

/// A relative path that stays where it's joined: plain names only, no `..`,
/// no drive or root, no empty segments; `/` or `\` separate folders.
pub fn safe_relative(path: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for part in path.split(['/', '\\']) {
        if part.is_empty() {
            continue;
        }
        let mut components = Path::new(part).components();
        match (components.next(), components.next()) {
            (Some(Component::Normal(name)), None) if !part.contains(':') && part != "." => out.push(name),
            _ => return Err(format!("\"{path}\" is not a valid relative path")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("no file name".into());
    }
    Ok(out)
}

/// Check (and normalize) a value for a declared setting field.
fn check_setting(field: &SettingField, value: Value) -> Result<Value, String> {
    let label = &field.label;
    match field.kind {
        SettingKind::Boolean => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| format!("\"{label}\" must be true or false")),
        SettingKind::Number => {
            let n = value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| format!("\"{label}\" must be a number"))?;
            let n = n.max(field.min.unwrap_or(f64::MIN)).min(field.max.unwrap_or(f64::MAX));
            serde_json::Number::from_f64(n)
                .map(Value::Number)
                .ok_or_else(|| format!("\"{label}\" must be a number"))
        }
        SettingKind::Text => value
            .as_str()
            .map(|s| Value::String(s.to_string()))
            .ok_or_else(|| format!("\"{label}\" must be text")),
        SettingKind::Choice => {
            let s = value.as_str().ok_or_else(|| format!("\"{label}\" must be one of its options"))?;
            if field.options.iter().any(|o| o.value == s) {
                Ok(Value::String(s.to_string()))
            } else {
                Err(format!("\"{s}\" is not an option of \"{label}\""))
            }
        }
    }
}

/// The official modules in `bundled` plus the user's modules in `dir`; a user
/// module replaces the official one with the same id. Sorted by name.
fn discover_all(dir: &Path, bundled: Option<&Path>) -> Vec<ModuleInfo> {
    let mut modules = discover(dir);
    if let Some(bundled) = bundled {
        for mut official in discover(bundled) {
            match modules.iter_mut().find(|m| m.id == official.id) {
                Some(user) => {
                    user.overrides_official = true;
                    user.official_version = Some(official.version);
                }
                None => {
                    official.official = true;
                    modules.push(official);
                }
            }
        }
    }
    modules.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    modules
}

/// Every module folder under `dir`, sorted by name; broken ones included with
/// an error so the user can see why they don't load.
fn discover(dir: &Path) -> Vec<ModuleInfo> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut modules: Vec<ModuleInfo> = read
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        // `.installing` (zip installs waiting for confirmation) and other
        // hidden folders aren't modules.
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| load_module(&e.path()))
        .collect();
    modules.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    modules
}

/// Read and validate one module folder.
pub fn load_module(folder: &Path) -> ModuleInfo {
    let folder_name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut info = ModuleInfo {
        id: folder_name.clone(),
        name: folder_name.clone(),
        version: String::new(),
        author: String::new(),
        description: String::new(),
        api: API_VERSION,
        min_pulsar: String::new(),
        main: "main.js".into(),
        folder: folder.to_string_lossy().into_owned(),
        settings: Vec::new(),
        status: ModuleStatus::Error,
        error: None,
        official: false,
        overrides_official: false,
        official_version: None,
    };
    let fail = |mut info: ModuleInfo, message: String| {
        info.error = Some(message);
        info
    };

    let text = match fs::read_to_string(folder.join(MANIFEST)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return fail(info, format!("{MANIFEST} is missing"))
        }
        Err(e) => return fail(info, format!("{MANIFEST} can't be read: {e}")),
    };
    let raw: RawManifest = match toml::from_str(&text) {
        Ok(m) => m,
        Err(e) => return fail(info, format!("{MANIFEST} is invalid: {}", e.message())),
    };

    if let Some(name) = raw.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        info.name = name.to_string();
    }
    info.version = raw.version.unwrap_or_default().trim().to_string();
    info.author = raw.author.unwrap_or_default().trim().to_string();
    info.description = raw.description.unwrap_or_default().trim().to_string();

    let id = raw.id.unwrap_or_default();
    if !is_valid_id(&folder_name) {
        return fail(
            info,
            "the folder name must be the module id (lower-case letters, digits and '-', starting with a letter)".into(),
        );
    }
    if id != folder_name {
        return fail(info, format!("the manifest id \"{id}\" doesn't match the folder name \"{folder_name}\""));
    }
    if BUILTIN_MODULES.contains(&id.as_str()) || RESERVED_IDS.contains(&id.as_str()) {
        return fail(info, format!("\"{id}\" is reserved for Pulsar"));
    }
    let Some(api) = raw.api else {
        return fail(info, "the manifest doesn't say which module API it uses (api = 1)".into());
    };
    info.api = api;
    if info.version.is_empty() {
        return fail(info, "the manifest has no version".into());
    }
    if let Some(min) = raw.min_pulsar.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        if crate::updates::version_key(&min).is_none() {
            return fail(info, format!("min_pulsar \"{min}\" isn't a version such as \"0.5.0\""));
        }
        info.min_pulsar = min;
    }

    if let Some(main) = raw.main.map(|m| m.trim().to_string()).filter(|m| !m.is_empty()) {
        info.main = main;
    }
    match safe_relative(&info.main) {
        Ok(rel) if !folder.join(&rel).is_file() => {
            let main = info.main.clone();
            return fail(info, format!("the entry point {main} is missing"));
        }
        Ok(_) if !(info.main.ends_with(".js") || info.main.ends_with(".mjs")) => {
            return fail(info, "the entry point must be a .js or .mjs file".into());
        }
        Ok(_) => {}
        Err(e) => return fail(info, format!("main: {e}")),
    }

    let mut seen = std::collections::HashSet::new();
    for field in &raw.settings {
        if field.key.trim().is_empty() || !seen.insert(field.key.clone()) {
            return fail(info, format!("settings: the key \"{}\" is empty or used twice", field.key));
        }
        if field.kind == SettingKind::Choice && field.options.is_empty() {
            return fail(info, format!("settings: the choice \"{}\" has no options", field.key));
        }
        if let Some(default) = &field.default {
            if let Err(e) = check_setting(field, default.clone()) {
                return fail(info, format!("settings: default of \"{}\": {e}", field.key));
            }
        }
    }
    info.settings = raw.settings;

    if api > API_VERSION || api == 0 {
        info.status = ModuleStatus::Incompatible;
        info.error = Some(format!("it is written for module API {api}, and this Pulsar has API {API_VERSION}"));
    } else if crate::updates::is_newer(&info.min_pulsar, PULSAR_VERSION) {
        info.status = ModuleStatus::Incompatible;
        info.error = Some(format!("it needs Pulsar {} or newer, and this is Pulsar {PULSAR_VERSION}", info.min_pulsar));
    } else {
        info.status = ModuleStatus::Ok;
    }
    info
}

/// MIME type of a file served to the WebView by extension.
pub fn mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pulsar-modules-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn module(dir: &Path, id: &str, manifest: &str, main: Option<&str>) -> PathBuf {
        let folder = dir.join(id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MANIFEST), manifest).unwrap();
        if let Some(main) = main {
            fs::write(folder.join(main), "export function activate() {}").unwrap();
        }
        folder
    }

    #[test]
    fn ids() {
        assert!(is_valid_id("listen-log"));
        assert!(is_valid_id("a1"));
        assert!(!is_valid_id("Listen"));
        assert!(!is_valid_id("1abc"));
        assert!(!is_valid_id("a/b"));
        assert!(!is_valid_id(""));
        assert!(!is_valid_id(&"a".repeat(65)));
    }

    #[test]
    fn relative_paths_stay_inside() {
        assert_eq!(safe_relative("a/b.js").unwrap(), PathBuf::from("a").join("b.js"));
        for bad in ["./x.json", "../x", "a/../../x", "C:\\x", "/", "", "a/./b", "c:x"] {
            assert!(safe_relative(bad).is_err(), "{bad:?} should be refused");
        }
        // A leading slash is just a separator.
        assert_eq!(safe_relative("/main.js").unwrap(), PathBuf::from("main.js"));
    }

    #[test]
    fn manifests_are_validated() {
        let dir = temp_dir("manifest");
        let ok = module(
            &dir,
            "listen-log",
            r#"id = "listen-log"
name = "Listen Log"
version = "1.0.0"
author = "Pulsar"
api = 1

[[settings]]
key = "min_percent"
type = "number"
label = "Minimum"
default = 50
min = 0
max = 100
"#,
            Some("main.js"),
        );
        let m = load_module(&ok);
        assert_eq!(m.status, ModuleStatus::Ok, "{:?}", m.error);
        assert_eq!(m.settings.len(), 1);

        let m = load_module(&module(&dir, "future", "id = \"future\"\nversion = \"1\"\napi = 2\n", Some("main.js")));
        assert_eq!(m.status, ModuleStatus::Incompatible);
        assert!(m.error.unwrap().contains("module API 2"));

        let newer = "id = \"newer\"\nversion = \"1\"\napi = 1\nmin_pulsar = \"99.0\"\n";
        let m = load_module(&module(&dir, "newer", newer, Some("main.js")));
        assert_eq!(m.status, ModuleStatus::Incompatible);
        assert!(m.error.unwrap().contains("Pulsar 99.0 or newer"));

        let older = "id = \"older\"\nversion = \"1\"\napi = 1\nmin_pulsar = \"0.1.0\"\n";
        let m = load_module(&module(&dir, "older", older, Some("main.js")));
        assert_eq!((m.status, m.min_pulsar.as_str()), (ModuleStatus::Ok, "0.1.0"));

        let bad = "id = \"badmin\"\nversion = \"1\"\napi = 1\nmin_pulsar = \"soon\"\n";
        let m = load_module(&module(&dir, "badmin", bad, Some("main.js")));
        assert_eq!(m.status, ModuleStatus::Error);
        assert!(m.error.unwrap().contains("min_pulsar"));

        let m = load_module(&module(&dir, "mismatch", "id = \"other\"\nversion = \"1\"\napi = 1\n", Some("main.js")));
        assert_eq!(m.status, ModuleStatus::Error);

        let m = load_module(&module(&dir, "nomain", "id = \"nomain\"\nversion = \"1\"\napi = 1\n", None));
        assert!(m.error.unwrap().contains("missing"));

        let m = load_module(&module(&dir, "escape", "id = \"escape\"\nversion = \"1\"\napi = 1\nmain = \"../x.js\"\n", None));
        assert_eq!(m.status, ModuleStatus::Error);

        let m = load_module(&module(&dir, "library", "id = \"library\"\nversion = \"1\"\napi = 1\n", Some("main.js")));
        assert!(m.error.unwrap().contains("reserved"));

        let m = load_module(&module(
            &dir,
            "baddefault",
            "id = \"baddefault\"\nversion = \"1\"\napi = 1\n[[settings]]\nkey = \"x\"\ntype = \"boolean\"\nlabel = \"X\"\ndefault = 3\n",
            Some("main.js"),
        ));
        assert_eq!(m.status, ModuleStatus::Error);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_modules_override_official_ones() {
        let dir = temp_dir("bundled");
        let (user, bundled) = (dir.join("user"), dir.join("bundled"));
        fs::create_dir_all(&user).unwrap();
        fs::create_dir_all(&bundled).unwrap();
        let manifest = |id: &str, version: &str| format!("id = \"{id}\"\nversion = \"{version}\"\napi = 1\n");
        module(&bundled, "health", &manifest("health", "1.0.0"), Some("main.js"));
        module(&bundled, "player", &manifest("player", "1.0.0"), Some("main.js"));
        module(&user, "player", &manifest("player", "9.9.9"), Some("main.js"));
        let registry = ModuleRegistry::new(user, Some(bundled), dir.join("module-data"));
        assert_eq!(registry.list().len(), 2);
        let health = registry.get("health").unwrap();
        assert!(health.official && !health.overrides_official);
        let player = registry.get("player").unwrap();
        assert_eq!(player.version, "9.9.9");
        assert!(!player.official && player.overrides_official);
        assert_eq!(player.official_version.as_deref(), Some("1.0.0"));
        assert_eq!(health.official_version, None);
        // Only a copy that replaces an official module can be reverted.
        assert!(registry.revert_to_official("health").unwrap_err().to_string().contains("doesn't replace"));
        assert!(registry.revert_to_official("nothing").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_and_settings_stay_in_their_folders() {
        let dir = temp_dir("files");
        let modules = dir.join("modules");
        fs::create_dir_all(&modules).unwrap();
        module(
            &modules,
            "demo",
            "id = \"demo\"\nversion = \"1\"\napi = 1\n[[settings]]\nkey = \"on\"\ntype = \"boolean\"\nlabel = \"On\"\ndefault = true\n[[settings]]\nkey = \"pct\"\ntype = \"number\"\nlabel = \"Pct\"\nmin = 0\nmax = 100\n",
            Some("main.js"),
        );
        fs::write(dir.join("secret.txt"), "no").unwrap();
        let registry = ModuleRegistry::new(modules.clone(), None, dir.join("module-data"));

        assert!(registry.resolve_file("demo", "main.js").is_some());
        assert!(registry.resolve_file("demo", "../../secret.txt").is_none());
        assert!(registry.resolve_file("demo", "module.toml").is_some());
        assert!(registry.resolve_file("other", "main.js").is_none());
        registry.write_text("demo", "views/a.js", "export function mount() {}").unwrap();
        assert!(registry.resolve_file("demo", "@data/views/a.js").is_some());
        assert!(registry.resolve_file("demo", "@data/../modules/demo/main.js").is_none());

        registry.write_text("demo", "logs/a.txt", "one\n").unwrap();
        registry.append_text("demo", "logs/a.txt", "two\n").unwrap();
        assert_eq!(registry.read_text("demo", "logs/a.txt").unwrap().unwrap(), "one\ntwo\n");
        assert!(registry.write_text("demo", "../escape.txt", "x").is_err());
        assert_eq!(registry.read_text("demo", "missing.txt").unwrap(), None);
        assert_eq!(registry.list_data("demo", "").unwrap().iter().filter(|e| e.is_folder).count(), 2);
        assert!(registry.remove_data("demo", "logs/a.txt").unwrap());

        assert_eq!(registry.settings("demo").unwrap()["on"], Value::Bool(true));
        assert!(registry.set_setting("demo", "on", Value::from(3)).is_err());
        assert_eq!(registry.set_setting("demo", "pct", Value::from(150)).unwrap(), Value::from(100.0));
        registry.set_setting("demo", "own", Value::from("anything")).unwrap();
        let s = registry.settings("demo").unwrap();
        assert_eq!(s["pct"], Value::from(100.0));
        assert_eq!(s["own"], Value::from("anything"));
        assert_eq!(registry.set_setting("demo", "on", Value::Null).unwrap(), Value::Bool(true));
        let _ = fs::remove_dir_all(&dir);
    }
}
