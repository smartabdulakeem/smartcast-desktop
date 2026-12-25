use crate::storage::settings::write_utf8_atomically;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

pub const CURRENT_SCHEMA_VERSION: u32 = 1;
pub const MIN_HOLD_SECONDS: f32 = 1.0;
pub const MAX_HOLD_SECONDS: f32 = 60.0;

pub const DEFAULT_POSITION: &str = "bottom";
pub const DEFAULT_THEME: &str = "dark_glass";
pub const DEFAULT_ANIMATION: &str = "pop";

const SEED_MARKER_FILE: &str = ".seeded";
const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_position() -> String {
    DEFAULT_POSITION.to_string()
}

fn default_theme() -> String {
    DEFAULT_THEME.to_string()
}

fn default_animation() -> String {
    DEFAULT_ANIMATION.to_string()
}

/// Single portable callout card inside a `v1` `CalloutDeck`.
/// Wire-compatible with SmartCast Android `CalloutDeckModels.kt`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalloutCard {
    pub id: String,
    pub text: String,
    #[serde(default = "default_position")]
    pub position: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub hold_seconds: Option<f32>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default = "default_animation")]
    pub animation: String,
    #[serde(default)]
    pub loop_animation: bool,
}

/// Portable `v1` callout deck shared between SmartCast Android and SmartCast Desktop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalloutDeck {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub deck_id: String,
    pub title: String,
    #[serde(default)]
    pub updated_at: String,
    pub cards: Vec<CalloutCard>,
}

fn normalize_wire_token(raw: &str) -> String {
    raw.trim().replace(['-', ' '], "_").to_ascii_lowercase()
}

pub fn normalize_position(raw: &str) -> &'static str {
    match normalize_wire_token(raw).as_str() {
        "top" => "top",
        "center" => "center",
        "bottom" => "bottom",
        _ => DEFAULT_POSITION,
    }
}

pub fn normalize_theme(raw: &str) -> &'static str {
    match normalize_wire_token(raw).as_str() {
        "dark_glass" => "dark_glass",
        "light_card" => "light_card",
        "accent_pill" => "accent_pill",
        "tajweed_gold" => "tajweed_gold",
        _ => DEFAULT_THEME,
    }
}

pub fn normalize_animation(raw: &str) -> &'static str {
    match normalize_wire_token(raw).as_str() {
        "pop" => "pop",
        "typewriter" => "typewriter",
        "word_spotlight" => "word_spotlight",
        "pulse_loop" => "pulse_loop",
        "float_bounce" => "float_bounce",
        "kinetic_drop" => "kinetic_drop",
        "focus_part" => "focus_part",
        _ => DEFAULT_ANIMATION,
    }
}

pub fn clamp_hold_seconds(value: Option<f32>) -> Option<f32> {
    value.and_then(|v| {
        if v.is_finite() {
            Some(v.clamp(MIN_HOLD_SECONDS, MAX_HOLD_SECONDS))
        } else {
            None
        }
    })
}

pub fn is_valid_deck_id(deck_id: &str) -> bool {
    let trimmed = deck_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed == "." || trimmed.contains("..") {
        return false;
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') || trimmed.contains(':') {
        return false;
    }
    true
}

fn normalize_and_validate_deck(mut deck: CalloutDeck) -> Result<CalloutDeck, String> {
    if deck.schema_version != CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported schemaVersion {}; expected {}.",
            deck.schema_version, CURRENT_SCHEMA_VERSION
        ));
    }

    let trimmed_id = deck.deck_id.trim().to_string();
    if !is_valid_deck_id(&trimmed_id) {
        return Err("Deck deckId must be non-empty and must not contain path separators or traversal segments.".to_string());
    }
    deck.deck_id = trimmed_id;

    let trimmed_title = deck.title.trim().to_string();
    if trimmed_title.is_empty() {
        return Err("Deck title must not be blank.".to_string());
    }
    deck.title = trimmed_title;

    if deck.cards.is_empty() {
        return Err("Deck must contain at least one card.".to_string());
    }

    if deck.updated_at.trim().is_empty() {
        deck.updated_at = Utc::now().to_rfc3339();
    }

    for (idx, card) in deck.cards.iter_mut().enumerate() {
        if card.text.trim().is_empty() {
            return Err(format!("Card at index {idx} has blank text."));
        }
        if card.id.trim().is_empty() {
            card.id = format!("card-{}", Uuid::new_v4());
        }
        card.position = normalize_position(&card.position).to_string();
        card.theme = normalize_theme(&card.theme).to_string();
        card.animation = normalize_animation(&card.animation).to_string();
        card.hold_seconds = clamp_hold_seconds(card.hold_seconds);
    }

    Ok(deck)
}

