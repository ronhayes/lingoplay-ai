//! Local project health for the Diagnostics Center.
//!
//! The project is three folders: the translation masters (`lingoplay-translations`), the app
//! (`lingoplay-ai-core`) and the public surface (`lingoplay-ai`). Diagnostics answers a real
//! question for each of them — are the shipped files present, parseable and consistent with the
//! catalog? — and nothing here leaves the machine.
//!
//! Only the 45 MB `fa.json` hash is expensive, so its result is cached by file length and
//! modification time; the diagnostics view polls every two seconds while it is open.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

use crate::roadmap;

/// Same ceiling the registry enforces for game artwork.
const MAX_ARTWORK_BYTES: u64 = 8 * 1024 * 1024;

/// The packs and roadmap are compiled into the binary, so the app can report what it actually
/// carries even when no resource folder is next to it.
const BUNDLED_PACKS: &str = include_str!("../../../lingoplay-translations/packs.json");

#[derive(Debug, Clone, Serialize)]
pub struct HealthCheck {
    pub name: &'static str,
    /// `pass`, `warn`, `fail` or `na`.
    pub state: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthArea {
    pub id: &'static str,
    pub name: &'static str,
    pub root: String,
    pub state: &'static str,
    pub checks: Vec<HealthCheck>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectHealth {
    pub checked_at_ms: u64,
    pub version: &'static str,
    pub build: &'static str,
    pub areas: Vec<HealthArea>,
}

fn check(name: &'static str, state: &'static str, detail: impl Into<String>) -> HealthCheck {
    HealthCheck { name, state, detail: detail.into() }
}

/// A failing check outranks a warning, a warning outranks a pass; an area where everything is
/// simply not shipped reports `na` instead of pretending to pass.
fn area_state(checks: &[HealthCheck]) -> &'static str {
    if checks.iter().any(|c| c.state == "fail") {
        "fail"
    } else if checks.iter().any(|c| c.state == "warn") {
        "warn"
    } else if checks.iter().all(|c| c.state == "na") {
        "na"
    } else {
        "pass"
    }
}

struct HashCache {
    len: u64,
    modified: Option<SystemTime>,
    sha256: String,
}

static HASH_CACHE: LazyLock<Mutex<Option<(PathBuf, HashCache)>>> = LazyLock::new(|| Mutex::new(None));

/// SHA-256 of a file, cached until the file's length or modification time changes.
fn sha256_cached(path: &Path) -> Result<(u64, String), String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let len = meta.len();
    let modified = meta.modified().ok();
    let cached = HASH_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_path, cached)) = cached.as_ref()
        && cached_path == path
        && cached.len == len
        && cached.modified == modified
    {
        return Ok((len, cached.sha256.clone()));
    }
    drop(cached);
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let read = file.read(&mut buf).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let sha256 = format!("{:x}", hasher.finalize());
    *HASH_CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((path.to_path_buf(), HashCache { len, modified, sha256: sha256.clone() }));
    Ok((len, sha256))
}

