//! Auto-update: "Version X is available — Update now".
//!
//! On start (after a short wait) and every hour, the app asks this fork's GitHub repository for
//! the latest release. If it is newer than this build, the window shows a banner. "Update now"
//! downloads this platform's executable and its signature, checks the signature against the
//! LingoPlay AI public key built in below (the private key exists only as this repository's
//! UPDATE_SIGNING_KEY secret), puts the new executable in place of the running one (the old one is
//! moved aside as "<name>.old" and removed on the next start) and restarts. Upstream releases can
//! never overwrite this fork. Anything that doesn't check out leaves the app as it is.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::config::Config;

/// This fork's releases only — never the upstream repository's releases.
const RELEASES: &str = "https://api.github.com/repos/ronhayes/lingoplay-ai/releases/latest";
/// Ed25519 public key for release files. The private key is only this repo's release secret;
/// page scripts keep the upstream core key and are checked separately.
pub(crate) use vi_translator_core::sign::{UPDATER_PUBLIC_KEY as PUBLIC_KEY, verify};
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// The release file for this platform: vi-translator-<windows|linux|macos>-<x64|arm64>[.exe]
pub fn asset_name() -> String {
    let os = if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    format!("lingoplay-ai-{os}-{arch}{}", if cfg!(windows) { ".exe" } else { "" })
}

/// "1.2.3" or "v1.2.3" -> (1, 2, 3)
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(r)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    /// The release's page (where the new .dmg is).
    pub page: String,
    /// Running as LingoPlay AI.app from a .dmg: the update is the new .dmg, from `page` (`in_app_bundle`).
    pub app_bundle: bool,
    #[serde(skip)]
    pub url: String,
    #[serde(skip)]
    pub sig_url: String,
}

/// The newest release, if it is newer than `current` and has a file (and signature) for this platform.
pub fn newer_release(json: &serde_json::Value, current: &str) -> Option<Update> {
    let tag = json["tag_name"].as_str()?;
    if json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) {
        return None;
    }
    if parse_version(tag)? <= parse_version(current)? {
        return None;
    }
    let assets = json["assets"].as_array()?;
    let url_of = |name: &str| {
        assets.iter().find(|a| a["name"].as_str() == Some(name)).and_then(|a| a["browser_download_url"].as_str()).map(String::from)
    };
    let name = asset_name();
    Some(Update {
        version: tag.trim_start_matches('v').to_string(),
        notes: json["body"].as_str().unwrap_or("").chars().take(2000).collect(),
        page: json["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string(),
        app_bundle: in_app_bundle(),
        url: url_of(&name)?,
        sig_url: url_of(&format!("{name}.sig"))?,
    })
}

/// What a release file's signature (`.sig`) signs: what it's for, the file's name (its system), the
/// version and the file's SHA-256. So a signed file can't pass for another version (an older one)
/// or another system's, and nothing else signed with the same key (a page script) for an update.
pub fn signed_text(asset: &str, version: &str, data: &[u8]) -> String {
    use sha2::Digest as _;
    format!("vi-translator-update-v1\n{asset}\n{version}\n{:x}\n", sha2::Sha256::digest(data))
}

fn http() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("lingoplay-ai/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(300))
        .build()
        .expect("http client")
}

/// The latest release, if newer than this build.
pub fn check() -> Result<Option<Update>> {
    let client = http();
    let r = match client.get(RELEASES).header("Accept", "application/vnd.github+json").timeout(Duration::from_secs(20)).send() {
        Ok(response) => response,
        Err(api_error) if api_error.is_connect() || api_error.is_timeout() => {
            // Some networks cannot resolve api.github.com but allow github.com.
            // Resolve the release tag only; installation still requires Ed25519.
            let page = client.head(RELEASES_PAGE).timeout(Duration::from_secs(12)).send()
                .and_then(|r| r.error_for_status()).map_err(|_| api_error)?;
            return release_from_redirect(page.url().as_str(), env!("CARGO_PKG_VERSION"));
        }
        Err(e) => return Err(e.into()),
    };
    if r.status().as_u16() == 404 {
        return Ok(None); // nothing released yet
    }
    let json: serde_json::Value = r.error_for_status()?.json()?;
    Ok(newer_release(&json, env!("CARGO_PKG_VERSION")))
}

