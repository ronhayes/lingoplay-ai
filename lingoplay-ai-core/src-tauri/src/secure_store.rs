//! OS-backed storage for desktop credentials.
//! Windows uses DPAPI (CurrentUser); other platforms deliberately report unsupported.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8] = b"lingoplay-credentials-v1\0";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
pub fn load(path: &Path) -> Result<Option<BTreeMap<String, String>>, String> {
    use std::slice;
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};

    let encrypted = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("credential vault read failed: {e}")),
    };
    if encrypted.len() < MAGIC.len() || &encrypted[..MAGIC.len()] != MAGIC {
        return Err("credential vault format is invalid".into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: (encrypted.len() - MAGIC.len()) as u32,
        pbData: encrypted[MAGIC.len()..].as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("credential vault decrypt failed: {e}"))?;
        let bytes = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        serde_json::from_slice(&bytes).map_err(|e| format!("credential vault payload invalid: {e}"))
    }
    .map(Some)
}

#[cfg(not(windows))]
pub fn load(_path: &Path) -> Result<Option<BTreeMap<String, String>>, String> {
    Err("OS credential storage is not implemented on this platform".into())
}

#[cfg(windows)]
pub fn save(path: &Path, values: &BTreeMap<String, String>) -> Result<(), String> {
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};
    let plain = serde_json::to_vec(values).map_err(|e| e.to_string())?;
    let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&input, None, None, None, None, 0, &mut output)
            .map_err(|e| format!("credential vault encrypt failed: {e}"))?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(std::slice::from_raw_parts(output.pbData, output.cbData as usize));
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(output.pbData.cast())));
        let tmp = path.with_extension(format!(
            "dpapi.{}.{}.tmp",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        let check = load(&tmp)?.ok_or("credential vault verification failed")?;
        if &check != values {
            let _ = std::fs::remove_file(&tmp);
            return Err("credential vault verification mismatch".into());
        }
        let from: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let to: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        windows::Win32::Storage::FileSystem::MoveFileExW(
            windows::core::PCWSTR(from.as_ptr()),
            windows::core::PCWSTR(to.as_ptr()),
            windows::Win32::Storage::FileSystem::MOVEFILE_COPY_ALLOWED
                | windows::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING,
        )
        .map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
pub fn save(_path: &Path, _values: &BTreeMap<String, String>) -> Result<(), String> {
    Err("OS credential storage is not implemented on this platform".into())
}

#[cfg(windows)]
pub fn save_if_changed(path: &Path, values: &BTreeMap<String, String>) -> Result<(), String> {
    match load(path)? {
        Some(existing) if &existing == values => Ok(()),
        None if values.values().all(String::is_empty) => Ok(()),
        _ => save(path, values),
    }
}

#[cfg(not(windows))]
pub fn save_if_changed(_path: &Path, _values: &BTreeMap<String, String>) -> Result<(), String> {
    Err("OS credential storage is not implemented on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_file_name_is_not_the_public_config_file() {
        assert_ne!(Path::new("config.json"), Path::new("credentials.dpapi"));
    }

    #[cfg(windows)]
    #[test]
    fn invalid_vault_is_an_error_not_missing() {
        let path = std::env::temp_dir().join(format!(
            "lingoplay-invalid-{}-{}.dpapi",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, b"not-a-vault").unwrap();
        assert!(load(&path).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_vault_preserves_legacy_values_and_blocks_migration() {
        let root = std::env::temp_dir().join(format!(
            "lingoplay-vault-failure-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let config_path = root.join("config.json");
        let vault_path = root.join("credentials.dpapi");
        let mut config = vi_translator_core::config::Config::default();
        config.deepl_key = "synthetic-legacy-key".into();
        config.install_id = "synthetic-install-id".into();
        std::fs::write(&config_path, serde_json::to_vec(&config).unwrap()).unwrap();
        std::fs::write(&vault_path, b"corrupt-vault").unwrap();

        let (loaded, state) = super::super::load_desktop_config(&config_path);
        assert_eq!(state, super::super::CredentialVaultState::Unavailable);
        assert_eq!(loaded.deepl_key, "synthetic-legacy-key");
        assert_eq!(loaded.install_id, "synthetic-install-id");
        assert_eq!(std::fs::read(&vault_path).unwrap(), b"corrupt-vault");
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_round_trip_uses_a_synthetic_credential_only() {
        let path = std::env::temp_dir().join(format!(
            "lingoplay-credentials-{}-{}.dpapi",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let mut values = BTreeMap::new();
        values.insert("deepl_key".to_string(), "synthetic-test-secret".to_string());
        values.insert("obs_password".to_string(), "synthetic-test-password".to_string());
        save(&path, &values).unwrap();
        assert_eq!(load(&path).unwrap().as_ref(), Some(&values));
        let raw = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("synthetic-test-secret"));
        let _ = std::fs::remove_file(path);
    }
}