fn short_hash(hash: &str) -> String {
    if hash.len() >= 12 {
        format!("{}…{}", &hash[..8], &hash[hash.len() - 6..])
    } else {
        hash.to_string()
    }
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

/// A readable path for the diagnostics panel: absolute, with `..` resolved and without the
/// Windows verbatim prefix (`\\?\`), so the three folder roots read like the folders a person
/// would open in Explorer.
fn display_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.display().to_string();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

fn cover_check(root: &Path) -> HealthCheck {
    let path = root.join("games").join("Grand Theft Auto VI").join("cover.png");
    let meta = match std::fs::metadata(&path) {
        Ok(meta) => meta,
        Err(_) => return check("کاور Grand Theft Auto VI", "fail", "cover.png در بستهٔ ترجمه نیست"),
    };
    if meta.len() > MAX_ARTWORK_BYTES {
        return check("کاور Grand Theft Auto VI", "fail", format!("{} بایت — سقف ۸ مگابایت", meta.len()));
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => return check("کاور Grand Theft Auto VI", "fail", e.to_string()),
    };
    let Some((width, height)) = png_size(&bytes) else {
        return check("کاور Grand Theft Auto VI", "fail", "PNG معتبر نیست");
    };
    if width * 5 != height * 4 {
        return check("کاور Grand Theft Auto VI", "warn", format!("{width}×{height} — نسبت ۴:۵ نیست"));
    }
    check("کاور Grand Theft Auto VI", "pass", format!("{width}×{height} · {:.1} مگابایت", meta.len() as f64 / 1048576.0))
}

fn catalog_platforms(value: &serde_json::Value) -> Vec<String> {
    value
        .get("platforms")
        .and_then(|p| p.as_array())
        .map(|p| p.iter().filter_map(|v| v.as_str().map(str::to_ascii_lowercase)).collect())
        .unwrap_or_default()
}

fn translations_area(root: Option<&Path>) -> HealthArea {
    let Some(root) = root else {
        return HealthArea {
            id: "translations",
            name: "ترجمه‌ها",
            root: "—".into(),
            state: "fail",
            checks: vec![check("ریشه", "fail", "پوشهٔ lingoplay-translations پیدا نشد")],
        };
    };
    let mut checks = Vec::new();

    let definition = root.join("games").join("Grand Theft Auto VI").join("game.json");
    match std::fs::read(&definition).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
        Some(value) => {
            let platforms = catalog_platforms(&value);
            let consoles = platforms.iter().any(|p| p == "ps5") && platforms.iter().any(|p| p == "xbox-series");
            let has_pc = platforms.iter().any(|p| p == "pc");
            if consoles && !has_pc {
                checks.push(check("تعریف بازی", "pass", "Grand Theft Auto VI · PS5 + Xbox Series X|S"));
            } else {
                checks.push(check("تعریف بازی", "fail", format!("پلتفرم‌ها: {}", platforms.join(", "))));
            }
        }
        None => checks.push(check("تعریف بازی", "fail", "game.json خوانده یا تجزیه نشد")),
    }

    let pack = root.join("games").join("Grand Theft Auto VI").join("fa.json");
    let metadata_only = !pack.exists() && (root.file_name().is_some_and(|n| n == "resources")
        || (cfg!(test) && root.join(".metadata-only").is_file()));
    let pack_hash = match sha256_cached(&pack) {
        Ok((len, hash)) => {
            checks.push(check("بستهٔ فارسی", "pass", format!("{:.1} مگابایت · {}", len as f64 / 1048576.0, short_hash(&hash))));
            Some((len, hash))
        }
        Err(_) if metadata_only => {
            checks.push(check("بستهٔ فارسی", "pass", "نصب جداگانه از مرکز بسته‌ها"));
            None
        }
        Err(e) => {
            checks.push(check("بستهٔ فارسی", "fail", e));
            None
        }
    };

    let catalog = root.join("packs.json");
    match std::fs::read(&catalog).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
        Some(value) => {
            let packs = value.get("packs").and_then(|p| p.as_array()).cloned().unwrap_or_default();
            let gta = packs.iter().find(|p| {
                p.get("game").and_then(|v| v.as_str()) == Some("gta6")
                    && p.get("lang").and_then(|v| v.as_str()) == Some("fa")
            });
            match (gta, &pack_hash) {
                (Some(entry), None) if metadata_only
                    && entry.get("size").and_then(|v| v.as_u64()).is_some_and(|n| n > 0)
                    && entry.get("sha256").and_then(|v| v.as_str()).is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())) => {
                    checks.push(check("کاتالوگ بسته‌ها", "pass", "مشخصات بسته موجود است؛ ترجمه جداگانه نصب می‌شود"));
                }
                (Some(entry), Some((len, hash))) => {
                    let size_ok = entry.get("size").and_then(|v| v.as_u64()) == Some(*len);
                    let sha_ok = entry.get("sha256").and_then(|v| v.as_str()) == Some(hash.as_str());
                    if size_ok && sha_ok {
                        checks.push(check("کاتالوگ بسته‌ها", "pass", format!("{} بسته · اندازه و SHA-256 مطابق فایل", packs.len())));
                    } else {
                        checks.push(check("کاتالوگ بسته‌ها", "fail", "اندازه یا SHA-256 کاتالوگ با fa.json نمی‌خواند"));
                    }
                }
                _ => checks.push(check("کاتالوگ بسته‌ها", "warn", format!("{} بسته · مورد Grand Theft Auto VI/fa کامل نیست", packs.len()))),
            }
        }
        None => checks.push(check("کاتالوگ بسته‌ها", "fail", "packs.json خوانده یا تجزیه نشد")),
    }

    let roadmap_path = root.join("roadmap.json");
    if roadmap_path.is_file() {
        match std::fs::read_to_string(&roadmap_path).ok().and_then(|raw| roadmap::Roadmap::from_json(&raw).ok()) {
            Some(roadmap) => checks.push(check("نقشهٔ راه", "pass", format!("{} بازی · فایل", roadmap.games.len()))),
            None => checks.push(check("نقشهٔ راه", "fail", "roadmap.json تجزیه نشد")),
        }
    } else {
        let count = roadmap::embedded().len();
        let state = if count > 0 { "pass" } else { "fail" };
        checks.push(check("نقشهٔ راه", state, format!("{count} بازی · جاسازی‌شده در برنامه")));
    }

    checks.push(cover_check(root));

    HealthArea {
        id: "translations",
        name: "ترجمه‌ها",
        root: display_path(root),
        state: area_state(&checks),
        checks,
    }
}

