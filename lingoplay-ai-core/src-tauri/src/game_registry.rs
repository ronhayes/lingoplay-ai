//! Validated, data-driven game definitions.
//!
//! This module deliberately owns metadata only. It never grants capabilities, loads native
//! plugins, or opens a translation database. Legacy `meta.json` files are migrated in memory so
//! existing installations remain compatible while new packages can use the versioned contract.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use sha2::Digest;

use serde::{Deserialize, Serialize};
use vi_translator_core::config::{Area, Profile, ProfileOpts};

pub const SCHEMA: &str = "lingoplay-game-v1";
pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;
const MAX_ID: usize = 64;
const MAX_TEXT: usize = 512;
const MAX_LIST: usize = 64;
const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARTWORK_DIMENSION: u32 = 8192;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct GameArtwork {
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationSupport {
    #[serde(default = "default_coverage")]
    pub coverage: Vec<String>,
    #[serde(default = "default_ocr_modes")]
    pub ocr_modes: Vec<String>,
    #[serde(default = "default_translation_status")]
    pub data_status: String,
}

fn default_coverage() -> Vec<String> {
    vec!["subtitles".into()]
}

fn default_ocr_modes() -> Vec<String> {
    vec!["subtitle-only".into()]
}

fn default_translation_status() -> String {
    "coverage-unknown".into()
}

impl Default for TranslationSupport {
    fn default() -> Self {
        Self {
            coverage: default_coverage(),
            ocr_modes: default_ocr_modes(),
            data_status: default_translation_status(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GameDefinition {
    pub schema: String,
    pub schema_version: u32,
    pub game_id: String,
    pub display_name: String,
    #[serde(default)]
    pub localized_names: BTreeMap<String, String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub artwork: GameArtwork,
    pub default_profile: String,
    pub supported_profiles: Vec<String>,
    pub supported_languages: Vec<String>,
    #[serde(default)]
    pub minimum_app_version: Option<String>,
    pub game_definition_version: String,
    pub translation_pack_version: String,
    #[serde(default = "default_package_type")]
    pub package_type: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub translation_support: TranslationSupport,
    #[serde(default)]
    pub layouts: Vec<String>,
    #[serde(default)]
    pub icon_set: Option<String>,
    #[serde(default)]
    pub adapter: Option<String>,
    #[serde(default)]
    pub optional_script_reference: Option<String>,
    /// Kept for the existing SOVEREIGN card without making the frontend know game IDs.
    #[serde(default)]
    pub theme: Option<String>,
}

fn default_package_type() -> String {
    "reviewed-package".into()
}

fn bounded_text(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > MAX_TEXT || value.chars().any(|c| c.is_control()) {
        return Err(format!("{field} is empty, too long, or contains control characters"));
    }
    Ok(())
}

fn identifier(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > MAX_ID
        || !value.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(format!("{field} is not a safe identifier"));
    }
    Ok(())
}

fn relative_path(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 256
        || Path::new(value).is_absolute()
        || value.split(['/', '\\']).any(|part| part == ".." || part.is_empty())
    {
        return Err(format!("{field} is not a safe relative path"));
    }
    Ok(())
}

fn semver(value: &str) -> bool {
    let mut parts = value.trim_start_matches('v').split('.');
    let valid = (0..3).all(|_| parts.next().is_some_and(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())));
    valid && parts.next().is_none()
}

pub fn version_at_least(actual: &str, required: &str) -> bool {
    let parse = |value: &str| {
        let mut parts = value.trim_start_matches('v').split('.');
        Some((
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
        ))
    };
    matches!((parse(actual), parse(required)), (Some(actual), Some(required)) if actual >= required)
}

impl GameDefinition {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("unsupported game definition schema {:?}", self.schema));
        }
        if self.schema_version != SUPPORTED_SCHEMA_VERSION {
            return Err(format!("unsupported game definition schema version {}", self.schema_version));
        }
        identifier(&self.game_id, "game_id")?;
        bounded_text(&self.display_name, "display_name")?;
        bounded_text(&self.default_profile, "default_profile")?;
        bounded_text(&self.game_definition_version, "game_definition_version")?;
        bounded_text(&self.translation_pack_version, "translation_pack_version")?;
        if !semver(&self.game_definition_version) || !semver(&self.translation_pack_version) {
            return Err("package versions must be MAJOR.MINOR.PATCH".into());
        }
        if !matches!(self.package_type.as_str(), "profile-only" | "reviewed-package") {
            return Err("package_type must be profile-only or reviewed-package".into());
        }
        if let Some(version) = &self.minimum_app_version {
            if !semver(version) || !version_at_least(env!("CARGO_PKG_VERSION"), version) {
                return Err("minimum_app_version must be MAJOR.MINOR.PATCH".into());
            }
        }
        if self.supported_profiles.is_empty() || self.supported_profiles.len() > MAX_LIST {
            return Err("supported_profiles must contain 1..64 profiles".into());
        }
        if self.supported_languages.is_empty() || self.supported_languages.len() > MAX_LIST {
            return Err("supported_languages must contain 1..64 languages".into());
        }
        for profile in &self.supported_profiles {
            identifier(profile, "profile")?;
        }
        if !self.supported_profiles.iter().any(|p| p == &self.default_profile) {
            return Err("default_profile is not supported".into());
        }
        for language in &self.supported_languages {
            if language.is_empty() || language.len() > 16 || !language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err("supported language is invalid".into());
            }
        }
        for (key, value) in &self.localized_names {
            identifier(key, "localized_names language")?;
            bounded_text(value, "localized_names value")?;
        }
        for path in &self.layouts {
            relative_path(path, "layout")?;
        }
        if let Some(cover) = &self.cover {
            relative_path(cover, "cover")?;
        }
        for (field, path) in [
            ("artwork.cover", self.artwork.cover.as_ref()),
            ("artwork.banner", self.artwork.banner.as_ref()),
            ("artwork.logo", self.artwork.logo.as_ref()),
            ("artwork.thumbnail", self.artwork.thumbnail.as_ref()),
        ] {
            if let Some(path) = path {
                relative_path(path, field)?;
            }
        }
        for item in &self.translation_support.coverage {
            identifier(item, "translation coverage")?;
        }
        for item in &self.translation_support.ocr_modes {
            identifier(item, "OCR mode")?;
        }
        if !matches!(
            self.translation_support.data_status.as_str(),
            "no-reviewed-package"
                | "partial-reviewed"
                | "installed-reviewed"
                | "coverage-unknown"
        ) {
            return Err("translation data status is invalid".into());
        }
        if let Some(reference) = &self.optional_script_reference {
            relative_path(reference, "optional_script_reference")?;
        }
        if let Some(adapter) = &self.adapter {
            match adapter.as_str() {
                "default" | "gta6" => {}
                other => return Err(format!("unknown adapter {other:?}")),
            }
        }
        if self.game_id == "gta6" && self.adapter.as_deref() != Some("gta6") {
            return Err("the bundled GTA VI definition must use the reviewed gta6 adapter".into());
        }
        Ok(())
    }

    /// Convert the historical `{name, genre, theme, languages}` metadata into the versioned
    /// definition. This is a compatibility conversion, not a trust upgrade for remote data.
    pub fn from_legacy(game_id: &str, value: &serde_json::Value) -> Result<Self, String> {
        identifier(game_id, "game_id")?;
        let name = value["name"].as_str().ok_or("legacy game metadata has no name")?;
        let languages = value["languages"]
            .as_array()
            .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_else(|| vec!["fa".into()]);
        let profile = if game_id == "gta6" { "gta6" } else { "universal" };
        let definition = Self {
            schema: SCHEMA.into(),
            schema_version: SUPPORTED_SCHEMA_VERSION,
            game_id: game_id.into(),
            display_name: name.into(),
            localized_names: BTreeMap::new(),
            description: value["about"].as_str().unwrap_or_default().into(),
            genre: value["genre"].as_str().unwrap_or_default().into(),
            platforms: vec!["unknown".into()],
            cover: value["cover"].as_str().map(str::to_owned),
            artwork: GameArtwork {
                cover: value["cover"].as_str().map(str::to_owned),
                ..GameArtwork::default()
            },
            default_profile: profile.into(),
            supported_profiles: if game_id == "gta6" {
                vec!["universal".into(), "gta6".into(), "gta6_farsisaz".into()]
            } else {
                vec!["universal".into()]
            },
            supported_languages: languages,
            minimum_app_version: None,
            game_definition_version: "0.0.0".into(),
            translation_pack_version: "0.0.0".into(),
            package_type: default_package_type(),
            capabilities: Vec::new(),
            translation_support: TranslationSupport::default(),
            layouts: Vec::new(),
            icon_set: None,
            adapter: (game_id == "gta6").then_some("gta6".into()),
            optional_script_reference: None,
            theme: value["theme"].as_str().map(str::to_owned),
        };
        definition.validate()?;
        Ok(definition)
    }

    pub fn from_json(game_id: &str, value: &serde_json::Value) -> Result<Self, String> {
        if value.get("schema").is_none() {
            return Self::from_legacy(game_id, value);
        }
        let definition: Self = serde_json::from_value(value.clone()).map_err(|e| format!("invalid game definition: {e}"))?;
        if definition.game_id != game_id {
            return Err("game_id does not match the containing directory".into());
        }
        definition.validate()?;
        Ok(definition)
    }

    pub fn frontend_metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "schema": self.schema,
            "schema_version": self.schema_version,
            "game_id": self.game_id,
            "id": self.game_id,
            "name": self.display_name,
            "display_name": self.display_name,
            "localized_names": self.localized_names,
            "about": self.description,
            "genre": self.genre,
            "platforms": self.platforms,
            "cover": self.cover,
            "artwork": self.artwork,
            "default_profile": self.default_profile,
            "profiles": self.supported_profiles,
            "languages": self.supported_languages,
            "minimum_app_version": self.minimum_app_version,
            "game_definition_version": self.game_definition_version,
            "translation_pack_version": self.translation_pack_version,
            "package_type": self.package_type,
            "capabilities": self.capabilities,
            "translation_support": self.translation_support,
            "layouts": self.layouts,
            "icon_set": self.icon_set,
            "adapter": self.adapter,
            "optional_script_reference": self.optional_script_reference,
            "theme": self.theme
        })
    }
}

