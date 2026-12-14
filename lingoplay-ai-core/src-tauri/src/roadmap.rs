//! Read-only Coming Soon roadmap metadata.
//!
//! The roadmap is deliberately metadata only. It never describes an installed package, a
//! translation database, an executable adapter, or a release date, and it is kept separate from
//! the validated game registry so a roadmap entry can never become playable by accident.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "lingoplay-roadmap-v1";
pub const SUPPORTED_SCHEMA_VERSION: u32 = 1;
pub const EMBEDDED: &str = include_str!("../../../lingoplay-translations/roadmap.json");

const MAX_GAMES: usize = 100;
const MAX_ID: usize = 64;
const MAX_TITLE: usize = 200;
const MAX_SHORT: usize = 120;
const MAX_NOTE: usize = 280;
const MAX_SOURCES: usize = 8;
const LANGS: [&str; 3] = ["fa", "en", "ar"];
const PLATFORMS: [&str; 7] = ["pc", "ps4", "ps5", "xbox-one", "xbox-series", "switch", "switch2"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RoadmapGame {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub edition: String,
    pub genre: BTreeMap<String, String>,
    #[serde(default)]
    pub note: BTreeMap<String, String>,
    pub platforms: Vec<String>,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Roadmap {
    pub schema: String,
    pub schema_version: u32,
    pub verified_at: String,
    pub games: Vec<RoadmapGame>,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID
        && value.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && value.ends_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !value.contains("--")
}

fn text_bounded(value: &str, field: &str, max: usize, required: bool) -> Result<(), String> {
    if required && value.trim().is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if value.chars().count() > max {
        return Err(format!("{field} exceeds {max} characters"));
    }
    if value.chars().any(|c| c.is_control()) {
        return Err(format!("{field} contains control characters"));
    }
    Ok(())
}

fn valid_source(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    !host.is_empty()
        && host.contains('.')
        && !host.starts_with('.')
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Roadmap {
    pub fn from_json(raw: &str) -> Result<Self, String> {
        let roadmap: Roadmap = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        roadmap.validate()?;
        Ok(roadmap)
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("unsupported roadmap schema: {}", self.schema));
        }
        if self.schema_version != SUPPORTED_SCHEMA_VERSION {
            return Err("unsupported roadmap schema version".into());
        }
        text_bounded(&self.verified_at, "verified_at", MAX_SHORT, true)?;
        if self.games.is_empty() || self.games.len() > MAX_GAMES {
            return Err("roadmap must contain a bounded number of games".into());
        }
        let mut ids = HashSet::new();
        for game in &self.games {
            if !valid_id(&game.id) {
                return Err(format!("invalid roadmap id: {}", game.id));
            }
            if !ids.insert(game.id.as_str()) {
                return Err(format!("duplicate roadmap id: {}", game.id));
            }
            text_bounded(&game.display_name, "display_name", MAX_TITLE, true)?;
            text_bounded(&game.edition, "edition", MAX_SHORT, false)?;
            for lang in LANGS {
                let value = game
                    .genre
                    .get(lang)
                    .ok_or_else(|| format!("{} is missing the {lang} genre", game.id))?;
                text_bounded(value, "genre", MAX_SHORT, true)?;
                if let Some(note) = game.note.get(lang) {
                    text_bounded(note, "note", MAX_NOTE, false)?;
                }
            }
            if game.genre.keys().any(|k| !LANGS.contains(&k.as_str())) {
                return Err(format!("{} has an unsupported genre language", game.id));
            }
            if game.note.keys().any(|k| !LANGS.contains(&k.as_str())) {
                return Err(format!("{} has an unsupported note language", game.id));
            }
            if game.platforms.is_empty() || game.platforms.len() > PLATFORMS.len() {
                return Err(format!("{} must list at least one platform", game.id));
            }
            let mut seen = HashSet::new();
            for platform in &game.platforms {
                if !PLATFORMS.contains(&platform.as_str()) {
                    return Err(format!("{} lists an unsupported platform", game.id));
                }
                if !seen.insert(platform.as_str()) {
                    return Err(format!("{} lists a platform twice", game.id));
                }
            }
            if game.sources.is_empty() || game.sources.len() > MAX_SOURCES {
                return Err(format!("{} must list an official source", game.id));
            }
            if !game.sources.iter().all(|s| valid_source(s)) {
                return Err(format!("{} has an invalid source URL", game.id));
            }
        }
        Ok(())
    }
}

/// Parses the embedded roadmap. A malformed file is a build-time regression, not a user error,
/// so the caller surfaces an empty list and the frontend shows a neutral unavailable state.
pub fn embedded() -> Vec<RoadmapGame> {
    Roadmap::from_json(EMBEDDED)
        .map(|roadmap| roadmap.games)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_roadmap_parses_and_is_unique() {
        let roadmap = Roadmap::from_json(EMBEDDED).expect("embedded roadmap validates");
        assert_eq!(roadmap.schema, SCHEMA);
        assert!(!roadmap.games.is_empty());
        assert!(roadmap.games.iter().all(|g| g.id != "gta6"));
        let ids: HashSet<_> = roadmap.games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids.len(), roadmap.games.len());
    }

    #[test]
    fn roadmap_rejects_execution_and_release_claims() {
        for field in ["\"adapter\": \"x\",", "\"release_date\": \"2026-01-01\",", "\"translation_support\": {},", "\"package\": {},"] {
            let raw = format!(
                "{{\"schema\":\"{SCHEMA}\",\"schema_version\":1,\"verified_at\":\"2026-12-09\",\"games\":[{{\"id\":\"demo\",\"display_name\":\"Demo\",\"genre\":{{\"fa\":\"الف\",\"en\":\"A\",\"ar\":\"أ\"}},\"platforms\":[\"pc\"],\"sources\":[\"https://example.com\"],{field}}}]}}"
            );
            assert!(Roadmap::from_json(&raw).is_err(), "{field} must be rejected");
        }
    }

    #[test]
    fn roadmap_rejects_bad_platform_and_missing_language() {
        let bad_platform = format!(
            "{{\"schema\":\"{SCHEMA}\",\"schema_version\":1,\"verified_at\":\"2026-12-09\",\"games\":[{{\"id\":\"demo\",\"display_name\":\"Demo\",\"genre\":{{\"fa\":\"الف\",\"en\":\"A\",\"ar\":\"أ\"}},\"platforms\":[\"dreamcast\"],\"sources\":[\"https://example.com\"]}}]}}"
        );
        assert!(Roadmap::from_json(&bad_platform).is_err());
        let missing = format!(
            "{{\"schema\":\"{SCHEMA}\",\"schema_version\":1,\"verified_at\":\"2026-12-09\",\"games\":[{{\"id\":\"demo\",\"display_name\":\"Demo\",\"genre\":{{\"en\":\"A\",\"ar\":\"أ\"}},\"platforms\":[\"pc\"],\"sources\":[\"https://example.com\"]}}]}}"
        );
        assert!(Roadmap::from_json(&missing).is_err());
    }

    #[test]
    fn roadmap_serializes_without_execution_fields() {
        let json = serde_json::to_string(&Roadmap::from_json(EMBEDDED).unwrap()).unwrap();
        for forbidden in ["adapter", "release_date", "translation_support", "package"] {
            assert!(!json.contains(forbidden), "{forbidden} leaked into roadmap output");
        }
    }
}