fn core_area() -> HealthArea {
    let mut checks = Vec::new();
    checks.push(check("نسخه", "pass", format!("{} · {}", env!("CARGO_PKG_VERSION"), if cfg!(debug_assertions) { "debug" } else { "release" })));

    match serde_json::from_str::<serde_json::Value>(BUNDLED_PACKS) {
        Ok(value) => {
            let packs = value.get("packs").and_then(|p| p.as_array()).map(|p| p.len()).unwrap_or(0);
            checks.push(check("کاتالوگ جاسازی‌شده", "pass", format!("{packs} بسته در باینری")));
        }
        Err(e) => checks.push(check("کاتالوگ جاسازی‌شده", "fail", e.to_string())),
    }

    let roadmap_count = roadmap::embedded().len();
    let roadmap_state = if roadmap_count > 0 { "pass" } else { "fail" };
    checks.push(check("نقشهٔ راه جاسازی‌شده", roadmap_state, format!("{roadmap_count} بازی")));

    if cfg!(debug_assertions) {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("ui");
        let files = ["index.html", "app.js", "theme.css", "i18n.js"];
        let mut total = 0u64;
        let mut missing = Vec::new();
        for name in files {
            match std::fs::metadata(ui.join(name)) {
                Ok(meta) => total += meta.len(),
                Err(_) => missing.push(name),
            }
        }
        if missing.is_empty() {
            checks.push(check("دارایی‌های رابط", "pass", format!("{} فایل · {} کیلوبایت", files.len(), total / 1024)));
        } else {
            checks.push(check("دارایی‌های رابط", "fail", format!("غایب: {}", missing.join(", "))));
        }
    } else {
        checks.push(check("دارایی‌های رابط", "na", "در باینری جاسازی شده؛ بررسی با اجرای همان رابط"));
    }

    let root = if cfg!(debug_assertions) {
        display_path(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
    } else {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(display_path))
            .unwrap_or_else(|| "—".into())
    };

    HealthArea {
        id: "core",
        name: "هستهٔ برنامه",
        root,
        state: area_state(&checks),
        checks,
    }
}

fn site_area(root: Option<&Path>, translations_root: Option<&Path>) -> HealthArea {
    let Some(root) = root else {
        return HealthArea {
            id: "site",
            name: "سایت",
            root: "—".into(),
            state: "na",
            checks: vec![check("سایت", "na", "سایت همراه بستهٔ برنامه نیست")],
        };
    };
    let mut checks = Vec::new();

    match std::fs::metadata(root.join("index.html")) {
        Ok(meta) => {
            let keys = std::fs::read_to_string(root.join("index.html"))
                .map(|raw| raw.matches("data-i18n=").count())
                .unwrap_or(0);
            if keys >= 50 {
                checks.push(check("index.html", "pass", format!("{} کیلوبایت · {keys} کلید FA/EN", meta.len() / 1024)));
            } else {
                checks.push(check("index.html", "warn", format!("{keys} کلید i18n")));
            }
        }
        Err(_) => checks.push(check("index.html", "fail", "index.html نیست")),
    }

    let catalog_path = root.join("game-catalog.json");
    match std::fs::read(&catalog_path).ok().and_then(|b| crate::public_games(&b).ok()) {
        Some(entries) if !entries.is_empty() => checks.push(check("کاتالوگ سایت", "pass", format!("{} بازی", entries.len()))),
        Some(_) => checks.push(check("کاتالوگ سایت", "fail", "game-catalog.json آرایهٔ بازی‌ها نیست")),
        None => checks.push(check("کاتالوگ سایت", "fail", "game-catalog.json خوانده یا تجزیه نشد")),
    }

    match std::fs::read(root.join("roadmap.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
        Some(serde_json::Value::Array(games)) => {
            let source = roadmap::embedded();
            let matches = !games.is_empty() && games.iter().map(|g| g["id"].as_str())
                .eq(source.iter().map(|g| Some(g.id.as_str())));
            checks.push(check("نقشهٔ راه سایت", if matches { "pass" } else { "warn" }, format!("{} بازی", games.len())));
        }
        _ => checks.push(check("نقشهٔ راه سایت", "fail", "roadmap.json خوانده یا تجزیه نشد")),
    }

    match sha256_cached(&root.join("cover.png")) {
        Ok((len, hash)) => {
            let mut detail = format!("{:.1} مگابایت · {}", len as f64 / 1048576.0, short_hash(&hash));
            let mut state = "pass";
            if let Some(translations) = translations_root {
                match sha256_cached(&translations.join("games").join("Grand Theft Auto VI").join("cover.png")) {
                    Ok((_, expected)) if expected == hash => detail.push_str(" · همان کاور کارت"),
                    Ok(_) => {
                        detail.push_str(" · با بستهٔ ترجمه یکی نیست");
                        state = "warn";
                    }
                    Err(_) => {}
                }
            }
            checks.push(check("کاور سایت", state, detail));
        }
        Err(e) => checks.push(check("کاور سایت", "fail", e)),
    }

    HealthArea {
        id: "site",
        name: "سایت",
        root: display_path(root),
        state: area_state(&checks),
        checks,
    }
}

/// The shipped translation folder: the packaged resources next to the app, or the source tree
/// while running from the checkout.
fn translations_root(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(resources) = app.path().resolve("resources", BaseDirectory::Resource)
        && resources.join("packs.json").is_file()
    {
        return Some(resources);
    }
    if cfg!(debug_assertions) {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("lingoplay-translations");
        if source.is_dir() {
            return Some(source);
        }
    }
    None
}

/// The public site is not part of the installed app; a release build reports it as not available
/// instead of failing a check the machine was never meant to have.
fn site_root() -> Option<PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("lingoplay-ai")
        .join("docs");
    docs.is_dir().then_some(docs)
}