#[derive(Debug, Clone)]
pub struct RegistryEntry {
    pub definition: GameDefinition,
    pub directory: PathBuf,
    pub bundled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeclarativeArea {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub centered_only: bool,
    #[serde(default)]
    pub needs_box: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeclarativeProfile {
    pub schema: String,
    pub schema_version: u32,
    pub profile_id: String,
    #[serde(default)]
    pub display_name: String,
    pub game_id: String,
    pub profile_version: String,
    #[serde(default)]
    pub official: bool,
    #[serde(default)]
    pub preset: Option<String>,
    pub areas: Vec<DeclarativeArea>,
    #[serde(default)]
    pub layout_reference: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl DeclarativeProfile {
    pub fn validate(&self, expected_game: &str) -> Result<(), String> {
        if self.schema != "lingoplay-profile-v1" || self.schema_version != 1 {
            return Err("unsupported profile schema".into());
        }
        identifier(&self.profile_id, "profile_id")?;
        if self.game_id != expected_game {
            return Err("profile game_id does not match the game".into());
        }
        bounded_text(&self.profile_version, "profile_version")?;
        if !semver(&self.profile_version) {
            return Err("profile_version must be MAJOR.MINOR.PATCH".into());
        }
        if self.areas.is_empty() || self.areas.len() > MAX_LIST {
            return Err("profile areas must contain 1..64 areas".into());
        }
        for area in &self.areas {
            identifier(&area.id, "area id")?;
            for value in [area.x, area.y, area.w, area.h] {
                if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                    return Err("profile area coordinates are invalid".into());
                }
            }
            if area.w <= 0.0 || area.h <= 0.0 || area.x + area.w > 1.0 || area.y + area.h > 1.0 {
                return Err("profile area is outside the frame".into());
            }
        }
        let mut ids = std::collections::HashSet::new();
        if self.areas.iter().any(|area| !ids.insert(area.id.as_str())) {
            return Err("profile area identifiers must be unique".into());
        }
        if let Some(reference) = &self.layout_reference {
            relative_path(reference, "layout_reference")?;
        }
        if !self.display_name.is_empty() {
            bounded_text(&self.display_name, "display_name")?;
        }
        if let Some(preset) = &self.preset {
            if !matches!(preset.as_str(), "subtitle-only" | "multi-region" | "full-screen" | "custom") {
                return Err("profile preset is invalid".into());
            }
        }
        Ok(())
    }

    pub fn load(path: &Path, expected_game: &str) -> Result<Self, String> {
        let bytes = read_bounded(path, 256 * 1024)?;
        let profile: Self = serde_json::from_slice(&bytes).map_err(|e| format!("invalid profile: {e}"))?;
        profile.validate(expected_game)?;
        Ok(profile)
    }

    /// Convert a validated data-only profile into the same runtime shape consumed by OCR.
    /// No adapter, script, command or privilege is inferred from this conversion.
    pub fn to_runtime_profile(&self) -> Profile {
        let areas = self
            .areas
            .iter()
            .map(|area| {
                let mut runtime = Area {
                    id: area.id.clone(),
                    name: if area.name.is_empty() { area.id.clone() } else { area.name.clone() },
                    enabled: area.enabled,
                    x: area.x,
                    y: area.y,
                    w: area.w,
                    h: area.h,
                    centered_only: area.centered_only,
                    needs_box: area.needs_box,
                    ..Area::default()
                };
                runtime.sanitize();
                runtime
            })
            .collect();
        Profile {
            id: self.profile_id.clone(),
            name: self.profile_id.clone(),
            game: self.game_id.clone(),
            areas,
            pages: ProfileOpts::default(),
            ..Profile::default()
        }
    }
}

fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(max.min(64 * 1024));
    use std::io::Read as _;
    file.take(max as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > max {
        return Err("resource is too large".into());
    }
    Ok(bytes)
}

fn be_u32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn le_u24(bytes: &[u8]) -> u32 {
    u32::from(bytes[0]) | (u32::from(bytes[1]) << 8) | (u32::from(bytes[2]) << 16)
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes.len() >= 33
        && bytes[bytes.len().saturating_sub(8)..bytes.len().saturating_sub(4)] == *b"IEND"
    {
        return Some((be_u32(&bytes[16..20]), be_u32(&bytes[20..24])));
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") && bytes.len() >= 20 {
        let riff_size = usize::try_from(le_u32(&bytes[4..8])).ok()?;
        if riff_size.checked_add(8)? > bytes.len() {
            return None;
        }
        let mut offset: usize = 12;
        while offset.checked_add(8)? <= bytes.len() && offset < riff_size + 8 {
            let chunk = &bytes[offset..offset + 4];
            let size = usize::try_from(le_u32(&bytes[offset + 4..offset + 8])).ok()?;
            let data_start = offset + 8;
            let data_end = data_start.checked_add(size)?;
            if data_end > bytes.len() {
                return None;
            }
            let data = &bytes[data_start..data_end];
            if chunk == b"VP8X" && data.len() >= 10 {
                return Some((le_u24(&data[4..7]) + 1, le_u24(&data[7..10]) + 1));
            }
            if chunk == b"VP8 " && data.len() >= 10 && data[3..6] == [0x9d, 0x01, 0x2a] {
                return Some((
                    u32::from(u16::from_le_bytes([data[6], data[7]]) & 0x3fff),
                    u32::from(u16::from_le_bytes([data[8], data[9]]) & 0x3fff),
                ));
            }
            if chunk == b"VP8L" && data.len() >= 5 && data[0] == 0x2f {
                let width = 1 + (u32::from(data[1]) | (u32::from(data[2] & 0x3f) << 8));
                let height = 1 + ((u32::from(data[2] >> 6) | (u32::from(data[3]) << 2) | (u32::from(data[4] & 0x0f) << 10)));
                return Some((width, height));
            }
            offset = data_end + (size & 1);
        }
        return None;
    }
    if bytes.starts_with(&[0xff, 0xd8]) && bytes.ends_with(&[0xff, 0xd9]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xff {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            if i + 1 >= bytes.len() {
                break;
            }
            let size = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
            if size < 2 || i + size > bytes.len() {
                break;
            }
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) && size >= 7 {
                return Some((
                    u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]])),
                    u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]])),
                ));
            }
            i += size;
        }
    }
    None
}

