#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod card_sound;
mod debug_frames;
// capture cards: Media Foundation on Windows, nokhwa (V4L2 / AVFoundation) elsewhere
#[cfg_attr(not(windows), path = "device_nokhwa.rs")]
mod device;
mod obs;
mod obs_page;
// installed fonts: DirectWrite on Windows, fontdb elsewhere
#[cfg_attr(not(windows), path = "fonts_fontdb.rs")]
mod fonts;
mod hotkey;
// the platform's OCR engine, for the core's text reading
mod ocr_engine;
mod overlay;
mod picture_find;
mod preview_shot;
#[cfg(debug_assertions)]
mod dev_debug;
mod lan;
mod updater;
mod game_registry;
mod roadmap;
mod project_health;
mod secure_store;
mod vcam;
// Xbox remote play in a window of the app (Microsoft's web player)
mod xbox;
// PS5 remote play in the app (chiaki-ng)
mod ps5;

// The reading and translating are the core's (shared with the phone apps); its modules read as this
// crate's own (`crate::config`, `crate::ocr` …).
use vi_translator_core::{config, engine, langs, memory, ocr, pagescript, screens, snapshot, speaker, sync, translate, tv};


use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::capture::Shared;
use crate::config::Config;
use crate::ocr::{Crop, Ocr};
use crate::ocr_engine::PlatformOcr;
use crate::translate::Translator;

pub const APP_TITLE: &str = "LingoPlay AI";
const IDENTIFIER: &str = "com.lingoplay.ai";
/// The folder name in Documents and Pictures.
const FOLDER: &str = "LingoPlay AI";
/// Where earlier versions kept their files (newest first): moved over on first start.
const OLD_NAMES: [(&str, &str); 2] = [("com.gta6translator.app", "GTA 6 Translator"), ("com.arabicsubs.app", "Arabic Subs")];

/// A marker inside a migrated folder: written only after the copy was checked, so a half-copied
/// folder is never taken for a finished migration.
const MIGRATION_MARK: &str = ".migrated-from";

/// What a folder migration did (logged by `move_old_folders`, checked by the tests).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Migrate {
    /// the data was copied, checked and put in place
    Copied,
    /// the destination is already a finished migration
    AlreadyDone,
    /// the destination has data of its own (or a half copy from an older build): left alone
    SkippedExisting,
    /// there is no old folder
    NoSource,
    /// the copy or the check failed; the old folder is untouched
    Failed(String),
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let path = e.path();
        // a link could point outside the folder: never follow one, and never copy its target
        if std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{} is a symbolic link", path.display())));
        }
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            std::fs::copy(&path, dest)?;
        }
    }
    Ok(())
}

/// Every entry under `root`, by relative path, with its length and SHA-256 (folders have an empty
/// hash and a trailing `/`). The migration marker itself is left out. Hashing the files is what
/// tells a complete copy from one with a same-length corrupt file.
fn tree_manifest(root: &std::path::Path) -> std::io::Result<Vec<(String, u64, String)>> {
    use sha2::{Digest, Sha256};
    use std::io::Read as _;
    fn hash(path: &std::path::Path) -> std::io::Result<String> {
        let mut f = std::fs::File::open(path)?;
        let mut h = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(format!("{:x}", h.finalize()))
    }
    fn walk(base: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, u64, String)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name == MIGRATION_MARK {
                continue;
            }
            if std::fs::symlink_metadata(&path)?.file_type().is_symlink() {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{} is a symbolic link", path.display())));
            }
            let rel = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if e.file_type()?.is_dir() {
                out.push((format!("{rel}/"), 0, String::new()));
                walk(base, &path, out)?;
            } else {
                let len = e.metadata()?.len();
                out.push((rel, len, hash(&path)?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if root.is_dir() {
        walk(root, root, &mut out)?;
    }
    out.sort();
    Ok(out)
}

/// The temporary folder a migration copies into (beside the destination, on the same disk).
fn migration_tmp(new: &std::path::Path) -> PathBuf {
    let name = new.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    new.with_file_name(format!(".{name}.migrating"))
}

/// Copy one old folder to its new place, safely and once:
/// - the copy goes to a temporary folder beside it; the old folder is never moved or deleted;
/// - it is checked file by file (names and lengths) before a marker is written;
/// - only then is it renamed into place, and only if the destination still doesn't exist;
/// - if the destination already has data (a player's, or a half copy from an old build) it is left
///   alone, never overwritten;
/// - a temporary copy left by an interrupted run is checked and finished, or copied again.
fn migrate_dir(old: &std::path::Path, new: &std::path::Path) -> Migrate {
    if !old.is_dir() {
        return Migrate::NoSource;
    }
    let source = match tree_manifest(old) {
        Ok(l) => l,
        Err(e) => return Migrate::Failed(format!("reading {}: {e}", old.display())),
    };
    if new.join(MIGRATION_MARK).is_file() {
        // a finished migration is only trusted while the destination still matches the source:
        // a changed source (or an invalid marker) leaves both folders for the player, never overwrites
        return match tree_manifest(new) {
            Ok(done) if done == source => Migrate::AlreadyDone,
            Ok(_) => Migrate::SkippedExisting,
            Err(e) => {
                eprintln!("[migrate] the finished migration {} can't be read: {e}", new.display());
                Migrate::SkippedExisting
            }
        };
    }
    if new.exists() {
        let empty = std::fs::read_dir(new).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !empty {
            return Migrate::SkippedExisting;
        }
        if let Err(e) = std::fs::remove_dir(new) {
            return Migrate::Failed(format!("{} is in the way: {e}", new.display()));
        }
    }
    let tmp = migration_tmp(new);
    // an interrupted run: a copy that is complete (names, lengths and hashes) is finished; an
    // incomplete or corrupt one—including a wrong marker—is copied again
    if tmp.exists() {
        let finished = tmp.join(MIGRATION_MARK).is_file();
        let same = tree_manifest(&tmp).map(|m| m == source).unwrap_or(false);
        if same {
            if !finished {
                let _ = std::fs::write(tmp.join(MIGRATION_MARK), old.to_string_lossy().as_bytes());
            }
            return match std::fs::rename(&tmp, new) {
                Ok(()) => Migrate::Copied,
                Err(_e) if new.exists() => {
                    let _ = std::fs::remove_dir_all(&tmp);
                    Migrate::SkippedExisting
                }
                Err(e) => Migrate::Failed(format!("putting {} in place: {e}", new.display())),
            };
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
    if let Err(e) = copy_dir(old, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Migrate::Failed(format!("copying {}: {e}", old.display()));
    }
    match tree_manifest(&tmp) {
        Ok(copied) if copied == source => {}
        Ok(_) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Migrate::Failed(format!("the copy doesn't match {} (source changed or a file is corrupt): copied again next start", old.display()));
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Migrate::Failed(format!("checking the copy: {e}"));
        }
    }
    // the marker goes in last: from here the copy may be finished by the next run as it is
    if let Err(e) = std::fs::write(tmp.join(MIGRATION_MARK), old.to_string_lossy().as_bytes()) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Migrate::Failed(format!("marking the copy: {e}"));
    }
    match std::fs::rename(&tmp, new) {
        Ok(()) => Migrate::Copied,
        Err(_e) if new.exists() => {
            let _ = std::fs::remove_dir_all(&tmp);
            Migrate::SkippedExisting
        }
        Err(e) => Migrate::Failed(format!("putting {} in place: {e}", new.display())),
    }
}

/// Copy the settings, downloaded model, translation memory and recordings of the app's earlier
/// names ("GTA 6 Translator", "Arabic Subs") to the new folders, once. The newest old folder that
/// exists wins; nothing is moved if the new folder exists, and an old folder is never deleted.
fn move_old_folders() {
    let appdata = app_data_root();
    let mut pairs = Vec::new();
    for (id, folder) in OLD_NAMES {
        pairs.push((appdata.join(id), data_dir()));
        for dir in [documents_dir(), pictures_dir()].into_iter().flatten() {
            pairs.push((dir.join(folder), dir.join(FOLDER)));
        }
    }
    for (old, new) in pairs {
        match migrate_dir(&old, &new) {
            Migrate::Copied => eprintln!("[migrate] {} -> {}", old.display(), new.display()),
            Migrate::Failed(e) => eprintln!("[migrate] {} not copied: {e}", old.display()),
            Migrate::SkippedExisting => eprintln!("[migrate] {} left alone: {} already has data", old.display(), new.display()),
            Migrate::AlreadyDone | Migrate::NoSource => {}
        }
    }
}

/// Where apps keep their settings: %APPDATA% on Windows, ~/Library/Application Support on macOS,
/// ~/.local/share on Linux.
fn app_data_root() -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into()));
    #[cfg(not(windows))]
    return dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
}
fn data_dir() -> PathBuf {
    app_data_root().join(IDENTIFIER)
}
fn config_path() -> PathBuf {
    data_dir().join("config.json")
}
fn credential_vault_path(config: &Path) -> PathBuf {
    config.with_file_name("credentials.dpapi")
}

const CREDENTIAL_FIELDS: [&str; 11] = [
    "deepl_key", "azure_key", "google_key", "libre_key", "claude_key",
    "openai_key", "custom_key", "snap_azure_key", "snap_gemini_key", "obs_password", "install_id",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CredentialVaultState {
    Missing,
    Valid,
    Unavailable,
}

fn credential_values(config: &Config) -> BTreeMap<String, String> {
    CREDENTIAL_FIELDS
        .iter()
        .filter_map(|field| {
            let value = match *field {
                "deepl_key" => &config.deepl_key,
                "azure_key" => &config.azure_key,
                "google_key" => &config.google_key,
                "libre_key" => &config.libre_key,
                "claude_key" => &config.claude_key,
                "openai_key" => &config.openai_key,
                "custom_key" => &config.custom_key,
                "snap_azure_key" => &config.snap_azure_key,
                "snap_gemini_key" => &config.snap_gemini_key,
                "obs_password" => &config.obs_password,
                "install_id" => &config.install_id,
                _ => return None,
            };
            Some(((*field).to_string(), value.clone()))
        })
        .collect()
}

fn apply_credential_values(config: &mut Config, values: &BTreeMap<String, String>) {
    for (field, value) in values {
        match field.as_str() {
            "deepl_key" => config.deepl_key = value.clone(),
            "azure_key" => config.azure_key = value.clone(),
            "google_key" => config.google_key = value.clone(),
            "libre_key" => config.libre_key = value.clone(),
            "claude_key" => config.claude_key = value.clone(),
            "openai_key" => config.openai_key = value.clone(),
            "custom_key" => config.custom_key = value.clone(),
            "snap_azure_key" => config.snap_azure_key = value.clone(),
            "snap_gemini_key" => config.snap_gemini_key = value.clone(),
            "obs_password" => config.obs_password = value.clone(),
            "install_id" => config.install_id = value.clone(),
            _ => {}
        }
    }
}

fn clear_persisted_credentials(config: &mut Config) {
    config.deepl_key.clear();
    config.azure_key.clear();
    config.google_key.clear();
    config.libre_key.clear();
    config.claude_key.clear();
    config.openai_key.clear();
    config.custom_key.clear();
    config.snap_azure_key.clear();
    config.snap_gemini_key.clear();
    config.obs_password.clear();
    config.install_id.clear();
}

fn load_desktop_config(path: &Path) -> (Config, CredentialVaultState) {
    let mut config = Config::load(&path.to_path_buf());
    #[cfg(windows)]
    {
        match secure_store::load(&credential_vault_path(path)) {
            Ok(Some(values)) => {
                apply_credential_values(&mut config, &values);
                return (config, CredentialVaultState::Valid);
            }
            Ok(None) => return (config, CredentialVaultState::Missing),
            Err(error) => {
                // Keep both the original vault and any legacy values untouched. Callers must
                // block persistence until the owner repairs the vault; this is never migration.
                eprintln!("[credentials] secure storage unavailable; persistence is blocked: {error}");
                return (config, CredentialVaultState::Unavailable);
            }
        }
    }
    #[cfg(not(windows))]
    (config, CredentialVaultState::Valid)
}
/// Debugging: where "Save frames" recordings go (one sub-folder per recording).
fn frames_dir() -> PathBuf {
    // Pictures\VI Translator\debug-frames: easy to find, and (unlike AppData) never redirected by Windows
    // into a private copy when the app is started from a packaged app.
    pictures_dir().map(|p| p.join(FOLDER).join("debug-frames")).unwrap_or_else(|| data_dir().join("debug-frames"))
}

/// The user's Pictures folder (follows OneDrive / moved folders).
fn pictures_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures);
    #[cfg(not(windows))]
    return dirs::picture_dir();
}

/// The user's Documents folder.
fn documents_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents);
    #[cfg(not(windows))]
    return dirs::document_dir();
}

/// Translation memory and lines log: Documents\VI Translator\translation-db (not AppData, which
/// Windows may redirect into a private copy).
fn db_dir() -> PathBuf {
    documents_dir()
        .map(|p| p.join(FOLDER).join("translation-db"))
        .unwrap_or_else(|| data_dir().join("translation-db"))
}

#[cfg(windows)]
fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}
fn model_dir() -> PathBuf {
    paths().model_dir()
}

/// The folders and settings file, for the core.
fn paths() -> sync::Paths {
    sync::Paths { data: data_dir(), db: db_dir(), config: config_path() }
}

/// Where game folders may be, most trusted first: one in the data dir (added later, or a translation
/// pack the player downloaded for it), then the resource dir in a packaged app, and the crate's own
/// `resources` folder under `cargo run`/`cargo tauri dev`.
fn game_roots(app: &AppHandle) -> Vec<PathBuf> {
    let mut roots = vec![data_dir().join("games")];
    for one in ["games", "resources/games"] {
        if let Ok(p) = app.path().resolve(one, tauri::path::BaseDirectory::Resource) {
            roots.push(p);
        }
    }
    // Dev-only convenience: when running straight from the crate (`cargo run`/`cargo tauri dev`)
    // the packaged resource resolver does not exist, so fall back to the source tree. A release
    // build must never read game data from the build machine's checkout: doing so masks missing
    // published packages on a developer machine and is a release-blocking trust issue.
    if cfg!(debug_assertions) {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("lingoplay-translations")
            .join("games");
        if source.is_dir() {
            roots.insert(1, source);
        }
    }
    roots
}

/// Each game's folders in every root, by game id: the data dir's first (added later, or the player's
/// own cover/pack), then the app's — so a download is never shadowed by the copy shipped with it.
fn game_dirs(app: &AppHandle) -> Vec<(String, Vec<PathBuf>)> {
    let mut found: Vec<(String, Vec<PathBuf>)> = Vec::new();
    for root in game_roots(app) {
        for game in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let path = game.path();
            if !path.is_dir() {
                continue;
            }
            let Some(id) = game.file_name().to_str().map(str::to_string) else { continue };
            let id = game_registry::folder_id(&id).to_owned();
            if id.starts_with('.') {
                continue;
            }
            match found.iter_mut().find(|(known, _)| *known == id) {
                Some((_, dirs)) => dirs.push(path),
                None => found.push((id, vec![path])),
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

// Resources and the developer checkout supply metadata and art only. Even stale
// resources left by an upgrade are not installations made by the player.
fn runtime_pack_dirs(app: &AppHandle) -> Vec<(String, Vec<PathBuf>)> {
    let mut games = game_dirs(app);
    let root = data_dir().join("games");
    for (id, dirs) in &mut games {
        dirs.retain(|dir| *dir == root.join(game_registry::folder(id)));
    }
    games
}

fn game_pack_paths(app: &AppHandle, game: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (id, dirs) in runtime_pack_dirs(app) {
        if game != id {
            continue;
        }
        // Canonical installed location is `translations/<lang>.json`.  The root-level
        // `<lang>.json` is legacy-only and is considered after the canonical location.
        let mut chosen: std::collections::BTreeMap<String, PathBuf> = std::collections::BTreeMap::new();
        for dir in dirs {
            for pack_dir in [dir.join("translations"), dir.clone()] {
                for lang in std::fs::read_dir(pack_dir).into_iter().flatten().flatten() {
                    let path = lang.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
                    if path.extension().is_none_or(|e| e != "json")
                        || name == "game.json"
                        || name == "meta.json"
                        || name.ends_with(".meta.json")
                        || name.ends_with(".old")
                    {
                        continue;
                    }
                    let Some(lang_id) = name.strip_suffix(".json").and_then(|v| lang_id(v).ok()) else { continue };
                    if !cached_pack_probe(&path, &id, &lang_id).valid { continue; }
                    chosen.entry(lang_id).or_insert(path);
                }
            }
        }
        paths.extend(chosen.into_values());
    }
    paths.sort();
    paths
}

/// The picture names tried in a game's folder, in order.
const COVER_NAMES: &[&str] = &["cover.jpg", "cover.jpeg", "cover.png", "cover.webp", "cover.svg"];

/// A game's cover as a data URL (the UI shows it straight away), from the name `meta.json` gives it
/// or the usual ones.
fn cover_of(dir: &std::path::Path, meta: &serde_json::Value) -> Option<String> {
    let named = meta["cover"].as_str().filter(|n| !n.is_empty() && !n.contains('/') && !n.contains('\\'));
    let mut names: Vec<&str> = named.into_iter().collect();
    names.extend(COVER_NAMES);
    for path in names.iter().map(|name| dir.join("user-artwork").join(name)).chain(names.iter().map(|name| dir.join(name))) {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        if bytes.len() > 6 * 1024 * 1024 {
            continue;
        }
        let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            Some("svg") => continue,
            Some("jpg" | "jpeg") => "image/jpeg",
            _ => continue,
        };
        if game_registry::validate_artwork_bytes(
            &bytes,
            path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(),
        )
        .is_err()
        {
            continue;
        }
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        return Some(format!("data:{mime};base64,{b64}"));
    }
    None
}

/// A game folder's id, as a folder name (nothing that could point outside `games`).
fn game_id(id: &str) -> Result<String, String> {
    let id = id.trim().to_ascii_lowercase();
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("bad game id".into());
    }
    Ok(id)
}

/// What the library shows of each validated game found on disk.
#[derive(Serialize)]
struct GameAsset {
    id: String,
    meta: serde_json::Value,
    cover: Option<String>,
    package_type: String,
    reviewed_languages: Vec<String>,
}

#[derive(Serialize)]
struct ArtworkResponse {
    kind: String,
    mime: String,
    data: String,
}

/// Where the owner's roadmap artwork may live, most trusted first: the data dir (always writable,
/// survives updates), the packaged resources, and the source tree while running from the checkout.
fn roadmap_roots(app: &AppHandle) -> Vec<PathBuf> {
    let mut roots = vec![data_dir().join("roadmap")];
    if let Ok(p) = app.path().resolve("resources/roadmap", tauri::path::BaseDirectory::Resource) {
        roots.push(p);
    }
    if cfg!(debug_assertions) {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("lingoplay-translations")
            .join("roadmap");
        if source.is_dir() {
            roots.insert(1, source);
        }
    }
    roots
}

/// A data URL for one validated cover file, or `None` when the bytes are not a picture we can show.
fn cover_data_url(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 6 * 1024 * 1024 {
        return None;
    }
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)?;
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return None,
    };
    game_registry::validate_artwork_bytes(&bytes, &ext).ok()?;
    use base64::Engine as _;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

/// The optional artwork a roadmap title may have: `roadmap/<id>/cover.*` in any root.
fn roadmap_cover(roots: &[PathBuf], id: &str) -> Option<String> {
    for root in roots {
        for name in COVER_NAMES {
            if let Some(url) = cover_data_url(&root.join(game_registry::folder(&id)).join(name)) {
                return Some(url);
            }
        }
    }
    None
}

/// The roadmap JSON the app should show: the player's/data-dir copy first, then the packaged
/// resource, then the source file while running from the checkout. Editing the file and reopening
/// the app is enough — no rebuild, but a malformed file never replaces the validated embedded list.
fn roadmap_entries(app: &AppHandle) -> Vec<roadmap::RoadmapGame> {
    roadmap_roots(app).into_iter().find_map(|root| {
        let bytes = read_bounded_file(&root.with_extension("json"), CATALOG_MAX_BYTES).ok()?;
        roadmap::Roadmap::from_json(std::str::from_utf8(&bytes).ok()?).ok()
    }).map(|roadmap| roadmap.games).unwrap_or_else(roadmap::embedded)
}

/// Read-only Coming Soon metadata. This never lists installed packages and cannot start a game:
/// it is a separate, validated roadmap surface used by the library and the public site. A cover is
/// attached when the owner dropped one in the roadmap folder; the UI draws its own art otherwise.
#[tauri::command]
fn roadmap_games(app: AppHandle) -> Vec<serde_json::Value> {
    let roots = roadmap_roots(&app);
    roadmap_entries(&app)
        .into_iter()
        .map(|game| {
            let cover = roadmap_cover(&roots, &game.id);
            let mut value = serde_json::to_value(&game).unwrap_or_default();
            if let (Some(cover), Some(obj)) = (cover, value.as_object_mut()) {
                obj.insert("cover".into(), serde_json::Value::String(cover));
            }
            value
        })
        .collect()
}

/// Every game folder's card information, shipped and the player's own. `game.json` is preferred;
/// historical `meta.json` is migrated by the registry loader. Invalid definitions never reach JS.
#[tauri::command]
fn game_assets(app: AppHandle) -> Vec<GameAsset> {    let mut out = Vec::new();
    let registry_roots: Vec<(PathBuf, bool)> = game_roots(&app)
        .into_iter()
        .map(|root| {
            let bundled = !root.starts_with(data_dir());
            (root, bundled)
        })
        .collect();
    let valid_ids: std::collections::HashSet<String> = game_registry::discover(&registry_roots)
        .into_iter()
        .map(|entry| {
            let _registry_location = (&entry.directory, entry.bundled);
            entry.definition.game_id
        })
        .collect();
    for (id, dirs) in game_dirs(&app) {
        if !valid_ids.contains(&id) {
            continue;
        }
        let mut meta = serde_json::Value::Null;
        let mut cover = None;
        for dir in &dirs {
            if meta.is_null() {
                meta = ["game.json", "meta.json"]
                    .into_iter()
                    .map(|name| dir.join(name))
                    .find_map(|path| std::fs::read_to_string(path).ok())
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|raw| game_registry::GameDefinition::from_json(&id, &raw).ok())
                    .map(|d| d.frontend_metadata())
                    .unwrap_or(serde_json::Value::Null);
            }
            if cover.is_none() {
                cover = cover_of(dir, &meta);
            }
            if !meta.is_null() && cover.is_some() {
                break;
            }
        }
        if meta.is_null() && cover.is_none() {
            continue;
        }
        let reviewed_languages = game_dirs(&app)
            .into_iter()
            .find(|(candidate, _)| candidate == &id)
            .map(|(_, dirs)| {
                dirs.into_iter()
                    .filter(|dir| dir.starts_with(data_dir()))
                    .flat_map(|dir| {
                        [dir.join("translations"), dir]
                            .into_iter()
                            .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
                            .filter_map(|entry| {
                                let path = entry.path();
                                let name = path.file_name()?.to_str()?;
                                let lang = name.strip_suffix(".json")?;
                                if name.ends_with(".meta.json")
                                    || validate_pack_json(
                                        &std::fs::read(&path).ok()?,
                                        &id,
                                        lang,
                                    )
                                    .is_err()
                                {
                                    return None;
                                }
                                Some(lang.to_string())
                            })
                    })
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let package_type = meta["package_type"]
            .as_str()
            .unwrap_or("reviewed-package")
            .to_string();
        out.push(GameAsset { id, meta, cover, package_type, reviewed_languages });
    }
    eprintln!("[game-assets] {} game card(s) from the games folders", out.len());
    out
}

/// Load one validated artwork resource on demand instead of decoding every full-size asset at
/// startup. The selected game's detail view can request its banner or logo explicitly.
#[tauri::command]
fn game_artwork(app: AppHandle, id: String, kind: String) -> Result<ArtworkResponse, String> {
    let id = game_id(&id)?;
    let kind = match kind.as_str() {
        "cover" | "banner" | "logo" | "thumbnail" => kind,
        _ => return Err("نوع artwork نامعتبر است.".into()),
    };
    let roots: Vec<(PathBuf, bool)> = game_roots(&app)
        .into_iter()
        .map(|root| {
            let bundled = !root.starts_with(data_dir());
            (root, bundled)
        })
        .collect();
    let entry = game_registry::discover(&roots)
        .into_iter()
        .find(|entry| entry.definition.game_id == id)
        .ok_or("بازی معتبر پیدا نشد.")?;
    let relative = match kind.as_str() {
        "cover" => entry.definition.artwork.cover.as_ref().or(entry.definition.cover.as_ref()),
        "banner" => entry.definition.artwork.banner.as_ref(),
        "logo" => entry.definition.artwork.logo.as_ref(),
        "thumbnail" => entry.definition.artwork.thumbnail.as_ref(),
        _ => unreachable!(),
    }
    .ok_or("این artwork برای بازی تعریف نشده است.")?;
    let (mime, bytes) = game_registry::read_validated_artwork(&entry.directory, relative)?;
    use base64::Engine as _;
    Ok(ArtworkResponse {
        kind,
        mime: mime.into(),
        data: format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
    })
}

/// A picture the player picked for a game: kept as a file with the game in the data dir, so covers
/// don't fill the webview's 5 MB storage and survive a cleared cache.
#[tauri::command]
fn save_game_cover(webview: tauri::Webview, id: String, data: String) -> Result<(), String> {
    main_only(&webview)?;
    let id = game_id(&id)?;
    let (mime, b64) = data.split_once(',').ok_or("not a data URL")?;
    if !mime.starts_with("data:image/") || mime.to_ascii_lowercase().contains("svg") {
        return Err("not a picture".into());
    }
    let b64 = b64.trim();
    if b64.len() > ((8 * 1024 * 1024 * 4) / 3 + 16) {
        return Err("picture too big".into());
    }
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("picture too big".into());
    }
    let ext = if mime.contains("png") {
        "png"
    } else if mime.contains("webp") {
        "webp"
    } else {
        "jpg"
    };
    game_registry::validate_artwork_bytes(&bytes, ext)?;
    let dir = data_dir().join("games").join(game_registry::folder(&id));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let user_dir = dir.join("user-artwork");
    std::fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
    for other in ["cover.png", "cover.jpg", "cover.webp", "cover.jpeg"] {
        let _ = std::fs::remove_file(user_dir.join(other));
    }
    let path = user_dir.join(format!("cover.{ext}"));
    vi_translator_core::config::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    eprintln!("[game-assets] cover saved: {}", path.display());
    Ok(())
}

// ---------------------------------------------------------------- translation packs ----------------------------------------------------------------

/// The small catalog the app reads: `{ "packs": [ { "game": "gta6", "lang": "fa", … } ] }`. It lives
/// on the project's own site, and each pack is a release asset it points at — a translation can be
/// updated without a new build of the app. `LINGOPLAY_PACKS_URL` points it elsewhere for testing.
const PACK_CATALOG_URL: &str = "https://ronhayes.github.io/lingoplay-ai/packs.json";
/// Provisioned only when the independent LingoPlay signing key is created.
/// An empty production root deliberately makes unsigned remote catalogs fail
/// closed rather than silently trusting the legacy catalog.
const LINGOPLAY_CATALOG_PUBLIC_KEY: &str = match option_env!("LINGOPLAY_RELEASE_CATALOG_PUBLIC_KEY") {
    Some(key) => key,
    None => "",
};
/// Provisioned with the same release key as the catalog unless a dedicated pack key is issued.
/// Packs are domain-separated, so a catalog signature can never be replayed as a pack signature.
const LINGOPLAY_PACK_PUBLIC_KEY: &str = match option_env!("LINGOPLAY_RELEASE_PACK_PUBLIC_KEY") {
    Some(key) => key,
    None => "",
};
const CATALOG_SCHEMA: &str = "lingoplay-catalog-v1";
const CATALOG_DOMAIN: &[u8] = b"lingoplay.catalog.v1";
const PACK_DOMAIN: &[u8] = b"lingoplay.pack.v1";
/// v2 authenticates the package metadata as well as the payload.
#[cfg(test)]
const PACK_ENVELOPE_DOMAIN: &[u8] = b"lingoplay.pack.v2";
/// A signed package is a small JSON envelope around the exact pack bytes. Versioned: v2 signs a
/// manifest (schema, game, language, version, payload SHA-256) together with the payload, so no
/// metadata field can be changed or moved into another one.
#[cfg(test)]
const PACK_ENVELOPE_SCHEMA: &str = "lingoplay-pack-envelope-v2";
#[cfg(test)]
const PACK_KEY_ID: &str = "lingoplay-pack-v1";
const CATALOG_MAX_BYTES: usize = 1024 * 1024;
const CATALOG_MAX_PACKS: usize = 4096;

#[derive(Clone, Deserialize)]
struct CatalogPack {
    game: String,
    lang: String,
    /// Content version, independent of signed container and profile versions.
    #[serde(default)]
    translation_version: Option<String>,
    #[serde(default = "default_catalog_package_type")]
    package_type: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    sha256: String,
    /// Mandatory for translation downloads; stored for offline verification on activation.
    #[serde(default)]
    signature: String,
    #[serde(default)]
    url: String,
    /// how the language is written in the player's own language ("فارسی")
    #[serde(default)]
    label: String,
    #[serde(default)]
    minimum_app_version: Option<String>,
    /// Optional signed data-only game artifacts. A non-empty list is required to contain the
    /// definition, every declarative profile/layout/cover reference, and never an executable.
    #[serde(default)]
    artifacts: Vec<CatalogArtifact>,
}

fn default_catalog_package_type() -> String {
    "reviewed-package".into()
}

#[derive(Clone, Deserialize)]
struct CatalogArtifact {
    kind: String,
    game: String,
    #[serde(default)]
    lang: Option<String>,
    version: String,
    size: u64,
    sha256: String,
    url: String,
    path: String,
    #[serde(default)]
    minimum_app_version: Option<String>,
}

#[derive(Default, Deserialize)]
struct Catalog {
    #[serde(default)]
    schema: String,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    packs: Vec<CatalogPack>,
}

#[derive(Deserialize)]
struct SignedCatalog {
    schema: String,
    key_id: String,
    revision: u64,
    /// Base64 of the exact UTF-8 bytes that are signed and parsed as Catalog.
    payload: String,
    signature: String,
}

#[derive(Serialize, Deserialize)]
struct CatalogTrustState {
    revision: u64,
    payload_sha256: String,
}

fn catalog_trust_path() -> PathBuf {
    data_dir().join("packs.catalog.trust.json")
}

fn accept_catalog_trust(body: &[u8], catalog: &Catalog) -> Result<(), String> {
    let payload = catalog_payload_bytes(body)?;
    let hash = sha256_hex(&payload);
    let path = catalog_trust_path();
    let previous = if path.exists() {
        Some(
            serde_json::from_slice::<CatalogTrustState>(&read_bounded_file(&path, 4096).map_err(|e| format!("trust state invalid: {e}"))?)
                .map_err(|e| format!("trust state invalid: {e}"))?,
        )
    } else {
        None
    };
    if let Some(previous) = previous.as_ref() {
        if catalog.revision < previous.revision {
            return Err("فهرست قدیمی‌تر از آخرین فهرست پذیرفته‌شده است.".into());
        }
        if catalog.revision == previous.revision && previous.payload_sha256 != hash {
            // Trust files written by the earlier Phase 04/05 implementation stored the
            // envelope hash.  Migrate that state only when the already verified envelope
            // contains the exact same signed payload; a same-revision payload change still
            // fails closed.
            let old = data_dir().join("packs.catalog.verified.json");
            let same_payload = read_bounded_file(&old, CATALOG_MAX_BYTES)
                .ok()
                .and_then(|bytes| catalog_payload_bytes(&bytes).ok())
                .is_some_and(|old_payload| old_payload == payload);
            let legacy_envelope_hash = read_bounded_file(&old, CATALOG_MAX_BYTES)
                .is_ok_and(|bytes| previous.payload_sha256 == sha256_hex(&bytes));
            if !(same_payload && legacy_envelope_hash) {
                return Err("دو payload متفاوت با یک revision دریافت شد.".into());
            }
        }
    }
    let verified = data_dir().join("packs.catalog.verified.json");
    let catalog_old = verified.with_extension("json.old");
    let trust_old = path.with_extension("json.old");
    let old_catalog = read_bounded_file(&verified, CATALOG_MAX_BYTES).ok();
    let old_trust = read_bounded_file(&path, 4096).ok();
    if let Some(bytes) = &old_catalog {
        vi_translator_core::config::write_atomic(&catalog_old, bytes).map_err(|e| format!("backup catalog: {e}"))?;
    }
    if let Some(bytes) = &old_trust {
        vi_translator_core::config::write_atomic(&trust_old, bytes).map_err(|e| format!("backup trust state: {e}"))?;
    }
    vi_translator_core::config::write_atomic(&data_dir().join("packs.catalog.verified.json"), body)
        .map_err(|e| {
            let _ = restore_catalog_pair(&verified, &path, old_catalog.as_deref(), old_trust.as_deref());
            format!("ذخیرهٔ catalog تأییدشده: {e}")
        })?;
    let state = serde_json::to_vec(&CatalogTrustState { revision: catalog.revision, payload_sha256: hash })
        .map_err(|e| e.to_string())?;
    if let Err(e) = vi_translator_core::config::write_atomic(&path, &state) {
        let _ = restore_catalog_pair(&verified, &path, old_catalog.as_deref(), old_trust.as_deref());
        return Err(format!("ذخیرهٔ trust state: {e}"));
    }
    let _ = std::fs::remove_file(catalog_old);
    let _ = std::fs::remove_file(trust_old);
    Ok(())
}

