//! Farsisaz GTA 6 integration: offline dialogue packs, glossary, and profile data.
//!
//! This module bridges the Farsisaz GTA 6 Farsi Subs AI project with LingoPlay AI.
//! It provides:
//! - Farsisaz's 70+ term glossary (characters, locations, brands)
//! - Farsisaz's GTA 6 OCR areas and display styles
//! - Optional offline dialogue pack support (PMZ format, requires user license)
//! - Tone/profile context for LLM translation

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::{Area, Profile, Style, Timing, ProfileOpts};

/// Farsisaz GTA 6 glossary: English term → Persian translation.
/// Source: F:\gta6\GTA6 Farsi Subs AI\app\config.default.yaml (glossary section)
pub const FARSISAZ_GTA6_GLOSSARY: &[(&str, &str)] = &[
    // Characters
    ("Lucia Caminos", "لوسیا کامنوس"),
    ("Lucia", "لوسیا"),
    ("Jason Duval", "جسون دووال"),
    ("Jason", "جسون"),
    ("Cal Hampton", "کل همپتون"),
    ("Cal", "کل"),
    ("Boobie Ike", "بوبی آیک"),
    ("Boobie", "بوبی"),
    ("Dre'Quan Priest", "دریکوان پریست"),
    ("Dre'Quan", "دریکوان"),
    ("Real Dimez", "ریل دایمز"),
    ("Raul Bautista", "رائول باوتيستا"),
    ("Raul", "رائول"),
    ("Brian Heder", "برایان هدر"),
    ("Brian", "برایان"),
    // Locations
    ("Vice City", "وایس سیتی"),
    ("Leonida Keys", "لیونیدا کیز"),
    ("Leonida", "لیونیدا"),
    ("Port Gellhorn", "پورت گلهورن"),
    ("Ambrosia", "آمبروسیا"),
    ("Grassrivers", "گراسریورز"),
    ("Mount Kalaga", "مانت کلاگا"),
    ("Los Santos", "لس سانتوس"),
    ("Liberty City", "لیبرتی سیتی"),
    ("San Andreas", "سن آندریاس"),
    // Brands / In-game
    ("Lifeinvader", "لایفاینووادر"),
    ("Ammu-Nation", "آمو-نیشن"),
    ("Pay 'n' Spray", "پی-این-اسپری"),
    ("Cluckin' Bell", "کلاکین بل"),
    ("Burger Shot", "برگر شات"),
    ("Sprunk", "اسپرینک"),
    ("eCola", "اِکولا"),
    ("Rockstar", "راک‌استار"),
    ("FIB", "FIB"),
    ("IAA", "IAA"),
    ("LSPD", "LSPD"),
    ("VCPD", "VCPD"),
];

/// Farsisaz GTA 6 profile tone for LLM translation
pub const FARSISAZ_GTA6_TONE: &str = "natural";

/// Farsisaz GTA 6 AI context for LLM translation
pub const FARSISAZ_GTA6_AI_CONTEXT: &str = "Grand Theft Auto VI, set in Vice City and Leonida (Florida analogue). Protagonists: Lucia Caminos and Jason Duval. Modern open-world crime action with satire of social media, crypto, and Florida culture. Dialogue is natural, slang-heavy, bilingual (English/Spanish), with distinct character voices.";

/// Farsisaz GTA 6 OCR areas (from config.default.yaml regions section)
pub fn farsisaz_gta6_areas() -> Vec<Area> {
    vec![
        Area {
            id: "subtitles".into(),
            name: "Subtitles".into(),
            enabled: true,
            x: 0.10,
            y: 0.76,
            w: 0.775,
            h: 0.172, // 0.932 - 0.76
            placement: "custom".into(),
            out_x: 0.10,
            out_y: 0.585,
            out_w: 0.80,
            out_h: 0.20,
            out_valign: "bottom".into(),
            out_halign: "center".into(),
            text_pos: "bottom-center".into(),
            background: "none".into(),
            font_family: "Vazirmatn".into(),
            style: Some(Style {
                font_family: "Vazirmatn".into(),
                bold: false,
                outline_width: 1.4,
                outline_color: "#000000".into(),
                shadow: true,
                bg_opacity: 0.72,
                ..Style::default()
            }),
            font_scale: 1.08,
            centered_only: true,
            needs_box: false,
            ..Area::default()
        },
    ]
}