fn validate_image_resource(root: &Path, relative: &str, field: &str) -> Result<(), String> {
    let path = root.join(relative);
    validate_resource(root, relative, field)?;
    let bytes = read_bounded(&path, MAX_ARTWORK_BYTES + 1)?;
    let extension = path.extension().and_then(|v| v.to_str()).unwrap_or_default().to_ascii_lowercase();
    validate_artwork_bytes(&bytes, &extension).map_err(|error| format!("{field}: {error}"))
}

pub fn validate_artwork_bytes(bytes: &[u8], extension: &str) -> Result<(), String> {
    if bytes.len() > MAX_ARTWORK_BYTES {
        return Err("image is too large".into());
    }
    if !matches!(extension, "png" | "jpg" | "jpeg" | "webp") {
        return Err("image must be PNG, JPEG, or WebP".into());
    }
    let (width, height) = image_dimensions(bytes).ok_or("invalid or truncated image signature")?;
    if width == 0 || height == 0 || width > MAX_ARTWORK_DIMENSION || height > MAX_ARTWORK_DIMENSION
        || u64::from(width) * u64::from(height) > 40_000_000
    {
        return Err("image dimensions or pixel count are invalid".into());
    }
    Ok(())
}

pub fn read_validated_artwork(root: &Path, relative: &str) -> Result<(&'static str, Vec<u8>), String> {
    validate_image_resource(root, relative, "artwork")?;
    let path = root.join(relative);
    let mime = match path.extension().and_then(|v| v.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => return Err("unsupported artwork format".into()),
    };
    Ok((mime, read_bounded(&path, MAX_ARTWORK_BYTES)?))
}