fn release_from_redirect(url: &str, current: &str) -> Result<Option<Update>> {
    let Some(tag) = url.strip_prefix("https://github.com/ronhayes/lingoplay-ai/releases/tag/v") else {
        bail!("Unexpected GitHub release address");
    };
    if !tag.bytes().all(|b| b.is_ascii_digit() || b == b'.') || parse_version(tag).is_none() {
        bail!("Unexpected GitHub release version");
    }
    if parse_version(tag) <= parse_version(current) {
        return Ok(None);
    }
    let file = if in_app_bundle() { "lingoplay-ai-macos-universal.dmg".to_owned() } else { asset_name() };
    let download = format!("https://github.com/ronhayes/lingoplay-ai/releases/download/v{tag}/{file}");
    Ok(Some(Update {
        version: tag.into(), notes: String::new(), page: url.into(), app_bundle: in_app_bundle(),
        sig_url: format!("{download}.sig"), url: download,
    }))
}

#[test]
fn fallback_requires_an_official_newer_release() {
    let url = "https://github.com/ronhayes/lingoplay-ai/releases/tag/v2.1.2";
    assert!(release_from_redirect(url, "2.1.2").unwrap().is_none());
    let update = release_from_redirect(url, "2.1.1").unwrap().unwrap();
    assert_eq!(update.sig_url, format!("{}.sig", update.url));
    assert!(release_from_redirect(&format!("{url}/other"), "2.1.1").is_err());
    assert!(release_from_redirect("https://example.org/releases/tag/v3.0.0", "2.1.1").is_err());
}

/// The releases page, for a release without its own page.
const RELEASES_PAGE: &str = "https://github.com/ronhayes/lingoplay-ai/releases/latest";
/// Every published release (newest first), for going back to an earlier one.
const ALL_RELEASES: &str = "https://api.github.com/repos/ronhayes/lingoplay-ai/releases?per_page=30";