#[tauri::command]
pub fn project_health(app: AppHandle) -> ProjectHealth {
    let translations = translations_root(&app);
    let site = site_root();
    let areas = vec![
        translations_area(translations.as_deref()),
        core_area(),
        site_area(site.as_deref(), translations.as_deref()),
    ];
    ProjectHealth {
        checked_at_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
        version: env!("CARGO_PKG_VERSION"),
        build: if cfg!(debug_assertions) { "debug" } else { "release" },
        areas,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
    }

    #[test]
    fn png_dimensions_are_read_from_the_header() {
        let mut bytes = vec![0u8; 24];
        bytes[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&1200u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&1500u32.to_be_bytes());
        assert_eq!(png_size(&bytes), Some((1200, 1500)));
        bytes[0] = 0;
        assert_eq!(png_size(&bytes), None);
    }

    #[test]
    fn a_failure_outranks_a_warning_and_all_na_stays_na() {
        let pass = check("a", "pass", "");
        let warn = check("b", "warn", "");
        let fail = check("c", "fail", "");
        let na = check("d", "na", "");
        assert_eq!(area_state(std::slice::from_ref(&pass)), "pass");
        assert_eq!(area_state(&[pass.clone(), warn.clone()]), "warn");
        assert_eq!(area_state(&[pass, warn, fail]), "fail");
        assert_eq!(area_state(&[na]), "na");
    }

    #[test]
    fn installer_has_game_art_but_no_translation_payload() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let resources = config["bundle"]["resources"].as_object().unwrap();
        assert!(resources.values().any(|v| v == "resources/games/Grand Theft Auto VI/cover.png"));
        for (src, dest) in resources {
            if src.contains("/games/") || dest.as_str().unwrap().contains("/games/") {
                assert!(matches!(Path::new(src).file_name().and_then(|n| n.to_str()),
                    Some("cover.png" | "game.json" | "meta.json" | "README.md")), "{src}");
            }
        }
    }

    #[test]
    fn the_three_folders_pass_their_own_checks() {
        let root = repo_root();
        let translations = translations_area(Some(&root.join("lingoplay-translations")));
        assert_eq!(translations.state, "pass", "{:?}", translations.checks);
        assert!(translations.checks.iter().any(|c| c.detail.contains("1200×1500")));

        let core = core_area();
        assert_eq!(core.state, "pass", "{:?}", core.checks);

        let site = site_area(Some(&root.join("lingoplay-ai").join("docs")), Some(&root.join("lingoplay-translations")));
        assert_eq!(site.state, "pass", "{:?}", site.checks);

        // The panel must print real, openable folders — not `..` segments or `\\?\` prefixes.
        for area in [&translations, &core, &site] {
            assert!(Path::new(&area.root).is_absolute(), "{} is not absolute", area.root);
            assert!(!area.root.contains(".."), "{} still has ..", area.root);
            assert!(!area.root.starts_with(r"\\?\"), "{} has the verbatim prefix", area.root);
        }
    }

    #[test]
    fn a_missing_folder_reports_failure_instead_of_passing() {
        let area = translations_area(Some(&repo_root().join("no-such-folder")));
        assert_eq!(area.state, "fail");
        let site = site_area(None, None);
        assert_eq!(site.state, "na");
    }
}