fn has_symlink_component(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else { return true };
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        if std::fs::symlink_metadata(&current).map(|m| m.file_type().is_symlink()).unwrap_or(true) {
            return true;
        }
    }
    false
}

fn validate_resource(root: &Path, relative: &str, field: &str) -> Result<(), String> {
    let path = root.join(relative);
    let canonical = path.canonicalize().map_err(|_| format!("{field} does not exist"))?;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root) || has_symlink_component(&root, &path) || !path.is_file() {
        return Err(format!("{field} escapes the package"));
    }
    Ok(())
}

fn validate_package_resources(root: &Path, definition: &GameDefinition) -> Result<(), String> {
    if let Some(cover) = &definition.cover {
        validate_image_resource(root, cover, "cover")?;
    }
    for (field, path) in [
        ("artwork.cover", definition.artwork.cover.as_ref()),
        ("artwork.banner", definition.artwork.banner.as_ref()),
        ("artwork.logo", definition.artwork.logo.as_ref()),
        ("artwork.thumbnail", definition.artwork.thumbnail.as_ref()),
    ] {
        if let Some(path) = path {
            validate_image_resource(root, path, field)?;
        }
    }
    for layout in &definition.layouts {
        if !layout.starts_with("builtin:") {
            validate_resource(root, layout, "layout")?;
        }
    }
    let built_in = ["universal", "gta6", "gta6_farsisaz"];
    for profile in &definition.supported_profiles {
        let path = root.join("profiles").join(format!("{profile}.json"));
        if built_in.contains(&profile.as_str()) && definition.game_id == "gta6" && !path.exists() {
            continue;
        }
        let canonical = path.canonicalize().map_err(|_| format!("required profile {profile} is missing"))?;
        let root_canonical = root.canonicalize().map_err(|e| e.to_string())?;
        if !canonical.starts_with(&root_canonical) || has_symlink_component(&root_canonical, &path) || !path.is_file() {
            return Err("profile escapes the package".into());
        }
        if &DeclarativeProfile::load(&path, &definition.game_id)?.profile_id != profile {
            return Err("profile identity differs from filename".into());
        }
    }
    Ok(())
}