fn restore_catalog_pair(catalog: &Path, trust: &Path, old_catalog: Option<&[u8]>, old_trust: Option<&[u8]>) -> Result<(), String> {
    match (old_catalog, old_trust) {
        (Some(catalog_bytes), Some(trust_bytes)) => {
            vi_translator_core::config::write_atomic(catalog, catalog_bytes).map_err(|e| e.to_string())?;
            vi_translator_core::config::write_atomic(trust, trust_bytes).map_err(|e| e.to_string())?;
        }
        _ => {
            let _ = std::fs::remove_file(catalog);
            let _ = std::fs::remove_file(trust);
        }
    }
    Ok(())
}

fn cached_catalog() -> Option<Catalog> {
    let catalog_path = data_dir().join("packs.catalog.verified.json");
    let trust_path = catalog_trust_path();
    let body = read_bounded_file(&catalog_path, CATALOG_MAX_BYTES).ok()?;
    let signed = parse_signed_catalog(&body).ok()?;
    let trust = serde_json::from_slice::<CatalogTrustState>(&read_bounded_file(&trust_path, 4096).ok()?).ok()?;
    if !catalog_cache_matches(&body, signed.revision, &trust) {
        return None;
    }
    Some(signed)
}

fn catalog_cache_matches(body: &[u8], revision: u64, trust: &CatalogTrustState) -> bool {
    if trust.revision != revision {
        return false;
    }
    let payload_hash = catalog_payload_bytes(body).ok().map(|payload| sha256_hex(&payload));
    payload_hash.as_deref() == Some(trust.payload_sha256.as_str()) || trust.payload_sha256 == sha256_hex(body)
}

fn catalog_payload_bytes(body: &[u8]) -> Result<Vec<u8>, String> {
    let signed: SignedCatalog = serde_json::from_slice(body).map_err(|e| format!("فهرست امضاشده معتبر نیست: {e}"))?;
    use base64::Engine as _;
    let payload = base64::engine::general_purpose::STANDARD
        .decode(signed.payload.trim())
        .map_err(|_| "payload فهرست base64 معتبر نیست.")?;
    if payload.len() > CATALOG_MAX_BYTES {
        return Err("payload فهرست بیش از حد بزرگ است.".into());
    }
    Ok(payload)
}

#[cfg(test)]
fn catalog_trust_allowed(previous: Option<&CatalogTrustState>, revision: u64, hash: &str) -> Result<(), String> {
    if let Some(previous) = previous {
        if revision < previous.revision {
            return Err("فهرست قدیمی‌تر از آخرین فهرست پذیرفته‌شده است.".into());
        }
        if revision == previous.revision && hash != previous.payload_sha256 {
            return Err("دو payload متفاوت با یک revision دریافت شد.".into());
        }
    }
    Ok(())
}

fn catalog_public_key() -> String {
    // Test-only injection is available in debug builds; release builds can only
    // use the compiled trust root provisioned at release time.
    if cfg!(debug_assertions) && let Ok(key) = std::env::var("LINGOPLAY_CATALOG_PUBLIC_KEY") {
        return key;
    }
    LINGOPLAY_CATALOG_PUBLIC_KEY.to_string()
}

fn pack_public_key() -> String {
    // The pack trust root is separate from the catalog root so one compromised key cannot
    // impersonate the other artifact class. Debug-only injection mirrors the catalog path.
    if cfg!(debug_assertions) && let Ok(key) = std::env::var("LINGOPLAY_PACK_PUBLIC_KEY") {
        return key;
    }
    LINGOPLAY_PACK_PUBLIC_KEY.to_string()
}

fn verify_pack_signature(payload: &[u8], signature: &str, public: &str) -> Result<(), String> {
    if public.trim().is_empty() {
        return Err("کلید اعتماد بستهٔ LingoPlay هنوز provision نشده است.".into());
    }
    vi_translator_core::sign::verify_domain(PACK_DOMAIN, payload, signature, public)
        .map_err(|_| "امضای بستهٔ ترجمه معتبر نیست.".into())
}

/// The manifest a v2 envelope signature covers. Fields are newline-delimited and validated
/// (identifiers cannot contain newlines), so none can be shifted into another.
#[cfg(test)]
fn pack_envelope_manifest(schema: &str, game: &str, lang: &str, version: &str, payload_sha256: &str) -> Vec<u8> {
    format!("{schema}\n{game}\n{lang}\n{version}\n{payload_sha256}").into_bytes()
}

/// Verifies the signature over manifest + payload. The payload is included in full, so the
/// signature authenticates the exact bytes that are installed, not only their hash.
#[cfg(test)]
fn verify_pack_envelope(manifest: &[u8], payload: &[u8], signature: &str, public: &str) -> Result<(), String> {
    if public.trim().is_empty() {
        return Err("کلید اعتماد بستهٔ LingoPlay هنوز provision نشده است.".into());
    }
    let mut data = manifest.to_vec();
    data.push(b'\n');
    data.extend_from_slice(payload);
    vi_translator_core::sign::verify_domain(PACK_ENVELOPE_DOMAIN, &data, signature, public)
        .map_err(|_| "امضای بستهٔ ترجمه معتبر نیست.".into())
}

/// A directly installable package file is either a bare pack (local import, unsigned) or a
/// signed envelope that can be authenticated without any catalog or network access.
#[cfg(test)]
struct UnpackedPack {
    body: Vec<u8>,
    signed: bool,
    version: Option<String>,
    /// Authenticated identity of a signed envelope; checked against the requested game/language.
    game: Option<String>,
    lang: Option<String>,
}

#[cfg(test)]
fn unpack_pack_file_with_key(raw: Vec<u8>, public: &str) -> Result<UnpackedPack, String> {
    let header = raw.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(raw.len());
    let looks_like_json = raw.get(header) == Some(&b'{');
    if !looks_like_json {
        return Ok(UnpackedPack { body: raw, signed: false, version: None, game: None, lang: None });
    }
    let value: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| format!("فایل بسته JSON معتبر نیست: {e}"))?;
    let schema = value.get("schema").and_then(|v| v.as_str()).unwrap_or_default();
    if schema != PACK_ENVELOPE_SCHEMA {
        if value.get("format").and_then(|v| v.as_str()) == Some("lingoplay-games-v1") {
            return Ok(UnpackedPack { body: raw, signed: false, version: None, game: None, lang: None });
        }
        // An older envelope version is a downgrade to unauthenticated metadata: refuse it.
        return Err("فایل بسته نه یک بستهٔ ترجمه است و نه یک پاکت امضاشدهٔ پشتیبانی‌شده.".into());
    }
    if value.get("key_id").and_then(|v| v.as_str()) != Some(PACK_KEY_ID) {
        return Err("شناسهٔ کلید پاکت بسته معتبر نیست.".into());
    }
    let game = value.get("game").and_then(|v| v.as_str()).ok_or("پاکت بسته بازی را مشخص نمی‌کند.")?;
    let game = game_id(game)?;
    let lang = value.get("lang").and_then(|v| v.as_str()).ok_or("پاکت بسته زبان را مشخص نمی‌کند.")?;
    let lang = lang_id(lang)?;
    let version = value
        .get("version")
        .and_then(|v| v.as_str())
        .filter(|v| is_semver(v))
        .ok_or("نسخهٔ بسته در پاکت معتبر نیست.")?
        .to_string();
    let claimed = value
        .get("payload_sha256")
        .and_then(|v| v.as_str())
        .filter(|v| v.len() == 64 && v.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or("checksum پاکت بسته معتبر نیست.")?
        .to_ascii_lowercase();
    let signature = value.get("signature").and_then(|v| v.as_str()).unwrap_or_default();
    let payload = value.get("payload").and_then(|v| v.as_str()).ok_or("پاکت بسته payload ندارد.")?;
    use base64::Engine as _;
    let body = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|_| "payload پاکت بسته base64 معتبر نیست.")?;
    if body.len() > PACK_MAX_BYTES {
        return Err("بستهٔ ترجمه بیش از حد بزرگ است.".into());
    }
    if sha256_hex(&body) != claimed {
        return Err("checksum پاکت بسته با محتوای آن یکی نیست.".into());
    }
    let manifest = pack_envelope_manifest(schema, &game, &lang, &version, &claimed);
    verify_pack_envelope(&manifest, &body, signature, public)?;
    Ok(UnpackedPack { body, signed: true, version: Some(version), game: Some(game), lang: Some(lang) })
}

#[cfg(debug_assertions)]
fn dev_debug_enabled_value(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1" | "true" | "yes" | "on"))
}

#[cfg(debug_assertions)]
fn dev_debug_enabled() -> bool {
    dev_debug_enabled_value(std::env::var("LINGOPLAY_ENABLE_DEV_DEBUG").ok().as_deref())
}

fn validate_catalog(c: &Catalog) -> Result<(), String> {
    if !c.schema.is_empty() && c.schema != CATALOG_SCHEMA {
        return Err("schema فهرست بسته پشتیبانی نمی‌شود.".into());
    }
    if c.packs.len() > CATALOG_MAX_PACKS {
        return Err("فهرست بسته‌ها بیش از حد بزرگ است.".into());
    }
    let mut ids = std::collections::HashSet::new();
    for p in &c.packs {
        let game = game_id(&p.game)?;
        let lang = lang_id(&p.lang)?;
        if !ids.insert((game, lang)) {
            return Err("شناسهٔ تکراری در فهرست بسته‌ها.".into());
        }
        if p.size > PACK_MAX_BYTES as u64 {
            return Err("اندازهٔ بسته در فهرست بیش از حد بزرگ است.".into());
        }
        if p.version.is_empty() || !is_semver(&p.version)
            || p.translation_version.as_deref().is_some_and(|v| !is_semver(v)) {
            return Err("نسخهٔ بسته در فهرست معتبر نیست.".into());
        }
        if let Some(version) = &p.minimum_app_version && !is_semver(version) {
            return Err("حداقل نسخهٔ برنامه در فهرست معتبر نیست.".into());
        }
        if !matches!(p.package_type.as_str(), "profile-only" | "reviewed-package") {
            return Err("نوع package در فهرست معتبر نیست.".into());
        }
        if p.package_type == "reviewed-package" && (p.sha256.len() != 64 || !p.sha256.chars().all(|c| c.is_ascii_hexdigit())) {
            return Err("checksum فهرست معتبر نیست.".into());
        }
        if p.package_type == "reviewed-package" && p.url.is_empty() {
            return Err("بستهٔ reviewed آدرس دانلود ندارد.".into());
        }
        if !p.signature.trim().is_empty() {
            use base64::Engine as _;
            let sig = base64::engine::general_purpose::STANDARD
                .decode(p.signature.trim())
                .map_err(|_| "امضای بسته در فهرست base64 معتبر نیست.")?;
            if sig.len() != 64 {
                return Err("امضای بسته در فهرست معتبر نیست.".into());
            }
        }
        if !p.url.is_empty() && !p.url.starts_with("https://") && !p.url.starts_with('/') && !p.url.starts_with("./") {
            return Err("آدرس بسته باید HTTPS باشد.".into());
        }
        if !p.artifacts.is_empty() {
            let mut destinations = std::collections::HashSet::new();
            let mut aggregate_size = p.size;
            for artifact in &p.artifacts {
                game_id(&artifact.game)?;
                let normalized_path = artifact.path.replace('\\', "/");
                let destination_key = normalized_path.to_ascii_lowercase();
                let reserved = destination_key == "meta.json"
                    || destination_key.starts_with("translations/")
                    || destination_key.ends_with(".meta.json");
                let kind_path_ok = match artifact.kind.as_str() {
                    "game-definition" => destination_key == "game.json",
                    "profile" => destination_key.starts_with("profiles/"),
                    "layout" => destination_key.starts_with("layouts/"),
                    "cover" => destination_key.starts_with("cover"),
                    "banner" => destination_key.starts_with("banner"),
                    "logo" => destination_key.starts_with("logo"),
                    "thumbnail" => destination_key.starts_with("thumbnail"),
                    _ => false,
                };
                if artifact.game != p.game
                    || !matches!(artifact.kind.as_str(), "game-definition" | "profile" | "layout" | "cover" | "banner" | "logo" | "thumbnail")
                    || !destinations.insert(destination_key)
                    || artifact.version.is_empty()
                    || !is_semver(&artifact.version)
                    || artifact.version != p.version
                    || artifact.path.is_empty()
                    || Path::new(&artifact.path).is_absolute()
                    || normalized_path.split('/').any(|part| part.is_empty() || part == "." || part == "..")
                    || artifact.path.ends_with(".js")
                    || artifact.path.ends_with(".exe")
                    || !kind_path_ok
                    || (reserved && artifact.kind != "game-definition")
                {
                    return Err("artifact reference in the catalog is invalid.".into());
                }
                aggregate_size = aggregate_size.checked_add(artifact.size).ok_or("حجم aggregate artifact بیش از حد است.")?;
                if aggregate_size > PACK_MAX_BYTES as u64 {
                    return Err("حجم aggregate package بیش از حد بزرگ است.".into());
                }
                if let Some(lang) = &artifact.lang {
                    if lang_id(lang).is_err() {
                        return Err("artifact language is invalid.".into());
                    }
                }
                if artifact.size == 0 || artifact.size > PACK_MAX_BYTES as u64
                    || artifact.sha256.len() != 64
                    || !artifact.sha256.chars().all(|c| c.is_ascii_hexdigit())
                    || !distribution_url_allowed(&resolve_url(&pack_catalog_url(), &artifact.url))
                {
                    return Err("artifact integrity or URL metadata is invalid.".into());
                }
                if let Some(version) = &artifact.minimum_app_version {
                    if !is_semver(version) || !game_registry::version_at_least(env!("CARGO_PKG_VERSION"), version) {
                        return Err("artifact minimum application version is invalid.".into());
                    }
                }
            }
            if !p.artifacts.iter().any(|a| a.kind == "game-definition")
                || !p.artifacts.iter().any(|a| a.kind == "profile")
                || (p.package_type == "reviewed-package" && !p.artifacts.iter().any(|a| a.kind == "cover"))
            {
                return Err("remote package artifacts are incomplete.".into());
            }
        }
    }
    Ok(())
}

fn parse_signed_catalog(body: &[u8]) -> Result<Catalog, String> {
    parse_signed_catalog_with_key(body, &catalog_public_key())
}

fn parse_signed_catalog_with_key(body: &[u8], public: &str) -> Result<Catalog, String> {
    if body.len() > CATALOG_MAX_BYTES {
        return Err("فهرست بسته بیش از حد بزرگ است.".into());
    }
    let signed: SignedCatalog = serde_json::from_slice(body).map_err(|e| format!("فهرست امضاشده معتبر نیست: {e}"))?;
    if signed.schema != CATALOG_SCHEMA || signed.key_id != "lingoplay-catalog-v1" || signed.revision == 0 {
        return Err("نسخه یا شناسهٔ کلید فهرست معتبر نیست.".into());
    }
    let payload = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(signed.payload.trim())
            .map_err(|_| "payload فهرست base64 معتبر نیست.")?
    };
    if payload.len() > CATALOG_MAX_BYTES {
        return Err("payload فهرست بیش از حد بزرگ است.".into());
    }
    if public.trim().is_empty() {
        return Err("کلید اعتماد فهرست LingoPlay هنوز provision نشده است.".into());
    }
    vi_translator_core::sign::verify_domain(CATALOG_DOMAIN, &payload, &signed.signature, public)
        .map_err(|_| "امضای فهرست بسته معتبر نیست.")?;
    let payload_header: serde_json::Value =
        serde_json::from_slice(&payload).map_err(|e| format!("payload فهرست معتبر نیست: {e}"))?;
    let payload_schema = payload_header["schema"].as_str().ok_or("schema باید داخل payload امضاشده باشد.")?;
    let payload_revision = payload_header["revision"].as_u64().ok_or("revision باید داخل payload امضاشده باشد.")?;
    if payload_schema != signed.schema || payload_revision != signed.revision || payload_revision == 0 {
        return Err("metadata امنیتی envelope با payload امضاشده یکسان نیست.".into());
    }
    let catalog: Catalog = serde_json::from_value(payload_header).map_err(|e| format!("payload فهرست معتبر نیست: {e}"))?;
    if catalog.revision != signed.revision {
        return Err("revision فهرست با payload نمی‌خواند.".into());
    }
    validate_catalog(&catalog)?;
    Ok(catalog)
}

fn is_semver(value: &str) -> bool {
    let mut parts = value.trim().trim_start_matches('v').split('.');
    let valid = (0..3).all(|_| parts.next().is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())));
    valid && parts.next().is_none()
}

/// What the settings tab shows of one pack: whether it is on this PC already (a download or the copy
/// shipped with the app) and whether that copy is the catalog's version.
#[derive(Serialize, Clone)]
struct PackStatus {
    game: String,
    lang: String,
    version: String,
    size: u64,
    sha256: String,
    label: String,
    /// downloaded into the data dir (the player can remove it)
    installed: bool,
    /// came with the app
    bundled: bool,
    /// the copy that would be used is exactly the catalog's file
    up_to_date: bool,
    local_size: u64,
    /// installed from a signature-verified envelope or a signed remote catalog, never a bare
    /// local JSON file the user found somewhere
    signed: bool,
}

fn pack_catalog_url() -> String {
    std::env::var("LINGOPLAY_PACKS_URL")
        .ok()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://127.0.0.1") || u.starts_with("http://localhost"))
        .unwrap_or_else(|| PACK_CATALOG_URL.to_string())
}

/// A pack language's folder name (ISO-like: `fa`, `pt-BR`).
fn lang_id(lang: &str) -> Result<String, String> {
    let lang = lang.trim().to_ascii_lowercase();
    if lang.is_empty() || lang.len() > 16 || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad language".into());
    }
    Ok(lang)
}