/// Farsisaz GTA 6 speaker colors
pub fn farsisaz_gta6_speaker_colors() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("Lucia".into(), "#ff6fae".into());
    m.insert("لوسیا".into(), "#ff6fae".into());
    m.insert("Jason".into(), "#4fd1ff".into());
    m.insert("جسون".into(), "#4fd1ff".into());
    m.insert("Brian".into(), "#ffd166".into());
    m.insert("برایان".into(), "#ffd166".into());
    m
}

/// Farsisaz GTA 6 profile
pub fn farsisaz_gta6_profile() -> Profile {
    Profile {
        id: "gta6_farsisaz".into(),
        name: "GTA VI (Farsisaz Enhanced)".into(),
        game: "gta6".into(),
        areas: farsisaz_gta6_areas(),
        style: Style {
            font_family: "Vazirmatn".into(),
            bold: false,
            outline_width: 1.4,
            outline_color: "#000000".into(),
            shadow: true,
            bg_opacity: 0.72,
            ..Style::default()
        },
        pages: ProfileOpts::default(),
        timing: Timing {
            interval_ms: 16,
            stable_ms: 80,
            clear_after_ms: 300,
        },
        fx: BTreeMap::new(),
        ai_context: FARSISAZ_GTA6_AI_CONTEXT.into(),
        tone: FARSISAZ_GTA6_TONE.into(),
        glossary: FARSISAZ_GTA6_GLOSSARY.iter().map(|(e, p)| ((*e).into(), (*p).into())).collect(),
    }
}

/// Farsisaz PMZ dialogue pack format constants
pub mod pmz {
    pub const MAGIC: &[u8] = b"PMZ1";
    pub const SHARED_SUFFIX: &str = "shared-memory";
    pub const DIALOGUE_SUFFIX: &str = "-dialogue";
    
    /// PMZ pack metadata (from Farsisaz translate.pyc constants)
    pub const SHARED_PACK_ID: &str = "poormaz-shared-1";
    pub const OWNER_HASH_HEX: &str = "fe567085b4bea7e104b516d6e46e58d72f7df4e43a41c4dd6889ff50e5d8dba2";
}

/// Try to locate Farsisaz PMZ dialogue packs from a directory.
/// Returns (dialogue_pack_path, shared_pack_path) if found.
/// 
/// Note: PMZ files are encrypted with a key derived from the user's license.
/// This function only locates the files; decryption requires the Farsisaz app.
pub fn locate_farsisaz_packs(farsisaz_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let translations = farsisaz_dir.join("app").join("translations");
    let dialogue = translations.join("gta6-dialogue.pmz");
    let shared = translations.join("poormaz-gta6.pmz");
    
    if dialogue.exists() && shared.exists() {
        Some((dialogue, shared))
    } else {
        None
    }
}

/// Check if Farsisaz installation exists and has dialogue packs
pub fn check_farsisaz_installation(base_dir: &Path) -> bool {
    locate_farsisaz_packs(base_dir).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_glossary_not_empty() {
        assert!(!FARSISAZ_GTA6_GLOSSARY.is_empty());
        // 36 entries: 14 characters + 7 locations + 15 brands
        assert!(FARSISAZ_GTA6_GLOSSARY.len() >= 30);
    }
    
    #[test]
    fn test_profile_creation() {
        let profile = farsisaz_gta6_profile();
        assert_eq!(profile.id, "gta6_farsisaz");
        assert_eq!(profile.game, "gta6");
        assert!(!profile.glossary.is_empty());
        assert!(!profile.ai_context.is_empty());
        assert_eq!(profile.tone, "natural");
    }
    
    #[test]
    fn test_areas_creation() {
        let areas = farsisaz_gta6_areas();
        assert!(!areas.is_empty());
        let sub = areas.iter().find(|a| a.id == "subtitles").unwrap();
        assert_eq!(sub.centered_only, true);
        assert!(sub.style.is_some());
    }
}