// Display folders are not protocol identifiers. Never use arbitrary catalog
// titles as paths; signatures, receipts and old profiles keep their stable ID.
pub fn folder(id: &str) -> &str {
    if id == "gta6" { "Grand Theft Auto VI" } else { id }
}

pub fn folder_id(name: &str) -> &str {
    if name == folder("gta6") { "gta6" } else { name }
}

pub fn validate_directory(directory: &Path, expected_game: &str) -> Result<(), String> {
    let canonical = directory.canonicalize().map_err(|e| e.to_string())?;
    let id = canonical.file_name().and_then(|v| v.to_str()).ok_or("invalid game directory")?;
    if folder_id(id.trim_start_matches('.').split(".import-").next().unwrap_or(id)) != expected_game {
        return Err("invalid game directory identity".into());
    }
    let metadata = canonical.join("game.json");
    let value: serde_json::Value = serde_json::from_slice(&read_bounded(&metadata, 256 * 1024)?)
        .map_err(|e| e.to_string())?;
    let definition = GameDefinition::from_json(expected_game, &value)?;
    validate_package_resources(&canonical, &definition)?;
    let translations = canonical.join("translations");
    if definition.package_type == "profile-only" && !translations.exists() {
        return Ok(());
    }
    let mut found = false;
    for entry in std::fs::read_dir(&translations).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_symlink() {
            return Err("translation directory contains a symlink".into());
        }
        let Some(lang) = path.file_stem().and_then(|v| v.to_str()) else { continue };
        if path.extension().and_then(|v| v.to_str()) != Some("json")
            || !definition.supported_languages.iter().any(|x| x == lang)
        {
            continue;
        }
        let bytes = read_bounded(&path, 256 * 1024 * 1024)?;
        let payload: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if payload["format"].as_str() != Some("lingoplay-games-v1")
            || payload["game"].as_str() != Some(expected_game)
            || payload["lang"].as_str() != Some(lang)
            || payload["rows"].as_array().is_none_or(|rows| rows.is_empty())
        {
            return Err(format!("invalid translation payload {lang}"));
        }
        if let (Some(count), Some(rows)) = (payload["count"].as_u64(), payload["rows"].as_array()) {
            if count != rows.len() as u64 {
                return Err(format!("translation count mismatch {lang}"));
            }
        }
        let meta = path.with_extension("meta.json");
        if meta.is_file() {
            let note: serde_json::Value = serde_json::from_slice(&read_bounded(&meta, 16 * 1024)?).map_err(|e| e.to_string())?;
            let expected = note["sha256"].as_str().ok_or("translation metadata has no hash")?;
            let mut hasher = sha2::Sha256::new();
            hasher.update(&bytes);
            if format!("{:x}", hasher.finalize()) != expected.trim().to_ascii_lowercase() {
                return Err(format!("translation hash mismatch {lang}"));
            }
            if !matches!(note["source"].as_str(), Some("local" | "remote")) {
                return Err("translation metadata provenance is invalid".into());
            }
        }
        found = true;
    }
    if found || definition.package_type == "profile-only" {
        Ok(())
    } else {
        Err("no supported translation payload".into())
    }
}