/// The newest release older than `current` that has a file (and signature) for this platform: the
/// "go back to the previous version" choice.
pub fn previous(current: &str) -> Result<Update> {
    let r = http().get(ALL_RELEASES).header("Accept", "application/vnd.github+json").timeout(Duration::from_secs(20)).send()?;
    let list: Vec<serde_json::Value> = r.error_for_status()?.json()?;
    let cur = parse_version(current).ok_or_else(|| anyhow::anyhow!("bad current version {current}"))?;
    let name = asset_name();
    let mut best: Option<((u64, u64, u64), Update)> = None;
    for rel in list {
        if rel["draft"].as_bool() == Some(true) || rel["prerelease"].as_bool() == Some(true) {
            continue;
        }
        let Some(tag) = rel["tag_name"].as_str() else { continue };
        let Some(v) = parse_version(tag) else { continue };
        if v >= cur {
            continue;
        }
        let Some(assets) = rel["assets"].as_array() else { continue };
        let url_of = |n: &str| {
            assets.iter().find(|a| a["name"].as_str() == Some(n)).and_then(|a| a["browser_download_url"].as_str()).map(String::from)
        };
        let (Some(url), Some(sig_url)) = (url_of(&name), url_of(&format!("{name}.sig"))) else { continue };
        let u = Update {
            version: tag.trim_start_matches('v').to_string(),
            notes: rel["body"].as_str().unwrap_or("").chars().take(2000).collect(),
            page: rel["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string(),
            app_bundle: in_app_bundle(),
            url,
            sig_url,
        };
        if best.as_ref().is_none_or(|(bv, _)| v > *bv) {
            best = Some((v, u));
        }
    }
    best.map(|(_, u)| u).ok_or_else(|| anyhow::anyhow!("no earlier release with a file for this platform"))
}

/// Running as LingoPlay AI.app (the macOS .dmg's), not as the bare program. The app's program
/// can't be swapped for a release file: the app is signed as a whole (a new program, or the old one
/// left beside it, breaks its signature) and runs on both kinds of Mac (the release file is for
/// one). Its update is the new .dmg.
pub fn in_app_bundle() -> bool {
    std::env::current_exe().ok().is_some_and(|p| is_app_bundle_exe(&p))
}

fn is_app_bundle_exe(exe: &Path) -> bool {
    exe.to_str().is_some_and(|s| s.contains(".app/Contents/MacOS/"))
}

/// Download, verify, swap the executable. Returns the path of the new executable (to restart).
pub fn install(u: &Update) -> Result<PathBuf> {
    if in_app_bundle() {
        bail!("LingoPlay AI.app is updated with its new .dmg, from the release's page");
    }
    let c = http();
    let data = c.get(&u.url).send()?.error_for_status()?.bytes().context("download")?;
    // The release file must carry the signature this build's key expects: the same file, version and
    // SHA-256 the release workflow signed. Anything else is refused and the app is left as it is.
    let sig = c.get(&u.sig_url).send()?.error_for_status()?.text().context("signature")?;
    verify(signed_text(&asset_name(), &u.version, &data).as_bytes(), &sig, PUBLIC_KEY)
        .context("the update's signature does not match")?;
    let exe = std::env::current_exe()?;
    replace_exe(&exe, &data)?;
    Ok(exe)
}

/// Put `data` in place of the executable at `exe`: the running file is renamed (allowed on
/// Windows while it runs) and the new one written under the original name.
fn replace_exe(exe: &Path, data: &[u8]) -> Result<()> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    let tmp = exe.with_extension("new");
    std::fs::write(&tmp, data).context("write the new version")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(exe, &old).context("move the old version aside")?;
    if let Err(e) = std::fs::rename(&tmp, exe) {
        let _ = std::fs::rename(&old, exe); // put the old one back
        bail!("put the new version in place: {e}");
    }
    Ok(())
}

fn old_path(exe: &Path) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(".old");
    PathBuf::from(p)
}

/// Remove what the last update left behind.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        let _ = std::fs::remove_file(exe.with_extension("new"));
    }
}