fn resolve_url(base: &str, url: &str) -> String {
    if url.contains("://") {
        return url.to_string();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    let host = rest.split('/').next().unwrap_or(rest);
    if url.starts_with('/') {
        format!("{scheme}://{host}{url}")
    } else {
        let dir = base.rsplit_once('/').map(|(d, _)| d).unwrap_or(base);
        format!("{dir}/{url}")
    }
}

/// One pack's installation at a time: two downloads of the same language can't mix their files.
static PACK_INSTALL: Mutex<()> = Mutex::new(());
static CREDENTIAL_TRANSACTION: Mutex<()> = Mutex::new(());
static DOWNLOAD_OPERATIONS: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static DOWNLOAD_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const MAX_CONCURRENT_DOWNLOADS: usize = 2;
const MAX_PENDING_DOWNLOADS: usize = 4;
static DOWNLOAD_SLOTS: LazyLock<(Mutex<usize>, std::sync::Condvar)> =
    LazyLock::new(|| (Mutex::new(MAX_CONCURRENT_DOWNLOADS), std::sync::Condvar::new()));
#[derive(Clone)]
struct PackProbe {
    signature: String,
    public_key: String,
    game: String,
    lang: String,
    modified: std::time::SystemTime,
    size: u64,
    valid: bool,
    sha256: Option<String>,
    last_used: u64,
}
const PACK_PROBE_CACHE_CAPACITY: usize = 512;
static PACK_PROBE_SEQUENCE: AtomicU64 = AtomicU64::new(1);
static PACK_PROBE_CACHE: LazyLock<Mutex<HashMap<PathBuf, PackProbe>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
/// Catalog refreshes are serialized so two callers cannot accept or overwrite trust state
/// concurrently.
static CATALOG_REFRESH: Mutex<()> = Mutex::new(());

struct DownloadSlot;

impl DownloadSlot {
    fn acquire(cancelled: &AtomicBool) -> Result<Self, String> {
        let (available, wake) = &*DOWNLOAD_SLOTS;
        let mut count = available.lock().unwrap_or_else(|e| e.into_inner());
        while *count == 0 {
            if cancelled.load(Ordering::Relaxed) {
                return Err("دانلود هنگام انتظار برای ظرفیت لغو شد.".into());
            }
            let (next, _) = wake
                .wait_timeout(count, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner());
            count = next;
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err("دانلود لغو شد.".into());
        }
        *count -= 1;
        Ok(Self)
    }
}

impl Drop for DownloadSlot {
    fn drop(&mut self) {
        let (available, wake) = &*DOWNLOAD_SLOTS;
        *available.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        wake.notify_one();
    }
}

struct DownloadOperationGuard {
    key: String,
}

impl Drop for DownloadOperationGuard {
    fn drop(&mut self) {
        DOWNLOAD_OPERATIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

/// The file beside the pack kept until the new one is in place (only when a rename can't replace).
fn pack_old(target: &std::path::Path) -> PathBuf {
    target.with_file_name(format!("{}.old", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
}

/// A unique temporary name for a pack download, on the pack's own disk.
fn pack_tmp(target: &std::path::Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    target.with_file_name(format!(
        "{}.{}-{}.download",
        target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Rename, waiting out a file another program holds open for a moment (Windows sharing violation).
fn rename_retry(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut wait = Duration::from_millis(20);
    let mut last = None;
    for _ in 0..5 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let transient = matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock)
                    || matches!(e.raw_os_error(), Some(32) | Some(33));
                if !transient {
                    return Err(e);
                }
                last = Some(e);
                std::thread::sleep(wait);
                wait *= 2;
            }
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("the pack could not be replaced")))
}

/// The largest shipped pack is ~43 MB; a much bigger or a row-heavy file is refused before it is
/// parsed, so a wrong file can't make the app allocate without limit.
const PACK_MAX_BYTES: usize = 256 * 1024 * 1024;
const PACK_MAX_ROWS: usize = 2_000_000;
const PACK_MAX_NAMES: usize = 100_000;

/// The package's own metadata, checked before it is written anywhere: the format, the game and
/// language it is for, its rows and names, and the row count it declares.
fn validate_pack_json(body: &[u8], game: &str, lang: &str) -> Result<serde_json::Value, String> {
    if body.len() > PACK_MAX_BYTES {
        return Err("بستهٔ ترجمه بیش از حد بزرگ است.".into());
    }
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|e| format!("بستهٔ ترجمه JSON معتبر نیست: {e}"))?;
    if v["format"].as_str() != Some("lingoplay-games-v1") {
        return Err("قالب بستهٔ ترجمه پشتیبانی نمی‌شود.".into());
    }
    if v["game"].as_str() != Some(game) {
        return Err("شناسهٔ بازی بسته با این بازی نمی‌خواند.".into());
    }
    if v["lang"].as_str() != Some(lang) {
        return Err("زبان بسته با این زبان نمی‌خواند.".into());
    }
    let rows = v["rows"].as_array().filter(|r| !r.is_empty()).ok_or("بسته ردیف ترجمه ندارد.")?;
    if rows.len() > PACK_MAX_ROWS {
        return Err("بسته ردیف‌های بیش از حد دارد.".into());
    }
    if v["count"].as_u64().is_some_and(|n| n != rows.len() as u64) {
        return Err("تعداد ردیف‌های بسته نمی‌خواند.".into());
    }
    if let Some(names) = v.get("names") {
        let names = names.as_object().ok_or("فهرست نام‌های بسته معتبر نیست.")?;
        if names.len() > PACK_MAX_NAMES {
            return Err("فهرست نام‌های بسته بیش از حد بزرگ است.".into());
        }
    }
    Ok(v)
}

/// The sidecar beside a pack: the version that was installed and its SHA-256.
fn pack_meta(target: &std::path::Path) -> PathBuf {
    target.with_extension("meta.json")
}

fn distribution_url_allowed(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return false };
    if parsed.username() != "" || parsed.password().is_some() || parsed.host_str().is_none() {
        return false;
    }
    match parsed.scheme() {
        "https" => matches!(
            parsed.host_str(),
            Some("ronhayes.github.io" | "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com")
        ),
        "http" if cfg!(debug_assertions) => matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1")),
        _ => false,
    }
}

fn pack_meta_old(target: &std::path::Path) -> PathBuf {
    target.with_file_name(format!("{}.old", pack_meta(target).file_name().unwrap_or_default().to_string_lossy()))
}

fn pack_version(target: &std::path::Path) -> Option<String> {
    let text = String::from_utf8(read_bounded_file(&pack_meta(target), 16 * 1024).ok()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let version = v["version"].as_str().filter(|s| !s.is_empty())?.to_string();
    // a version note from another package is not trusted: its hash must be this file's
    let recorded = v["sha256"].as_str()?.trim().to_ascii_lowercase();
    let actual = sha256_file(target)?;
    (recorded.len() == 64 && recorded == actual).then_some(version)
}

/// Is `a` a newer version than `b`? The catalog's versions are `MAJOR.MINOR.PATCH`; anything else
/// isn't compared (an unknown one never blocks a replacement).
fn version_gt(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Option<(u64, u64, u64)> {
        let mut it = s.trim().trim_start_matches('v').split('.');
        let x = it.next()?.parse().ok()?;
        let y = it.next()?.parse().ok()?;
        let z = it.next()?.trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
        (it.next().is_none()).then_some((x, y, z))
    };
    matches!((parse(a), parse(b)), (Some(x), Some(y)) if x > y)
}

fn downloaded_signature(path: &Path) -> Option<String> {
    let meta: serde_json::Value = serde_json::from_slice(&read_bounded_file(&pack_meta(path), 16 * 1024).ok()?).ok()?;
    if meta["source"] != "remote" { return None; }
    Some(meta["signature"].as_str()?.to_owned())
}

fn load_downloaded_pack(path: &Path) -> anyhow::Result<(String, Vec<memory::Entry>)> {
    let (game, lang) = pack_ids(path).ok_or_else(|| anyhow::anyhow!("invalid pack identity"))?;
    let signature = downloaded_signature(path).ok_or_else(|| anyhow::anyhow!("missing download signature"))?;
    let body = read_bounded_file(path, PACK_MAX_BYTES).map_err(anyhow::Error::msg)?;
    verify_pack_signature(&body, &signature, &pack_public_key()).map_err(anyhow::Error::msg)?;
    validate_pack_json(&body, &game, &lang).map_err(anyhow::Error::msg)?;
    memory::parse_game_pack(path, body.as_slice())
}

fn write_download_meta(target: &Path, version: &str, sha256: &str, signature: &str) -> Result<(), String> {
    let body = serde_json::json!({ "version": version, "sha256": sha256, "source": "remote", "signature": signature }).to_string();
    vi_translator_core::config::write_atomic(&pack_meta(target), body.as_bytes())
        .map_err(|e| format!("نوشتن نسخهٔ بسته: {e}"))
}

/// The game and language a pack path is for (its folder and file name), validated like the rest.
fn pack_ids(target: &std::path::Path) -> Option<(String, String)> {
    let parent = target.parent()?;
    let dir = if parent.file_name()? == "translations" { parent.parent()? } else { parent };
    let game = game_id(game_registry::folder_id(dir.file_name()?.to_str()?)).ok()?;
    let name = target.file_name()?.to_str()?;
    // the backup keeps the pack's name with ".old" after it (fa.json.old)
    let name = name.strip_suffix(".old").unwrap_or(name);
    let lang = lang_id(name.strip_suffix(".json").unwrap_or(name)).ok()?;
    Some((game, lang))
}

/// Is this the pack for its folder and language, with usable rows? (A recovery keeps a backup only
/// when the copy in place is really this game's pack.)
fn pack_valid_file(target: &std::path::Path) -> bool {
    let Some((game, lang)) = pack_ids(target) else { return false };
    // enforce the size limit before reading the file, not after allocating it
    if std::fs::metadata(target).map(|m| m.len() > PACK_MAX_BYTES as u64).unwrap_or(true) {
        return false;
    }
    let Ok(body) = std::fs::read(target) else { return false };
    if validate_pack_json(&body, &game, &lang).is_err() {
        return false;
    }
    memory::load_game_pack(target).map(|(_, entries)| !entries.is_empty()).unwrap_or(false)
}

/// If an earlier replacement was cut between "the old pack aside" and "the new one in place", the
/// old pack is put back. A good copy in place wins; a corrupt copy is replaced by a valid backup;
/// if neither can be read, both are kept so nothing is lost. Call with the install lock held.
fn recover_pack(target: &std::path::Path) {
    let old = pack_old(target);
    if !old.is_file() {
        if target.is_file() && !pack_valid_file(target) {
            eprintln!("[game-pack] {} is not a valid pack (no backup to restore)", target.display());
        }
        return;
    }
    let target_ok = target.is_file() && pack_valid_file(target);
    let old_ok = pack_valid_file(&old);
    if target_ok {
        let _ = std::fs::remove_file(&old);
    } else if old_ok {
        match std::fs::rename(&old, target) {
            Ok(()) => {
                // Restore the metadata that belonged to the recovered package when it was
                // preserved before a replacement. A mismatching note is never trusted.
                let meta = pack_meta(target);
                let meta_old = pack_meta_old(target);
                if meta_old.is_file() {
                    let _ = std::fs::remove_file(&meta);
                    let _ = std::fs::rename(meta_old, &meta);
                } else if pack_version(target).is_none() {
                    let _ = std::fs::remove_file(meta);
                }
                eprintln!("[game-pack] recovered the previous pack {}", target.display());
            }
            Err(e) => eprintln!("[game-pack] could not recover {}: {e}", target.display()),
        }
    } else {
        eprintln!("[game-pack] both {} and its backup are invalid; kept for inspection", target.display());
    }
}

fn valid_installed_game_directory(root: &Path, directory: &Path) -> bool {
    let Ok(canonical) = directory.canonicalize() else { return false };
    let Ok(root_canonical) = root.canonicalize() else { return false };
    if !canonical.starts_with(&root_canonical) || canonical == root_canonical { return false }
    if directory.file_name().and_then(|v| v.to_str()).is_some_and(|v| v.starts_with('.')) {
        let Some(name) = directory.file_name().and_then(|v| v.to_str()) else { return false };
        let Some(game) = transaction_game_name(name) else { return false };
        return game_registry::validate_directory(&canonical, game).is_ok()
            && canonical.starts_with(&root_canonical);
    }
    game_registry::discover(&[(root.to_path_buf(), false)])
        .into_iter()
        .any(|entry| entry.directory == canonical)
}

fn transaction_game_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix('.')?;
    if let Some(game) = name.strip_suffix(".import-old") {
        return game_id(game).ok().map(|_| game);
    }
    let (game, nonce) = name.split_once(".import-")?;
    if game.is_empty() || nonce.is_empty() || nonce.contains('/') || nonce.contains('\\') {
        return None;
    }
    game_id(game).ok().map(|_| game)
}

fn activate_game_directory_transaction(root: &Path, target: &Path, stage: &Path, old: &Path, game: &str) -> Result<(), String> {
    if target.exists() {
        if old.exists() {
            return Err("تراکنش قبلی package هنوز قابل بررسی است.".into());
        }
        std::fs::rename(target, old).map_err(|e| format!("کنارگذاری package قبلی: {e}"))?;
    }
    if let Err(e) = std::fs::rename(stage, target) {
        if old.exists() && !target.exists() {
            let _ = std::fs::rename(old, target);
        }
        return Err(format!("فعال‌سازی package: {e}"));
    }
    let valid = valid_installed_game_directory(root, target)
        && game_registry::discover(&[(root.to_path_buf(), false)])
            .into_iter()
            .any(|found| found.definition.game_id == game && found.directory == target.canonicalize().unwrap_or_else(|_| target.to_path_buf()));
    if !valid {
        let _ = std::fs::remove_dir_all(target);
        if old.exists() {
            let _ = std::fs::rename(old, target);
        }
        return Err("package نهایی پس از فعال‌سازی معتبر نیست.".into());
    }
    if old.exists() {
        if let Err(error) = std::fs::remove_dir_all(old) {
            eprintln!("[game-pack] committed package cleanup deferred: {error}");
        }
    }
    Ok(())
}

/// Recover a complete-game directory transaction without deleting an unknown
/// directory.  The old copy is removed only after the active copy validates;
/// if activation was interrupted, a validated old copy is restored.
fn recover_game_directory_transactions() {
    let root = data_dir().join("games");
    let legacy = root.join("gta6");
    let named = root.join(game_registry::folder("gta6"));
    if !named.exists() && legacy.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.is_symlink())
        && valid_installed_game_directory(&root, &legacy)
        && let Err(e) = std::fs::rename(&legacy, &named) {
        eprintln!("[game-pack] directory migration failed: {e}");
    }
    let Ok(entries) = std::fs::read_dir(&root) else { return };
    let mut entries: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|item| (item.file_name().to_string_lossy().into_owned(), item.path()))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in entries {
        if name.ends_with(".import-old") && path.is_dir() {
            let Some(game) = transaction_game_name(&name) else { continue };
            let target = root.join(game_registry::folder(game));
            if valid_installed_game_directory(&root, &target) {
                let _ = std::fs::remove_dir_all(&path);
            } else if valid_installed_game_directory(&root, &path) && !target.exists() {
                let _ = std::fs::rename(&path, &target);
            }
        } else if name.starts_with('.') && name.contains(".import-") && path.is_dir() {
            // A valid staged directory may be activated only when no target exists.
            // Otherwise retain it for inspection; no arbitrary hidden directory is removed.
            let Some(game) = transaction_game_name(&name) else { continue };
            let target = root.join(game_registry::folder(game));
            if !target.exists() && valid_installed_game_directory(&root, &path) {
                let _ = std::fs::rename(&path, &target);
            } else if target.exists() && valid_installed_game_directory(&root, &target) {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}

/// At start: finish or clean up any replacement that was interrupted, for every game's packs.
fn recover_packs() {
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    recover_game_directory_transactions();
    let root = data_dir().join("games");
    let Ok(games) = std::fs::read_dir(&root) else { return };
    for game in games.flatten().filter(|g| g.path().is_dir()) {
        let Ok(files) = std::fs::read_dir(game.path()) else { continue };
        for f in files.flatten() {
            let path = f.path();
            let name = f.file_name().to_string_lossy().into_owned();
            if let Some(base) = name.strip_suffix(".old") {
                recover_pack(&game.path().join(base));
            } else if name.ends_with(".download") {
                // an abandoned download: kept a day in case a running install still uses it
                let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > Duration::from_secs(24 * 60 * 60));
                if old {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }
}

/// Put a downloaded pack in place: checked as this game's and language's pack, written beside it,
/// read back as the app reads it, then swapped in. The pack in place stays until the new one is
/// verified; a crash leaves either the old pack, the new one, or a recoverable `.old` copy. A
/// version older than the one already installed never replaces it.
/// Tests use the unlocked wrapper; production holds `PACK_INSTALL` and calls the locked one.
#[cfg(test)]
fn install_pack_file(target: &std::path::Path, game: &str, lang: &str, body: &[u8], version: &str) -> Result<(String, Vec<memory::Entry>), String> {
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    install_pack_file_locked(target, game, lang, body, version, "")
}

#[cfg(test)]
fn install_pack_file_locked(
    target: &std::path::Path,
    game: &str,
    lang: &str,
    body: &[u8],
    version: &str,
    signature: &str,
) -> Result<(String, Vec<memory::Entry>), String> {
    use std::io::Write as _;
    let dir = target.parent().ok_or("مسیر بستهٔ ترجمه نامعتبر است.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("پوشهٔ بسته ساخته نشد: {e}"))?;
    recover_pack(target);
    validate_pack_json(body, game, lang)?;
    if let Some(old) = pack_version(target).or_else(|| pack_version(&pack_old(target))).filter(|old| version_gt(old, version)) {
        return Err(format!("نسخهٔ {old} نصب است؛ نسخهٔ قدیمی‌تر {version} جای آن نمی‌نشیند."));
    }
    let tmp = pack_tmp(target);
    let meta = pack_meta(target);
    let meta_old = pack_meta_old(target);
    let previous_meta = std::fs::read(&meta).ok();
    let result = (|| -> Result<(String, Vec<memory::Entry>), String> {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| format!("نوشتن بسته: {e}"))?;
        f.write_all(body).map_err(|e| format!("نوشتن بسته: {e}"))?;
        f.sync_all().map_err(|e| format!("نوشتن بسته: {e}"))?;
        drop(f);
        if std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0) != body.len() as u64 {
            return Err("بسته کامل نوشته نشد.".into());
        }
        // read back exactly as the app reads it: the schema (rows, names) too
        let (pack_lang, entries) = memory::parse_game_pack(&tmp, body).map_err(|e| format!("بسته خوانده نشد: {e:#}"))?;
        if entries.is_empty() {
            return Err("بسته هیچ خط قابل استفاده‌ای ندارد.".into());
        }
        // The version note is written first, with this package's hash: if the package rename
        // fails (or a crash lands between), `pack_version` sees a hash mismatch and ignores it—
        // an old version is never trusted for new content. A failed note aborts before the swap.
        // Keep the previous note beside the old package. This closes the crash window where
        // metadata was replaced but the package rename had not happened yet.
        if previous_meta.is_some() {
            let _ = std::fs::remove_file(&meta_old);
            std::fs::rename(&meta, &meta_old).map_err(|e| format!("کنار گذاشتن متادیتای قبلی: {e}"))?;
        }
        write_download_meta(target, version, &sha256_hex(body), signature)?;
        // a rename replaces the file on Windows and Unix: the old pack stays until it works
        if rename_retry(&tmp, target).is_err() {
            // a file system where it can't replace: the old pack is set aside until the new is in
            let old = pack_old(target);
            let had = target.is_file();
            if had {
                std::fs::rename(target, &old).map_err(|e| format!("کنار گذاشتن بستهٔ قبلی: {e}"))?;
            }
            match std::fs::rename(&tmp, target) {
                Ok(()) => {
                    if had {
                        let _ = std::fs::remove_file(&old);
                    }
                    let _ = std::fs::remove_file(&meta_old);
                }
                Err(e) => {
                    if had {
                        let _ = std::fs::rename(&old, target);
                    }
                    let _ = std::fs::remove_file(pack_meta(target));
                    return Err(format!("جایگزینی بسته: {e}"));
                }
            }
        }
        let _ = std::fs::remove_file(&meta_old);
        Ok((pack_lang, entries))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&meta);
        if let Some(old) = previous_meta {
            let _ = std::fs::write(&meta, old);
        } else {
            let _ = std::fs::remove_file(&meta_old);
        }
    }
    if result.is_ok() {
        invalidate_pack_probe(target);
    }
    result
}

/// May this pack be applied to the translation memory now? Only the game in use: a download for
/// another game (or a switch made while it was downloading) must not replace the active lines.
fn pack_is_active(active_game: &str, pack_game: &str) -> bool {
    active_game == pack_game
}

// Keep the signed catalog that installed this game's profile. The global
// catalog may advance or drop this game while the player is offline.
const PROFILE_RECEIPT: &str = "profiles/catalog.signed";

fn profile_matches(entry: &game_registry::RegistryEntry, pack: &CatalogPack) -> bool {
    let d = &entry.definition;
    let matches = |kind: &str, path: &str| pack.artifacts.iter().any(|a| {
        a.kind == kind && a.path == path && read_bounded_file(&entry.directory.join(path), 256 * 1024)
            .is_ok_and(|bytes| bytes.len() as u64 == a.size && sha256_hex(&bytes).eq_ignore_ascii_case(&a.sha256))
    });
    pack.game == d.game_id && pack.package_type == d.package_type
        && (pack.package_type == "profile-only" || pack.version == d.translation_pack_version)
        && matches("game-definition", "game.json")
        && d.supported_profiles.iter().all(|id| matches("profile", &format!("profiles/{id}.json")))
}

fn restore_package_profiles(cfg: &mut Config) {
    let entries = game_registry::discover(&[(data_dir().join("games"), false)]);
    let mut verified = Vec::new();
    for entry in entries {
        let Ok(bytes) = read_bounded_file(&entry.directory.join(PROFILE_RECEIPT), CATALOG_MAX_BYTES) else { continue };
        let Ok(catalog) = parse_signed_catalog(&bytes) else { continue };
        if catalog.packs.iter().any(|p| profile_matches(&entry, p)
            && (p.package_type == "profile-only" || cached_pack_probe(
                &entry.directory.join("translations").join(format!("{}.json", p.lang)), &p.game, &p.lang
            ).sha256.is_some_and(|hash| hash.eq_ignore_ascii_case(&p.sha256))))
            && let Ok(Some(profile)) = game_registry::load_default_runtime_profile(&entry)
        {
            verified.push(profile);
        }
    }
    let keep = |id: &str| !id.starts_with("data:") || verified.iter().any(|p| id == format!("data:{}:{}", p.game, p.id));
    cfg.builtins.retain(|p| keep(&p.id));
    cfg.server_games.retain(|id| keep(id));
    cfg.game_profiles.retain(|_, id| keep(id));
    if !keep(&cfg.profile) {
        cfg.profile = if cfg.profile.starts_with("data:gta6:") { "gta6" } else { "universal" }.into();
        cfg.profile_rev = config::next_revision();
        cfg.normalize();
    }
    for profile in verified {
        cfg.install_data_profile(profile);
    }
}

fn fetch_catalog() -> Result<Catalog, String> {
    let _refresh = CATALOG_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
    let bundled = shipped_catalog;
    let url = pack_catalog_url();
    recover_catalog_cache();
    let fallback = || cached_catalog().or_else(|| bundled().ok()).unwrap_or_default();
    let http = vi_translator_core::net::http_client()
        .user_agent(concat!("lingoplay-ai/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if distribution_url_allowed(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let remote = if distribution_url_allowed(&url) {
        match http
            .get(&url)
            .send()
            .ok()
            .filter(|r| r.status().is_success())
            .and_then(|r| distribution_url_allowed(r.url().as_str()).then_some(r))
            .and_then(|r| read_response_bounded(r, CATALOG_MAX_BYTES).ok())
        {
            Some(body) => match parse_signed_catalog(&body) {
                Ok(c) => match accept_catalog_trust(&body, &c) {
                    Ok(()) => Some(c),
                    Err(e) => {
                        eprintln!("[packs] remote catalog trust state rejected: {e}");
                        None
                    }
                },
                Err(e) => {
                    eprintln!("[packs] remote catalog rejected: {e}");
                    None
                }
            },
            None => None,
        }
    } else {
        return bundled();
    };
    // Shipped metadata provides discovery, never download authority.
    let Some(mut remote) = remote else {
        let mut base = fallback();
        if let Ok(local) = bundled() {
            for bundled_pack in local.packs {
                if !base.packs.iter().any(|p| p.game == bundled_pack.game && p.lang == bundled_pack.lang) {
                    base.packs.push(bundled_pack);
                }
            }
        }
        return Ok(base);
    };
    validate_catalog(&remote)?;
    // Keep unpublished titles visible without advertising a download.
    let local = bundled()?;
    for bundled_pack in local.packs {
        if !remote.packs.iter().any(|p| p.game == bundled_pack.game && p.lang == bundled_pack.lang) {
            remote.packs.push(bundled_pack);
        }
    }
    Ok(remote)
}

fn recover_catalog_cache() {
    let catalog = data_dir().join("packs.catalog.verified.json");
    let trust = catalog_trust_path();
    if cached_catalog().is_some() {
        let _ = std::fs::remove_file(catalog.with_extension("json.old"));
        let _ = std::fs::remove_file(trust.with_extension("json.old"));
        return;
    }
    let old_catalog = catalog.with_extension("json.old");
    let old_trust = trust.with_extension("json.old");
    let Ok(catalog_bytes) = read_bounded_file(&old_catalog, CATALOG_MAX_BYTES) else { return };
    let Ok(trust_bytes) = read_bounded_file(&old_trust, 4096) else { return };
    let Ok(signed) = parse_signed_catalog(&catalog_bytes) else { return };
    let Ok(state) = serde_json::from_slice::<CatalogTrustState>(&trust_bytes) else { return };
    let current_state = read_bounded_file(&trust, 4096)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<CatalogTrustState>(&bytes).ok());
    if !catalog_recovery_revision_allowed(current_state.as_ref(), state.revision) {
        return;
    }
    if state.revision == signed.revision && catalog_cache_matches(&catalog_bytes, signed.revision, &state) {
        let _ = restore_catalog_pair(&catalog, &trust, Some(&catalog_bytes), Some(&trust_bytes));
    }
}

fn catalog_recovery_revision_allowed(current: Option<&CatalogTrustState>, candidate: u64) -> bool {
    current.is_none_or(|state| candidate >= state.revision)
}

fn read_bounded_file(path: &std::path::Path, max: usize) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > max as u64 {
        return Err("فایل cache بیش از حد بزرگ است.".into());
    }
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(size as usize);
    let mut chunk = [0u8; 8192];
    use std::io::Read as _;
    loop {
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if bytes.len().saturating_add(n) > max {
            return Err("فایل cache بیش از حد بزرگ است.".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    Ok(bytes)
}

fn read_response_bounded(mut response: reqwest::blocking::Response, max: usize) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err("پاسخ فهرست بیش از حد بزرگ است.".into());
    }
    let mut bytes = Vec::with_capacity(response.content_length().unwrap_or(0).min(max as u64) as usize);
    let mut chunk = [0u8; 16 * 1024];
    use std::io::Read as _;
    loop {
        let n = response.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if bytes.len().saturating_add(n) > max {
            return Err("پاسخ فهرست بیش از حد بزرگ است.".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    Ok(bytes)
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn sha256_file(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read as _;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(format!("{:x}", h.finalize()))
}

/// Verified downloads in AppData. The second slot is retained for legacy status compatibility.
fn local_pack_files(app: &AppHandle, game: &str, lang: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let data = data_dir();
    let (mut installed, mut bundled) = (None, None);
    for (id, dirs) in runtime_pack_dirs(app) {
        if id != game {
            continue;
        }
        for dir in dirs {
            // Canonical path wins over the legacy root path.  A candidate is only
            // considered if its schema matches the logical game/language identity.
            for pack_dir in [dir.join("translations"), dir.clone()] {
                let path = pack_dir.join(format!("{lang}.json"));
                if !path.is_file() {
                    continue;
                }
                if !cached_pack_probe(&path, game, lang).valid { continue; }
                if dir.starts_with(&data) {
                    installed.get_or_insert(path);
                } else {
                    bundled.get_or_insert(path);
                }
            }
        }
    }
    (installed, bundled)
}

// The first reviewed edition predates translation_version. Match the payload,
// never downgrade the signed package version used by install and rollback.
fn translation_edition(hash: &str, package_version: &str) -> String {
    if hash.eq_ignore_ascii_case("f763b6ab9c0b5cc6b6ae05263d5da6feb293b80c31e04706db983a2fac1be651") {
        "1.0.0".into()
    } else {
        package_version.to_owned()
    }
}

fn pack_status(app: &AppHandle, pack: &CatalogPack) -> PackStatus {
    let Ok(game) = game_id(&pack.game) else {
        return PackStatus { game: pack.game.clone(), lang: pack.lang.clone(), version: pack.version.clone(), size: pack.size, sha256: pack.sha256.clone(), label: pack.label.clone(), installed: false, bundled: false, up_to_date: false, local_size: 0, signed: !pack.signature.trim().is_empty() };
    };
    let Ok(lang) = lang_id(&pack.lang) else {
        return PackStatus { game, lang: pack.lang.clone(), version: pack.version.clone(), size: pack.size, sha256: pack.sha256.clone(), label: pack.label.clone(), installed: false, bundled: false, up_to_date: false, local_size: 0, signed: !pack.signature.trim().is_empty() };
    };
    let (installed, bundled) = local_pack_files(app, &game, &lang);
    let local = installed.as_ref().or(bundled.as_ref());
    let local_size = local.and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
    let want = pack.sha256.trim().to_ascii_lowercase();
    let up_to_date = !want.is_empty()
        && pack.artifacts.iter().filter(|a| matches!(a.kind.as_str(), "profile" | "game-definition"))
            .all(|a| read_bounded_file(&data_dir().join("games").join(game_registry::folder(&game)).join(&a.path), 256 * 1024)
                .is_ok_and(|bytes| sha256_hex(&bytes).eq_ignore_ascii_case(&a.sha256)))
        && local.and_then(|p| pack_ids(p).and_then(|(g, l)| cached_pack_probe(p, &g, &l).sha256))
            .is_some_and(|have| have == want);
    let offline = installed.is_some() && pack.signature.trim().is_empty();
    let version = if let Some(path) = installed.as_ref().filter(|_| offline) {
        let hash = cached_pack_probe(path, &game, &lang).sha256.unwrap_or_default();
        translation_edition(&hash, &pack_version(path).unwrap_or_default())
    } else {
        pack.translation_version.clone().unwrap_or_else(|| translation_edition(&want, &pack.version))
    };
    PackStatus {
        game,
        lang,
        version,
        size: if offline { local_size } else { pack.size },
        sha256: pack.sha256.clone(),
        label: pack.label.clone(),
        installed: installed.is_some(),
        bundled: bundled.is_some(),
        up_to_date,
        local_size,
        signed: !pack.signature.trim().is_empty(),
    }
}

fn shipped_catalog() -> Result<Catalog, String> {
    serde_json::from_str(include_str!("../../../lingoplay-translations/packs.json"))
        .map_err(|e| format!("فهرست بستهٔ داخلی خوانده نشد: {e}"))
}

fn catalog_statuses(app: &AppHandle, offline: bool) -> Result<Vec<PackStatus>, String> {
    let catalog = if offline { shipped_catalog()? } else { fetch_catalog()? };
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    let mut out: Vec<PackStatus> = catalog.packs.iter().map(|p| pack_status(app, p)).collect();
    // Verified downloads remain removable even when absent from the current feed.
    let data = data_dir();
    for (game, dirs) in runtime_pack_dirs(app) {
        if game_id(&game).as_ref() != Ok(&game) { continue; }
        for dir in dirs.into_iter().filter(|dir| dir.starts_with(&data)) {
            for folder in [dir.join("translations"), dir] {
                for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                    let path = entry.path();
                    let Some(lang) = path.file_name().and_then(|n| n.to_str())
                        .and_then(|n| n.strip_suffix(".json")).and_then(|l| lang_id(l).ok()) else { continue };
                    if matches!(lang.as_str(), "game" | "meta")
                        || out.iter().any(|p| p.game == game && p.lang == lang)
                        || !cached_pack_probe(&path, &game, &lang).valid { continue; }
                    let size = entry.metadata().map(|m| m.len()).unwrap_or_default();
                    let hash = cached_pack_probe(&path, &game, &lang).sha256.unwrap_or_default();
                    out.push(PackStatus {
                        game: game.clone(), lang, installed: true, bundled: false, signed: false,
                        up_to_date: false, local_size: size, size, version: translation_edition(&hash, &pack_version(&path).unwrap_or_default()),
                        sha256: String::new(), label: "بستهٔ دانلودشده".into(),
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.game, &a.lang).cmp(&(&b.game, &b.lang)));
    Ok(out)
}

/// Only display fields may cross from the public feed, never package state or URLs.
#[derive(Deserialize, Serialize)]
struct PublicGame {
    game_id: String,
    display_name: String,
    #[serde(default)]
    platforms: Vec<String>,
}

fn public_games(bytes: &[u8]) -> Result<Vec<PublicGame>, String> {
    let rows: Vec<PublicGame> = serde_json::from_slice(bytes).map_err(|_| "invalid game list")?;
    let mut seen = std::collections::HashSet::new();
    if rows.len() > 1000 || rows.iter().any(|g| {
        game_id(&g.game_id).as_ref() != Ok(&g.game_id)
            || !seen.insert(&g.game_id) || g.display_name.trim().is_empty()
            || g.display_name.len() > 512 || g.display_name.chars().any(char::is_control)
            || g.platforms.iter().any(|p| !matches!(p.as_str(), "ps4" | "ps5" | "xbox" | "xbox-one" | "xbox-series"))
    }) {
        return Err("invalid game metadata".into());
    }
    Ok(rows)
}

#[test]
fn public_feed_cannot_assert_installation_or_inject_paths() {
    let rows = public_games(br#"[{"game_id":"new","display_name":"New","installed":true,"url":"file:///x"}]"#).unwrap();
    assert_eq!(serde_json::to_value(rows).unwrap(), serde_json::json!([{"game_id":"new","display_name":"New","platforms":[]}]));
    assert!(public_games(br#"[{"game_id":"../new","display_name":"New"}]"#).is_err());
    assert!(public_games(br#"[{"game_id":"a","display_name":"A"},{"game_id":"a","display_name":"B"}]"#).is_err());
}

#[tauri::command]
async fn game_catalog() -> Result<Vec<PublicGame>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let url = resolve_url(&pack_catalog_url(), "game-catalog.json");
        if !distribution_url_allowed(&url) { return Err("invalid catalog origin".into()); }
        let response = vi_translator_core::net::http_client()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build().map_err(|_| "catalog client unavailable")?
            .get(url).header("Cache-Control", "no-cache")
            .send().map_err(|_| "catalog offline")?;
        if !response.status().is_success() { return Err("catalog unavailable".into()); }
        public_games(&read_response_bounded(response, CATALOG_MAX_BYTES)?)
    }).await.map_err(|_| "catalog task failed")?
}

/// Signed distribution catalog with local installation status.
#[tauri::command]
async fn pack_catalog(app: AppHandle, offline: Option<bool>) -> Result<Vec<PackStatus>, String> {
    tauri::async_runtime::spawn_blocking(move || catalog_statuses(&app, offline.unwrap_or(false)))
        .await
        .map_err(|e| e.to_string())?
}

fn download_profile_only_blocking(
    app: &AppHandle,
    memory: &Arc<Mutex<memory::Memory>>,
    cfg: &Arc<Mutex<Config>>,
    game: &str,
    lang: &str,
    operation_id: &str,
    cancelled: &AtomicBool,
    pack: &CatalogPack,
) -> Result<PackStatus, String> {
    let http = vi_translator_core::net::http_client()
        .user_agent(concat!("lingoplay-ai/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if distribution_url_allowed(attempt.url().as_str()) { attempt.follow() } else { attempt.stop() }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let root = data_dir().join("remote-package-staging");
    let operation = root.join(format!("{game}-{lang}-{operation_id}"));
    let stage = operation.join(game);
    let _ = std::fs::remove_dir_all(&operation);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        for artifact in &pack.artifacts {
            if cancelled.load(Ordering::Relaxed) {
                return Err("دانلود لغو شد.".into());
            }
            let url = resolve_url(&pack_catalog_url(), artifact.url.trim());
            let bytes = download_verified_artifact(&http, artifact, &url, cancelled)?;
            let destination = stage.join(&artifact.path);
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            vi_translator_core::config::write_atomic(&destination, &bytes).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_dir_all(&operation);
        return Err(error);
    }
    let result = install_downloaded_directory(app, memory, cfg, &stage, game, lang, None);
    let _ = std::fs::remove_dir_all(&operation);
    result
}

/// Download a pack from the catalog, check its size and SHA-256, and keep it with the game in the
/// data dir with its signature for offline use.
fn download_pack_blocking(
    app: &AppHandle,
    memory: &Arc<Mutex<memory::Memory>>,
    cfg: &Arc<Mutex<Config>>,
    game: &str,
    lang: &str,
    operation_id: &str,
    cancelled: &AtomicBool,
) -> Result<PackStatus, String> {
    let _slot = DownloadSlot::acquire(cancelled)?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("دانلود لغو شد.".into());
    }
    use std::io::Read as _;
    let game = game_id(game)?;
    let lang = lang_id(lang)?;
    let catalog = fetch_catalog()?;
    let pack = catalog
        .packs
        .into_iter()
        .find(|p| game_id(&p.game).is_ok_and(|g| g == game) && lang_id(&p.lang).is_ok_and(|l| l == lang))
        .ok_or_else(|| "این بسته در فهرست نیست.".to_string())?;
    if pack.signature.trim().is_empty() && pack.package_type != "profile-only" {
        return Err("دانلود این ترجمه هنوز امضای معتبر ندارد.".into());
    }
    if pack.package_type == "profile-only" {
        if pack.artifacts.is_empty() {
            return Err("بستهٔ profile-only artifact ندارد.".into());
        }
        return download_profile_only_blocking(app, memory, cfg, &game, &lang, operation_id, cancelled, &pack);
    }
    if pack.artifacts.is_empty() {
        return Err("پروفایل بازی در فهرست امضاشده موجود نیست.".into());
    }
    let want = pack.sha256.trim().to_ascii_lowercase();
    if want.len() != 64 || !want.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("این بسته checksum معتبر ندارد.".into());
    }
    if pack.url.trim().is_empty() {
        return Err("این بسته آدرس دانلود ندارد.".into());
    }
    let url = resolve_url(&pack_catalog_url(), pack.url.trim());
    if !distribution_url_allowed(&url) {
        return Err("آدرس دانلود بسته مجاز نیست؛ فقط HTTPS یا localhost پذیرفته می‌شود.".into());
    }
    let http = vi_translator_core::net::http_client()
        .user_agent(concat!("lingoplay-ai/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if distribution_url_allowed(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let mut r = http.get(&url).send().map_err(|e| format!("دانلود ناموفق بود: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("دانلود ناموفق بود: HTTP {}", r.status()));
    }
    if !distribution_url_allowed(r.url().as_str()) {
        return Err("redirect نهایی به مقصد توزیع غیرمجاز رسید.".into());
    }
    let total = r.content_length().unwrap_or(pack.size);
    if total > PACK_MAX_BYTES as u64 {
        return Err("بستهٔ ترجمه بیش از حد بزرگ است.".into());
    }
    if pack.size > 0 && total > 0 && total != pack.size {
        return Err(format!("حجم بسته با فهرست نمی‌خواند ({total} ≠ {}).", pack.size));
    }
    let mut body = Vec::with_capacity(total.min(128 * 1024 * 1024) as usize);
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut last = Instant::now();
    let started = Instant::now();
    let _ = app.emit("pack-progress", serde_json::json!({ "operation_id": operation_id, "game": game, "lang": lang, "state": "downloading", "done": 0, "total": total }));
    loop {
        if cancelled.load(Ordering::Relaxed) {
            let _ = app.emit("pack-progress", serde_json::json!({ "operation_id": operation_id, "game": game, "lang": lang, "state": "cancelled", "done": done, "total": total }));
            return Err("دانلود لغو شد.".into());
        }
        let n = r.read(&mut buf).map_err(|e| format!("دانلود نیمه‌کاره ماند: {e}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
        done += n as u64;
        if body.len() > PACK_MAX_BYTES {
            return Err("بستهٔ ترجمه بیش از حد بزرگ است.".into());
        }
        if last.elapsed() >= Duration::from_millis(200) {
            last = Instant::now();
            let seconds = started.elapsed().as_secs_f64().max(0.001);
            let _ = app.emit("pack-progress", serde_json::json!({ "operation_id": operation_id, "game": game, "lang": lang, "state": "downloading", "done": done, "total": total, "bytes_per_second": (done as f64 / seconds) as u64 }));
        }
    }
    if pack.size > 0 && body.len() as u64 != pack.size {
        return Err(format!("دانلود کامل نشد ({} از {} بایت).", body.len(), pack.size));
    }
    let have = sha256_hex(&body);
    if have != want {
        return Err("checksum بسته نمی‌خواند؛ دانلود دوباره تلاش کنید.".into());
    }
    // A per-pack signature makes these exact bytes authentic even if the catalog hash were
    // tampered with; the catalog itself is already signature-verified. Both paths are signed.
    verify_pack_signature(&body, &pack.signature, &pack_public_key())?;
    {
        let operation = data_dir().join("remote-package-staging").join(format!("{game}-{lang}-{operation_id}"));
        let stage = operation.join(&game);
        let _ = std::fs::remove_dir_all(&operation);
        std::fs::create_dir_all(&stage).map_err(|e| format!("ساخت staging بازی: {e}"))?;
        let artifact_result = (|| -> Result<(), String> {
            for artifact in &pack.artifacts {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("دانلود لغو شد.".into());
                }
                let artifact_url = resolve_url(&pack_catalog_url(), artifact.url.trim());
                let bytes = download_verified_artifact(&http, artifact, &artifact_url, cancelled)?;
                let destination = stage.join(&artifact.path);
                if let Some(parent) = destination.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                vi_translator_core::config::write_atomic(&destination, &bytes).map_err(|e| e.to_string())?;
            }
            let translation = stage.join("translations").join(format!("{lang}.json"));
            if let Some(parent) = translation.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            vi_translator_core::config::write_atomic(&translation, &body).map_err(|e| e.to_string())?;
            write_download_meta(&translation, &pack.version, &have, &pack.signature)?;
            Ok(())
        })();
        if let Err(error) = artifact_result {
            let _ = std::fs::remove_dir_all(&operation);
            return Err(error);
        }
        let result = install_downloaded_directory(app, memory, cfg, &stage, &game, &lang, Some(&pack.signature));
        let _ = std::fs::remove_dir_all(&operation);
        if result.is_ok() {
            let _ = app.emit("pack-progress", serde_json::json!({ "operation_id": operation_id, "game": game, "lang": lang, "state": "installed", "done": done, "total": total, "done_pack": true }));
        }
        result
    }
}

fn download_verified_artifact(
    http: &reqwest::blocking::Client,
    artifact: &CatalogArtifact,
    url: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String> {
    if !distribution_url_allowed(url) {
        return Err("آدرس artifact مجاز نیست.".into());
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err("دانلود لغو شد.".into());
    }
    let response = http.get(url).send().map_err(|e| format!("دانلود artifact ناموفق بود: {e}"))?;
    if !response.status().is_success() || !distribution_url_allowed(response.url().as_str()) {
        return Err("مقصد artifact پاسخ معتبر نداد.".into());
    }
    let bytes = read_response_bounded(response, artifact.size as usize)?;
    if bytes.len() as u64 != artifact.size || sha256_hex(&bytes) != artifact.sha256.to_ascii_lowercase() {
        return Err("integrity artifact با catalog نمی‌خواند.".into());
    }
    Ok(bytes)
}

fn cached_pack_probe(path: &Path, game: &str, lang: &str) -> PackProbe {
    probe_signed_pack(path, game, lang, &pack_public_key())
}

fn probe_signed_pack(path: &Path, game: &str, lang: &str, public: &str) -> PackProbe {
    let signature = downloaded_signature(path).unwrap_or_default();
    let metadata = std::fs::metadata(path);
    let (modified, size) = match metadata {
        Ok(meta) => (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len()),
        Err(_) => {
            return PackProbe { signature, public_key: public.into(), game: game.to_string(), lang: lang.to_string(), modified: std::time::UNIX_EPOCH, size: 0, valid: false, sha256: None, last_used: 0 };
        }
    };
    {
        let mut cache = PACK_PROBE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = cache.get_mut(path)
            && cached.game == game && cached.lang == lang && cached.modified == modified && cached.size == size
            && cached.signature == signature && cached.public_key == public
        {
            cached.last_used = PACK_PROBE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            return cached.clone();
        }
    }
    let result = (!signature.is_empty() && !public.is_empty()).then_some(())
        .ok_or_else(|| "missing pack signature or verification key".to_string())
        .and_then(|_| read_bounded_file(path, PACK_MAX_BYTES)).and_then(|body| {
        verify_pack_signature(&body, &signature, public)?;
        validate_pack_json(&body, game, lang)?;
        Ok::<_, String>(sha256_hex(&body))
    });
    let probe = PackProbe {
        signature,
        public_key: public.into(),
        game: game.to_string(),
        lang: lang.to_string(),
        modified,
        size,
        valid: result.is_ok(),
        sha256: result.ok(),
        last_used: PACK_PROBE_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    };
    let mut cache = PACK_PROBE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= PACK_PROBE_CACHE_CAPACITY && !cache.contains_key(path) {
        if let Some(oldest) = cache.iter().min_by_key(|(_, value)| value.last_used).map(|(key, _)| key.clone()) {
            cache.remove(&oldest);
        }
    }
    cache.insert(path.to_path_buf(), probe.clone());
    probe
}

fn invalidate_pack_probe(path: &Path) {
    PACK_PROBE_CACHE.lock().unwrap_or_else(|e| e.into_inner()).remove(path);
}

#[tauri::command]
async fn download_game_pack(webview: tauri::Webview, app: AppHandle, state: tauri::State<'_, AppState>, game: String, lang: String) -> Result<PackStatus, String> {
    main_only(&webview)?;
    let key = format!("{}:{}", game_id(&game)?, lang_id(&lang)?);
    let operation_id = format!("pack-{}", DOWNLOAD_SEQUENCE.fetch_add(1, Ordering::Relaxed));
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut operations = DOWNLOAD_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
        if operations.contains_key(&key) {
            return Err("دانلود این بسته از قبل در حال اجراست.".into());
        }
        if operations.len() >= MAX_PENDING_DOWNLOADS {
            return Err("ظرفیت صف دانلود پر است؛ ابتدا یکی از دانلودهای جاری را لغو کنید.".into());
        }
        operations.insert(key.clone(), cancelled.clone());
    }
    let _operation_guard = DownloadOperationGuard { key };
    let memory = state.memory.clone();
    let cfg = state.cfg.clone();
    tauri::async_runtime::spawn_blocking(move || download_pack_blocking(&app, &memory, &cfg, &game, &lang, &operation_id, &cancelled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel_game_pack_download(webview: tauri::Webview, game: String, lang: String) -> Result<(), String> {
    main_only(&webview)?;
    let key = format!("{}:{}", game_id(&game)?, lang_id(&lang)?);
    let operations = DOWNLOAD_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(flag) = operations.get(&key) else { return Err("دانلود فعالی برای این بسته وجود ندارد.".into()) };
    flag.store(true, Ordering::Relaxed);
    Ok(())
}

// Preflight every candidate before deleting anything. Never derive deletion paths from
// game discovery: it also sees the developer's source tree and custom game folders.
fn removal_files(base: &Path, root: &str, game: &str, lang: &str, shipped_hash: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let game = game_id(game)?;
    let lang = lang_id(lang)?;
    if matches!(lang.as_str(), "game" | "meta") { return Err("زبان بسته نامعتبر است.".into()); }
    let mut files = Vec::new();
    let dir = base.join(root).join(game_registry::folder(&game));
    for folder in [dir.join("translations"), dir] {
        let target = folder.join(format!("{lang}.json"));
        let mut candidates = vec![target.clone()];
        if shipped_hash.is_none() {
            candidates.extend([pack_old(&target), pack_meta(&target), pack_meta_old(&target)]);
        }
        let mut validated = false;
        for (i, path) in candidates.into_iter().enumerate() {
            if i >= 2 && !validated { break; }
            if !path.try_exists().map_err(|e| e.to_string())? { continue; }
            let expected = base.canonicalize().map_err(|e| e.to_string())?
                .join(path.strip_prefix(base).map_err(|e| e.to_string())?);
            if !path.is_file() || path.canonicalize().map_err(|e| e.to_string())? != expected {
                return Err("مسیر بسته به محل دیگری اشاره می‌کند.".into());
            }
            if i < 2 {
                let bytes = read_bounded_file(&path, PACK_MAX_BYTES)?;
                validate_pack_json(&bytes, &game, &lang)?;
                if shipped_hash.is_some_and(|hash| !hash.eq_ignore_ascii_case(&sha256_hex(&bytes))) {
                    return Err("فایل همراه با نسخهٔ اصلی تطابق ندارد؛ حذف نشد.".into());
                }
                validated = true;
            }
            files.push(path);
        }
    }
    Ok(files)
}

fn remove_pack_blocking(app: &AppHandle, memory: &Arc<Mutex<memory::Memory>>, cfg: &Arc<Mutex<Config>>, game: &str, lang: &str, include_bundled: bool) -> Result<PackStatus, String> {
    let game = game_id(game)?;
    let lang = lang_id(lang)?;
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    if DOWNLOAD_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&format!("{game}:{lang}")) {
        return Err("ابتدا دانلود این بسته را متوقف کنید.".into());
    }
    let mut files = removal_files(&data_dir(), "games", &game, &lang, None)?;
    if include_bundled {
        let seed = shipped_catalog()?.packs.into_iter().find(|p| p.game == game && p.lang == lang)
            .ok_or("این بسته در فهرست داخلی نیست.")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let base = exe.parent().ok_or("مسیر برنامه مشخص نیست.")?;
        let shipped = removal_files(base, "resources/games", &game, &lang, Some(&seed.sha256))?;
        if shipped.is_empty() { return Err("نسخهٔ همراه در پوشهٔ نصب پیدا نشد.".into()); }
        files.splice(0..0, shipped);
    }
    if files.is_empty() { return Err("این بسته روی این رایانه نصب نیست.".into()); }
    let mut failure = None;
    // Remove backups first: recovery must not resurrect a pack after interruption.
    files.sort_by_key(|path| path.extension().is_none_or(|ext| ext != "old"));
    for file in files {
        if let Err(e) = std::fs::remove_file(&file) {
            failure = Some(format!("حذف بسته کامل نشد: {e}"));
            break;
        }
        invalidate_pack_probe(&file);
    }
    let (installed, bundled) = local_pack_files(app, &game, &lang);
    let active = cfg.lock().unwrap_or_else(|e| e.into_inner()).game();
    if pack_is_active(&active, &game) {
        match installed.as_ref().or(bundled.as_ref()) {
            Some(path) => match load_downloaded_pack(&path) {
                Ok((pack_lang, entries)) => {
                    let n = entries.len();
                    memory.lock().unwrap_or_else(|e| e.into_inner()).set_builtin_for_game(&game, &pack_lang, Arc::new(entries));
                    eprintln!("[game-pack] {game}/{lang} removed; back to the shipped copy: {n} lines");
                }
                Err(e) => eprintln!("[game-pack] back to {}: {e:#}", path.display()),
            },
            None => memory.lock().unwrap_or_else(|e| e.into_inner()).drop_builtin(&lang),
        }
    }
    if let Some(error) = failure { return Err(error); }
    if installed.is_some() || (include_bundled && bundled.is_some()) {
        return Err("یک نسخهٔ دیگر از این بسته هنوز روی سیستم وجود دارد.".into());
    }
    // Profiles are shared. Only retire package-owned files after the last
    // signed language is gone; never recursively delete the player's folder.
    let dir = data_dir().join("games").join(game_registry::folder(&game));
    let receipt = dir.join(PROFILE_RECEIPT);
    if receipt.is_file() && !game_pack_paths(app, &game).iter().any(|path|
        pack_ids(path).is_some_and(|(g,l)| cached_pack_probe(path, &g, &l).valid))
    {
        let canonical = data_dir().canonicalize().map_err(|e| e.to_string())?.join("games").join(game_registry::folder(&game));
        if receipt.canonicalize().ok() != Some(canonical.join(PROFILE_RECEIPT)) {
            return Err("مسیر پروفایل معتبر نیست.".into());
        }
        if let Ok(catalog) = read_bounded_file(&receipt, CATALOG_MAX_BYTES).and_then(|b| parse_signed_catalog(&b))
            && let Some(pack) = catalog.packs.iter().find(|p| p.game == game && p.lang == lang)
        {
            for a in pack.artifacts.iter().filter(|a| a.kind == "profile") {
                let file = dir.join(&a.path);
                if file.canonicalize().ok() == Some(canonical.join(&a.path))
                    && sha256_file(&file).is_some_and(|hash| hash.eq_ignore_ascii_case(&a.sha256))
                {
                    std::fs::remove_file(file).map_err(|e| e.to_string())?;
                }
            }
        }
        std::fs::remove_file(receipt).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir(dir.join("profiles"));
        restore_package_profiles(&mut cfg.lock().unwrap_or_else(|e| e.into_inner()));
    }
    let local_size = bundled.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
    Ok(PackStatus { game, lang, version: String::new(), size: local_size, sha256: String::new(), label: String::new(), installed: installed.is_some(), bundled: bundled.is_some(), up_to_date: false, local_size, signed: false })
}

#[tauri::command]
async fn remove_game_pack(webview: tauri::Webview, app: AppHandle, state: tauri::State<'_, AppState>, game: String, lang: String, include_bundled: Option<bool>) -> Result<PackStatus, String> {
    main_only(&webview)?;
    let memory = state.memory.clone();
    let cfg = state.cfg.clone();
    tauri::async_runtime::spawn_blocking(move || remove_pack_blocking(&app, &memory, &cfg, &game, &lang, include_bundled.unwrap_or(false)))
        .await
        .map_err(|e| e.to_string())?
}

/// Load a game's packs (the player's download first, then the shipped copies) into the translation
/// memory. The library calls this for the game it shows, so packs of games never played aren't kept
/// in memory.
fn load_game_packs_blocking(app: &AppHandle, memory: &Arc<Mutex<memory::Memory>>, cfg: &Arc<Mutex<Config>>, game: &str) -> Result<usize, String> {
    let game = game_id(game)?;
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    let mut loaded: Vec<(String, Vec<memory::Entry>)> = Vec::new();
    let mut lines = 0;
    for path in game_pack_paths(app, &game) {
        recover_pack(&path);
        match load_downloaded_pack(&path) {
            Ok((lang, entries)) => {
                let n = entries.len();
                eprintln!("[game-pack] {game}: {} {n} reviewed lines ({lang})", path.display());
                lines += n;
                loaded.push((lang, entries));
            }
            Err(e) => eprintln!("[game-pack] {}: {e:#}", path.display()),
        }
    }
    // a switch while the packs were opening: don't put this game's lines into the new game's memory
    let active = cfg.lock().unwrap_or_else(|e| e.into_inner()).game();
    if pack_is_active(&active, &game) {
        let mut m = memory.lock().unwrap_or_else(|e| e.into_inner());
        m.activate_game(&game);
        for (lang, entries) in loaded {
            m.set_builtin_for_game(&game, &lang, Arc::new(entries));
        }
    }
    Ok(lines)
}

#[tauri::command]
async fn load_game_packs(webview: tauri::Webview, app: AppHandle, state: tauri::State<'_, AppState>, game: String) -> Result<usize, String> {
    main_only(&webview)?;
    let memory = state.memory.clone();
    let cfg = state.cfg.clone();
    tauri::async_runtime::spawn_blocking(move || load_game_packs_blocking(&app, &memory, &cfg, &game))
        .await
        .map_err(|e| e.to_string())?
}

struct AppState {
    cfg: Arc<Mutex<Config>>,
    shared: Arc<Shared>,
    saver: Arc<debug_frames::SaverState>,
    memory: Arc<Mutex<memory::Memory>>,
    /// a newer version found by the updater
    update: Arc<Mutex<Option<updater::Update>>>,
    credential_vault_blocked: Arc<AtomicBool>,
}


/// Commands that change things or reach outside the app answer the main window only: an overlay
/// window shows text the game showed, and has no business asking for more.
fn main_only(w: &tauri::Webview) -> Result<(), String> {
    if window_allowed(w.label()) { Ok(()) } else { Err("not allowed in this window".into()) }
}

/// Which window may use the commands that change things or reach outside the app: the main one
/// only (an overlay shows text the game showed, and a remote page has no business at all).
fn window_allowed(label: &str) -> bool {
    label == "main"
}

/// Translation memory: on/off, size, hits/misses and the time saved.
#[tauri::command]
fn memory_status(state: tauri::State<AppState>) -> memory::Stats {
    state.memory.lock().unwrap().stats()
}

/// A line's translation from the memory, in the language in use, as plain text (the Game profile's
/// look previews show a real game line): None when the memory doesn't have it.
/// Grand Theft Auto VI's phone's translations now up (see the core's engine), for its overlay window when it opens.
#[tauri::command]
fn get_phone(state: tauri::State<AppState>) -> Option<serde_json::Value> {
    state.shared.phone.lock().unwrap().clone()
}

/// What the memory takes a line for, and its translation and where it came from (for checking a
/// reading the app showed: dev builds' console).
#[tauri::command]
fn memory_probe(state: tauri::State<AppState>, line: String) -> serde_json::Value {
    let m = state.memory.lock().unwrap();
    let got = m.get(&line, &[], &[]);
    serde_json::json!({
        "line_of": m.line_of(&line),
        "ar": got.as_ref().map(|(segs, _)| segs.iter().map(|s| s.0.as_str()).collect::<String>()),
        "source": got.map(|(_, src)| src),
    })
}

#[tauri::command]
fn memory_line(state: tauri::State<AppState>, line: String) -> Option<String> {
    let m = state.memory.lock().unwrap();
    m.get(&line, &[], &[]).map(|(segs, _)| segs.iter().map(|s| s.0.as_str()).collect::<String>().trim().to_string())
}

#[tauri::command]
fn memory_clear(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<(), String> {
    main_only(&webview)?;
    state.memory.lock().unwrap().clear();
    Ok(())
}

#[derive(Serialize, Clone)]
struct FrameEvent {
    /// a picture is coming in (the preview itself comes from /preview)
    live: bool,
    /// full frame size (what areas are fractions of)
    w: u32,
    h: u32,
    status: String,
    /// where the live preview streams from
    preview_url: String,
}

// ------------------------------------------------------------------------------------- commands

/// The languages the app can translate into.
#[tauri::command]
fn list_langs() -> Vec<langs::Lang> {
    langs::LANGS.to_vec()
}

/// Test the active translation engine with a sample line and return `{ translation, ms }`.
/// (off the UI thread: the free offline model may have to download itself first, ~900 MB for
/// Persian, and its progress goes to the log as "status-msg")
#[tauri::command]
async fn test_translate(app: AppHandle, state: tauri::State<'_, AppState>, text: String) -> Result<serde_json::Value, String> {
    let cfg = state.cfg.lock().unwrap().clone();
    let sample = if text.trim().is_empty() { "Hey, back off, man!".to_string() } else { text.trim().to_string() };
    if cfg.game() == "gta6" {
        let start = Instant::now();
        let memory = state.memory.lock().unwrap();
        let text = memory.pack_line("gta6", &cfg.target_lang, &sample, true)
            .ok_or_else(|| if cfg.ui_lang == "fa" { "این متن در بستهٔ بازی نیست." } else { "No match in the game pack." })?;
        return Ok(serde_json::json!({"translation":text,"ms":start.elapsed().as_millis() as u64}));
    }
    let models = model_dir();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = Instant::now();
        let mut tr = Translator::new(models);
        let status = |s: String| {
            let _ = app.emit("status-msg", s);
        };
        let segs = tr.translate(&cfg, &sample, &[], &[], &status).map_err(|e| format!("{e:#}"))?;
        let out: String = segs.into_iter().map(|(s, _)| s).collect();
        Ok(serde_json::json!({ "translation": out, "ms": t0.elapsed().as_millis() as u64 }))
    })
    .await
    .map_err(|e| format!("{e}"))?
}

/// Ask AI to generate a localization context & glossary for a game, movie, or series title.
#[tauri::command]
async fn ai_build_profile(state: tauri::State<'_, AppState>, title: String, provider: String) -> Result<serde_json::Value, String> {
    let cfg = state.cfg.lock().unwrap().clone();
    let models = model_dir();
    tauri::async_runtime::spawn_blocking(move || {
        let t0 = Instant::now();
        let mut tr = Translator::new(models);
        let (tone, context, glossary) = tr.generate_profile_glossary(&cfg, &title, &provider).map_err(|e| format!("{e:#}"))?;
        let count = glossary.len();
        Ok(serde_json::json!({
            "tone": tone,
            "context": context,
            "glossary": glossary,
            "count": count,
            "ms": t0.elapsed().as_millis() as u64,
        }))
    })
    .await
    .map_err(|e| format!("task failed: {e}"))?
}

/// This build's version (from the release tag).
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A development build (`cargo tauri dev`, debug): the Show on tab shows the tools for developing
/// the app. Releases never do.
#[tauri::command]
fn dev_build() -> bool {
    cfg!(debug_assertions)
}

/// Dev builds' debug server: a page's answer to an /eval (dev_debug.rs). Nothing in a release build.
#[tauri::command]
fn dev_report(id: String, value: serde_json::Value) -> Result<(), String> {
    #[cfg(debug_assertions)]
    {
        dev_debug::report(id, value);
        Ok(())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = (id, value);
        Err("dev builds only".into())
    }
}

/// Whether this build has the free offline translator (not on Intel Macs: see Cargo.toml).
#[tauri::command]
fn has_offline() -> bool {
    vi_translator_core::translate::HAS_OFFLINE
}

/// A newer version of the app, if one was found.
#[tauri::command]
fn update_status(state: tauri::State<AppState>) -> Option<updater::Update> {
    state.update.lock().unwrap().clone()
}

/// Download and check the newer version, put it in place and restart into it.
#[tauri::command]
async fn install_update(app: AppHandle, webview: tauri::Webview, state: tauri::State<'_, AppState>) -> Result<(), String> {
    main_only(&webview)?;
    let u = state.update.lock().unwrap().clone().ok_or("no update available")?;
    // LingoPlay AI.app (the .dmg's): its update is the new .dmg, on the release's page
    if u.app_bundle {
        return std::process::Command::new("open").arg(&u.page).spawn().map(|_| ()).map_err(|e| format!("could not open {}: {e}", u.page));
    }
    tauri::async_runtime::spawn_blocking(move || updater::install(&u)).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
    app.restart()
}

/// Check GitHub for a newer release right now (the Update tab's button, rather than the hourly
/// background check) and keep what it found.
#[tauri::command]
async fn check_update(state: tauri::State<'_, AppState>) -> Result<Option<updater::Update>, String> {
    let u = tauri::async_runtime::spawn_blocking(updater::check).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
    *state.update.lock().unwrap() = u.clone();
    Ok(u)
}

/// Go back to the newest release older than this build (its signed file), then restart into it.
#[tauri::command]
async fn install_previous(app: AppHandle, webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    let cur = env!("CARGO_PKG_VERSION").to_string();
    let u = tauri::async_runtime::spawn_blocking(move || updater::previous(&cur))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))?;
    if u.app_bundle {
        return std::process::Command::new("open").arg(&u.page).spawn().map(|_| ()).map_err(|e| format!("could not open {}: {e}", u.page));
    }
    let u2 = u.clone();
    tauri::async_runtime::spawn_blocking(move || updater::install(&u2)).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))?;
    app.restart()
}

/// The home-network page: on/off, its address and a QR code of it.
#[tauri::command]
fn lan_info(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<lan::LanInfo, String> {
    main_only(&webview)?;
    let c = state.cfg.lock().unwrap().clone();
    Ok(lan::info(&c, &state.shared))
}

/// TVs on the home network waiting to be connected (the VI Translator app on the TV), and whether each is
/// connected already.
#[tauri::command]
async fn find_tvs(webview: tauri::Webview, state: tauri::State<'_, AppState>) -> Result<Vec<tv::FoundTv>, String> {
    main_only(&webview)?;
    let shared = state.shared.clone();
    tauri::async_runtime::spawn_blocking(move || tv::find(&shared.tvs)).await.map_err(|e| e.to_string())
}

/// Connect the TV at `address` with the code it shows. Its name, or why not ("wrong_code",
/// "too_many", "no_answer", "not_sharing").
#[tauri::command]
async fn connect_tv(webview: tauri::Webview, state: tauri::State<'_, AppState>, address: String, code: String) -> Result<String, String> {
    main_only(&webview)?;
    let (c, shared) = (state.cfg.lock().unwrap().clone(), state.shared.clone());
    // the TV loads its page from the home-network sharing, which has to be on (the window turns it on first)
    let running = shared.lan_running.load(std::sync::atomic::Ordering::Relaxed);
    // (this PC's address on the TV's network, when it's on several)
    let ip = lan::lan_ip_toward(&address);
    let (true, true, Some(ip)) = (c.lan_page, running, ip) else { return Err(tv::PairError::NotSharing.code().into()) };
    let pc = format!("{ip}:{}", c.lan_port);
    tauri::async_runtime::spawn_blocking(move || tv::pair(&shared.tvs, &address, &code, &pc, &tv::pc_name()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.code().to_string())
}

/// The connected TVs (names only).
#[tauri::command]
fn list_tvs(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<Vec<tv::TvInfo>, String> {
    main_only(&webview)?;
    Ok(state.shared.tvs.list())
}

/// Disconnect a TV: its key stops working, and the TV shows a new code.
#[tauri::command]
fn remove_tv(webview: tauri::Webview, state: tauri::State<AppState>, id: String) -> Result<(), String> {
    main_only(&webview)?;
    state.shared.tvs.remove_id(&id);
    Ok(())
}

/// Opens the home-network page in the default browser (only that address: the page passes none).
#[tauri::command]
fn open_lan_page(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<(), String> {
    main_only(&webview)?;
    let c = state.cfg.lock().unwrap().clone();
    let url = lan::info(&c, &state.shared).url.ok_or("The page is not running")?;
    open_url(&url)
}

/// Opens Windows' camera privacy settings, where a blocked capture card can be allowed.
#[tauri::command]
fn open_camera_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        open_url("ms-settings:privacy-webcam")
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Camera privacy settings are only available on Windows".into())
    }
}

/// Opens one of the project's own addresses (the Support tab) in the default browser.
#[tauri::command]
fn open_project_link(webview: tauri::Webview, url: String) -> Result<(), String> {
    main_only(&webview)?;
    let base = "https://github.com/ronhayes/lingoplay-ai";
    if url != "https://t.me/ACCI_DEV" && url != base && !url.starts_with(&format!("{base}/")) {
        return Err("not one of the project's addresses".into());
    }
    open_url(&url)
}

/// Opens an address in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {    // Windows: the shell's own "open" (the default browser), as Explorer does for a link
    let parsed = reqwest::Url::parse(url).map_err(|_| "آدرس نامعتبر است.".to_string())?;
    let allowed = matches!(parsed.scheme(), "https" | "http")
        || (cfg!(target_os = "windows") && parsed.scheme() == "ms-settings");
    if !allowed || (matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_none()) {
        return Err("فقط آدرس‌های HTTP(S) مجاز هستند.".into());
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, w};
        let r = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
        // (a value above 32 means it worked)
        if r.0 as isize > 32 { Ok(()) } else { Err(format!("could not open {url}")) }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/// PS5 in the app: signed in, linked PS5, whether the stream wants the login passcode.
#[tauri::command]
fn ps5_status(webview: tauri::Webview) -> Result<serde_json::Value, String> {
    main_only(&webview)?;
    Ok(ps5::status())
}

/// Sony's sign-in page in a window of the app (for the account ID linking needs). (async: on Windows
/// a window made from a synchronous command stays blank)
#[tauri::command]
async fn ps5_sign_in(webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    ps5::sign_in(&data_dir())
}

/// Signing in with a browser instead: Sony's page opens there, and the address it ends on comes back.
#[tauri::command]
fn ps5_browser_sign_in(webview: tauri::Webview) -> Result<String, String> {
    main_only(&webview)?;
    let url = ps5::login_url_for_browser();
    open_url(&url)?;
    Ok(url)
}

/// Sony's sign-in address (to copy into a browser).
#[tauri::command]
fn ps5_login_url(webview: tauri::Webview) -> Result<String, String> {
    main_only(&webview)?;
    Ok(ps5::login_url_for_browser())
}

#[tauri::command]
async fn ps5_sign_in_address(webview: tauri::Webview, address: String) -> Result<(), String> {
    main_only(&webview)?;
    tauri::async_runtime::spawn_blocking(move || ps5::sign_in_with_address(&address)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn ps5_set_account(webview: tauri::Webview, id: String) -> Result<(), String> {
    main_only(&webview)?;
    ps5::set_account_id(&id)
}

#[tauri::command]
fn ps5_wake(webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    ps5::wake()
}

/// The PS5's sound on this computer: on or off, and its volume (0–100).
#[tauri::command]
fn ps5_set_sound(webview: tauri::Webview, on: bool, volume: u32) -> Result<(), String> {
    main_only(&webview)?;
    ps5::set_sound(on, volume);
    Ok(())
}

#[tauri::command]
fn ps5_set_resolution(webview: tauri::Webview, resolution: u32) -> Result<(), String> {
    main_only(&webview)?;
    ps5::set_resolution(resolution);
    Ok(())
}

#[tauri::command]
fn ps5_sign_out(webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    ps5::sign_out();
    Ok(())
}

/// The PS5s on the home network.
#[tauri::command]
async fn ps5_find(webview: tauri::Webview) -> Result<Vec<ps5::Found>, String> {
    main_only(&webview)?;
    tauri::async_runtime::spawn_blocking(ps5::find).await.map_err(|e| e.to_string())?
}

/// Links the PS5 at `host` with the PIN it shows (Settings > System > Remote Play > Link Device).
#[tauri::command]
async fn ps5_link(webview: tauri::Webview, host: String, pin: String) -> Result<String, String> {
    main_only(&webview)?;
    tauri::async_runtime::spawn_blocking(move || ps5::link(&host, &pin)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn ps5_forget(webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    ps5::forget();
    Ok(())
}

/// The PlayStation login passcode the PS5 asked for.
#[tauri::command]
fn ps5_login_pin(webview: tauri::Webview, pin: String) -> Result<(), String> {
    main_only(&webview)?;
    ps5::give_pin(&pin);
    Ok(())
}

/// Opens Xbox remote play in its window of the app (or brings it to the front). (async: on Windows a
/// window made from a synchronous command stays blank)
#[tauri::command]
async fn open_xbox(app: AppHandle, webview: tauri::Webview) -> Result<(), String> {
    main_only(&webview)?;
    xbox::open(&app, &data_dir())
}

/// The settings: whole for the main window only. Any other window uses `get_public_config`, which
/// never contains credentials.
#[tauri::command]
fn get_config(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<Config, String> {
    main_only(&webview)?;
    Ok(state.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// The settings an overlay may see: areas, style and language; never credentials or the install id.
#[tauri::command]
fn get_public_config(state: tauri::State<AppState>) -> Config {
    state.cfg.lock().unwrap_or_else(|e| e.into_inner()).redacted()
}

/// The game pages a game's script has, and the switches it declares (for Game pages).
#[tauri::command]
fn page_options(game: String) -> serde_json::Value {
    pagescript::page_options(&game, &data_dir())
}

/// The settings merge of a window's save into the app's own: what the backend owns stays the
/// backend's (the installed game profiles, the layout versions, the install id), and the
/// window's own choices are kept (a credential cleared on purpose stays cleared: an empty one
/// is a choice, not a missing field).
fn merge_saved(mut config: Config, now: &Config) -> Config {
    // the built-in profiles are the app's (layout updates may have changed them meanwhile)
    config.builtins = now.builtins.clone();
    config.server_games = now.server_games.clone();
    config.games_version = now.games_version;
    config.layout_version = now.layout_version;
    config.layout_versions = now.layout_versions.clone();
    // (the defaults already moved stay moved: a window that left the field out can't undo it)
    config.defaults_version = config.defaults_version.max(now.defaults_version);
    // sent before the window heard of a game switch the app made by itself: the switch stays
    if config.profile_rev != now.profile_rev {
        config.profile = now.profile.clone();
        config.profile_rev = now.profile_rev;
    }
    // (a settings file that's there but couldn't be read stays as it is: see Config::load)
    config.unreadable = now.unreadable;
    // the install id names this installation (the server's counts): the window never sets it,
    // and it must survive every save even if an old or redacted settings object arrives empty
    config.install_id = now.install_id.clone();
    // this merged state is newer than the one in memory: the save assigns the next revision
    config.revision = config::next_revision();
    // A credential the window sends empty stays as it is, unless the window says it cleared it on
    // purpose (`cleared_keys`): an old window, or a settings object that came back without its
    // secrets, can never erase the keys, the OBS password or an AI key. A new or replaced one is
    // taken as it comes.
    macro_rules! keep_secret {
        ($($f:ident),* $(,)?) => {$(
            if config.$f.is_empty() && !config.cleared_keys.iter().any(|k| k == stringify!($f)) {
                config.$f = now.$f.clone();
            }
        )*};
    }
    keep_secret!(deepl_key, azure_key, google_key, libre_key, claude_key, openai_key, custom_key, snap_azure_key, snap_gemini_key, obs_password);
    // the marker is for this save only: it is never kept in the settings
    config.cleared_keys.clear();
    // The subtitle look the player set is theirs: kept even for a built-in profile (whose own style
    // can't change), so normalize applies it back over the profile's. A game switch sends the old
    // style with a new profile id, which must not be stored for the new one.
    if config.profile == now.profile {
        let own = config
            .builtins
            .iter()
            .chain(config.profiles.iter())
            .find(|p| p.id == config.profile)
            .map(|p| p.style.clone());
        match own {
            Some(own) if own == config.style => {
                config.style_saved.remove(&config.profile);
            }
            _ => {
                config.style_saved.insert(config.profile.clone(), config.style.clone());
            }
        }
    }
    config.normalize();
    config
}

/// Send the settings to the windows: the whole file to the main window only, and without its
/// secrets to the overlays (they draw text and need areas, style and language). Nothing is
/// broadcast to every window, so a remote page or an overlay never hears a key.
fn emit_config(app: &AppHandle, c: &Config) -> tauri::Result<()> {
    // the main window alone gets the event with the credentials; overlays get a public copy under
    // a different name, so a global listener can never mistake it for the main settings
    app.emit_to("main", "config", c)?;
    for label in app.webview_windows().keys().filter(|l| l.starts_with("ov-")) {
        app.emit_to(label.as_str(), "config-public", c.redacted())?;
    }
    Ok(())
}

/// Write the settings as they are now, and keep writing while another thread changes them: the
/// file is never left older than the settings in memory. The settings lock is held only to copy the
/// settings, never during the write itself. A revisioned save (`Config::save`) refuses a stale
/// snapshot, and a save that can't become durable within the rounds is an error, never `Ok`.
fn persist_config(cfg: &Arc<Mutex<Config>>, path: &std::path::Path) -> Result<(), String> {
    const ROUNDS: usize = 16;
    let mut last_error: Option<String> = None;
    for _ in 0..ROUNDS {
        #[cfg(windows)]
        let _credential_transaction = CREDENTIAL_TRANSACTION.lock().unwrap_or_else(|e| e.into_inner());
        let mut snapshot = {
            let now = cfg.lock().unwrap_or_else(|e| e.into_inner());
            if now.unreadable {
                return Err("the settings file couldn't be read when the app started: it isn't written over (restart the app)".into());
            }
            // the picture-width setting takes effect without restarting the capture
            capture::set_preview_max(capture::preview_width_of(now.preview_width, now.picture_4k));
            now.clone()
        };
        #[cfg(windows)]
        {
            let vault_path = credential_vault_path(path);
            let previous_vault = secure_store::load(&vault_path)
                .map_err(|error| format!("credential transaction cannot read vault: {error}"))?;
            let values = credential_values(&snapshot);
            let vault_changed = previous_vault.as_ref() != Some(&values)
                && !(previous_vault.is_none() && values.values().all(String::is_empty));
            secure_store::save_if_changed(&vault_path, &values)?;
            clear_persisted_credentials(&mut snapshot);
            match snapshot.save(path) {
                Ok(()) => {
                    let mut now = cfg.lock().unwrap_or_else(|e| e.into_inner());
                    if now.revision < snapshot.revision {
                        now.revision = snapshot.revision;
                    }
                    if now.revision <= snapshot.revision {
                        return Ok(());
                    }
                }
                Err(config_error) => {
                    if vault_changed {
                        let rollback = match previous_vault {
                            Some(previous) => secure_store::save(&vault_path, &previous),
                            None => match std::fs::remove_file(&vault_path) {
                                Ok(()) => Ok(()),
                                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                                Err(error) => Err(error.to_string()),
                            },
                        };
                        if let Err(rollback_error) = rollback {
                            return Err(format!(
                                "credential transaction rollback failed after config save error ({config_error}): {rollback_error}"
                            ));
                        }
                    }
                    let message = config_error.to_string();
                    if message.contains("stale") {
                        last_error = Some(message);
                        continue;
                    }
                    return Err(message);
                }
            }
            continue;
        }
        #[cfg(not(windows))]
        match snapshot.save(path) {
            Ok(()) => {
                // the file now has this revision; keep the in-memory one from going back
                let mut now = cfg.lock().unwrap_or_else(|e| e.into_inner());
                if now.revision < snapshot.revision {
                    now.revision = snapshot.revision;
                }
                if now.revision <= snapshot.revision {
                    return Ok(());
                }
                // changed again while this copy was being written: the newer copy goes after it
            }
            Err(e) => {
                let message = e.to_string();
                if message.contains("stale") {
                    last_error = Some(message);
                    continue;
                }
                return Err(message);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "the settings kept changing; the last change was not written to disk".into()))
}

#[tauri::command]
fn save_config(app: AppHandle, webview: tauri::Webview, state: tauri::State<AppState>, config: Config) -> Result<(), String> {
    main_only(&webview)?;
    if state.credential_vault_blocked.load(Ordering::Acquire) {
        return Err("امنیت اعتبارنامه‌ها در دسترس نیست؛ تا تعمیر vault هیچ تنظیمی ذخیره نمی‌شود.".into());
    }
    // (the profile in use decides the areas, style and pages; a built-in one can't be changed)
    {
        let mut now = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
        *now = merge_saved(config, &now);
    }
    // (the change is in use whether or not the file could be written: the windows hear of it
    // either way; the write itself is outside the settings lock)
    let saved = persist_config(&state.cfg, &config_path());
    let current = state.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _ = emit_config(&app, &current);
    saved
}

#[tauri::command]
fn list_windows(webview: tauri::Webview) -> Result<Vec<capture::WindowInfo>, String> {
    main_only(&webview)?;
    Ok(other_windows())
}

/// Other apps' windows (the Xbox player's window is a source of its own).
fn other_windows() -> Vec<capture::WindowInfo> {
    let mut w = capture::list_windows(APP_TITLE);
    w.retain(|w| w.title != xbox::TITLE);
    w
}

/// The screens (for a whole screen as the source, or to draw the Arabic over).
#[tauri::command]
fn list_screens(webview: tauri::Webview) -> Result<Vec<capture::ScreenInfo>, String> {
    main_only(&webview)?;
    Ok(capture::list_screens())
}

/// Everything that can be a source: windows, capture devices, and OBS's sources (if OBS answers).
#[tauri::command]
async fn list_sources(webview: tauri::Webview, state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    main_only(&webview)?;
    let (port, password) = {
        let c = state.cfg.lock().unwrap();
        (c.obs_port, c.obs_password.clone())
    };
    let (windows, devices, obs) = tauri::async_runtime::spawn_blocking(move || {
        let obs = match obs::list(port, &password) {
            Ok((list, canvas)) => serde_json::json!({
                "ok": true,
                "sources": list.into_iter().map(|(n, k)| serde_json::json!({ "name": n, "kind": k })).collect::<Vec<_>>(),
                "canvas": canvas.map(|(w, h)| serde_json::json!({ "w": w, "h": h })),
            }),
            Err(e) => serde_json::json!({ "ok": false, "error": format!("{e:#}") }),
        };
        (other_windows(), device::list(), obs)
    })
    .await
    .map_err(|e| e.to_string())?;
    // (the Xbox player: its own entry, whether its window is open or not)
    let xbox = xbox::available().then_some(xbox::TITLE);
    Ok(serde_json::json!({ "windows": windows, "devices": devices, "obs": obs, "screens": capture::list_screens(), "xbox": xbox, "ps5": ps5::PREFIX }))
}

/// A still of a whole window (all of it, whatever part of it is the source), to choose the part
/// showing the game: {"w", "h", "img": JPEG data URL}.
#[tauri::command]
async fn window_still(webview: tauri::Webview, title: String) -> Result<serde_json::Value, String> {
    main_only(&webview)?;
    tauri::async_runtime::spawn_blocking(move || {
        let f = capture::grab_once(&title).map_err(|e| format!("{e:#}"))?;
        let img = snapshot::jpeg_data_url(&f, 1920, 90).map_err(|e| format!("{e:#}"))?;
        Ok(serde_json::json!({ "w": f.w, "h": f.h, "img": img }))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The part of a window showing the game (x, y, w, h fractions): what moves in it over a second or
/// so. None when too little moved (the game paused, a still menu).
#[tauri::command]
async fn find_picture(webview: tauri::Webview, title: String) -> Result<Option<[f64; 4]>, String> {
    main_only(&webview)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut frames = Vec::new();
        for i in 0..3 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(600));
            }
            frames.push(capture::grab_once(&title).map_err(|e| format!("{e:#}"))?);
        }
        let refs: Vec<&capture::FrameData> = frames.iter().map(|f| f.as_ref()).collect();
        Ok(picture_find::moving_part(&refs).and_then(config::clean_crop))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The sound inputs (for the capture card's sound) and what that sound is doing now.
#[tauri::command]
async fn sound_inputs(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let status = state.shared.sound_status.lock().unwrap().clone();
    let inputs = tauri::async_runtime::spawn_blocking(card_sound::list_inputs).await.map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "inputs": inputs, "status": status }))
}

#[tauri::command]
fn sound_status(state: tauri::State<AppState>) -> String {
    state.shared.sound_status.lock().unwrap().clone()
}

/// The snapshot's keyboard shortcut: in use now and kept in the settings, or why these keys can't be.
#[tauri::command]
fn set_snap_hotkey(app: AppHandle, webview: tauri::Webview, state: tauri::State<AppState>, keys: String) -> Result<(), String> {
    main_only(&webview)?;
    if state.credential_vault_blocked.load(Ordering::Acquire) {
        return Err("امنیت اعتبارنامه‌ها در دسترس نیست؛ تا تعمیر vault هیچ تنظیمی ذخیره نمی‌شود.".into());
    }
    let keys = keys.trim().to_string();
    if let Err(e) = hotkey::set(&app, &keys) {
        // (the one in use before stays)
        let old = state.cfg.lock().unwrap().snap_hotkey.clone();
        let _ = hotkey::set(&app, &old);
        return Err(e);
    }
    {
        let mut c = state.cfg.lock().unwrap_or_else(|e| e.into_inner());
        c.snap_hotkey = keys;
        c.revision = config::next_revision();
    }
    let saved = persist_config(&state.cfg, &config_path());
    let current = state.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _ = emit_config(&app, &current);
    saved
}

/// The snapshot (opened by its shortcut) was closed: back to the game's window.
#[tauri::command]
fn back_to_game() {
    hotkey::back();
}

/// What the virtual camera is doing ("" while it's off).
#[tauri::command]
fn vcam_status(state: tauri::State<AppState>) -> String {
    vcam::status(&state.shared)
}

/// The profile screen on show right now (layout + Arabic reason), for windows opened after it appeared.
#[tauri::command]
fn get_screen(state: tauri::State<AppState>) -> serde_json::Value {
    serde_json::json!({
        "layout": state.shared.screen.lock().unwrap().clone(),
        "reason": state.shared.screen_reason.lock().unwrap().clone(),
    })
}

/// Debugging: state of the frame saver (on/off, frames saved, folder).
#[tauri::command]
fn frame_saver_status(state: tauri::State<AppState>) -> debug_frames::SaverEvent {
    let on = state.cfg.lock().unwrap().debug_save_frames;
    state.saver.event(on)
}

/// Debugging: open the last recording's folder (or the parent folder) in File Explorer.
#[tauri::command]
fn open_frames_folder(webview: tauri::Webview, state: tauri::State<AppState>) -> Result<String, String> {
    main_only(&webview)?;
    let dir = state.saver.folder.lock().unwrap().clone().unwrap_or_else(frames_dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    debug_frames::open_folder(&dir).map_err(|e| e.to_string())?;
    Ok(dir.display().to_string())
}

/// Debugging: save a picture of the preview (`area`: where it is in the page). The first one of a run makes a
/// new folder in Pictures\VI Translator\previews, the next ones go to the same folder. The file's path.
/// Next to it, "frame_NNN.png": the game's frame at the size the app captures and reads it (the preview's
/// picture is only as big as the preview on screen).
#[tauri::command]
async fn save_preview(webview: tauri::Webview, area: preview_shot::Area, state: tauri::State<'_, AppState>) -> Result<String, String> {
    main_only(&webview)?;
    let base = pictures_dir().map(|p| p.join(FOLDER).join("previews")).unwrap_or_else(|| data_dir().join("previews"));
    // (the frame first: the one the preview is showing now)
    let frame = state.shared.latest();
    let path = preview_shot::save(&webview, area, &base).await?;
    if let (Some(f), Some(name)) = (frame, path.file_name().and_then(|n| n.to_str())) {
        let full = path.with_file_name(name.replacen("preview_", "frame_", 1));
        debug_frames::save_png_fast(&f, &full).map_err(|e| format!("the full-size frame: {e:#}"))?;
    }
    Ok(path.display().to_string())
}

/// Where snapshots are kept: Pictures\VI Translator\snapshots.
fn snapshots_dir() -> PathBuf {
    pictures_dir().map(|p| p.join(FOLDER).join("snapshots")).unwrap_or_else(|| data_dir().join("snapshots"))
}

/// A snapshot of the picture on screen now: translated with the snapshot service (the core's
/// `snapshot::now`); with "Keep every snapshot", its picture is saved (and Azure's translated
/// picture; the app saves its own drawing of the others, see `save_snapshot_render`).
fn snapshot_now(cfg: &Mutex<Config>, shared: &Shared, memory: &Mutex<memory::Memory>) -> anyhow::Result<snapshot::Snapshot> {
    let Some(frame) = shared.latest() else { anyhow::bail!("no picture yet: pick a source first") };
    let private = shared.screen_private.lock().unwrap().clone();
    let c = cfg.lock().unwrap().clone();
    let id = debug_frames::timestamp();
    let ocr = || {
        Ocr::init_thread();
        Ocr::new()
    };
    let snap = snapshot::now(&frame, &private, &c, memory, &paths(), &ocr, id.clone())?;
    if c.snap_save {
        let dir = snapshots_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{id}_original.png")), snapshot::png_bytes(&snapshot::covered(&frame, &private))?)?;
        if let Some((bytes, ext)) = snap.translated_image.as_deref().and_then(snapshot::data_url_bytes) {
            std::fs::write(dir.join(format!("{id}_{}.{ext}", snap.lang)), bytes)?;
        }
    }
    Ok(snap)
}

/// Translate the whole picture now (the Snapshot tab's button and Play's).
#[tauri::command]
async fn take_snapshot(webview: tauri::Webview, state: tauri::State<'_, AppState>) -> Result<snapshot::Snapshot, String> {
    main_only(&webview)?;
    let (cfg, shared, memory) = (state.cfg.clone(), state.shared.clone(), state.memory.clone());
    tauri::async_runtime::spawn_blocking(move || snapshot_now(&cfg, &shared, &memory).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}

/// The app's drawing of a snapshot (its picture with the translation over it), saved next to its picture.
#[tauri::command]
fn save_snapshot_render(webview: tauri::Webview, id: String, lang: String, data: String) -> Result<String, String> {
    main_only(&webview)?;
    // (names the app made: a timestamp and a language code)
    let ok = |t: &str, max: usize| !t.is_empty() && t.len() <= max && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !ok(&id, 40) || !ok(&lang, 10) {
        return Err("bad name".into());
    }
    let (bytes, ext) = snapshot::data_url_bytes(&data).ok_or("not a picture")?;
    let dir = snapshots_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{id}_{lang}.{ext}"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn open_snapshots_folder(webview: tauri::Webview) -> Result<String, String> {
    main_only(&webview)?;
    let dir = snapshots_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    debug_frames::open_folder(&dir).map_err(|e| e.to_string())?;
    Ok(dir.display().to_string())
}

/// Debugging: open the folder the preview pictures go to (this run's, or the one for all of them).
#[tauri::command]
fn open_previews_folder(webview: tauri::Webview) -> Result<String, String> {
    main_only(&webview)?;
    let dir = preview_shot::FOLDER.lock().unwrap().clone().unwrap_or_else(|| pictures_dir().map(|p| p.join(FOLDER).join("previews")).unwrap_or_else(|| data_dir().join("previews")));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    debug_frames::open_folder(&dir).map_err(|e| e.to_string())?;
    Ok(dir.display().to_string())
}

#[tauri::command]
fn list_fonts() -> Vec<fonts::FontInfo> {
    fonts::list_fonts()
}

// ------------------------------------------------------------------------------------- workers

/// The live preview: turns small preview frames into JPEG (only while the preview is watched; the
/// app's picture asks for them one by one at http://127.0.0.1:<port>/preview), and tells the main window
/// twice a second whether a picture is coming in, its size and the capture status.
/// q85 made a 1920px preview look soft once the browser scaled it to the window; q95 keeps game text crisp.
const PREVIEW_JPEG_QUALITY: u8 = 95;
static PREVIEW_ENCODED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static WORKER_RESTARTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OCR_REQUESTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OCR_PROCESSED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OCR_SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OCR_DEDUPLICATED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OCR_FORCED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A cheap sampled fingerprint of a preview frame: every nth byte, bounded work at 4K.
fn preview_sig(rgba: &[u8]) -> u64 {
    if rgba.is_empty() {
        return 0;
    }
    let step = (rgba.len() / 2048).max(1);
    let mut h: u64 = 1469598103934665603;
    let mut i = 0;
    while i < rgba.len() {
        h ^= rgba[i] as u64;
        h = h.wrapping_mul(1099511628211);
        i += step;
    }
    h
}


fn copy_bounded_file(source: &Path, target: &Path, max: usize) -> Result<(), String> {
    let bytes = read_bounded_file(source, max)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    vi_translator_core::config::write_atomic(target, &bytes).map_err(|e| e.to_string())
}

fn install_downloaded_directory(
    app: &AppHandle,
    memory: &Arc<Mutex<memory::Memory>>,
    cfg: &Arc<Mutex<Config>>,
    source: &Path,
    requested_game: &str,
    requested_lang: &str,
    signature: Option<&str>,
) -> Result<PackStatus, String> {
    let game = game_id(requested_game)?;
    let lang = lang_id(requested_lang)?;
    if !source.is_dir() {
        return Err("پوشهٔ دانلود بازی پیدا نشد.".into());
    }
    let parent = source.parent().ok_or("مسیر package نامعتبر است.")?;
    let canonical = source.canonicalize().map_err(|e| e.to_string())?;
    let entry = game_registry::discover(&[(parent.to_path_buf(), false)])
        .into_iter()
        .find(|entry| entry.directory == canonical && entry.definition.game_id == game)
        .ok_or("تعریف کامل و معتبر بازی پیدا نشد.")?;
    if !entry.definition.supported_languages.iter().any(|value| value == &lang) {
        return Err("زبان در تعریف بازی پشتیبانی نمی‌شود.".into());
    }
    let translation = [source.join("translations").join(format!("{lang}.json")), source.join(format!("{lang}.json"))]
        .into_iter()
        .find(|path| path.is_file())
        .map(|path| read_bounded_file(&path, PACK_MAX_BYTES))
        .transpose()?;
    if entry.definition.package_type == "reviewed-package" && translation.is_none() {
        return Err("بستهٔ reviewed باید فایل ترجمهٔ انتخاب‌شده را داشته باشد.".into());
    }
    let body = translation.as_deref().map_or_else(|| Ok::<Vec<u8>, String>(Vec::new()), |body| {
        verify_pack_signature(body, signature.ok_or("امضای ترجمه موجود نیست.")?, &pack_public_key())?;
        validate_pack_json(body, &game, &lang)?;
        Ok(body.to_vec())
    })?;
    let version = entry.definition.translation_pack_version.clone();
    let incoming_hash = if body.is_empty() { String::new() } else { sha256_hex(&body) };
    let receipt = read_bounded_file(&data_dir().join("packs.catalog.verified.json"), CATALOG_MAX_BYTES)?;
    let catalog = parse_signed_catalog(&receipt)?;
    if !catalog.packs.iter().any(|p| p.lang == lang && profile_matches(&entry, p)
        && (body.is_empty() || p.sha256.eq_ignore_ascii_case(&incoming_hash))) {
        return Err("پروفایل و ترجمه با فهرست امضاشده مطابقت ندارند.".into());
    }
    let profile = game_registry::load_default_runtime_profile(&entry)?.ok_or("پروفایل بازی پیدا نشد.")?;
    let _one = PACK_INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    if !body.is_empty() {
      if let (Some(existing), _) = local_pack_files(app, &game, &lang) {
        if let Some(existing_version) = pack_version(&existing) {
            if version_gt(&existing_version, &version) {
                return Err(format!("نسخهٔ معتبر جدیدتر {existing_version} از قبل نصب است."));
            }
            if existing_version == version && sha256_file(&existing).as_deref() != Some(incoming_hash.as_str()) {
                return Err("بستهٔ هم‌نسخه با محتوای متفاوت جایگزین نمی‌شود.".into());
            }
        }
      }
    }
    let root = data_dir().join("games");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let target = root.join(game_registry::folder(&game));
    let stage = root.join(format!(".{game}.import-{}-{}", std::process::id(), config::next_revision()));
    let old = root.join(format!(".{game}.import-old"));
    let result = (|| -> Result<(), String> {
        // Start from the installed directory, if any. This is a merge transaction:
        // importing one language must not erase other languages, profiles, layouts,
        // user covers, or newer verified package metadata.
        if target.is_dir() {
            copy_dir(&target, &stage).map_err(|e| format!("کپی محتوای قبلی package: {e}"))?;
        }
        if entry.definition.package_type == "profile-only" {
            // A metadata-only replacement must not leave a reviewed payload from a
            // different package state active under the new definition.
            let _ = std::fs::remove_dir_all(stage.join("translations"));
        }
        std::fs::create_dir_all(stage.join("profiles")).map_err(|e| e.to_string())?;
        config::write_atomic(&stage.join(PROFILE_RECEIPT), &receipt).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(stage.join("translations")).map_err(|e| e.to_string())?;
        copy_bounded_file(&source.join("game.json"), &stage.join("game.json"), 256 * 1024)?;
        for profile in &entry.definition.supported_profiles {
            let destination = stage.join("profiles").join(format!("{profile}.json"));
            copy_bounded_file(&source.join("profiles").join(format!("{profile}.json")), &destination, 256 * 1024)?;
        }
        for layout in &entry.definition.layouts {
            if !layout.starts_with("builtin:") {
                let destination = stage.join(layout);
                if !destination.is_file() {
                    copy_bounded_file(&source.join(layout), &destination, 8 * 1024 * 1024)?;
                }
            }
        }
        let mut artwork_paths = std::collections::BTreeSet::new();
        if let Some(cover) = &entry.definition.cover {
            artwork_paths.insert(cover.clone());
        }
        for artwork in [
            entry.definition.artwork.cover.as_ref(),
            entry.definition.artwork.banner.as_ref(),
            entry.definition.artwork.logo.as_ref(),
            entry.definition.artwork.thumbnail.as_ref(),
        ] {
            if let Some(path) = artwork {
                artwork_paths.insert(path.clone());
            }
        }
        for artwork in artwork_paths {
            let destination = stage.join(&artwork);
            if !destination.is_file() {
                copy_bounded_file(&source.join(&artwork), &destination, 8 * 1024 * 1024)?;
            }
        }
        if !body.is_empty() {
            vi_translator_core::config::write_atomic(&stage.join("translations").join(format!("{lang}.json")), &body).map_err(|e| e.to_string())?;
            write_download_meta(&stage.join("translations").join(format!("{lang}.json")), &version, &incoming_hash, signature.ok_or("امضای ترجمه موجود نیست.")?)?;
            // Do not let the obsolete root-level copy win or reappear after a remove.
            let _ = std::fs::remove_file(stage.join(format!("{lang}.json")));
            let _ = std::fs::remove_file(stage.join(format!("{lang}.meta.json")));
        }
        game_registry::validate_directory(&stage, &game)?;
        activate_game_directory_transaction(&root, &target, &stage, &old, &game)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&stage);
    }
    result?;
    cfg.lock().unwrap_or_else(|e| e.into_inner()).install_data_profile(profile);
    if !body.is_empty() {
        let installed = target.join("translations").join(format!("{lang}.json"));
        let (_, entries) = load_downloaded_pack(&installed).map_err(|e| e.to_string())?;
        let active = cfg.lock().unwrap_or_else(|e| e.into_inner()).game();
        if active == game {
            memory.lock().unwrap_or_else(|e| e.into_inner()).set_builtin_for_game(&game, &lang, Arc::new(entries));
        }
    }
    let _ = app;
    Ok(PackStatus {
        game,
        lang,
        version,
        size: body.len() as u64,
        sha256: incoming_hash,
        label: entry.definition.display_name,
        installed: true,
        bundled: false,
        up_to_date: true,
        local_size: body.len() as u64,
        signed: true,
    })
}

fn preview_sig_exact(rgba: &[u8]) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for byte in rgba {
        h ^= *byte as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn preview_loop(app: AppHandle, cfg: Arc<Mutex<Config>>, shared: Arc<Shared>) {
    let mut last_sig: Option<(u32, u32, u64)> = None;
    let mut last_exact: Option<(u32, u32, u64)> = None;
    let mut last_verified = Instant::now() - Duration::from_secs(1);
    let mut last_status = Instant::now() - Duration::from_secs(5);
    loop {
        std::thread::sleep(Duration::from_millis(5));
        let raw = shared.preview_raw.lock().unwrap().clone();
        // someone started watching, but the picture hasn't changed since: start from the last full frame
        let watching = shared.watching();
        let raw = match raw {
            None if watching && shared.preview_jpeg.lock().unwrap().is_none() && shared.preview_yuv.lock().unwrap().is_none() => shared.latest().map(|f| {
                let small = Arc::new(capture::shrink(&f.rgba, f.w, f.h, (f.w * 4) as usize, false));
                *shared.preview_raw.lock().unwrap() = Some(small.clone());
                small
            }),
            r => r,
        };
        if let Some(f) = raw {
            // The sampled signature is a cheap fast path. It is not treated as proof of equality:
            // periodically verify every byte so a localized unsampled subtitle change recovers.
            let sig = preview_sig(&f.rgba);
            let verify = last_verified.elapsed() >= Duration::from_millis(500);
            let exact = verify.then(|| {
                last_verified = Instant::now();
                preview_sig_exact(&f.rgba)
            });
            let same = last_sig.is_some_and(|(w, h, s)| w == f.w && h == f.h && s == sig)
                && (!verify || last_exact == Some((f.w, f.h, exact.unwrap_or(0))));
            if !same {
                let t = Instant::now();
                // a fast (SIMD) encoder straight from RGBA: a full 1080p picture in a few ms, so the
                // preview can be full size without falling behind
                let mut jpeg = Vec::with_capacity(f.rgba.len() / 10);
                let enc = jpeg_encoder::Encoder::new(&mut jpeg, PREVIEW_JPEG_QUALITY);
                if enc.encode(&f.rgba, f.w as u16, f.h as u16, jpeg_encoder::ColorType::Rgba).is_ok() {
                    last_sig = Some((f.w, f.h, sig));
                    if let Some(exact) = exact {
                        last_exact = Some((f.w, f.h, exact));
                    }
                    PREVIEW_ENCODED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    shared.put_preview_jpeg(jpeg);
                }
                if std::env::var_os("VI_TRANSLATOR_DEBUG").is_some() {
                    eprintln!("[preview] {}x{} JPEG in {:.1} ms", f.w, f.h, t.elapsed().as_secs_f64() * 1000.0);
                }
            }
        }
        if last_status.elapsed() >= Duration::from_millis(500) {
            last_status = Instant::now();
            let visible = app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
            shared.preview_paused.store(!visible, std::sync::atomic::Ordering::Relaxed);
            let frame = shared.latest();
            let status = shared.status.lock().unwrap().clone();
            let cfg_port = cfg.lock().unwrap().obs_page_port;
            // the port the preview server actually bound (the configured one may have been taken)
            let port = match shared.preview_port.load(std::sync::atomic::Ordering::Relaxed) {
                0 => cfg_port,
                p => p,
            };
            let (w, h) = frame.as_ref().map(|f| (f.w, f.h)).unwrap_or((0, 0));
            let _ = app.emit_to(
                "main",
                "frame",
                FrameEvent { live: frame.is_some(), w, h, status, preview_url: format!("http://127.0.0.1:{port}/preview") },
            );
            if frame.is_none() {
                *shared.preview_raw.lock().unwrap() = None;
                *shared.preview_jpeg.lock().unwrap() = None;
                *shared.preview_yuv.lock().unwrap() = None;
            }
        }
    }
}


/// The window and overlays hear the core's events as Tauri events of the same name.
struct TauriSink {
    app: AppHandle,
    /// The app's settings: the main window gets them whole; the core's own `config` event stays
    /// without secrets, so the mobile/FFI listeners and every other Sink never see a credential.
    cfg: Arc<Mutex<Config>>,
}

impl vi_translator_core::Sink for TauriSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        // (what the home-network page changed, and its snapshots: for the main window only)
        let _ = match event {
            // The main window may edit the credentials, so it gets the app's settings whole (from
            // the app itself, not from the event); overlays get the version without secrets.
            "config" => {
                let c = self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
                emit_config(&self.app, &c)
            }
            "lan-control" | "snapshot" => self.app.emit_to("main", event, payload),
            _ => self.app.emit(event, payload),
        };
    }
}

/// Reads every enabled area of the latest frame, waits for text to be stable, then queues it for
/// translation (the core's reader: vi_translator_core::engine).
fn ocr_loop(app: AppHandle, ctx: engine::Context, shared: Arc<Shared>) {
    Ocr::init_thread();
    let mut backoff = Duration::from_secs(1);
    loop {
        // OCR can fail to initialise on a transient COM/runtime error: retry instead of dying
        // for the whole session. Also, a panic inside the reader must not permanently disable
        // reading — catch it, log it, and restart.
        let ocr = match Ocr::new() {
            Ok(o) => { backoff = Duration::from_secs(1); o }
            Err(e) => {
                let _ = app.emit("status-msg", format!("OCR unavailable: {e}; retrying"));
                WORKER_RESTARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        let ctx2 = ctx.clone();
        let shared2 = shared.clone();
        let reader_app = app.clone();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let mut reader = engine::start(ctx2.clone());
            let mut loaded_game = String::new();
            let mut observed_seq = 0u64;
            let mut next_ocr = Instant::now();
            let mut last_forced = Instant::now() - Duration::from_secs(1);
            loop {
                let now = Instant::now();
                if now < next_ocr {
                    std::thread::sleep((next_ocr - now).min(Duration::from_millis(4)));
                    continue;
                }
                // Never send the first subtitle to a slow fallback while the
                // verified pack is still opening. Preview runs independently.
                let game = ctx2.cfg.lock().unwrap_or_else(|e| e.into_inner()).game();
                if game != loaded_game {
                    ctx2.memory.lock().unwrap_or_else(|e| e.into_inner()).activate_game(&game);
                    if game != "universal" {
                        if let Err(error) = load_game_packs_blocking(&reader_app, &ctx2.memory, &ctx2.cfg, &game) {
                            eprintln!("[game-pack] {game}: {error}");
                        }
                    }
                    loaded_game = game;
                    continue;
                }
                let frame = shared2.latest();
                OCR_REQUESTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let new_frame = frame.as_ref().is_some_and(|f| f.seq != observed_seq);
                if new_frame {
                    observed_seq = frame.as_ref().map_or(observed_seq, |f| f.seq);
                }
                // Capture keeps publishing at its configured FPS, while OCR gets a bounded,
                // monotonic budget. A duplicate frame is checked periodically so a missed
                // localized change cannot be suppressed forever.
                let force = last_forced.elapsed() >= Duration::from_millis(250);
                if frame.is_some() && !new_frame && !force {
                    OCR_SKIPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    OCR_DEDUPLICATED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    next_ocr = Instant::now() + Duration::from_millis(50);
                    continue;
                }
                if force && !new_frame {
                    OCR_FORCED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                OCR_PROCESSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let wait = match &frame {
                    Some(f) => reader.step(engine::Input::Frame(f, &ocr)),
                    None => reader.step(engine::Input::Nothing),
                };
                // New text is allowed a faster follow-up; stable text falls back to the
                // lower-cost cadence. `wait` still supplies the reader's clear/stability floor.
                let cadence = if new_frame { Duration::from_millis(50) } else { Duration::from_millis(120) };
                next_ocr = Instant::now() + cadence.max(wait);
                last_forced = Instant::now();
            }
        }));
        match res {
            Ok(()) => break, // normal exit (shouldn't happen)
            Err(e) => {
                let msg = format!("{:?}", e);
                eprintln!("[ocr] panicked: {msg}; restarting");
                let _ = app.emit("status-msg", format!("OCR crashed, restarting: {msg}"));
                WORKER_RESTARTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
        }
    }
}

/// How the app keeps up, over the last minute (see vi_translator_core::perf).
#[tauri::command]
fn perf_status() -> serde_json::Value {
    let mut v = vi_translator_core::perf::perf_status();
    v["pipeline"] = vi_translator_core::engine::pipeline_stats();
    v["preview_encoded"] = serde_json::json!(PREVIEW_ENCODED.load(std::sync::atomic::Ordering::Relaxed));
    v["worker_restarts"] = serde_json::json!(WORKER_RESTARTS.load(std::sync::atomic::Ordering::Relaxed));
    v["cache"] = vi_translator_core::translate::cache_stats();
    v["ocr_scheduler"] = serde_json::json!({
        "mode": "ADAPTIVE",
        "requested": OCR_REQUESTED.load(std::sync::atomic::Ordering::Relaxed),
        "processed": OCR_PROCESSED.load(std::sync::atomic::Ordering::Relaxed),
        "skipped": OCR_SKIPPED.load(std::sync::atomic::Ordering::Relaxed),
        "deduplicated": OCR_DEDUPLICATED.load(std::sync::atomic::Ordering::Relaxed),
        "forced_verification": OCR_FORCED.load(std::sync::atomic::Ordering::Relaxed),
        "target_fps_when_changed": 20,
        "target_fps_when_stable": 8,
    });
    v
}

// ------------------------------------------------------------------------------------- test mode

/// `vi-translator --test-image shot.png [--area help]`: OCR + translate one screenshot and print the result.
/// See `--read-video`: frames come from ffmpeg (raw RGBA on its stdout, never saved).
/// `--phone-crops` (dev builds): the phone read in a saved frame, its pieces and their crops.
#[cfg(debug_assertions)]
fn phone_crops(file: &str, out: &str) -> anyhow::Result<()> {
    use vi_translator_core::phone;
    let img = image::open(file)?.to_rgba8();
    let (w, h) = img.dimensions();
    let rgba = img.as_raw();
    std::fs::create_dir_all(out)?;
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let scr = phone::find_screen(rgba, w, h)
        .or_else(|| phone::find_screen_unsure(rgba, w, h))
        .ok_or_else(|| anyhow::anyhow!("no phone screen found"))?;
    println!("screen {scr:?}");
    let read = phone::read_screen_any(&ocr, rgba, w, h, scr);
    println!("turn {:.2} upright {} slant {:?}", read.angle, read.upright.is_some(), phone::tilt_of(&read.pieces));
    println!("quad {:?}", read.quad.map(|q| q.map(|(x, y)| (x.round(), y.round()))));
    let corners = read.quad_in_pieces;
    println!("photos {:?}", read.photos);
    let photo_boxes = read.photos.clone();
    let pieces = read.pieces;
    let up_img = read.upright.map(|u| image::RgbaImage::from_raw(w, h, u).expect("frame size"));
    let img = up_img.unwrap_or(img);
    let rgba = img.as_raw();
    let mut marked = img.clone();
    let mut boxed = |r: (i32, i32, u32, u32), c: [u8; 4]| {
        for t in 0..2i32 {
            for xx in r.0..r.0 + r.2 as i32 {
                for yy in [r.1 + t, r.1 + r.3 as i32 - 1 - t] {
                    if xx >= 0 && yy >= 0 && (xx as u32) < w && (yy as u32) < h {
                        marked.put_pixel(xx as u32, yy as u32, image::Rgba(c));
                    }
                }
            }
            for yy in r.1..r.1 + r.3 as i32 {
                for xx in [r.0 + t, r.0 + r.2 as i32 - 1 - t] {
                    if xx >= 0 && yy >= 0 && (xx as u32) < w && (yy as u32) < h {
                        marked.put_pixel(xx as u32, yy as u32, image::Rgba(c));
                    }
                }
            }
        }
    };
    let save = |name: String, r: (u32, u32, u32, u32), o: (i32, i32, u32, u32), hh: u32| {
        if let Some(png) = phone::part_png(rgba, w, h, r, o, hh) {
            let _ = std::fs::write(std::path::Path::new(out).join(name), png);
        }
    };
    for (i, p) in pieces.iter().enumerate() {
        println!(
            "{i}: {}rect {:?} name {:?} en {:?} label {} avatar {:?} badge {:?} preview {:?} emoji {}",
            if p.title { "TITLE " } else { "" }, p.rect, p.name, p.en, p.look.label, p.avatar, p.badge, p.preview, p.emoji.len()
        );
        boxed((p.rect.0 as i32, p.rect.1 as i32, p.rect.2, p.rect.3), [255, 0, 0, 255]);
        let at = |o: (i32, i32, u32, u32)| (p.rect.0 as i32 + o.0, p.rect.1 as i32 + o.1, o.2, o.3);
        if let Some(a) = p.avatar {
            boxed(at((a.0, a.1, a.2, a.2)), [0, 200, 255, 255]);
            save(format!("{i:02}_avatar.png"), p.rect, (a.0, a.1, a.2, a.2), 56);
        }
        if let Some(b) = p.badge {
            boxed(at(b), [0, 220, 0, 255]);
            save(format!("{i:02}_badge.png"), p.rect, b, 28);
        }
        if let Some(b) = p.preview {
            boxed(at(b), [255, 160, 0, 255]);
            save(format!("{i:02}_preview.png"), p.rect, b, 28);
        }
        for (j, e) in p.emoji.iter().enumerate() {
            boxed((e.0 as i32, e.1 as i32, e.2, e.3), [255, 0, 255, 255]);
            save(format!("{i:02}_emoji{j}.png"), *e, (0, 0, e.2, e.3), 40);
        }
    }
    let (sx, sy, sw, sh) = scr;
    boxed((sx as i32, sy as i32, sw, sh), [255, 255, 0, 255]);
    for r in &photo_boxes {
        boxed((r.0 as i32, r.1 as i32, r.2, r.3), [0, 255, 0, 255]);
    }
    for (x, y) in corners.into_iter().flatten() {
        boxed((x as i32 - 6, y as i32 - 6, 12, 12), [255, 0, 255, 255]);
    }
    let cut = image::imageops::crop_imm(&marked, sx.saturating_sub(60), sy.saturating_sub(40), (sw + 120).min(w), (sh + 80).min(h)).to_image();
    cut.save(std::path::Path::new(out).join("marked.png"))?;
    Ok(())
}

fn read_video(file: &str, fps: f64, from: f64, to: f64) -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let cfg = Config::load(&config_path());
    let areas: Vec<_> = cfg.areas.iter().filter(|a| a.enabled).cloned().collect();
    // the picture's size
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", file])
        .output()?;
    let dims = String::from_utf8_lossy(&probe.stdout).trim().to_string();
    let (w, h) = dims.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?))).ok_or_else(|| anyhow::anyhow!("no video size in {dims:?}"))?;
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-v", "error"]);
    if from > 0.0 {
        cmd.args(["-ss", &format!("{from}")]);
    }
    cmd.args(["-i", file]);
    if to > from {
        cmd.args(["-t", &format!("{}", to - from)]);
    }
    cmd.args(["-an", "-vf", &format!("fps={fps}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"]).stdout(std::process::Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut pipe = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no ffmpeg output"))?;
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let mut frame = vec![0u8; (w * h * 4) as usize];
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut n = 0u64;
    while pipe.read_exact(&mut frame).is_ok() {
        let t = from + n as f64 / fps;
        n += 1;
        for area in &areas {
            let Some(crop) = Crop::from_frame(&frame, w, h, area.x, area.y, area.w, area.h) else { continue };
            let (mut words, sure) = ocr.recognize_checked(&crop)?;
            if area.centered_only {
                words = ocr::centered_words(&words, area.x.clamp(0.0, 1.0) * w as f64, w as f64);
            }
            let en = ocr::clean(&words);
            if en.is_empty() {
                continue;
            }
            let (en_icons, icons, block) = ocr::text_with_icons(&crop, &words);
            let phrases = ocr::colored_phrases(&crop, &words);
            let parts = if icons.is_empty() && area.centered_only { ocr::speaker_lines(&crop, &words) } else { Vec::new() };
            // where the text sits across the frame (areas that read only centred text skip the rest)
            let cx = block.map(|(x, _, bw, _)| (area.x * w as f64 + x as f64 + bw as f64 / 2.0) / w as f64);
            let line = serde_json::json!({
                "t": (t * 100.0).round() / 100.0, "area": area.id, "en": if icons.is_empty() { en } else { en_icons },
                "sure": sure, "icons": icons.len(), "cx": cx, "phrases": phrases,
                "parts": parts.iter().map(|(p, rel)| serde_json::json!([p, (rel * 100.0).round() / 100.0])).collect::<Vec<_>>(),
            });
            writeln!(out, "{line}")?;
        }
        if n % 600 == 0 {
            eprintln!("read-video: {:.0} min", t / 60.0);
            out.flush()?;
        }
    }
    let _ = child.wait();
    eprintln!("read-video: {n} frames");
    Ok(())
}

/// One English line translated outside the running app (--test-image, --translate-frames) the way
/// the app does it: a speaker name or "In Spanish:" kept apart, the memory and the downloaded reviewed
/// lines first, then the translator; harsh words softened.
fn offline_line(
    tr: &mut Translator,
    cfg: &Config,
    mem: &memory::Memory,
    en: &str,
    icons: &[String],
    phrases: &[(String, String)],
    log: &dyn Fn(String),
) -> anyhow::Result<translate::Segments> {
    if cfg.game() == "gta6" {
        anyhow::bail!("Grand Theft Auto VI requires the verified game pack in Studio; offline model testing is disabled");
    }
    let one = |tr: &mut Translator, line: &str, phrases: &[(String, String)]| -> anyhow::Result<translate::Segments> {
        Ok(match mem.get(line, icons, phrases) {
            Some((segs, src)) => {
                log(format!("From memory ({src})"));
                translate::polite(&cfg.target_lang, tr.recolor(cfg, segs, phrases, log))
            }
            None => tr.translate(cfg, line, phrases, icons, log)?,
        })
    };
    let named = speaker::split(en, phrases).or_else(|| {
        let (name, rest) = speaker::plain_name(en)?;
        let reviewed = mem.get(&name, &[], &[]).is_some_and(|(_, src)| src == "reviewed");
        (speaker::is_known(&name) || speaker::is_role(&name) || reviewed || mem.knows(rest)).then(|| (name, speaker::PLAIN_NAME_COLOR.to_string(), rest))
    });
    let (line, phrases) = match &named {
        Some((name, color, rest)) => {
            log(format!("Speaker: {name} ({color})"));
            (*rest, speaker::phrases_without(phrases, name))
        }
        None => (en, phrases.to_vec()),
    };
    let segs = match speaker::language_tag(line) {
        Some((language, sentence)) => {
            log(format!("Language: {language}"));
            let segs = one(tr, sentence, &phrases)?;
            let tag = speaker::language_in(&cfg.target_lang, &language).unwrap_or_else(|| format!("In {language}:"));
            speaker::with_language(&tag, segs)
        }
        None => one(tr, line, &phrases)?,
    };
    Ok(match named {
        Some((name, color, _)) => {
            let mut reviewed: Option<String> = mem.get(&name, &[], &[]).filter(|(_, src)| src == "reviewed").map(|(s, _)| s.iter().map(|x| x.0.as_str()).collect());
            let role = speaker::is_role(&name) && cfg.target_lang != "ar";
            if role && reviewed.is_none() {
                reviewed = one(tr, &name, &[]).ok().map(|segs| segs.iter().map(|s| s.0.as_str()).collect());
            }
            let shown = if role {
                reviewed.map(|r| r.trim().trim_end_matches(|ch: char| matches!(ch, ':' | '.' | '!' | '?' | '،' | '؟' | '…')).trim().to_string()).filter(|r| !r.is_empty()).unwrap_or(name)
            } else {
                speaker::name_in(&cfg.target_lang, &name, reviewed)
            };
            speaker::with_name(&shown, &color, segs)
        }
        None => segs,
    })
}

/// `--translate-frames <video> <times file> <out dir>`: the frames at those times (seconds, one per
/// line) read and translated as the app would, each saved as <out dir>/<time>.jpg with a JSON line on
/// stdout: {"t", "file", "w", "h", "areas": [{"id", "segs", "line_h", "text_box", "game_box"}]}.
/// The frames come from ffmpeg in order (2 per second), so a whole stream is decoded once.
fn translate_frames(file: &str, times_file: &str, out_dir: &str) -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let cfg = Config::load(&config_path());
    let areas: Vec<_> = cfg.areas.iter().filter(|a| a.enabled).cloned().collect();
    let mut wanted: Vec<f64> = std::fs::read_to_string(times_file)?.lines().filter_map(|l| l.trim().parse().ok()).collect();
    wanted.sort_by(|a, b| a.total_cmp(b));
    std::fs::create_dir_all(out_dir)?;
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", file])
        .output()?;
    let dims = String::from_utf8_lossy(&probe.stdout).trim().to_string();
    let (w, h) = dims.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?))).ok_or_else(|| anyhow::anyhow!("no video size in {dims:?}"))?;
    let fps = 2.0;
    // (several of these can share a video: each starts at its own first frame)
    let start = wanted.first().map(|t| (t * fps).floor() / fps).unwrap_or(0.0);
    let mut child = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{start}"), "-i", file, "-an", "-vf", "fps=2", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no ffmpeg output"))?;
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let mut tr = Translator::new(model_dir());
    let mut mem = memory::Memory::load(db_dir(), &cfg.target_lang);
    if let Some(entries) = sync::kept_pack_in(&data_dir(), &cfg.game(), &cfg.target_lang) {
        mem.set_shared(&cfg.target_lang, entries);
    }
    let quiet = |_: String| {};
    let mut frame = vec![0u8; (w * h * 4) as usize];
    let out = std::io::stdout();
    let mut out = out.lock();
    let (mut n, mut next) = (0u64, 0usize);
    while next < wanted.len() && pipe.read_exact(&mut frame).is_ok() {
        let t = start + n as f64 / fps;
        n += 1;
        if (t - wanted[next]).abs() > 0.01 {
            continue;
        }
        next += 1;
        let mut shown = Vec::new();
        for area in &areas {
            let Some(crop) = Crop::from_frame(&frame, w, h, area.x, area.y, area.w, area.h) else { continue };
            let (mut words, sure) = ocr.recognize_checked(&crop)?;
            if area.centered_only {
                words = ocr::centered_words(&words, area.x.clamp(0.0, 1.0) * w as f64, w as f64);
            }
            let en = ocr::clean(&words);
            // (a reading the app isn't sure of, text still fading in, is one it would wait out)
            if en.is_empty() || (!sure && area.id != "subtitles") {
                continue;
            }
            let (en_icons, icons, block) = ocr::text_with_icons(&crop, &words);
            // instructions and help: only lines the reviewed translations know (a half-faded
            // "Follow the p" isn't a line; the app would show the whole one a moment later)
            if area.id != "subtitles" && !mem.knows(if icons.is_empty() { &en } else { &en_icons }) {
                continue;
            }
            let (cx0, cy0) = ((area.x.clamp(0.0, 1.0) * w as f64) as u32, (area.y.clamp(0.0, 1.0) * h as f64) as u32);
            let to_frame = |(x, y, bw, bh): (u32, u32, u32, u32)| [(cx0 + x) as f64 / w as f64, (cy0 + y) as f64 / h as f64, bw as f64 / w as f64, bh as f64 / h as f64];
            // (areas that read only centred text skip a menu's hint at the side, as the app does)
            if area.centered_only {
                if let Some((x, _, bw, _)) = block {
                    if ((cx0 + x + bw / 2) as f64 / w as f64 - 0.5).abs() > 0.04 {
                        continue;
                    }
                }
            }
            let phrases = ocr::colored_phrases(&crop, &words);
            let mut hs: Vec<u32> = words.iter().map(|wd| wd.rect.3).collect();
            hs.sort_unstable();
            let lh = hs.get(hs.len() / 2).copied().unwrap_or(20);
            if area.needs_box && block.and_then(|b| ocr::box_around(&crop, b, lh)).is_none() {
                continue;
            }
            let parts = if icons.is_empty() && area.centered_only { ocr::speaker_lines(&crop, &words) } else { Vec::new() };
            let segs = if parts.len() > 1 {
                let mut all: translate::Segments = Vec::new();
                for (i, (p, rel)) in parts.iter().enumerate() {
                    if i > 0 {
                        all.push(("\n".into(), None));
                    }
                    let grey = (*rel < 0.95).then(|| "dim".to_string());
                    let segs = offline_line(&mut tr, &cfg, &mem, p, &[], &phrases, &quiet)?;
                    all.extend(segs.into_iter().map(|(t, col)| (t, col.or_else(|| grey.clone()))));
                }
                all
            } else {
                let line = if icons.is_empty() { en.clone() } else { en_icons.clone() };
                offline_line(&mut tr, &cfg, &mem, &line, &icons, &phrases, &quiet)?
            };
            let game_box = match block {
                Some(b) if area.placement == "under_text" => ocr::box_around(&crop, b, lh).map(to_frame),
                _ => None,
            };
            shown.push(serde_json::json!({
                "id": area.id, "en": en, "segs": segs, "line_h": lh as f64 / h as f64,
                "text_box": block.map(to_frame), "game_box": game_box,
            }));
        }
        let name = format!("{:07.1}.jpg", t);
        let img = image::RgbaImage::from_raw(w, h, frame.clone()).ok_or_else(|| anyhow::anyhow!("frame"))?;
        image::DynamicImage::ImageRgba8(img).to_rgb8().save_with_format(std::path::Path::new(out_dir).join(&name), image::ImageFormat::Jpeg)?;
        writeln!(out, "{}", serde_json::json!({ "t": t, "file": name, "w": w, "h": h, "areas": shown }))?;
        out.flush()?;
        if next % 100 == 0 {
            eprintln!("translate-frames: {next}/{}", wanted.len());
        }
    }
    let _ = child.kill();
    eprintln!("translate-frames: {next} frames");
    Ok(())
}

/// `--read-lines <dir> [--area <id>]`: each saved frame's lines in a read area as the reading sees
/// them (an area whose lines stack up read as far above it as the app reads): each OCR line with its
/// middle and height (frame pixels), then what's kept as the area's text.
fn read_lines(dir: &str, area_id: &str) -> anyhow::Result<()> {
    let cfg = Config::load(&config_path());
    let area_cfg = cfg.areas.iter().find(|a| a.id == area_id).cloned().ok_or_else(|| anyhow::anyhow!("no area {area_id}"))?;
    let stacks = cfg.fx(area_id).stacks(area_id);
    let area = if stacks { config::stack_grown(&area_cfg) } else { area_cfg.clone() };
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let mut files: Vec<_> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png" || x == "jpg") && !p.to_string_lossy().ends_with("_overlay.png")).collect();
    files.sort();
    let mut known_box: Option<((u32, u32, u32, u32), String, u64)> = None;
    let mut anchored_at: Option<(u32, u32)> = None;
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let img = image::open(&path)?.to_rgba8();
        let (w, h) = img.dimensions();
        // (as the reading does: an area that stacks up in two parts, the second only when needed)
        let t = Instant::now();
        let (crop, mut words, _) = if stacks {
            engine::read_stacked(&ocr, img.as_raw(), w, h, &area_cfg, &area)
        } else {
            let c = Crop::from_frame(img.as_raw(), w, h, area.x, area.y, area.w, area.h);
            let r = c.as_ref().map(|c| ocr.recognize_checked(c)).transpose()?.unwrap_or_default();
            (c, r.0, r.1)
        };
        let ms = t.elapsed().as_millis();
        let Some(crop) = crop else { continue };
        if area.centered_only {
            words = ocr::centered_words(&words, area.x.clamp(0.0, 1.0) * w as f64, w as f64);
        }
        let y0 = (area.y.clamp(0.0, 1.0) * h as f64) as u32;
        let mut lines: std::collections::BTreeMap<u32, Vec<&ocr::Word>> = Default::default();
        for wd in &words {
            lines.entry(wd.line).or_default().push(wd);
        }
        println!("{name} ({ms} ms)");
        for (_, ws) in lines {
            let mid = ws.iter().map(|w| w.rect.1 + w.rect.3 / 2).sum::<u32>() / ws.len() as u32 + y0;
            let hh = ws.iter().map(|w| w.rect.3).max().unwrap_or(0);
            println!("   y {mid:4} h {hh:3}  {}", ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        }
        if stacks && !words.is_empty() {
            words = ocr::bottom_stack(&words, crop.h as f64);
        }
        // (as the reading does: the box where it was found last, for 15 s (the frames' times), and then
        // only for the same instruction or one of two lines or more)
        let at_ms: u64 = name.rsplit('_').next().and_then(|t| t.trim_end_matches(".png").trim_end_matches("ms").parse().ok()).unwrap_or(0);
        let anchor = config::box_anchor(&area).map(|[ax, ay, aw]| {
            let (cx0, cy0) = ((area.x.clamp(0.0, 1.0) * w as f64) as u32, (area.y.clamp(0.0, 1.0) * h as f64) as u32);
            (((ax * w as f64).round() as u32).saturating_sub(cx0), ((ay * h as f64).round() as u32).saturating_sub(cy0), (aw * w as f64) as u32)
        });
        if let (true, Some(anchor)) = (area.needs_box && !words.is_empty(), anchor) {
            match ocr::in_anchored_box(&words, anchor) {
                Some((b, kept)) => {
                    let first = kept.first().map(|w| (w.rect.0, w.rect.1)).unwrap_or_default();
                    let still = anchored_at.is_some_and(|(x, y): (u32, u32)| x.abs_diff(first.0) <= 3 && y.abs_diff(first.1) <= 3);
                    let e = ocr::in_game_box(&crop, &kept, None).map(|(e, _, _)| e).filter(|e| e.0.abs_diff(b.0) <= 12 && e.1.abs_diff(b.1) <= 12);
                    anchored_at = Some(first);
                    let right = kept.iter().map(|w| w.rect.0 + w.rect.2).max().unwrap_or(0);
                    let bottom = kept.iter().map(|w| w.rect.1 + w.rect.3).max().unwrap_or(0);
                    println!("   box {b:?} edges {e:?} text right {right} bottom {bottom}{}", if still { " still" } else { "" });
                    words = if still || e.is_some() { kept } else { Vec::new() };
                }
                None => {
                    anchored_at = None;
                    words.clear();
                }
            }
        } else if area.needs_box && !words.is_empty() {
            let known = known_box.as_ref().filter(|(_, _, t)| at_ms.saturating_sub(*t) < 15_000).map(|(b, _, _)| *b);
            match ocr::in_game_box(&crop, &words, known) {
                Some((_, kept, false))
                    if !ocr::similar(&ocr::clean(&kept), known_box.as_ref().map_or("", |k| k.1.as_str()))
                        && kept.iter().map(|w| w.line).collect::<std::collections::HashSet<_>>().len() < 2 =>
                {
                    words.clear()
                }
                Some((b, kept, seen)) => {
                    println!("   game box {b:?}{}", if seen { "" } else { " (where it was found last)" });
                    if seen {
                        known_box = Some((b, ocr::clean(&kept), at_ms));
                    }
                    words = kept;
                }
                None => words.clear(),
            }
        }
        let mut text = ocr::clean(&words);
        if area.needs_box && (ocr::mostly_capitals(&text) || (config::box_anchor(&area).is_some() && !ocr::reads_as_sentences(&text))) {
            text.clear();
        }
        println!("   => {text:?}");
    }
    Ok(())
}

/// `--read-chat <dir>`: each saved frame's message bubble at the bottom right (see the core's chat.rs):
/// its box, the name and the message, its picture and colours, and how long finding and reading took.
fn read_chat(dir: &str) -> anyhow::Result<()> {
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let mut files: Vec<_> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png" || x == "jpg") && !p.to_string_lossy().ends_with("_overlay.png")).collect();
    files.sort();
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let img = image::open(&path)?.to_rgba8();
        let (w, h) = img.dimensions();
        let t = Instant::now();
        let Some(rect) = vi_translator_core::chat::find_bubble(img.as_raw(), w, h) else {
            println!("{name}: no bubble ({} ms)", t.elapsed().as_millis());
            continue;
        };
        let found_ms = t.elapsed().as_millis();
        match vi_translator_core::chat::read_bubble(&ocr, img.as_raw(), w, h, rect) {
            Some(b) => println!(
                "{name}: bubble {rect:?} ({found_ms} + {} ms)\n   name {:?} message {:?}{}\n   avatar {:?} badge {:?} bg {:?} fg {:?} name fg {:?}\n   emoji {:?}",
                t.elapsed().as_millis() - found_ms,
                b.name,
                b.en,
                if b.cut() { " CUT" } else { "" },
                b.avatar,
                b.badge,
                b.bg,
                b.fg,
                b.name_fg,
                b.emoji
            ),
            None => println!("{name}: bubble {rect:?}, no text read ({} ms)", t.elapsed().as_millis()),
        }
    }
    Ok(())
}

/// `--read-phone <dir>`: each saved frame's phone screen (where it was found) and its text in pieces,
/// as the reading finds them.
fn read_phone(dir: &str) -> anyhow::Result<()> {
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let mut files: Vec<_> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png" || x == "jpg") && !p.to_string_lossy().ends_with("_overlay.png")).collect();
    files.sort();
    // (as the reading does: steady from one frame to the next, by the frames' times)
    let mut seen = Vec::new();
    let start = Instant::now();
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let at_ms: u64 = name.rsplit('_').next().and_then(|t| t.trim_end_matches(".png").trim_end_matches(".jpg").trim_end_matches("ms").parse().ok()).unwrap_or(0);
        let when = start + Duration::from_millis(at_ms);
        let img = image::open(&path)?.to_rgba8();
        let (w, h) = img.dimensions();
        let t = Instant::now();
        let screen = vi_translator_core::phone::find_screen(img.as_raw(), w, h)
            .or_else(|| vi_translator_core::phone::find_screen_unsure(img.as_raw(), w, h).filter(|_| vi_translator_core::phone::phone_buttons(&vi_translator_core::phone::read_buttons(&ocr, img.as_raw(), w, h))));
        let Some(screen) = screen else {
            println!("{name}: no phone ({} ms)", t.elapsed().as_millis());
            continue;
        };
        let pieces = vi_translator_core::phone::read_screen(&ocr, img.as_raw(), w, h, screen);
        let pieces = vi_translator_core::phone::steady(&mut seen, pieces, screen, when);
        println!("{name}: phone {screen:?} ({} ms)", t.elapsed().as_millis());
        let sbg = vi_translator_core::phone::screen_bg(img.as_raw(), w, h, screen, screen.1, screen.1 + screen.3);
        println!("   screen bg {sbg:?}");
        for (r, en) in vi_translator_core::phone::read_buttons(&ocr, img.as_raw(), w, h) {
            println!("   BUTTON {r:?} {en:?} icon {:?}", vi_translator_core::phone::button_icon(img.as_raw(), w, h, r));
        }
        for p in pieces {
            let l = &p.look;
            println!("   {}{:?} {:?}{} bg {:?} fg {:?}{}{}{}", if p.title { "TITLE " } else { "" }, p.rect, p.en, p.name.as_ref().map(|n| format!(" (name {n:?})")).unwrap_or_default(), l.bg, l.fg, if l.label { " LABEL" } else { "" }, if l.end { " END" } else { "" }, l.edge.map(|e| format!(" EDGE {e:?}")).unwrap_or_default() + &p.avatar.map(|a| format!(" AVATAR {a:?}")).unwrap_or_default() + &p.preview.map(|a| format!(" PREVIEW {a:?}")).unwrap_or_default() + &p.badge.map(|a| format!(" BADGE {a:?}")).unwrap_or_default() + &(if p.emoji.is_empty() { String::new() } else { format!(" EMOJI {:?}", p.emoji) }));
        }
    }
    Ok(())
}

fn test_image(path: &str, area_id: &str) -> anyhow::Result<()> {
    let cfg = Config::load(&config_path());
    let mut area = cfg.areas.iter().find(|a| a.id == area_id).cloned().ok_or_else(|| anyhow::anyhow!("no area {area_id}"))?;
    // `--region x,y,w,h` (fractions) overrides the saved area, so tests do not depend on your layout
    let args: Vec<String> = std::env::args().collect();
    if let Some(r) = args.iter().position(|a| a == "--region").and_then(|j| args.get(j + 1)) {
        let v: Vec<f64> = r.split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if let [x, y, w, h] = v[..] {
            (area.x, area.y, area.w, area.h) = (x, y, w, h);
        }
    }
    let img = image::open(path)?.to_rgba8();
    let (w, h) = img.dimensions();
    let crop = Crop::from_frame(img.as_raw(), w, h, area.x, area.y, area.w, area.h).ok_or_else(|| anyhow::anyhow!("empty crop"))?;
    Ocr::init_thread();
    let ocr = Ocr::new()?;
    let t = Instant::now();
    let mut words = ocr.recognize(&crop)?;
    if std::env::var_os("VI_TRANSLATOR_DEBUG").is_some() {
        eprintln!("[ocr] words: {:?}", words.iter().map(|w| (&w.text, w.rect)).collect::<Vec<_>>());
    }
    if area.centered_only {
        words = ocr::centered_words(&words, area.x.clamp(0.0, 1.0) * w as f64, w as f64);
    }
    let en = ocr::clean(&words);
    let phrases = ocr::colored_phrases(&crop, &words);
    println!("OCR ({} ms): {en:?}", t.elapsed().as_millis());
    let t2 = Instant::now();
    let (en_icons, icons, block) = ocr::text_with_icons(&crop, &words);
    println!("Text block (crop px): {block:?}");
    if let Some(b) = block {
        let mut hs: Vec<u32> = words.iter().map(|w| w.rect.3).collect();
        hs.sort_unstable();
        let lh = hs.get(hs.len() / 2).copied().unwrap_or(20);
        // the game's own box around it, in frame pixels (the crop starts at the area's top-left)
        let (cx0, cy0) = ((area.x.clamp(0.0, 1.0) * w as f64) as u32, (area.y.clamp(0.0, 1.0) * h as f64) as u32);
        println!("Game box (frame px): {:?}", ocr::box_around(&crop, b, lh).map(|(x, y, bw, bh)| (cx0 + x, cy0 + y, bw, bh)));
    }
    // with VI_TRANSLATOR_ICON_DIR set, write the cut-out icons there (to check how they look)
    if let Some(dir) = std::env::var_os("VI_TRANSLATOR_ICON_DIR") {
        use base64::Engine as _;
        for (n, url) in icons.iter().enumerate() {
            let (rel, png) = url.split_once('|').unwrap_or(("?", url.as_str()));
            println!("icon {}: {} x the text height", n + 1, rel);
            if let Some(b64) = png.strip_prefix("data:image/png;base64,") {
                let bytes = base64::engine::general_purpose::STANDARD.decode(b64)?;
                let stem = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().to_string();
                std::fs::write(std::path::Path::new(&dir).join(format!("{stem}_icon{}.png", n + 1)), bytes)?;
            }
        }
    }
    println!("With icons ({} ms, {} icon(s)): {en_icons:?}", t2.elapsed().as_millis(), icons.len());
    if !phrases.is_empty() {
        println!("Highlighted: {phrases:?}");
    }
    let mut tr = Translator::new(model_dir());
    // the memory as the app has it (the downloaded reviewed lines too); read only, nothing is saved
    let mut mem = memory::Memory::load(db_dir(), &cfg.target_lang);
    if let Some(entries) = sync::kept_pack_in(&data_dir(), &cfg.game(), &cfg.target_lang) {
        mem.set_shared(&cfg.target_lang, entries);
    }
    let line = |tr: &mut Translator, en: &str, icons: &[String]| offline_line(tr, &cfg, &mem, en, icons, &phrases, &|s| println!("{s}"));
    let t = Instant::now();
    // two speakers' lines (white and grey): each translated on its own, as the app does
    let parts = if icons.is_empty() && area.centered_only { ocr::speaker_lines(&crop, &words) } else { Vec::new() };
    let segs = if parts.len() > 1 {
        println!("Speakers: {parts:?}");
        let mut all: translate::Segments = Vec::new();
        for (i, (en, rel)) in parts.iter().enumerate() {
            if i > 0 {
                all.push(("\n".into(), None));
            }
            let grey = (*rel < 0.95).then(|| "dim".to_string());
            let segs = line(&mut tr, en, &[])?;
            all.extend(segs.into_iter().map(|(t, col)| (t, col.or_else(|| grey.clone()))));
        }
        all
    } else {
        line(&mut tr, &en_icons, &icons)?
    };
    println!("Segments: {}", serde_json::to_string(&segs).unwrap_or_default());
    let shown: String = segs
        .iter()
        .map(|(t, c)| match c {
            Some(c) if c.starts_with("icon:") => "🎮".to_string(),
            Some(_) => format!("[{t}]"),
            None => t.clone(),
        })
        .collect();
    println!("Translation ({} ms, {}): {shown}", t.elapsed().as_millis(), cfg.engine);
    Ok(())
}

// ------------------------------------------------------------------------------------- main

/// Where the app writes its log (panics and thread crashes). Useful for debugging a build
/// that dies silently, since release builds have no console.
fn log_path() -> std::path::PathBuf {
    data_dir().join("lingoplay.log")
}

/// A panic log is for diagnosis, not an archive: keep one current file up to 2 MB and one rotated
/// copy. Rotation failures never take the panic hook down.
const LOG_MAX_BYTES: u64 = 2 * 1024 * 1024;
static LOG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn append_log_bounded(path: &std::path::Path, line: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Keep diagnostic records bounded without ever slicing through a UTF-8 code point.
    const MAX_RECORD: usize = 64 * 1024;
    let line = if line.len() > MAX_RECORD {
        let mut end = MAX_RECORD;
        while end > 0 && !line.is_char_boundary(end) {
            end -= 1;
        }
        &line[..end]
    } else {
        line
    };
    let current = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if current > 0 && current.saturating_add(line.len() as u64) > LOG_MAX_BYTES {
        let old = path.with_extension("log.1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(path, &old);
    }
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| {
        use std::io::Write as _;
        f.write_all(line.as_bytes())
    });
}

/// Install a panic hook that appends a timestamp, the panicking thread and a backtrace to the
/// log file, so a crash in a background thread is no longer invisible. Also tees to stderr in
/// debug builds.
fn setup_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>");
        let backtrace = std::backtrace::Backtrace::force_capture();
        let line = format!(
            "[{}] PANIC in thread '{}': {}\n{}\n",
            chrono_like_now(),
            name,
            info,
            backtrace
        );
        // bounded and rotatable; a failure here must not recurse into another panic
        append_log_bounded(&log_path(), &line);
        default(info);
    }));
}

/// A tiny wall-clock timestamp without pulling in chrono.
fn chrono_like_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // days since epoch -> Y-M-D is overkill; ISO-ish seconds since epoch is enough to correlate
    format!("{}", secs)
}

fn main() {
    setup_panic_hook();
    move_old_folders();
    let args: Vec<String> = std::env::args().collect();
    // `--screen-copy "Window title" out.png`: copy that window's area of the screen (overlays included).
    if let Some(i) = args.iter().position(|a| a == "--screen-copy") {
        let (Some(title), Some(out)) = (args.get(i + 1), args.get(i + 2)) else { std::process::exit(2) };
        let hwnd = capture::find_window(title).unwrap_or(0);
        let r = capture::client_rect(hwnd).and_then(|(x, y, w, h)| capture::grab_screen_region(x, y, w, h).map(|px| (w, h, px)));
        match r {
            Some((w, h, px)) => {
                let f = capture::FrameData { w: w as u32, h: h as u32, rgba: px, seq: 0 };
                capture::save_png(&f, std::path::Path::new(out)).expect("save");
                println!("saved {w}x{h} screen copy to {out}");
            }
            None => eprintln!("screen copy failed"),
        }
        return;
    }
    // `--grab "Window title" out.png`: save one frame of a window (for building/testing profiles).
    // `--grab-device "fifine Video Capture" out.png` / `--list-devices`: test a capture card.
    if args.iter().any(|a| a == "--list-devices") {
        for d in device::list() {
            println!("{d}");
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--grab-device") {
        let (Some(name), Some(out)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: --grab-device \"Device name\" out.png");
            std::process::exit(2);
        };
        let t = std::time::Instant::now();
        match device::grab_once(name).and_then(|f| capture::save_png(&f, std::path::Path::new(out)).map(|_| f)) {
            Ok(f) => println!("saved {}x{} frame to {out} ({} ms)", f.w, f.h, t.elapsed().as_millis()),
            Err(e) => {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    // `--grab-obs "Video Capture Device" out.png`: one frame of an OBS source, using the app's saved
    // OBS port and password.
    // `--translate "line" ["line" ...]`: translate text with the configured engine (for testing).
    if let Some(i) = args.iter().position(|a| a == "--translate") {
        let cfg = Config::load(&config_path());
        let mut tr = translate::Translator::new(model_dir());
        for line in &args[i + 1..] {
            match tr.translate(&cfg, line, &[], &[], &|s| eprintln!("{s}")) {
                Ok(segs) => println!("{line}
  -> {}", segs.iter().map(|s| s.0.as_str()).collect::<String>()),
                Err(e) => println!("{line}
  !! {e:#}"),
            }
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--grab-obs") {
        let (Some(name), Some(out)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: --grab-obs \"OBS source name\" out.png");
            std::process::exit(2);
        };
        let cfg = Config::load(&config_path());
        let t = std::time::Instant::now();
        let r = obs::Obs::connect(cfg.obs_port, &cfg.obs_password).and_then(|mut o| {
            let list = o.inputs()?;
            println!("OBS sources: {}", list.iter().map(|(n, k)| format!("{n} ({k})")).collect::<Vec<_>>().join(", "));
            let t1 = std::time::Instant::now();
            let f = o.snapshot(name)?;
            let full_ms = t1.elapsed().as_millis();
            let t2 = std::time::Instant::now();
            let j = o.preview_jpeg(name)?;
            println!("full frame {}x{} in {full_ms} ms; preview JPEG {} KB in {} ms", f.w, f.h, j.len() / 1024, t2.elapsed().as_millis());
            capture::save_png(&f, std::path::Path::new(out))?;
            Ok(())
        });
        match r {
            Ok(()) => println!("saved to {out} ({} ms total)", t.elapsed().as_millis()),
            Err(e) => {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    #[cfg(not(target_os = "linux"))]
    if let Some(i) = args.iter().position(|a| a == "--test-sound") {
        card_sound::test(args.get(i + 1).map(String::as_str));
        return;
    }
    // `--find-picture "Window title"`: the part of that window showing the game (what moves), as fractions.
    if let Some(title) = args.iter().position(|a| a == "--find-picture").and_then(|i| args.get(i + 1)) {
        let mut frames = Vec::new();
        for i in 0..3 {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(600));
            }
            match capture::grab_once(title) {
                Ok(f) => frames.push(f),
                Err(e) => {
                    eprintln!("error: {e:#}");
                    std::process::exit(1);
                }
            }
        }
        let refs: Vec<&capture::FrameData> = frames.iter().map(|f| f.as_ref()).collect();
        let (w, h) = (frames[0].w, frames[0].h);
        match picture_find::moving_part(&refs).and_then(config::clean_crop) {
            Some(c) => println!("{w}x{h}: x {:.4} y {:.4} w {:.4} h {:.4} = {:?} px", c[0], c[1], c[2], c[3], capture::crop_px(w, h, c)),
            None => println!("{w}x{h}: nothing moved enough (or the whole window)"),
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--grab") {
        let (Some(title), Some(out)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: --grab \"Window title\" out.png");
            std::process::exit(2);
        };
        match capture::grab_once(title).and_then(|f| capture::save_png(&f, std::path::Path::new(out)).map(|_| f)) {
            Ok(f) => println!("saved {}x{} frame to {out}", f.w, f.h),
            Err(e) => {
                eprintln!("error: {e:#}");
                std::process::exit(1);
            }
        }
        return;
    }
    // `--test-recolor "<arabic>" "<highlighted english>"`: colour a remembered (uncoloured) line.
    if let Some(i) = args.iter().position(|a| a == "--test-recolor") {
        let (Some(ar), Some(phrase)) = (args.get(i + 1), args.get(i + 2)) else { return };
        let cfg = Config::load(&config_path());
        let mut tr = Translator::new(model_dir());
        let segs = tr.recolor(&cfg, vec![(ar.clone(), None)], &[(phrase.clone(), "#7ed957".into())], &|_| {});
        println!("{segs:?}");
        return;
    }
    // `--read-pages <folder> [--game <id>] [--script <file.js>] [--full]`: what a pages script reads
    // on every PNG in a folder (saved debug frames), page by page — to try a new page before it's
    // signed and sent to testers. Without --script: the game's script as the app would load it (its
    // own, or a signed download). A --script file needn't be signed (it's yours, on your PC).
    if let Some(dir) = args.iter().position(|a| a == "--read-pages").and_then(|i| args.get(i + 1)) {
        let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let full = args.iter().any(|a| a == "--full");
        let run = || -> anyhow::Result<()> {
            Ocr::init_thread();
            let ocr = Ocr::new()?;
            let game = opt("--game").unwrap_or_else(|| Config::load(&config_path()).game());
            // (the language in use, for a script's own words: `--lang xx` to try another)
            screens::use_words_for(&game, &opt("--lang").unwrap_or_else(|| Config::load(&config_path()).target_lang));
            let pages = match opt("--script") {
                Some(file) => {
                    let mut p = pagescript::Pages::load(&std::fs::read_to_string(&file)?)?;
                    p.origin = format!("{file}, version {}", pagescript::version_of(&std::fs::read_to_string(&file)?));
                    p
                }
                None => pagescript::Pages::for_game(&game, &data_dir()).ok_or_else(|| anyhow::anyhow!("no pages script for {game}: give one with --script"))?,
            };
            println!("script: {} · pages: {}", pages.origin, pages.list.iter().map(|i| i.id.as_str()).collect::<Vec<_>>().join(", "));
            for o in &pages.options {
                println!("switch: {} ({}), on by default: {}", o.id, o.name, o.on);
            }
            // (the frames only: not the "_overlay.png" copies saved next to them, with the translation drawn)
            let mut files: Vec<_> = std::fs::read_dir(dir)?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "png") && !p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_overlay.png")))
                .collect();
            files.sort();
            let (mut n, mut found, mut recognised) = (0, 0, 0);
            for path in files {
                let Ok(img) = image::open(&path) else { continue };
                let img = img.to_rgba8();
                let (w, h) = img.dimensions();
                let frame = capture::FrameData { w, h, rgba: img.into_raw(), seq: 1 };
                n += 1;
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let mut any = false;
                for info in &pages.list {
                    let t = Instant::now();
                    let present = pages.present(&info.id, &frame, &ocr);
                    if std::env::var_os("VI_TRANSLATOR_TIMING").is_some() {
                        eprintln!("[timing] {name} {} present {} µs", info.id, t.elapsed().as_micros());
                    }
                    let Some(k) = present else { continue };
                    let read = pages.read(&info.id, &frame, &ocr, &k);
                    let ms = t.elapsed().as_millis();
                    any = true;
                    found += 1;
                    match read {
                        None => println!("{name} {}: on screen, but read() found nothing ({ms} ms)", info.id),
                        Some(l) if full => println!("{name} {} ({ms} ms): {}", info.id, serde_json::to_string_pretty(&l).unwrap_or_default()),
                        Some(l) => {
                            let mut parts = Vec::new();
                            if l.title.w > 0.0 {
                                parts.push(format!("title at {:.3},{:.3}", l.title.x, l.title.y));
                            }
                            if !l.reason_en.is_empty() {
                                parts.push(format!("reason {:?}", l.reason_en));
                            }
                            if !l.buttons.is_empty() {
                                parts.push(format!("buttons {:?}", l.buttons.iter().map(|b| b.en.as_str()).collect::<Vec<_>>()));
                            }
                            if !l.labels.is_empty() {
                                parts.push(format!("labels {:?}", l.labels.iter().map(|b| b.en.as_str()).collect::<Vec<_>>()));
                            }
                            if let Some(p) = &l.player {
                                parts.push(format!("player {:?}", p.en));
                            }
                            if !l.menu.is_empty() {
                                let shown: Vec<String> = l.menu.iter().take(12).map(|m| if m.private { "(private)".to_string() } else { m.en.clone() }).collect();
                                parts.push(format!("{} text box(es) {:?}{}", l.menu.len(), shown, if l.menu.len() > 12 { " …" } else { "" }));
                            }
                            println!("{name} {} ({ms} ms): {}", info.id, if parts.is_empty() { "an empty page".to_string() } else { parts.join(" · ") });
                        }
                    }
                }
                if pages.recognize(&frame, &ocr) {
                    recognised += 1;
                }
                if !any {
                    println!("{name}: no page");
                }
            }
            println!("{n} frames, {found} pages on screen, the game recognised on {recognised}");
            Ok(())
        };
        if let Err(e) = run() {
            eprintln!("read-pages: {e:#}");
        }
        return;
    }
    // `--read-video <file> [--fps N] [--from S] [--to S]`: every enabled area of every frame read the
    // way the app reads them (nothing translated), as JSON lines on stdout — to collect a game's lines.
    if let Some(file) = args.iter().position(|a| a == "--read-video").and_then(|i| args.get(i + 1)) {
        let num = |name: &str, def: f64| args.iter().position(|a| a == name).and_then(|j| args.get(j + 1)).and_then(|v| v.parse().ok()).unwrap_or(def);
        if let Err(e) = read_video(file, num("--fps", 2.0), num("--from", 0.0), num("--to", 0.0)) {
            eprintln!("read-video: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--translate-frames") {
        let (Some(video), Some(times), Some(out)) = (args.get(i + 1), args.get(i + 2), args.get(i + 3)) else {
            eprintln!("usage: --translate-frames <video> <times file> <out dir>");
            std::process::exit(2);
        };
        if let Err(e) = translate_frames(video, times, out) {
            eprintln!("translate-frames: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    // --test-snapshot <frame.png> [--service <id>]: a snapshot of a saved frame, its blocks printed
    // --phone-crops <frame.png> <out dir> (dev builds): Grand Theft Auto VI's phone read in a saved frame, as the engine
    // reads it: each piece printed, its crops (picture, mark, emoji) saved, and the frame with them drawn on
    #[cfg(debug_assertions)]
    if let Some(i) = args.iter().position(|a| a == "--phone-crops") {
        let (Some(file), Some(out)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: --phone-crops <frame.png> <out dir>");
            std::process::exit(2);
        };
        if let Err(e) = phone_crops(file, out) {
            eprintln!("read-phone: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(file) = args.iter().position(|a| a == "--test-snapshot").and_then(|i| args.get(i + 1)) {
        let run = || -> anyhow::Result<()> {
            let img = image::open(file)?.to_rgba8();
            let (w, h) = img.dimensions();
            let frame = capture::FrameData { w, h, rgba: img.into_raw(), seq: 0 };
            let mut c = Config::load(&config_path());
            if let Some(s) = args.iter().position(|a| a == "--service").and_then(|j| args.get(j + 1)) {
                c.snap_service = s.clone();
            }
            let mut mem = memory::Memory::load(db_dir(), &c.target_lang);
            if let Some(entries) = sync::kept_pack_in(&data_dir(), &c.game(), &c.target_lang) {
                mem.set_shared(&c.target_lang, entries);
            }
            let lang = c.target_lang.clone();
            let lookup = |en: &str| mem.get(en, &[], &[]).filter(|(_, src)| src == "reviewed").map(|(segs, _)| translate::polite(&lang, segs));
            let mut tr = Translator::new(model_dir());
            let ocr = || {
                Ocr::init_thread();
                Ocr::new()
            };
            let snap = snapshot::make(&frame, &[], snapshot::Tools { cfg: &c, tr: &mut tr, memory: &lookup, ocr: &ocr }, "test".into())?;
            println!("{} block(s), {} ms, service {}", snap.blocks.len(), snap.ms, snap.service);
            for b in &snap.blocks {
                let t: String = b.segs.iter().map(|s| s.0.as_str()).collect();
                println!("[{:.3} {:.3} {:.3} {:.3}] {} line(s) {} fg {} bg {} | {} -> {}", b.rect[0], b.rect[1], b.rect[2], b.rect[3], b.lines, b.align, b.fg, b.bg, b.en, t);
            }
            if let Some(out) = args.iter().position(|a| a == "--json").and_then(|j| args.get(j + 1)) {
                std::fs::write(out, serde_json::to_string(&snap)?)?;
            }
            Ok(())
        };
        if let Err(e) = run() {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(dir) = args.iter().position(|a| a == "--read-chat").and_then(|i| args.get(i + 1)) {
        if let Err(e) = read_chat(dir) {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(dir) = args.iter().position(|a| a == "--read-phone").and_then(|i| args.get(i + 1)) {
        if let Err(e) = read_phone(dir) {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(dir) = args.iter().position(|a| a == "--read-lines").and_then(|i| args.get(i + 1)) {
        let area = args.iter().position(|a| a == "--area").and_then(|j| args.get(j + 1)).map(String::as_str).unwrap_or("subtitles");
        if let Err(e) = read_lines(dir, area) {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--test-image") {
        let area = args.iter().position(|a| a == "--area").and_then(|j| args.get(j + 1)).map(String::as_str).unwrap_or("subtitles");
        let Some(image) = args.get(i + 1) else {
            eprintln!("usage: --test-image <picture.png> [--area <id>]");
            std::process::exit(2);
        };
        if let Err(e) = test_image(image, area) {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        return;
    }

    recover_packs();
    let (mut loaded, vault_state) = load_desktop_config(&config_path());
    restore_package_profiles(&mut loaded);
    let credential_vault_blocked = Arc::new(AtomicBool::new(vault_state == CredentialVaultState::Unavailable));
    loaded.debug_save_frames = false; // recording always starts off
    let mut save_now = std::mem::take(&mut loaded.defaults_moved); // (a setting moved to a new default)
    if loaded.install_id.is_empty() && vault_state != CredentialVaultState::Unavailable {
        // a random id for this install (no account): lets the server count distinct players
        loaded.install_id = uuid::Uuid::new_v4().to_string();
        save_now = true;
    }
    #[cfg(windows)]
    if vault_state == CredentialVaultState::Missing
        && credential_values(&loaded).values().any(|value| !value.is_empty())
    {
        save_now = true;
    }
    if save_now {
        loaded.revision = config::next_revision();
        let startup_cfg = Arc::new(Mutex::new(loaded.clone()));
        if let Err(e) = persist_config(&startup_cfg, &config_path()) {
            eprintln!("[config] startup settings not saved: {e}");
            credential_vault_blocked.store(true, Ordering::Release);
        }
    }
    let cfg = Arc::new(Mutex::new(loaded));
    let saver = Arc::new(debug_frames::SaverState::default());
    let memory = Arc::new(Mutex::new(memory::Memory::load(db_dir(), &cfg.lock().unwrap().target_lang)));
    let shared = Arc::new(Shared::default());
    // the TVs connected to show the overlays, and their keys (their own file, not the settings)
    shared.tvs.load(data_dir().join("tvs.json"));
    let update: Arc<Mutex<Option<updater::Update>>> = Arc::new(Mutex::new(None));

    tauri::Builder::default()
        .plugin(hotkey::plugin())
        .manage(AppState {
            cfg: cfg.clone(),
            shared: shared.clone(),
            saver: saver.clone(),
            memory: memory.clone(),
            update: update.clone(),
            credential_vault_blocked: credential_vault_blocked.clone(),
        })
        .invoke_handler(tauri::generate_handler![app_version, game_assets, game_catalog, roadmap_games, game_artwork, save_game_cover, pack_catalog, download_game_pack, cancel_game_pack_download, remove_game_pack, load_game_packs, dev_build, dev_report, has_offline, test_translate, ai_build_profile, memory_line, memory_probe, get_phone, update_status, install_update, check_update, install_previous, open_project_link, lan_info, open_lan_page, open_camera_settings, find_tvs, connect_tv, list_tvs, remove_tv, list_langs, list_sources, window_still, find_picture, vcam_status, sound_inputs, sound_status, set_snap_hotkey, back_to_game, get_config, get_public_config, save_config, page_options, list_windows, list_screens, list_fonts, get_screen, frame_saver_status, open_frames_folder, save_preview, open_previews_folder, take_snapshot, save_snapshot_render, open_snapshots_folder, perf_status, memory_status, memory_clear, open_xbox, ps5_status, ps5_sign_in, ps5_browser_sign_in, ps5_login_url, ps5_sign_in_address, ps5_set_account, ps5_wake, ps5_set_sound, ps5_set_resolution, ps5_sign_out, ps5_find, ps5_link, ps5_forget, ps5_login_pin, project_health::project_health])
        .setup(move |app| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title(&format!("LingoPlay AI {}", env!("CARGO_PKG_VERSION")));
            }
            {
                // the snapshot's keyboard shortcut, if one is set
                let keys = cfg.lock().unwrap().snap_hotkey.clone();
                if let Err(e) = hotkey::set(app.handle(), &keys) {
                    eprintln!("[hotkey] \"{keys}\": {e}");
                }
            }
            ps5::init(app.handle().clone(), &data_dir());
            // Xbox in the app as the source (or `--xbox`): its player opens with the app
            if xbox::available() && (cfg.lock().unwrap().window_title == xbox::TITLE || args.iter().any(|a| a == "--xbox")) {
                if let Err(e) = xbox::open(app.handle(), &data_dir()) {
                    eprintln!("[xbox] {e}");
                }
            }
            let handle = app.handle().clone();
            let sink: Arc<dyn vi_translator_core::Sink> = Arc::new(TauriSink { app: handle.clone(), cfg: cfg.clone() });
            {
                // the Arabic-only page for an OBS Browser Source
                let (h, c, s) = (handle.clone(), cfg.clone(), shared.clone());
                std::thread::spawn(move || obs_page::run(h, c, s));
            }
            {
                let (h, c, s, m, k) = (app.handle().clone(), cfg.clone(), shared.clone(), memory.clone(), sink.clone());
                std::thread::spawn(move || lan::run(h, c, s, m, k));
            }
            {
                let (h, c, u) = (app.handle().clone(), cfg.clone(), update.clone());
                std::thread::spawn(move || updater::run(h, c, u));
            }

            {
                let (s, c) = (shared.clone(), cfg.clone());
                std::thread::spawn(move || capture::run_manager(s, c));
            }
            // (dev builds only, and only after explicit opt-in: the debug server
            // exposes evaluation and controller helpers)
            #[cfg(debug_assertions)]
            {
                if dev_debug_enabled() {
                    let (h, s) = (app.handle().clone(), shared.clone());
                    let out = pictures_dir().map(|p| p.join(FOLDER).join("dev-shots")).unwrap_or_else(|| data_dir().join("dev-shots"));
                    std::thread::spawn(move || dev_debug::run(h, s, data_dir(), out));
                } else {
                    eprintln!("[dev-debug] disabled; set LINGOPLAY_ENABLE_DEV_DEBUG=1 for explicit local testing");
                }
            }
            {
                // the capture card's sound on the speakers (with a card as the source)
                let (s, c) = (shared.clone(), cfg.clone());
                std::thread::spawn(move || card_sound::run(c, s));
            }
            {
                // the game with its translations as a webcam (off unless turned on)
                let (s, c) = (shared.clone(), cfg.clone());
                std::thread::spawn(move || vcam::run(c, s));
            }
            {
                let (h, c, s) = (handle.clone(), cfg.clone(), shared.clone());
                std::thread::spawn(move || preview_loop(h, c, s));
            }
            {
                // the reading (and, in the core, its translator and presenter threads)
                let ctx = engine::Context { cfg: cfg.clone(), live: shared.live.clone(), memory: memory.clone(), sink: sink.clone(), paths: paths() };
                let (h, s) = (handle.clone(), shared.clone());
                std::thread::spawn(move || ocr_loop(h, ctx, s));
            }
            {
                let (h, c, s) = (handle.clone(), cfg.clone(), shared.clone());
                std::thread::spawn(move || overlay::position_loop(h, c, s));
            }
            {
                let (h, c, s, sv) = (handle.clone(), cfg.clone(), shared.clone(), saver.clone());
                std::thread::spawn(move || debug_frames::run(h, c, s, sv, frames_dir()));
            }
            {
                let (k, c, m) = (sink.clone(), cfg.clone(), memory.clone());
                std::thread::spawn(move || sync::run(k, c, m, paths()));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window quits the app (overlays included).
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running LingoPlay AI");

}

#[cfg(test)]
mod preview_quality_tests {
    use super::*;

    #[test]
    fn preview_jpeg_is_high_quality() {
        assert!(PREVIEW_JPEG_QUALITY >= 90, "a scaled 1080p preview needs q90+");
    }

    #[test]
    fn the_preview_signature_matches_content_not_identity() {
        let a = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let b = a.clone();
        assert_eq!(preview_sig(&a), preview_sig(&b));
        let mut c = a.clone();
        c[3] = 99;
        assert_ne!(preview_sig(&a), preview_sig(&c));
        assert_eq!(preview_sig(&[]), 0);
    }

    #[test]
    fn exact_preview_signature_detects_a_localized_change() {
        let mut a = vec![0u8; 16 * 1024];
        let b = a.clone();
        a[12_345] = 255;
        assert_eq!(preview_sig(&a), preview_sig(&b), "sampled signatures may collide by design");
        assert_ne!(preview_sig_exact(&a), preview_sig_exact(&b));
    }

    #[test]
    fn the_panic_log_rotates_at_the_limit() {
        let dir = std::env::temp_dir().join(format!("lingoplay-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lingoplay.log");
        std::fs::write(&path, vec![b'x'; (LOG_MAX_BYTES + 1) as usize]).unwrap();
        append_log_bounded(&path, "new panic\n");
        assert!(path.with_extension("log.1").is_file(), "the old log is rotated");
        assert!(std::fs::metadata(&path).unwrap().len() < LOG_MAX_BYTES);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new panic\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn panic_log_truncation_keeps_persian_utf8_valid() {
        let dir = std::env::temp_dir().join(format!("lingoplay-log-unicode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lingoplay.log");
        let text = "خطای فارسی / mixed 日本語 ".repeat(20_000);
        append_log_bounded(&path, &text);
        let bytes = std::fs::read(&path).unwrap();
        assert!(std::str::from_utf8(&bytes).is_ok(), "log must remain valid UTF-8");
        assert!(bytes.len() <= 64 * 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }
}


#[cfg(test)]
mod game_assets_tests {
    use super::*;

    #[test]
    fn a_games_cover_is_read_as_a_data_url() {
        let dir = std::env::temp_dir().join(format!("lp-cover-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cover.png"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lingoplay-translations/games/Grand Theft Auto VI/cover.png")),
        )
        .unwrap();
        let url = cover_of(&dir, &serde_json::json!({ "cover": "cover.png" })).expect("the named picture");
        assert!(url.starts_with("data:image/png;base64,"), "{url}");
        // a name meta.json gives that isn't there falls back to the usual ones
        std::fs::write(
            dir.join("cover.jpg"),
            b"\xff\xd8\xff\xc0\0\x0b\x08\0\x01\0\x01\x01\x01\x11\0\xff\xd9",
        )
        .unwrap();
        let url = cover_of(&dir, &serde_json::json!({ "cover": "missing.png" })).expect("a usual picture");
        assert!(url.starts_with("data:image/jpeg;base64,"), "{url}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn game_ids_cannot_point_outside_their_folder() {
        assert_eq!(game_id(" GTA6 ").unwrap(), "gta6");
        for bad in ["", " ", "../x", "a/b", "a\\b", "..", "x".repeat(65).as_str()] {
            assert!(game_id(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("lingoplay-migrate-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        (base.join("old"), base.join("new"))
    }

    fn write(path: &std::path::Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_first_migration_copies_everything_and_keeps_the_old_folder() {
        let (old, new) = dirs("first");
        write(&old.join("config.json"), "settings");
        write(&old.join("models").join("model.onnx"), "model");
        write(&old.join("unknown.bin"), "kept");
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert_eq!(std::fs::read_to_string(new.join("config.json")).unwrap(), "settings");
        assert_eq!(std::fs::read_to_string(new.join("models").join("model.onnx")).unwrap(), "model");
        assert_eq!(std::fs::read_to_string(new.join("unknown.bin")).unwrap(), "kept");
        assert!(new.join(MIGRATION_MARK).is_file());
        assert!(old.join("config.json").is_file(), "the old folder is never deleted");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_finished_migration_is_not_done_again() {
        let (old, new) = dirs("repeat");
        write(&old.join("a.txt"), "one");
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        write(&old.join("later.txt"), "two");
        // the source changed after it was migrated: the finished destination is left alone
        assert_eq!(migrate_dir(&old, &new), Migrate::SkippedExisting);
        assert!(!new.join("later.txt").exists(), "the finished destination isn't changed");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn an_interrupted_copy_is_copied_again() {
        let (old, new) = dirs("interrupted");
        write(&old.join("a.txt"), "one");
        write(&old.join("b.txt"), "two");
        // a run that stopped halfway: a partial temporary folder, no marker
        write(&migration_tmp(&new).join("a.txt"), "one");
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert_eq!(std::fs::read_to_string(new.join("b.txt")).unwrap(), "two");
        assert!(!migration_tmp(&new).exists());
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_finished_temporary_copy_is_put_in_place() {
        let (old, new) = dirs("finish");
        write(&old.join("a.txt"), "one");
        let tmp = migration_tmp(&new);
        write(&tmp.join("a.txt"), "one");
        std::fs::write(tmp.join(MIGRATION_MARK), old.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert_eq!(std::fs::read_to_string(new.join("a.txt")).unwrap(), "one");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn an_existing_destination_is_never_overwritten() {
        let (old, new) = dirs("existing");
        write(&old.join("a.txt"), "old data");
        write(&new.join("a.txt"), "the player's");
        assert_eq!(migrate_dir(&old, &new), Migrate::SkippedExisting);
        assert_eq!(std::fs::read_to_string(new.join("a.txt")).unwrap(), "the player's");
        assert_eq!(std::fs::read_to_string(old.join("a.txt")).unwrap(), "old data");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_half_destination_from_an_old_build_is_left_alone() {
        let (old, new) = dirs("half");
        write(&old.join("a.txt"), "one");
        write(&new.join("half.txt"), "from an old interrupted build");
        assert_eq!(migrate_dir(&old, &new), Migrate::SkippedExisting);
        assert!(new.join("half.txt").is_file());
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn an_empty_destination_is_used() {
        let (old, new) = dirs("empty");
        write(&old.join("a.txt"), "one");
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert!(new.join("a.txt").is_file());
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn only_the_main_window_may_change_things() {
        assert!(window_allowed("main"));
        for other in ["ov-subtitles", "ov-screen", "ov-phone", "xbox", "psn"] {
            assert!(!window_allowed(other), "{other} must not be allowed");
        }
    }

    #[test]
    fn no_old_folder_is_nothing_to_do() {
        let (old, new) = dirs("none");
        assert_eq!(migrate_dir(&old, &new), Migrate::NoSource);
        assert!(!new.exists());
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_same_size_corrupt_copy_is_not_finished() {
        let (old, new) = dirs("same-size");
        write(&old.join("config.json"), "settings");
        // a temporary copy with the same name and length but different bytes, and a marker
        let tmp = migration_tmp(&new);
        write(&tmp.join("config.json"), "SETTINGS");
        std::fs::write(tmp.join(MIGRATION_MARK), old.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert_eq!(std::fs::read_to_string(new.join("config.json")).unwrap(), "settings");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_finished_copy_with_a_changed_source_is_not_finished() {
        let (old, new) = dirs("changed-source");
        write(&old.join("a.txt"), "one");
        let tmp = migration_tmp(&new);
        write(&tmp.join("a.txt"), "one");
        std::fs::write(tmp.join(MIGRATION_MARK), old.to_string_lossy().as_bytes()).unwrap();
        write(&old.join("b.txt"), "two");
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert_eq!(std::fs::read_to_string(new.join("b.txt")).unwrap(), "two");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_finished_migration_keeps_an_empty_folder() {
        let (old, new) = dirs("empty-dir");
        write(&old.join("a.txt"), "one");
        std::fs::create_dir_all(old.join("empty")).unwrap();
        assert_eq!(migrate_dir(&old, &new), Migrate::Copied);
        assert!(new.join("empty").is_dir());
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }

    #[test]
    fn a_symbolic_link_is_not_followed() {
        let (old, new) = dirs("symlink");
        write(&old.join("a.txt"), "one");
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(old.join("a.txt"), old.join("link.txt")).is_ok();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(old.join("a.txt"), old.join("link.txt")).is_ok();
        if !made {
            // creating a link needs a privilege (Windows developer mode) or a supported platform
            let _ = std::fs::remove_dir_all(old.parent().unwrap());
            return;
        }
        assert!(matches!(migrate_dir(&old, &new), Migrate::Failed(_)));
        assert!(old.join("a.txt").is_file(), "the source is untouched");
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }
}

#[cfg(test)]
mod pack_install_tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lingoplay-pack-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // the target lives in a game folder, as the real data dir does
        std::fs::create_dir_all(d.join("gta6")).unwrap();
        d
    }

    fn pack(game: &str, lang: &str, rows: &[(&str, &str)]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "format": "lingoplay-games-v1",
            "game": game,
            "lang": lang,
            "count": rows.len(),
            "names": { "Stranger": "غریبه" },
            "rows": rows,
        }))
        .unwrap()
    }

    #[test]
    fn uninstall_pack_cleans_both_layouts_without_removing_other_data() {
        let d = dir("uninstall");
        let game = d.join("games/Grand Theft Auto VI");
        std::fs::create_dir_all(game.join("translations")).unwrap();
        let body = pack("gta6", "fa", &[("One.", "یک.")]);
        for folder in [&game, &game.join("translations")] {
            let file = folder.join("fa.json");
            for path in [file.clone(), pack_old(&file), pack_meta(&file), pack_meta_old(&file)] {
                std::fs::write(path, &body).unwrap();
            }
        }
        for name in ["game.json", "cover.png", "en.json"] {
            std::fs::write(game.join(name), b"keep").unwrap();
        }
        let files = removal_files(&d, "games", "gta6", "fa", None).unwrap();
        assert_eq!(files.len(), 8);
        for path in files { std::fs::remove_file(path).unwrap(); }
        assert_eq!(std::fs::read_dir(&game).unwrap().count(), 4);
        assert_eq!(std::fs::read_dir(game.join("translations")).unwrap().count(), 0);
        assert!(removal_files(&d, "games", "gta6", "game", None).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn uninstall_requires_exact_shipped_bytes_and_rejects_redirects() {
        let d = dir("uninstall-shipped");
        let game = d.join("resources/games/Grand Theft Auto VI");
        std::fs::create_dir_all(&game).unwrap();
        let body = pack("gta6", "fa", &[("One.", "یک.")]);
        let file = game.join("fa.json");
        std::fs::write(&file, &body).unwrap();
        let check = |hash: &str| removal_files(&d, "resources/games", "gta6", "fa", Some(hash));
        assert!(check("wrong").is_err());
        assert_eq!(check(&sha256_hex(&body)).unwrap(), vec![file.clone()]);
        #[cfg(unix)]
        {
            std::fs::rename(&file, d.join("original")).unwrap();
            std::os::unix::fs::symlink(d.join("original"), &file).unwrap();
            assert!(check(&sha256_hex(&body)).is_err());
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_downloaded_pack_replaces_the_one_in_place() {
        let d = dir("replace");
        let target = d.join("gta6").join("fa.json");
        let first = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, &first).unwrap();
        let second = pack("gta6", "fa", &[("Two.", "دو."), ("Three.", "سه.")]);
        let (lang, entries) = install_pack_file(&target, "gta6", "fa", &second, "2.0.0").unwrap();
        assert_eq!(lang, "fa");
        assert_eq!(entries.len(), 2 + 1, "the two rows and the speaker name");
        assert_eq!(std::fs::read(&target).unwrap(), second);
        assert!(!pack_old(&target).exists());
        let left: Vec<_> = std::fs::read_dir(target.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["fa.json".to_string(), "fa.meta.json".to_string()], "only the pack and its version note are left");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bad_pack_never_touches_the_one_in_place() {
        let d = dir("bad");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, &good).unwrap();
        for (what, body) in [
            ("invalid JSON", b"{ half".to_vec()),
            ("wrong game", pack("other", "fa", &[("One.", "یک.")])),
            ("wrong language", pack("gta6", "ar", &[("One.", "یک.")])),
            ("no rows", pack("gta6", "fa", &[])),
            ("wrong count", serde_json::to_vec(&serde_json::json!({ "format": "lingoplay-games-v1", "game": "gta6", "lang": "fa", "count": 9, "rows": [["One.", "یک."]] })).unwrap()),
            ("wrong format", serde_json::to_vec(&serde_json::json!({ "format": "other-v1", "game": "gta6", "lang": "fa", "rows": [["One.", "یک."]] })).unwrap()),
        ] {
            assert!(install_pack_file(&target, "gta6", "fa", &body, "2.0.0").is_err(), "{what} was accepted");
            assert_eq!(std::fs::read(&target).unwrap(), good, "{what} changed the pack");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failed_replacement_keeps_the_old_pack() {
        let d = dir("failed");
        // the target is a folder: the rename can't replace it
        let target = d.join("gta6").join("fa.json");
        std::fs::create_dir_all(target.join("inside")).unwrap();
        std::fs::write(target.join("inside").join("old.txt"), b"old").unwrap();
        let body = pack("gta6", "fa", &[("One.", "یک.")]);
        assert!(install_pack_file(&target, "gta6", "fa", &body, "2.0.0").is_err());
        assert_eq!(std::fs::read_to_string(target.join("inside").join("old.txt")).unwrap(), "old");
        let left: Vec<_> = std::fs::read_dir(target.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["fa.json".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_interrupted_replacement_is_recovered_at_the_next_start() {
        let d = dir("recover");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(pack_old(&target), &good).unwrap();
        assert!(!target.exists());
        recover_pack(&target);
        assert_eq!(std::fs::read(&target).unwrap(), good);
        assert!(!pack_old(&target).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn interrupted_replacement_restores_metadata_with_the_previous_pack() {
        let d = dir("recover-meta");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(pack_old(&target), &good).unwrap();
        std::fs::write(&target.with_extension("meta.json"), serde_json::json!({
            "version": "9.0.0", "sha256": sha256_hex(b"new")
        }).to_string()).unwrap();
        std::fs::write(pack_meta_old(&target), serde_json::json!({
            "version": "1.0.0", "sha256": sha256_hex(&good)
        }).to_string()).unwrap();
        recover_pack(&target);
        assert_eq!(pack_version(&target).as_deref(), Some("1.0.0"));
        assert!(!pack_meta_old(&target).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn concurrent_installs_leave_one_complete_pack() {
        let d = dir("concurrent");
        let target = d.join("gta6").join("fa.json");
        let a = pack("gta6", "fa", &[("One.", "یک.")]);
        let b = pack("gta6", "fa", &[("Two.", "دو."), ("Three.", "سه.")]);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            for body in [&a, &b] {
                let (target, barrier) = (target.clone(), &barrier);
                s.spawn(move || {
                    barrier.wait();
                    install_pack_file(&target, "gta6", "fa", body, "1.0.0").unwrap();
                });
            }
        });
        let now = std::fs::read(&target).unwrap();
        assert!(now == a || now == b, "the pack is one of the two, whole");
        memory::load_game_pack(&target).expect("and it reads as a pack");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_metadata_write_failure_aborts_before_the_package_changes() {
        let d = dir("meta-fail");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, &good).unwrap();
        // a folder where the version note goes: write_atomic can't replace it
        std::fs::create_dir_all(pack_meta(&target).join("inside")).unwrap();
        let new = pack("gta6", "fa", &[("Two.", "دو.")]);
        assert!(install_pack_file(&target, "gta6", "fa", &new, "2.0.0").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), good, "the old package is untouched");
        let _ = std::fs::remove_dir_all(pack_meta(&target));
        install_pack_file(&target, "gta6", "fa", &new, "2.0.0").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), new);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stale_version_metadata_is_not_trusted() {
        let d = dir("stale-meta");
        let target = d.join("gta6").join("fa.json");
        let pack = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, &pack).unwrap();
        // a note that names another file: its version must not block a valid replacement
        std::fs::write(pack_meta(&target), serde_json::json!({ "version": "9.0.0", "sha256": "0".repeat(64) }).to_string()).unwrap();
        assert_eq!(pack_version(&target), None);
        install_pack_file(&target, "gta6", "fa", &pack, "1.0.0").unwrap();
        assert_eq!(pack_version(&target).as_deref(), Some("1.0.0"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_older_download_never_replaces_a_newer_pack() {
        let d = dir("version");
        let target = d.join("gta6").join("fa.json");
        let new = pack("gta6", "fa", &[("New.", "جدید.")]);
        install_pack_file(&target, "gta6", "fa", &new, "2.0.0").unwrap();
        let old = pack("gta6", "fa", &[("Old.", "قدیمی.")]);
        assert!(install_pack_file(&target, "gta6", "fa", &old, "1.0.0").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), new);
        assert_eq!(pack_version(&target).as_deref(), Some("2.0.0"));
        // a same-version repair is allowed
        install_pack_file(&target, "gta6", "fa", &old, "2.0.0").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), old);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_good_pack_wins_over_an_invalid_backup() {
        let d = dir("good-target");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, &good).unwrap();
        std::fs::write(pack_old(&target), b"{ corrupt").unwrap();
        recover_pack(&target);
        assert_eq!(std::fs::read(&target).unwrap(), good);
        assert!(!pack_old(&target).exists(), "the invalid backup is removed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_valid_backup_restores_a_corrupt_pack() {
        let d = dir("restore");
        let target = d.join("gta6").join("fa.json");
        let good = pack("gta6", "fa", &[("One.", "یک.")]);
        std::fs::write(&target, b"{ corrupt").unwrap();
        std::fs::write(pack_old(&target), &good).unwrap();
        recover_pack(&target);
        assert_eq!(std::fs::read(&target).unwrap(), good);
        assert!(!pack_old(&target).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_invalid_packs_are_both_kept() {
        let d = dir("both-bad");
        let target = d.join("gta6").join("fa.json");
        std::fs::write(&target, b"{ corrupt").unwrap();
        std::fs::write(pack_old(&target), b"{ also").unwrap();
        recover_pack(&target);
        assert!(target.is_file());
        assert!(pack_old(&target).is_file(), "the only possible data isn't deleted");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn two_games_may_share_a_language() {
        let d = dir("two-games");
        let a = d.join("gta6").join("fa.json");
        let b = d.join("another").join("fa.json");
        let pa = pack("gta6", "fa", &[("A.", "الف.")]);
        let pb = pack("another", "fa", &[("B.", "ب.")]);
        install_pack_file(&a, "gta6", "fa", &pa, "1.0.0").unwrap();
        install_pack_file(&b, "another", "fa", &pb, "1.0.0").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), pa);
        assert_eq!(std::fs::read(&b).unwrap(), pb);
        assert!(pack_is_active("gta6", "gta6"));
        assert!(!pack_is_active("gta6", "another"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn local_distribution_lifecycle_keeps_versions_offline_and_isolated() {
        let d = dir("lifecycle");
        let a = d.join("gta6").join("fa.json");
        let bdir = d.join("another");
        std::fs::create_dir_all(&bdir).unwrap();
        let b = bdir.join("fa.json");
        let a_v1 = pack("gta6", "fa", &[("Same.", "الف۱")]);
        let a_v2 = pack("gta6", "fa", &[("Same.", "الف۲")]);
        let b_v1 = pack("another", "fa", &[("Same.", "ب")]);
        install_pack_file(&a, "gta6", "fa", &a_v1, "1.0.0").unwrap();
        install_pack_file(&b, "another", "fa", &b_v1, "1.0.0").unwrap();
        let mut memory = memory::Memory::load(d.join("memory"), "fa");
        memory.activate_game("gta6");
        let (_, entries_a) = memory::load_game_pack(&a).unwrap();
        memory.set_builtin_for_game("gta6", "fa", Arc::new(entries_a));
        assert_eq!(memory.get("Same.", &[], &[]).unwrap().0.iter().map(|x| x.0.as_str()).collect::<String>(), "الف۱");
        memory.activate_game("another");
        let (_, entries_b) = memory::load_game_pack(&b).unwrap();
        memory.set_builtin_for_game("another", "fa", Arc::new(entries_b));
        assert_eq!(memory.get("Same.", &[], &[]).unwrap().0.iter().map(|x| x.0.as_str()).collect::<String>(), "ب");
        install_pack_file(&a, "gta6", "fa", &a_v2, "2.0.0").unwrap();
        memory.activate_game("gta6");
        assert!(memory.get("Same.", &[], &[]).is_none(), "inactive update was not cached");
        let (_, entries_a2) = memory::load_game_pack(&a).unwrap();
        memory.set_builtin_for_game("gta6", "fa", Arc::new(entries_a2));
        assert_eq!(memory.get("Same.", &[], &[]).unwrap().0.iter().map(|x| x.0.as_str()).collect::<String>(), "الف۲");
        std::fs::remove_file(&a).unwrap();
        std::fs::remove_file(pack_meta(&a)).unwrap();
        memory.drop_builtin("fa");
        assert!(memory.get("Same.", &[], &[]).is_none(), "removed package left a reviewed cache");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn transaction_identity_requires_a_valid_game_and_preserves_the_game_name() {
        assert_eq!(transaction_game_name(".gta6.import-old"), Some("gta6"));
        assert_eq!(transaction_game_name(".gta6.import-123-7"), Some("gta6"));
        assert_eq!(transaction_game_name(".gta6.import-"), None);
        assert_eq!(transaction_game_name(".gta6.import-../x"), None);
        assert_eq!(transaction_game_name(".not a game.import-old"), None);
        assert_eq!(transaction_game_name("gta6.import-old"), None);
    }

    #[test]
    fn a_first_install_does_not_require_a_nonexistent_backup_cleanup() {
        let d = dir("first-install");
        let target = d.join("gta6").join("fa.json");
        let body = pack("gta6", "fa", &[("First.", "اول.")]);
        assert!(!pack_old(&target).exists());
        install_pack_file(&target, "gta6", "fa", &body, "1.0.0").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert!(!pack_old(&target).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn download_slots_are_globally_bounded_and_released_after_drop() {
        let cancelled = AtomicBool::new(false);
        let first = DownloadSlot::acquire(&cancelled).unwrap();
        let second = DownloadSlot::acquire(&cancelled).unwrap();
        let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let started_clone = started.clone();
        let waiter = std::thread::spawn(move || {
            let _slot = DownloadSlot::acquire(&AtomicBool::new(false)).unwrap();
            started_clone.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(25));
        assert!(!started.load(Ordering::SeqCst));
        drop(first);
        waiter.join().unwrap();
        assert!(started.load(Ordering::SeqCst));
        drop(second);
    }

    #[test]
    fn package_probe_cache_is_bounded_and_identity_aware() {
        let root = std::env::temp_dir().join(format!("lingoplay-probes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        PACK_PROBE_CACHE.lock().unwrap().clear();
        let body = pack("gta6", "fa", &[("Cached.", "کش")]);
        for i in 0..(PACK_PROBE_CACHE_CAPACITY + 64) {
            let path = root.join(format!("{i}.json"));
            std::fs::write(&path, &body).unwrap();
            let _ = cached_pack_probe(&path, "gta6", "fa");
        }
        assert!(PACK_PROBE_CACHE.lock().unwrap().len() <= PACK_PROBE_CACHE_CAPACITY);
        let path = root.join("identity.json");
        std::fs::write(&path, &body).unwrap();
        use base64::Engine as _;
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[12; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let public = b64.encode(key.verifying_key().to_bytes());
        let signature = b64.encode(key.sign(&[PACK_DOMAIN, b"\0", &body].concat()).to_bytes());
        assert!(!probe_signed_pack(&path, "gta6", "fa", &public).valid);
        write_download_meta(&path, "1.0.0", &sha256_hex(&body), &signature).unwrap();
        assert!(probe_signed_pack(&path, "gta6", "fa", &public).valid);
        assert!(!probe_signed_pack(&path, "other", "fa", &public).valid);
        assert!(probe_signed_pack(&path, "gta6", "fa", &public).valid);
        write_download_meta(&path, "1.0.0", &sha256_hex(&body), "invalid").unwrap();
        assert!(!probe_signed_pack(&path, "gta6", "fa", &public).valid);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn complete_directory_first_install_commits_without_an_old_directory() {
        let root = std::env::temp_dir().join(format!("lingoplay-directory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let stage = root.join(".gta6.import-test");
        let target = root.join("gta6");
        let old = root.join(".gta6.import-old");
        std::fs::create_dir_all(stage.join("translations")).unwrap();
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lingoplay-translations/games/Grand Theft Auto VI");
        std::fs::copy(
            resources.join("game.json"),
            stage.join("game.json"),
        )
        .unwrap();
        std::fs::copy(
            resources.join("cover.png"),
            stage.join("cover.png"),
        )
        .unwrap();
        let body = pack("gta6", "fa", &[("Directory.", "پوشه")]);
        std::fs::write(stage.join("translations/fa.json"), &body).unwrap();
        std::fs::write(stage.join("translations/fa.meta.json"), serde_json::json!({
            "version": "1.0.0", "sha256": sha256_hex(&body), "source": "local"
        }).to_string()).unwrap();
        let staged_validation = game_registry::validate_directory(&stage, "gta6");
        assert!(staged_validation.is_ok(), "staged package must validate: {staged_validation:?}");
        activate_game_directory_transaction(&root, &target, &stage, &old, "gta6").unwrap();
        assert!(target.join("translations/fa.json").is_file());
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod config_save_tests {
    use super::*;

    fn with_secrets() -> Config {
        let mut c = Config::default();
        c.install_id = "synthetic-install".into();
        c.deepl_key = "synthetic-deepl".into();
        c.claude_key = "synthetic-claude".into();
        c.obs_password = "synthetic-obs".into();
        c
    }

    #[test]
    fn an_unrelated_save_keeps_the_credentials_and_the_install_id() {
        let now = with_secrets();
        let mut incoming = now.clone();
        // an old window, or one that got a settings event without secrets
        incoming.install_id.clear();
        incoming.deepl_key.clear();
        incoming.claude_key.clear();
        incoming.obs_password.clear();
        incoming.theme = "light".into();
        let m = merge_saved(incoming, &now);
        assert_eq!(m.install_id, "synthetic-install", "the install id is the backend's");
        assert_eq!(m.deepl_key, "synthetic-deepl", "a redacted event can't erase a key");
        assert_eq!(m.claude_key, "synthetic-claude");
        assert_eq!(m.obs_password, "synthetic-obs");
        assert_eq!(m.theme, "light", "the player's change is kept");
    }

    #[test]
    fn a_credential_can_still_be_cleared_or_replaced_on_purpose() {
        let now = with_secrets();
        let mut cleared = now.clone();
        cleared.deepl_key.clear();
        cleared.cleared_keys = vec!["deepl_key".into()];
        let m = merge_saved(cleared, &now);
        assert_eq!(m.deepl_key, "", "an empty one marked cleared is a choice");
        assert!(m.cleared_keys.is_empty(), "the marker never stays in the settings");
        let mut replaced = now.clone();
        replaced.claude_key = "synthetic-new".into();
        assert_eq!(merge_saved(replaced, &now).claude_key, "synthetic-new");
    }

    #[test]
    fn the_backend_owned_profile_data_stays_the_backends() {
        let mut now = with_secrets();
        now.server_games = vec!["gta6".into()];
        now.games_version = 7;
        now.layout_versions.insert("gta6".into(), 12);
        let mut incoming = now.clone();
        incoming.server_games.clear();
        incoming.games_version = 0;
        incoming.layout_versions.clear();
        let m = merge_saved(incoming, &now);
        assert_eq!(m.server_games, ["gta6"]);
        assert_eq!(m.games_version, 7);
        assert_eq!(m.layout_versions.get("gta6"), Some(&12));
    }

    #[test]
    fn an_older_settings_file_still_saves() {
        // fields a version didn't have yet are filled by their defaults
        let old: Config = serde_json::from_str(r#"{"install_id":"synthetic-old","deepl_key":"synthetic-key"}"#).unwrap();
        let now = with_secrets();
        let m = merge_saved(old, &now);
        assert_eq!(m.deepl_key, "synthetic-key", "the old file's own key is kept");
        assert_eq!(m.install_id, "synthetic-install", "the install id is the running one");
        assert_eq!(m.target_lang, "fa");
    }

    #[test]
    fn settings_revisions_are_unique_across_threads() {
        use std::sync::Mutex as StdMutex;
        let seen = Arc::new(StdMutex::new(std::collections::HashSet::new()));
        std::thread::scope(|s| {
            for _ in 0..8 {
                let seen = seen.clone();
                s.spawn(move || {
                    for _ in 0..50 {
                        let r = config::next_revision();
                        assert!(seen.lock().unwrap().insert(r), "revision {r} was given twice");
                    }
                });
            }
        });
        assert_eq!(seen.lock().unwrap().len(), 400);
    }

    #[test]
    fn a_stale_snapshot_cannot_overwrite_a_newer_save() {
        let dir = std::env::temp_dir().join(format!("lingoplay-rev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let mut older = with_secrets();
        older.revision = 1;
        older.theme = "dark".into();
        older.save(&path).unwrap();
        let mut newer = with_secrets();
        newer.revision = 2;
        newer.theme = "light".into();
        newer.save(&path).unwrap();
        // the slow writer with the older snapshot is refused, not allowed to undo the newer save
        assert!(older.save(&path).is_err());
        let back = Config::load(&path);
        assert_eq!(back.theme, "light");
        assert!(back.revision >= 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_writers_never_go_backwards() {
        let dir = std::env::temp_dir().join(format!("lingoplay-concurrent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            for (revision, theme) in [(1u64, "dark"), (2, "light")] {
                let (path, barrier) = (path.clone(), &barrier);
                s.spawn(move || {
                    let mut c = with_secrets();
                    c.revision = revision;
                    c.theme = theme.into();
                    barrier.wait();
                    let _ = c.save(&path); // one may be refused as stale; neither may go backwards
                });
            }
        });
        let back = Config::load(&path);
        assert_eq!(back.theme, "light", "the newer revision wins");
        assert!(back.revision >= 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn more_than_eight_changes_are_all_written() {
        let dir = std::env::temp_dir().join(format!("lingoplay-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let cfg = Arc::new(Mutex::new(with_secrets()));
        for i in 0..12 {
            {
                let mut c = cfg.lock().unwrap();
                c.theme = if i % 2 == 0 { "dark".into() } else { "light".into() };
                c.revision = c.revision.saturating_add(1);
            }
            persist_config(&cfg, &path).unwrap();
        }
        let back = Config::load(&path);
        assert_eq!(back.theme, "light");
        assert!(back.revision >= 12);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_can_be_retried_and_the_old_file_stays() {
        let dir = std::env::temp_dir().join(format!("lingoplay-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let mut first = with_secrets();
        first.theme = "dark".into();
        first.save(&path).unwrap();
        // a folder in the way of the rename: the write fails, the old file is untouched
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        let mut second = with_secrets();
        second.theme = "light".into();
        second.revision = config::next_revision();
        assert!(second.save(&blocked).is_err());
        assert_eq!(Config::load(&path).theme, "dark");
        // the retry on the real path works
        second.save(&path).unwrap();
        assert_eq!(Config::load(&path).theme, "light");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod catalog_security_tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed_catalog() -> (Vec<u8>, String) {
        use base64::Engine as _;
        let key = SigningKey::from_bytes(&[9; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let public = b64.encode(key.verifying_key().to_bytes());
        let payload = br#"{"schema":"lingoplay-catalog-v1","revision":7,"packs":[]}"#;
        let mut signed = CATALOG_DOMAIN.to_vec();
        signed.push(0);
        signed.extend_from_slice(payload);
        let envelope = serde_json::json!({
            "schema": CATALOG_SCHEMA,
            "key_id": "lingoplay-catalog-v1",
            "revision": 7,
            "payload": b64.encode(payload),
            "signature": b64.encode(key.sign(&signed).to_bytes())
        });
        (serde_json::to_vec(&envelope).unwrap(), public)
    }

    #[test]
    fn signed_catalog_accepts_the_exact_payload() {
        let (body, public) = signed_catalog();
        assert_eq!(parse_signed_catalog_with_key(&body, &public).unwrap().revision, 7);
    }

    #[test]
    fn signed_catalog_binds_a_complete_data_only_game() {
        use base64::Engine as _;
        let key = SigningKey::from_bytes(&[10; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let payload = serde_json::json!({
            "schema": CATALOG_SCHEMA,
            "revision": 8,
            "packs": [{
                "game": "demo-game",
                "lang": "fa",
                "version": "1.0.0",
                "size": 1,
                "sha256": hash,
                "url": "https://github.com/ronhayes/lingoplay-translations/releases/download/demo/fa.json",
                "artifacts": [
                    {"kind": "game-definition", "game": "demo-game", "version": "1.0.0", "size": 1, "sha256": hash, "url": "https://github.com/ronhayes/lingoplay-translations/releases/download/demo/game.json", "path": "game.json"},
                    {"kind": "profile", "game": "demo-game", "version": "1.0.0", "size": 1, "sha256": hash, "url": "https://github.com/ronhayes/lingoplay-translations/releases/download/demo/profile.json", "path": "profiles/universal.json"},
                    {"kind": "layout", "game": "demo-game", "version": "1.0.0", "size": 1, "sha256": hash, "url": "https://github.com/ronhayes/lingoplay-translations/releases/download/demo/layout.json", "path": "layouts/default.json"},
                    {"kind": "cover", "game": "demo-game", "version": "1.0.0", "size": 1, "sha256": hash, "url": "https://github.com/ronhayes/lingoplay-translations/releases/download/demo/cover.png", "path": "cover.png"}
                ]
            }]
        });
        let bytes = serde_json::to_vec(&payload).unwrap();
        let mut signed = CATALOG_DOMAIN.to_vec();
        signed.push(0);
        signed.extend_from_slice(&bytes);
        let envelope = serde_json::json!({
            "schema": CATALOG_SCHEMA,
            "key_id": "lingoplay-catalog-v1",
            "revision": 8,
            "payload": b64.encode(&bytes),
            "signature": b64.encode(key.sign(&signed).to_bytes())
        });
        let catalog = parse_signed_catalog_with_key(
            &serde_json::to_vec(&envelope).unwrap(),
            &b64.encode(key.verifying_key().to_bytes()),
        )
        .unwrap();
        assert_eq!(catalog.packs[0].artifacts.len(), 4);
        assert_eq!(catalog.packs[0].artifacts[0].kind, "game-definition");
    }

    #[test]
    fn catalog_rejects_modified_payload_wrong_key_and_unknown_key_id() {
        let (body, public) = signed_catalog();
        let mut modified = body.clone();
        let last = modified.len() - 3;
        modified[last] ^= 1;
        assert!(parse_signed_catalog_with_key(&modified, &public).is_err());
        use base64::Engine as _;
        let wrong = base64::engine::general_purpose::STANDARD.encode([1u8; 32]);
        assert!(parse_signed_catalog_with_key(&body, &wrong).is_err());
        let mut value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        value["key_id"] = serde_json::Value::String("unknown".into());
        assert!(parse_signed_catalog_with_key(&serde_json::to_vec(&value).unwrap(), &public).is_err());
    }

    #[test]
    fn catalog_rejects_unsupported_schema_and_oversized_manifest() {
        let (body, public) = signed_catalog();
        let mut value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        value["schema"] = serde_json::Value::String("other".into());
        assert!(parse_signed_catalog_with_key(&serde_json::to_vec(&value).unwrap(), &public).is_err());
        assert!(parse_signed_catalog_with_key(&vec![b'x'; CATALOG_MAX_BYTES + 1], &public).is_err());
    }

    #[test]
    fn signed_catalog_requires_security_metadata_inside_the_signed_payload() {
        use base64::Engine as _;
        let key = SigningKey::from_bytes(&[9; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let payload = br#"{"packs":[]}"#;
        let mut signed = CATALOG_DOMAIN.to_vec();
        signed.push(0);
        signed.extend_from_slice(payload);
        let envelope = serde_json::json!({
            "schema": CATALOG_SCHEMA, "key_id": "lingoplay-catalog-v1", "revision": 8,
            "payload": b64.encode(payload), "signature": b64.encode(key.sign(&signed).to_bytes())
        });
        let body = serde_json::to_vec(&envelope).unwrap();
        let public = b64.encode(key.verifying_key().to_bytes());
        assert!(parse_signed_catalog_with_key(&body, &public).is_err());
    }

    #[test]
    fn catalog_revision_replay_and_equivocation_are_rejected() {
        let previous = CatalogTrustState { revision: 12, payload_sha256: "a".into() };
        assert!(catalog_trust_allowed(Some(&previous), 11, "a").is_err());
        assert!(catalog_trust_allowed(Some(&previous), 12, "b").is_err());
        assert!(catalog_trust_allowed(Some(&previous), 12, "a").is_ok());
        assert!(catalog_trust_allowed(Some(&previous), 13, "c").is_ok());
        assert!(catalog_trust_allowed(None, 1, "first").is_ok());
    }

    fn pack_envelope_for(game: &str, lang: &str, payload: &[u8], version: &str, key: &SigningKey) -> Vec<u8> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        let hash = sha256_hex(payload);
        let manifest = pack_envelope_manifest(PACK_ENVELOPE_SCHEMA, game, lang, version, &hash);
        let mut signed = PACK_ENVELOPE_DOMAIN.to_vec();
        signed.push(0);
        signed.extend_from_slice(&manifest);
        signed.push(b'\n');
        signed.extend_from_slice(payload);
        serde_json::to_vec(&serde_json::json!({
            "schema": PACK_ENVELOPE_SCHEMA,
            "key_id": PACK_KEY_ID,
            "game": game,
            "lang": lang,
            "version": version,
            "payload_sha256": hash,
            "payload": b64.encode(payload),
            "signature": b64.encode(key.sign(&signed).to_bytes()),
        }))
        .unwrap()
    }

    fn pack_envelope(payload: &[u8], version: Option<&str>, key: &SigningKey) -> Vec<u8> {
        pack_envelope_for("demo", "fa", payload, version.unwrap_or("1.2.3"), key)
    }

    #[test]
    fn legacy_envelope_parser_distinguishes_signed_and_bare_payloads() {
        let key = SigningKey::from_bytes(&[11; 32]);
        let public = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(key.verifying_key().to_bytes())
        };
        let payload = br#"{"format":"lingoplay-games-v1","game":"demo","lang":"fa","count":1,"rows":[]}"#;
        let unpacked = unpack_pack_file_with_key(pack_envelope(payload, Some("1.2.3"), &key), &public).unwrap();
        assert!(unpacked.signed);
        assert_eq!(unpacked.body, payload);
        assert_eq!(unpacked.version.as_deref(), Some("1.2.3"));
        assert_eq!(unpacked.game.as_deref(), Some("demo"));
        assert_eq!(unpacked.lang.as_deref(), Some("fa"));

        // Parsing is not installation authority.
        let bare = unpack_pack_file_with_key(payload.to_vec(), &public).unwrap();
        assert!(!bare.signed);
        assert_eq!(bare.body, payload);
    }

    #[test]
    fn a_modified_or_foreign_signed_pack_is_rejected() {
        use base64::Engine as _;
        let key = SigningKey::from_bytes(&[12; 32]);
        let b64 = base64::engine::general_purpose::STANDARD;
        let public = b64.encode(key.verifying_key().to_bytes());
        let payload = br#"{"format":"lingoplay-games-v1","game":"demo","lang":"fa","count":1,"rows":[]}"#;
        let body = pack_envelope(payload, Some("1.2.3"), &key);
        let parse: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let check = |value: &serde_json::Value| unpack_pack_file_with_key(serde_json::to_vec(value).unwrap(), &public);

        // Payload tampering.
        let mut modified = parse.clone();
        modified["payload"] = serde_json::Value::String(b64.encode(br#"{"format":"lingoplay-games-v1","game":"demo","lang":"fa","count":2,"rows":[]}"#));
        assert!(check(&modified).is_err());

        // Every metadata field is authenticated: changing any one breaks the signature.
        for (field, value) in [
            ("game", "other"),
            ("lang", "ar"),
            ("version", "9.9.9"),
            ("payload_sha256", "0000000000000000000000000000000000000000000000000000000000000000"),
            ("schema", "lingoplay-pack-envelope-v1"),
            ("key_id", "other"),
        ] {
            let mut changed = parse.clone();
            changed[field] = serde_json::Value::String(value.into());
            assert!(check(&changed).is_err(), "{field} must be authenticated");
        }

        // A foreign key and an unprovisioned root fail closed.
        let other = SigningKey::from_bytes(&[13; 32]);
        let other_public = b64.encode(other.verifying_key().to_bytes());
        assert!(unpack_pack_file_with_key(body.clone(), &other_public).is_err());
        assert!(unpack_pack_file_with_key(body, "").is_err(), "an unprovisioned root must fail closed");
    }

    #[test]
    fn cached_catalog_requires_matching_revision_and_payload_hash() {
        let body = b"verified-catalog";
        let good = CatalogTrustState { revision: 3, payload_sha256: sha256_hex(body) };
        assert!(catalog_cache_matches(body, 3, &good));
        assert!(!catalog_cache_matches(b"changed", 3, &good));
        assert!(!catalog_cache_matches(body, 4, &good));
        let corrupt = CatalogTrustState { revision: 3, payload_sha256: "not-a-hash".into() };
        assert!(!catalog_cache_matches(body, 3, &corrupt));
    }

    #[test]
    fn catalog_cache_trust_hashes_decoded_payload_not_the_envelope() {
        let (body, _) = signed_catalog();
        let payload = catalog_payload_bytes(&body).unwrap();
        let trust = CatalogTrustState { revision: 7, payload_sha256: sha256_hex(&payload) };
        assert!(catalog_cache_matches(&body, 7, &trust));
        let envelope_trust = CatalogTrustState { revision: 7, payload_sha256: sha256_hex(&body) };
        assert!(catalog_cache_matches(&body, 7, &envelope_trust), "legacy cache must remain readable");
    }

    #[test]
    fn catalog_recovery_never_restores_an_older_revision() {
        let current = CatalogTrustState { revision: 9, payload_sha256: "current".into() };
        assert!(!catalog_recovery_revision_allowed(Some(&current), 8));
        assert!(catalog_recovery_revision_allowed(Some(&current), 9));
        assert!(catalog_recovery_revision_allowed(None, 1));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_activation_requires_an_explicit_true_value() {
        assert!(!dev_debug_enabled_value(None));
        assert!(!dev_debug_enabled_value(Some("")));
        assert!(!dev_debug_enabled_value(Some("0")));
        assert!(!dev_debug_enabled_value(Some(" false ")));
        assert!(dev_debug_enabled_value(Some("1")));
        assert!(dev_debug_enabled_value(Some(" true ")));
    }

    #[test]
    fn distribution_urls_reject_unsafe_schemes_and_non_local_http() {
        assert!(distribution_url_allowed("https://ronhayes.github.io/packs"));
        assert_eq!(distribution_url_allowed("http://127.0.0.1:8080/packs"), cfg!(debug_assertions));
        assert!(!distribution_url_allowed("http://example.test/packs"));
        assert!(!distribution_url_allowed("file:///C:/secret"));
        assert!(!distribution_url_allowed("javascript:alert(1)"));
    }
}

#[cfg(test)]
mod roadmap_cover_tests {
    use super::*;

    /// A structurally valid PNG header (signature + IHDR) the cover reader can measure.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; 68];
        bytes[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        bytes[8..12].copy_from_slice(&13u32.to_be_bytes());
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        bytes[60..64].copy_from_slice(b"IEND");
        bytes
    }

    #[test]
    fn a_dropped_roadmap_cover_becomes_a_data_url() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lp-roadmap-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(dir.join("demo")).unwrap();
        std::fs::write(dir.join("demo").join("cover.png"), png(1200, 1500)).unwrap();
        let url = roadmap_cover(&[dir.clone()], "demo").expect("a dropped cover is read");
        assert!(url.starts_with("data:image/png;base64,"));
        assert!(roadmap_cover(&[dir.clone()], "other").is_none());
        // A file that is not a picture must never become a data URL.
        std::fs::write(dir.join("demo").join("cover.jpg"), b"not an image").unwrap();
        std::fs::remove_file(dir.join("demo").join("cover.png")).unwrap();
        assert!(roadmap_cover(&[dir.clone()], "demo").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