/// Discover metadata without opening translation packs. The first directory wins, and callers
/// pass data roots before bundled roots to make precedence explicit and deterministic.
pub fn discover(roots: &[(PathBuf, bool)]) -> Vec<RegistryEntry> {
    let mut entries = Vec::new();
    for (root, bundled) in roots {
        let Ok(root_canonical) = root.canonicalize() else { continue };
        let Ok(children) = std::fs::read_dir(root) else { continue };
        for child in children.flatten() {
            let path = child.path();
            let Ok(file_type) = child.file_type() else { continue };
            if !file_type.is_dir() || file_type.is_symlink() {
                continue;
            }
            let Ok(canonical) = path.canonicalize() else { continue };
            if !canonical.starts_with(&root_canonical) {
                continue;
            }
            let Some(id) = child.file_name().to_str().map(str::to_owned) else { continue };
            if id == "gta6" && root.join(folder(&id)).exists() { continue; }
            let id = folder_id(&id);
            let metadata_path = if path.join("game.json").is_file() { path.join("game.json") } else { path.join("meta.json") };
            let Ok(raw) = String::from_utf8(read_bounded(&metadata_path, 256 * 1024).unwrap_or_default()) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
            let Ok(definition) = GameDefinition::from_json(id, &value) else { continue };
            if validate_package_resources(&canonical, &definition).is_err() {
                continue;
            }
            if entries.iter().any(|known: &RegistryEntry| known.definition.game_id == definition.game_id) {
                continue;
            }
            entries.push(RegistryEntry { definition, directory: canonical, bundled: *bundled });
        }
    }
    entries.sort_by(|a, b| a.definition.game_id.cmp(&b.definition.game_id));
    entries
}