/// Background check: on start (after a minute) and every hour; tells the window when an update exists.
pub fn run(app: AppHandle, cfg: Arc<Mutex<Config>>, found: Arc<Mutex<Option<Update>>>) {
    clean_up();
    std::thread::sleep(Duration::from_secs(60));
    loop {
        if cfg.lock().unwrap().update_check {
            if let Ok(Some(u)) = check() {
                *found.lock().unwrap() = Some(u.clone());
                let _ = app.emit("update-available", &u);
            }
        }
        std::thread::sleep(CHECK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_mac_app_from_the_bare_program() {
        use std::path::Path;
        assert!(super::is_app_bundle_exe(Path::new("/Applications/VI Translator.app/Contents/MacOS/vi-translator")));
        assert!(!super::is_app_bundle_exe(Path::new("/Users/me/Downloads/vi-translator-macos-arm64")));
        assert!(!super::is_app_bundle_exe(Path::new(r"C:\Users\me\vi-translator-windows-x64.exe")));
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("0.10.0"), Some((0, 10, 0)));
        assert!(parse_version("v1.2").is_none() && parse_version("1.2.3-beta").is_none() && parse_version("1.2.3.4").is_none());
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
    }

    fn release(tag: &str, with_sig: bool) -> serde_json::Value {
        let name = asset_name();
        let mut assets = vec![serde_json::json!({ "name": name, "browser_download_url": "https://x/bin" })];
        if with_sig {
            assets.push(serde_json::json!({ "name": format!("{name}.sig"), "browser_download_url": "https://x/sig" }));
        }
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": false, "body": "notes", "assets": assets })
    }

    #[test]
    fn only_newer_signed_releases() {
        let u = newer_release(&release("v0.2.0", true), "0.1.0").expect("newer");
        assert_eq!((u.version.as_str(), u.url.as_str(), u.sig_url.as_str()), ("0.2.0", "https://x/bin", "https://x/sig"));
        assert!(newer_release(&release("v0.1.0", true), "0.1.0").is_none(), "same version");
        assert!(newer_release(&release("v0.0.9", true), "0.1.0").is_none(), "older");
        assert!(newer_release(&release("v0.2.0", false), "0.1.0").is_none(), "no signature: no update");
        let mut pre = release("v0.2.0", true);
        pre["prerelease"] = serde_json::json!(true);
        assert!(newer_release(&pre, "0.1.0").is_none(), "pre-release");
    }

    #[test]
    fn signatures() {
        use base64::Engine;
        use ed25519_dalek::{Signer, SigningKey};
        let b64 = base64::engine::general_purpose::STANDARD;
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let public = b64.encode(key.verifying_key().to_bytes());
        let data = b"new version";
        let sig = b64.encode(key.sign(data).to_bytes());
        assert!(verify(data, &sig, &public).is_ok());
        assert!(verify(b"tampered", &sig, &public).is_err(), "changed file");
        assert!(verify(data, &sig, PUBLIC_KEY).is_err(), "signed with another key");
        assert!(verify(data, "not base64!", &public).is_err());
    }

    #[test]
    fn swaps_the_executable() {
        let dir = std::env::temp_dir().join(format!("vit-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("vi-translator.exe");
        std::fs::write(&exe, b"old").unwrap();
        replace_exe(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod openssl_signature {
    /// A file signed the way the release workflow signs (`signed_text` of it, with openssl pkeyutl
    /// -sign -rawin, base64): set VIT_SIGNED_FILE to its path (its signature is next to it,
    /// "<path>.sig", and the file keeps its release name) and VIT_SIGNED_VERSION to its version.
    #[test]
    #[ignore]
    fn verifies_with_the_built_in_key() {
        // VIT_SIGNED_FILE: a release file (its .sig next to it); VIT_SIGNED_VERSION: its version
        let path = std::env::var("VIT_SIGNED_FILE").expect("VIT_SIGNED_FILE");
        let version = std::env::var("VIT_SIGNED_VERSION").expect("VIT_SIGNED_VERSION");
        let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().to_string();
        let data = std::fs::read(&path).unwrap();
        let sig = std::fs::read_to_string(format!("{path}.sig")).unwrap();
        super::verify(super::signed_text(&name, &version, &data).as_bytes(), &sig, super::PUBLIC_KEY).unwrap();
        let mut bad = data.clone();
        bad[0] ^= 1;
        assert!(super::verify(super::signed_text(&name, &version, &bad).as_bytes(), &sig, super::PUBLIC_KEY).is_err());
    }

    #[test]
    fn a_signature_is_for_one_file_version_and_system() {
        use base64::Engine as _;
        use ed25519_dalek::Signer as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        let key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let public = b64.encode(key.verifying_key().to_bytes());
        let data = b"the new version".to_vec();
        let sig = b64.encode(key.sign(super::signed_text("vi-translator-windows-x64.exe", "1.2.0", &data).as_bytes()).to_bytes());
        let ok = |asset: &str, version: &str, data: &[u8]| super::verify(super::signed_text(asset, version, data).as_bytes(), &sig, &public).is_ok();
        assert!(ok("vi-translator-windows-x64.exe", "1.2.0", &data));
        assert!(!ok("vi-translator-linux-x64", "1.2.0", &data), "another system's file");
        assert!(!ok("vi-translator-windows-x64.exe", "1.1.0", &data), "another version");
        assert!(!ok("vi-translator-windows-x64.exe", "1.2.0", b"something else"), "another file");
        // a signature of the bare file (what a page script's is) doesn't do
        let raw = b64.encode(key.sign(&data).to_bytes());
        assert!(super::verify(super::signed_text("vi-translator-windows-x64.exe", "1.2.0", &data).as_bytes(), &raw, &public).is_err());
    }
}
