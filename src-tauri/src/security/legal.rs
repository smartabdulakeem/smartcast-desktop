use crate::security::constant_time_eq;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CURRENT_POLICY_VERSION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalDocuments {
    pub policy_version: i32,
    pub terms_title: String,
    pub terms_body: String,
    pub privacy_title: String,
    pub privacy_body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalInfo {
    pub documents: LegalDocuments,
    pub accepted_version: i32,
    pub requires_acceptance: bool,
}

pub fn get_legal_documents() -> LegalDocuments {
    LegalDocuments {
        policy_version: CURRENT_POLICY_VERSION,
        terms_title: "SmartCast Desktop Terms of Use".to_string(),
        terms_body: "\
1. Local Desktop Presenter Tool
SmartCast Desktop is a local Windows screen-recording, invisible presenter HUD, annotation, and callout presentation utility. Screen capture, audio mixing, callout decks, settings, and recordings are processed locally on your computer.

2. User Responsibility & Content Rights
You are solely responsible for the monitors, application windows, regions, camera feeds, audio, and callout text you record or share using SmartCast Desktop. Only capture or publish third-party software, media, or conversations when you have the legal right or permission to do so.

3. Capture, Audio & Phone Camera Connections
Monitor, window, and region capture, microphone/system audio capture, and optional local Wi-Fi QR or USB Android phone camera bridges are active only when you enable them. You may stop recording, disarm the overlay, or disconnect phone camera bridges at any time.

4. Pro Trial, Creator Ownership & Smart System Licensing
SmartCast Desktop includes a 3-day full-Pro free trial. You retain 100% ownership and commercial rights to all recordings and decks you create. Permanent Pro features unlock via a valid Smart System license key (`SC-...` / `SS-...`) or offline SmartCast Pro key (`SMARTCAST-PRO-...`). Keep your personal license key private; tampering with license checks or redistributing paid keys is prohibited. Full Terms, EULA & 14-Day Refund Policy: https://smartstudioo.vercel.app/legal/terms.html"
            .to_string(),
        privacy_title: "SmartCast Desktop Privacy Policy".to_string(),
        privacy_body: "\
1. Zero Telemetry & Zero Cloud Media Uploads
SmartCast Desktop does not collect analytics, crash telemetry, advertising identifiers, or usage logs. No screen video, camera frames, microphone audio, desktop audio, annotations, or callout decks leave your PC unless you manually share an exported file.

2. Local-Only Processing & Private Phone Camera Bridges
• Screen, window, region, webcam, and WASAPI audio streams are encoded directly to your chosen local Videos folder only while recording.
• Optional Wi-Fi QR WebRTC and Wired USB Android phone camera links operate strictly over your local LAN or local USB loopback (`127.0.0.1`) with per-session pairing tokens—never routed through external cloud servers.
• Optional AI camera background segmentation runs locally on-device.

3. One-Time Smart System License Verification & Local Storage
• Only when you manually activate a Smart System cloud key (`SC-*` / `SS-*`) does SmartCast perform a read-only HTTPS lookup to verify that key's status and cache the result locally for offline use.
• Settings, callout decks, and optional salted App Lock PIN hashes remain stored locally on your machine (`%APPDATA%\\SmartCast`) and can be cleared or uninstalled at any time.
• Data Protection & Rights (Nigeria NDPA 2023, GDPR & CCPA): We never sell personal data. For access, correction, or deletion requests, contact privacy@smartstudio.app. Full Privacy Policy: https://smartstudioo.vercel.app/legal/privacy.html"
            .to_string(),
    }
}

fn is_valid_pin(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn decode_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = decode_hex_nibble(bytes[i * 2])?;
        let lo = decode_hex_nibble(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn compute_pin_digest(salt_hex: &str, pin: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"smartcast-pin-v1:");
    hasher.update(salt_hex.as_bytes());
    hasher.update(b":");
    hasher.update(pin.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Validates a 4..=8 ASCII digit PIN, generates a 16-byte cryptographic salt,
/// and returns `"v1:<salt_hex>:<sha256_hex>"`.
pub fn hash_pin(pin: &str) -> Result<String, String> {
    if !is_valid_pin(pin) {
        return Err("PIN must be 4 to 8 numeric digits.".to_string());
    }
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let salt_hex = encode_hex_lower(&salt);
    let digest = compute_pin_digest(&salt_hex, pin);
    let digest_hex = encode_hex_lower(&digest);
    Ok(format!("v1:{salt_hex}:{digest_hex}"))
}

/// Verifies a candidate PIN against a stored `"v1:<salt_hex>:<sha256_hex>"` hash
/// using constant-time digest comparison.
pub fn verify_pin(pin: &str, stored_hash: &str) -> bool {
    if !is_valid_pin(pin) {
        return false;
    }
    let mut parts = stored_hash.split(':');
    let (Some(version), Some(salt_hex), Some(digest_hex), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if version != "v1"
        || salt_hex.len() != 32
        || !salt_hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return false;
    }
    let Some(expected_digest) = decode_hex_32(digest_hex) else {
        return false;
    };
    let actual_digest = compute_pin_digest(salt_hex, pin);
    constant_time_eq(&expected_digest, &actual_digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pin_hash_and_verify() {
        // Valid 4..=8 ASCII digit PINs
        let hash1 = hash_pin("2468").expect("4-digit PIN should hash");
        let hash2 = hash_pin("2468").expect("identical PIN should hash again");
        assert!(hash1.starts_with("v1:"));
        assert_ne!(hash1, hash2, "each PIN hash must use a unique random salt");
        assert!(verify_pin("2468", &hash1));
        assert!(verify_pin("2468", &hash2));
        assert!(!verify_pin("2469", &hash1));
        assert!(!verify_pin("2468 ", &hash1));

        let hash8 = hash_pin("01234567").expect("8-digit PIN should hash");
        assert!(verify_pin("01234567", &hash8));
        assert!(!verify_pin("01234568", &hash8));

        // Reject invalid lengths and non-digits
        assert!(hash_pin("").is_err());
        assert!(hash_pin("123").is_err());
        assert!(hash_pin("123456789").is_err());
        assert!(hash_pin("12a4").is_err());
        assert!(hash_pin("12 4").is_err());

        // Reject malformed stored hashes
        assert!(!verify_pin("2468", ""));
        assert!(!verify_pin("2468", "v2:aaaa:bbbb"));
        assert!(!verify_pin("2468", "v1:short:hash"));
    }

    #[test]
    fn test_legal_documents_desktop_content() {
        let docs = get_legal_documents();
        assert_eq!(docs.policy_version, CURRENT_POLICY_VERSION);
        assert!(!docs.terms_title.trim().is_empty());
        assert!(!docs.privacy_title.trim().is_empty());
        assert!(docs.terms_body.contains("SmartCast"));
        assert!(docs.privacy_body.to_lowercase().contains("telemetry"));
        assert!(
            docs.privacy_body.contains("LAN") || docs.privacy_body.contains("USB"),
            "Desktop privacy policy must cover local LAN/USB phone camera privacy"
        );
    }
}