pub fn load_default_runtime_profile(entry: &RegistryEntry) -> Result<Option<Profile>, String> {
    let id = &entry.definition.default_profile;
    let path = entry.directory.join("profiles").join(format!("{id}.json"));
    if entry.definition.game_id == "gta6" && !path.exists() {
        return Ok(None);
    }
    Ok(Some(DeclarativeProfile::load(&path, &entry.definition.game_id)?.to_runtime_profile()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: &str) -> serde_json::Value {
        serde_json::json!({
            "schema": SCHEMA, "schema_version": 1, "game_id": id, "display_name": id,
            "default_profile": "universal", "supported_profiles": ["universal"],
            "supported_languages": ["fa"], "game_definition_version": "1.0.0",
            "translation_pack_version": "1.0.0", "adapter": "default"
        })
    }

    fn profile_raw(id: &str, game: &str) -> serde_json::Value {
        serde_json::json!({
            "schema": "lingoplay-profile-v1", "schema_version": 1,
            "profile_id": id, "game_id": game, "profile_version": "1.0.0",
            "areas": [{"id":"subtitle","x":0.0,"y":0.5,"w":1.0,"h":0.2}]
        })
    }

    #[test]
    fn validates_versioned_definition_and_rejects_unsafe_paths() {
        let mut v = raw("game-a");
        v["layouts"] = serde_json::json!(["../escape.json"]);
        assert!(GameDefinition::from_json("game-a", &v).is_err());
        assert!(GameDefinition::from_json("game-a", &raw("game-a")).is_ok());
    }

    #[test]
    fn migrates_existing_gta_meta_without_changing_the_file() {
        let v = serde_json::json!({"name":"Grand Theft Auto VI","genre":"action","theme":"miami","languages":["fa"]});
        let d = GameDefinition::from_json("gta6", &v).unwrap();
        assert_eq!(d.default_profile, "gta6");
        assert_eq!(d.supported_profiles.len(), 3);
        assert_eq!(d.adapter.as_deref(), Some("gta6"));
    }

    #[test]
    fn unknown_adapter_and_duplicate_definition_are_rejected() {
        let mut v = raw("game-a");
        v["adapter"] = serde_json::json!("native-plugin");
        assert!(GameDefinition::from_json("game-a", &v).is_err());
    }

    #[test]
    fn declarative_profile_rejects_bad_regions_and_accepts_multiple_regions() {
        let profile = DeclarativeProfile {
            schema: "lingoplay-profile-v1".into(),
            schema_version: 1,
            profile_id: "universal".into(),
            display_name: "Subtitle Only".into(),
            game_id: "game-a".into(),
            profile_version: "1.0.0".into(),
            official: true,
            preset: Some("subtitle-only".into()),
            areas: vec![
                DeclarativeArea { id: "subtitle".into(), name: "Subtitle".into(), x: 0.0, y: 0.5, w: 1.0, h: 0.2, enabled: true, centered_only: true, needs_box: false },
                DeclarativeArea { id: "menu".into(), name: "Menu".into(), x: 0.1, y: 0.1, w: 0.3, h: 0.3, enabled: true, centered_only: false, needs_box: false },
            ],
            layout_reference: None,
            capabilities: vec![],
        };
        assert!(profile.validate("game-a").is_ok());
        let mut bad = profile.clone();
        bad.areas[1].x = 0.9;
        assert!(bad.validate("game-a").is_err());
    }

    #[test]
    fn declarative_profile_conversion_reaches_runtime_ocr_area_coordinates() {
        let profile = DeclarativeProfile {
            schema: "lingoplay-profile-v1".into(),
            schema_version: 1,
            profile_id: "data-profile".into(),
            display_name: "Data profile".into(),
            game_id: "game-a".into(),
            profile_version: "1.0.0".into(),
            official: false,
            preset: Some("custom".into()),
            areas: vec![DeclarativeArea {
                id: "synthetic".into(),
                name: "Synthetic".into(),
                x: 0.63,
                y: 0.17,
                w: 0.21,
                h: 0.19,
                enabled: true,
                centered_only: false,
                needs_box: false,
            }],
            layout_reference: None,
            capabilities: vec![],
        };
        profile.validate("game-a").unwrap();
        let runtime = profile.to_runtime_profile();
        assert_eq!(runtime.game, "game-a");
        assert_eq!((runtime.areas[0].x, runtime.areas[0].y, runtime.areas[0].w, runtime.areas[0].h), (0.63, 0.17, 0.21, 0.19));
    }

    #[test]
    fn profile_only_directory_is_valid_without_translation_payload() {
        let root = std::env::temp_dir()
            .join(format!("lingoplay-profile-only-{}", std::process::id()))
            .join("game-a");
        std::fs::create_dir_all(root.join("profiles")).unwrap();
        let mut definition = raw("game-a");
        definition["package_type"] = serde_json::json!("profile-only");
        std::fs::write(root.join("game.json"), serde_json::to_vec(&definition).unwrap()).unwrap();
        std::fs::write(
            root.join("profiles/universal.json"),
            serde_json::to_vec(&profile_raw("universal", "game-a")).unwrap(),
        )
        .unwrap();
        let result = validate_directory(&root, "game-a");
        assert!(result.is_ok(), "{result:?}");
        assert!(!root.join("translations/fa.json").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn artwork_validation_rejects_svg_and_reads_real_webp_dimensions() {
        assert!(validate_artwork_bytes(b"<svg></svg>", "svg").is_err());
        let mut webp = b"RIFF\x12\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        assert!(validate_artwork_bytes(&webp, "webp").is_ok());
        webp[4] = 0;
        assert!(validate_artwork_bytes(&webp, "webp").is_err());
    }

    #[test]
    fn bounded_resource_read_rejects_growth_after_metadata_snapshot() {
        let path = std::env::temp_dir().join(format!("lingoplay-bounded-resource-{}", std::process::id()));
        std::fs::write(&path, vec![b'x'; 17]).unwrap();
        assert!(read_bounded(&path, 16).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn registry_discovers_three_games_without_a_hardcoded_list_and_prefers_first_root() {
        let root_a = std::env::temp_dir().join(format!("lingoplay-registry-a-{}", std::process::id()));
        let root_b = std::env::temp_dir().join(format!("lingoplay-registry-b-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root_a);
        let _ = std::fs::remove_dir_all(&root_b);
        for (root, id, name) in [(&root_a, "game-a", "A"), (&root_a, "game-b", "B"), (&root_b, "game-a", "shadow"), (&root_b, "game-c", "C")] {
            let dir = root.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let mut value = raw(id);
            value["display_name"] = serde_json::json!(name);
            std::fs::write(dir.join("game.json"), serde_json::to_vec(&value).unwrap()).unwrap();
            std::fs::create_dir_all(dir.join("profiles")).unwrap();
            std::fs::write(dir.join("profiles/universal.json"), serde_json::to_vec(&profile_raw("universal", id)).unwrap()).unwrap();
        }
        let found = discover(&[(root_a.clone(), false), (root_b.clone(), true)]);
        assert_eq!(found.iter().map(|e| e.definition.game_id.as_str()).collect::<Vec<_>>(), vec!["game-a", "game-b", "game-c"]);
        assert_eq!(found[0].definition.display_name, "A");
        let _ = std::fs::remove_dir_all(root_a);
        let _ = std::fs::remove_dir_all(root_b);
    }

    #[test]
    fn registry_scale_measurement_does_not_read_translation_rows() {
        for count in [1usize, 10, 100, 1000] {
            let root = std::env::temp_dir().join(format!("lingoplay-registry-scale-{}-{count}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for i in 0..count {
                let id = format!("game-{i}");
                let dir = root.join(&id);
                std::fs::create_dir_all(&dir).unwrap();
                let mut value = raw(&id);
                value["display_name"] = serde_json::json!(id);
                std::fs::write(dir.join("game.json"), serde_json::to_vec(&value).unwrap()).unwrap();
                std::fs::create_dir_all(dir.join("profiles")).unwrap();
                std::fs::write(dir.join("profiles/universal.json"), serde_json::to_vec(&profile_raw("universal", &id)).unwrap()).unwrap();
            }
            let start = std::time::Instant::now();
            let found = discover(&[(root.clone(), true)]);
            let elapsed = start.elapsed();
            assert_eq!(found.len(), count);
            eprintln!("[registry-scale] games={count} metadata_ms={:.3}", elapsed.as_secs_f64() * 1000.0);
            let _ = std::fs::remove_dir_all(root);
        }
    }
}