/// Decodes and validates a portable `v1` CalloutDeck JSON document (Android & Desktop compatible).
pub fn decode_v1_json(raw: &str) -> Result<CalloutDeck, String> {
    if raw.trim().is_empty() {
        return Err("Deck JSON must not be blank.".to_string());
    }
    let parsed: CalloutDeck =
        serde_json::from_str(raw).map_err(|err| format!("Malformed deck JSON: {err}"))?;
    normalize_and_validate_deck(parsed)
}

/// Encodes a `CalloutDeck` to pretty-printed UTF-8 `v1` JSON.
pub fn encode_v1_json(deck: &CalloutDeck) -> Result<String, String> {
    let normalized = normalize_and_validate_deck(deck.clone())?;
    serde_json::to_string_pretty(&normalized)
        .map_err(|err| format!("Failed to encode deck JSON: {err}"))
}

/// Builds the default bilingual English + Quranic Arabic starter deck seeded on first launch.
pub fn default_starter_deck() -> CalloutDeck {
    CalloutDeck {
        schema_version: CURRENT_SCHEMA_VERSION,
        deck_id: "smartcast-starter-bilingual".to_string(),
        title: "SmartCast Starter — English & القرآن الكريم".to_string(),
        updated_at: "2026-12-25T00:00:00Z".to_string(),
        cards: vec![
            CalloutCard {
                id: "starter-1".to_string(),
                text: "Welcome to **SmartCast Desktop** — Invisible Controls, Crystal Teaching".to_string(),
                position: "bottom".to_string(),
                theme: "dark_glass".to_string(),
                hold_seconds: Some(5.0),
                badge: Some("Intro".to_string()),
                animation: "pop".to_string(),
                loop_animation: false,
            },
            CalloutCard {
                id: "starter-2".to_string(),
                text: "بِسْمِ **اللَّهِ** الرَّحْمَٰنِ الرَّحِيمِ".to_string(),
                position: "bottom".to_string(),
                theme: "dark_glass".to_string(),
                hold_seconds: Some(6.0),
                badge: Some("القرآن • Arabic".to_string()),
                animation: "pop".to_string(),
                loop_animation: false,
            },
            CalloutCard {
                id: "starter-3".to_string(),
                text: "نۡ **تنوين** — Notice the clear pronunciation rule".to_string(),
                position: "top".to_string(),
                theme: "accent_pill".to_string(),
                hold_seconds: Some(5.0),
                badge: Some("Tajweed Tip".to_string()),
                animation: "pop".to_string(),
                loop_animation: false,
            },
        ],
    }
}

fn is_direct_safe_ascii_name(deck_id: &str) -> bool {
    if deck_id.is_empty() || deck_id.len() > 120 {
        return false;
    }
    let mut chars = deck_id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return false;
    }
    let stem = deck_id.split('.').next().unwrap_or(deck_id).to_ascii_uppercase();
    !WINDOWS_RESERVED_NAMES.contains(&stem.as_str())
}

/// Deterministic FNV-1a 64-bit hex suffix for non-ASCII or reserved deck IDs.
fn short_stable_hash(value: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in value.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:012x}")
}

/// File-backed local repository storing one UTF-8 `<safeName>.json` file per `CalloutDeck`.
#[derive(Debug, Clone)]
pub struct DeckStore {
    dir: PathBuf,
}

impl DeckStore {
    pub fn new(dir: PathBuf) -> DeckStore {
        DeckStore { dir }
    }

    fn safe_deck_path(&self, deck_id: &str) -> Result<PathBuf, String> {
        if !is_valid_deck_id(deck_id) {
            return Err(format!("Invalid deckId: {deck_id}"));
        }
        let base_name = if is_direct_safe_ascii_name(deck_id) {
            deck_id.to_string()
        } else {
            let slug: String = deck_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let trimmed = slug.trim_matches('_');
            let prefix = if trimmed.is_empty() {
                "deck"
            } else {
                &trimmed[..trimmed.len().min(40)]
            };
            format!("{prefix}_{}", short_stable_hash(deck_id))
        };
        let candidate = self.dir.join(format!("{base_name}.json"));
        if candidate.parent() != Some(self.dir.as_path()) {
            return Err("Resolved deck path escapes decks directory.".to_string());
        }
        Ok(candidate)
    }

    fn mark_seeded(&self) {
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(self.dir.join(SEED_MARKER_FILE), b"1");
    }

