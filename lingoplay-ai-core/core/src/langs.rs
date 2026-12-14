//! Target languages. Most game-source languages are left out because players can switch the
//! game to them, but English is included as a passthrough/original-text output for capture-card
//! and debug workflows. The rest are languages the games don't ship with.

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug)]
pub struct Lang {
    /// our id (ISO 639-1, "fil" for Filipino)
    pub code: &'static str,
    pub name: &'static str,
    pub native: &'static str,
    /// written right to left
    pub rtl: bool,
    pub google: &'static str,
    pub azure: &'static str,
    pub deepl: &'static str,
    pub libre: &'static str,
    /// free offline model (Hugging Face repo with an ONNX export of OPUS-MT), if there is one
    pub local: Option<&'static str>,
    /// fonts for this script, after the user's chosen font (CSS list)
    pub fonts: &'static str,
}

const PERSIAN: &str = "\"Vazirmatn\", \"Shabnam\", Tahoma, sans-serif";

macro_rules! lang {
    ($code:literal, $name:literal, $native:literal, $rtl:literal, $g:literal, $az:literal, $dl:literal, $lb:literal, $local:expr, $fonts:expr) => {
        Lang { code: $code, name: $name, native: $native, rtl: $rtl, google: $g, azure: $az, deepl: $dl, libre: $lb, local: $local, fonts: $fonts }
    };
}

pub const LANGS: [Lang; 1] = [
    lang!("fa", "Persian", "فارسی", true, "fa", "fa", "FA", "fa", Some("Xenova/nllb-200-distilled-600M"), PERSIAN),
];

/// The language for a code (Arabic for an unknown one).
pub fn get(code: &str) -> &'static Lang {
    LANGS.iter().find(|l| l.code == code).unwrap_or(&LANGS[0])
}

/// True when the selected output should keep the original English text.
pub fn is_english_output(code: &str) -> bool {
    code == "en"
}

/// Letters each language needs (a font with all of them can write it).
pub const NEEDS: [(&str, &[u32]); 1] = [
    ("fa", &[0x0639, 0x067E, 0x06AF]),  // ع پ گ
];