    /// Loads all valid `v1` decks sorted by `updatedAt` desc, `title` asc, `deckId` asc.
    /// Seeds the default bilingual English + Quranic Arabic starter deck if the store is fresh/empty.
    pub fn load_all(&self) -> Vec<CalloutDeck> {
        let mut loaded: HashMap<String, CalloutDeck> = HashMap::new();
        let mut found_json_file = false;

        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_json = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("json"))
                    .unwrap_or(false);
                if !path.is_file() || !is_json {
                    continue;
                }
                found_json_file = true;
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(deck) = decode_v1_json(&raw) {
                        loaded.insert(deck.deck_id.clone(), deck);
                    }
                }
            }
        }

        if !found_json_file && !self.dir.join(SEED_MARKER_FILE).exists() {
            let starter = default_starter_deck();
            if let Ok(saved) = self.save_deck(starter.clone()) {
                return vec![saved];
            }
            return vec![starter];
        }

        let mut decks: Vec<CalloutDeck> = loaded.into_values().collect();
        decks.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.deck_id.cmp(&b.deck_id))
        });
        decks
    }

    pub fn save_deck(&self, deck: CalloutDeck) -> Result<CalloutDeck, String> {
        let normalized = normalize_and_validate_deck(deck)?;
        let target = self.safe_deck_path(&normalized.deck_id)?;
        let encoded = encode_v1_json(&normalized)?;
        write_utf8_atomically(&self.dir, &target, "deck", &encoded)?;
        self.mark_seeded();
        Ok(normalized)
    }

    pub fn delete_deck(&self, deck_id: &str) -> Result<bool, String> {
        let target = self.safe_deck_path(deck_id)?;
        if !target.exists() {
            return Ok(false);
        }
        fs::remove_file(&target)
            .map_err(|err| format!("Failed to delete deck {deck_id}: {err}"))?;
        self.mark_seeded();
        Ok(true)
    }

    pub fn import_json(&self, raw: &str) -> Result<CalloutDeck, String> {
        let decoded = decode_v1_json(raw)?;
        self.save_deck(decoded)
    }

    pub fn export_json(&self, deck_id: &str) -> Result<String, String> {
        let target = self.safe_deck_path(deck_id)?;
        let raw = fs::read_to_string(&target)
            .map_err(|_| format!("Deck not found: {deck_id}"))?;
        let deck = decode_v1_json(&raw)?;
        encode_v1_json(&deck)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let path = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_decode_android_v1_deck_json_round_trip() {
        let android_json = r#"{
            "schemaVersion": 1,
            "deckId": "android-tajweed-01",
            "title": "أحكام النون الساكنة — Tajweed Lesson 1",
            "updatedAt": "2026-12-18T01:19:00Z",
            "cards": [
                {
                    "id": "card-1",
                    "text": "نۡ **تنوين** — إظهار حلقي",
                    "position": "TOP",
                    "theme": "TAJWEED-GOLD",
                    "holdSeconds": 120.0,
                    "badge": "Tajweed",
                    "animation": "Focus-Part",
                    "loopAnimation": true
                },
                {
                    "id": "card-2",
                    "text": "Key rule: Notice the clear pronunciation",
                    "position": "dark_unknown_pos",
                    "theme": "dark-glass",
                    "holdSeconds": 0.25
                }
            ]
        }"#;

        let decoded = decode_v1_json(android_json).expect("decode valid android v1 deck");
        assert_eq!(decoded.schema_version, 1);
        assert_eq!(decoded.deck_id, "android-tajweed-01");
        assert_eq!(decoded.cards.len(), 2);

        let c1 = &decoded.cards[0];
        assert_eq!(c1.text, "نۡ **تنوين** — إظهار حلقي");
        assert_eq!(c1.position, "top");
        assert_eq!(c1.theme, "tajweed_gold");
        assert_eq!(c1.animation, "focus_part");
        assert!(c1.loop_animation);
        assert!((c1.hold_seconds.unwrap() - MAX_HOLD_SECONDS).abs() < 1e-5);

        let c2 = &decoded.cards[1];
        assert_eq!(c2.position, "bottom");
        assert_eq!(c2.theme, "dark_glass");
        assert_eq!(c2.animation, "pop");
        assert!(!c2.loop_animation);
        assert!((c2.hold_seconds.unwrap() - MIN_HOLD_SECONDS).abs() < 1e-5);

        let reencoded = encode_v1_json(&decoded).expect("encode v1 deck");
        assert!(reencoded.contains("\"schemaVersion\": 1"));
        assert!(reencoded.contains("\"deckId\": \"android-tajweed-01\""));
        assert!(reencoded.contains("\"holdSeconds\""));
        assert!(reencoded.contains("\"loopAnimation\": true"));
        assert!(reencoded.contains("\"tajweed_gold\""));

        let round_tripped = decode_v1_json(&reencoded).expect("decode reencoded deck");
        assert_eq!(decoded, round_tripped);

        // Reject unsupported schemaVersion: 2
        let v2_json = r#"{
            "schemaVersion": 2,
            "deckId": "future-deck",
            "title": "Future",
            "updatedAt": "2026-12-25T00:00:00Z",
            "cards": [{ "id": "c1", "text": "Hi" }]
        }"#;
        assert!(decode_v1_json(v2_json).is_err());

        // Reject empty cards array
        let empty_cards_json = r#"{
            "schemaVersion": 1,
            "deckId": "empty-deck",
            "title": "Empty",
            "updatedAt": "2026-12-25T00:00:00Z",
            "cards": []
        }"#;
        assert!(decode_v1_json(empty_cards_json).is_err());

        // Reject blank deckId, blank title, blank card text, and malformed JSON
        assert!(decode_v1_json("{malformed").is_err());
        assert!(decode_v1_json("   ").is_err());
        let blank_text_json = r#"{
            "schemaVersion": 1,
            "deckId": "d1",
            "title": "Valid",
            "updatedAt": "2026-12-25T00:00:00Z",
            "cards": [{ "id": "c1", "text": "   " }]
        }"#;
        assert!(decode_v1_json(blank_text_json).is_err());
    }

    #[test]
    fn test_deck_store_crud_and_default_seed() {
        let tmp = TempDirGuard::new("smartcast-decks");
        let store = DeckStore::new(tmp.0.clone());

        // First load on empty directory seeds a bilingual English + Quranic Arabic starter deck
        let seeded = store.load_all();
        assert_eq!(seeded.len(), 1);
        assert_eq!(seeded[0].schema_version, 1);
        assert!(!seeded[0].cards.is_empty());
        assert!(
            seeded[0]
                .cards
                .iter()
                .any(|c| c.text.chars().any(|ch| ('\u{0600}'..='\u{06FF}').contains(&ch))),
            "Starter deck should include Quranic Arabic text"
        );
        assert!(
            seeded[0]
                .cards
                .iter()
                .any(|c| c.text.chars().any(|ch| ch.is_ascii_alphabetic())),
            "Starter deck should include English text"
        );

        // Save a new deck and verify persistence across reload
        let custom = CalloutDeck {
            schema_version: 1,
            deck_id: "lesson-physics-01".to_string(),
            title: "Physics Walkthrough".to_string(),
            updated_at: "2026-12-25T10:00:00Z".to_string(),
            cards: vec![CalloutCard {
                id: "p1".to_string(),
                text: "F = m × a".to_string(),
                position: "TOP".to_string(),
                theme: "DARK-GLASS".to_string(),
                hold_seconds: Some(4.5),
                badge: Some("Formula".to_string()),
                animation: "pop".to_string(),
                loop_animation: false,
            }],
        };

        let saved = store.save_deck(custom).expect("save custom deck");
        assert_eq!(saved.cards[0].position, "top");
        assert_eq!(saved.cards[0].theme, "dark_glass");

        let after_save = store.load_all();
        assert_eq!(after_save.len(), 2);
        assert!(after_save.iter().any(|d| d.deck_id == "lesson-physics-01"));

        // Export & re-import with new ID
        let exported = store
            .export_json("lesson-physics-01")
            .expect("export custom deck");
        let imported = store
            .import_json(&exported.replace("lesson-physics-01", "lesson-physics-copy"))
            .expect("import deck json");
        assert_eq!(imported.deck_id, "lesson-physics-copy");
        assert_eq!(store.load_all().len(), 3);

        // Reject path-traversal deck IDs
        let mut evil = saved.clone();
        evil.deck_id = "../escape".to_string();
        assert!(store.save_deck(evil).is_err());

        // Delete existing & non-existing decks
        assert!(store.delete_deck("lesson-physics-01").expect("delete custom"));
        assert!(store
            .delete_deck("lesson-physics-copy")
            .expect("delete copy"));
        assert!(!store.delete_deck("nonexistent-deck").expect("delete missing"));
        let after_delete = store.load_all();
        assert_eq!(after_delete.len(), 1);
        assert_ne!(after_delete[0].deck_id, "lesson-physics-01");
    }
}
