use crate::security::constant_time_eq;
use crate::storage::settings::AppSettings;
use chrono::DateTime;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const PRO_PRICE_DISPLAY: &str = "₦20,000";
pub const TRIAL_DURATION_DAYS: i64 = 3;
pub const TRIAL_DURATION_MS: i64 = 259_200_000;
pub const PAYSTACK_PURCHASE_URL: &str = "https://smartstudioo.vercel.app/app.html?slug=smartcast";

const CLOCK_ROLLBACK_GRACE_MS: i64 = 300_000; // 5 minutes
const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const HMAC_SECRET: &str = "smartcast-v1.1-offline-hmac-2026-tajweed-pro";
const FIRESTORE_COLLECTION_URL: &str =
    "https://firestore.googleapis.com/v1/projects/the-reading-blueprints-3745d/databases/(default)/documents/smart_system_licenses";
const CLOUD_TIMEOUT_SECS: u64 = 8;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessTier {
    PaidPro,
    FreeTrial,
    FreeExpired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProEntitlements {
    pub is_pro: bool,
    pub can_use_phone_camera_bridges: bool,
    pub can_use_all_capture_modes: bool,
    pub can_use_reaction_camera: bool,
    pub can_use_ai_background_removal: bool,
    pub can_use_advanced_text_animations: bool,
    pub can_use_tajweed_gold_theme: bool,
    pub can_use_app_lock: bool,
    pub access_tier: AccessTier,
    pub trial_remaining_ms: i64,
    pub trial_remaining_label: String,
    pub is_cloud_license: bool,
    pub pro_price_display: String,
    pub paystack_purchase_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LicenseVerificationResult {
    #[serde(rename_all = "camelCase")]
    Valid {
        normalized_key: String,
        payload: String,
        is_cloud_key: bool,
        expires_at_epoch_ms: i64,
    },
    #[serde(rename_all = "camelCase")]
    Invalid { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CloudLicenseResult {
    #[serde(rename_all = "camelCase")]
    Valid {
        normalized_key: String,
        expires_at_epoch_ms: i64,
        tier: String,
        recipient_name: String,
    },
    #[serde(rename_all = "camelCase")]
    Invalid { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseActivationOutcome {
    pub activated: bool,
    pub normalized_key: String,
    pub is_cloud_key: bool,
    pub expires_at_epoch_ms: i64,
    pub tier: String,
    pub recipient_name: String,
    pub message: String,
    pub entitlements: ProEntitlements,
}

/// Dual-anchor helper syncing `firstLaunchEpochMs` with Windows Registry
/// (`HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs`) so deleting
/// `settings.json` cannot reset the 3-day free trial.
pub struct TrialAnchor;

#[cfg(target_os = "windows")]
impl TrialAnchor {
    const REGISTRY_SUBKEY: &'static str = r"Software\SmartStudio\SmartCast";
    const REGISTRY_VALUE_NAME: &'static str = "FirstLaunchEpochMs";

    pub fn read_registry() -> Option<i64> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let key = hkcu.open_subkey(Self::REGISTRY_SUBKEY).ok()?;
        if let Ok(val) = key.get_value::<u64, _>(Self::REGISTRY_VALUE_NAME) {
            if val > 0 && val <= i64::MAX as u64 {
                return Some(val as i64);
            }
        }
        if let Ok(raw) = key.get_value::<String, _>(Self::REGISTRY_VALUE_NAME) {
            if let Ok(val) = raw.trim().parse::<i64>() {
                if val > 0 {
                    return Some(val);
                }
            }
        }
        None
    }

    pub fn write_registry(epoch_ms: i64) -> Result<(), String> {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;

        if epoch_ms <= 0 {
            return Err("Trial anchor timestamp must be positive.".to_string());
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(Self::REGISTRY_SUBKEY)
            .map_err(|err| format!("Unable to open/create trial anchor registry key: {err}"))?;
        key.set_value(Self::REGISTRY_VALUE_NAME, &(epoch_ms as u64))
            .map_err(|err| format!("Unable to write trial anchor registry value: {err}"))?;
        Ok(())
    }

    pub fn read_or_init(settings_ts: i64, now_epoch_ms: i64) -> i64 {
        let reg_ts = Self::read_registry();
        let anchor = resolve_first_launch_epoch_ms(settings_ts, reg_ts, now_epoch_ms);
        if anchor > 0 && reg_ts != Some(anchor) {
            let _ = Self::write_registry(anchor);
        }
        anchor
    }
}

#[cfg(not(target_os = "windows"))]
impl TrialAnchor {
    pub fn read_registry() -> Option<i64> {
        None
    }

    pub fn write_registry(_epoch_ms: i64) -> Result<(), String> {
        Ok(())
    }

    pub fn read_or_init(settings_ts: i64, now_epoch_ms: i64) -> i64 {
        resolve_first_launch_epoch_ms(settings_ts, None, now_epoch_ms)
    }
}

fn is_base32_byte(b: u8) -> bool {
    matches!(b, b'A'..=b'Z' | b'2'..=b'7')
}

fn is_base32_8(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(is_base32_byte)
}

fn is_key_separator(b: u8) -> bool {
    matches!(b, b'-' | b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn encode_base32_first_5_bytes(bytes: &[u8]) -> String {
    debug_assert!(bytes.len() >= 5);
    let mut buffer: u32 = 0;
    let mut bits_left: u32 = 0;
    let mut out = String::with_capacity(8);
    for &byte in &bytes[..5] {
        buffer = (buffer << 8) | (byte as u32);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1F) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    out
}

fn normalize_payload_to_base32(payload: &str) -> String {
    let trimmed = payload.trim().to_uppercase();
    let cleaned = if trimmed.is_empty() {
        "OWNER".to_string()
    } else {
        trimmed
    };
    if is_base32_8(&cleaned) {
        return cleaned;
    }
    let hash = Sha256::digest(cleaned.as_bytes());
    encode_base32_first_5_bytes(&hash)
}

fn compute_signature(base32_payload: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(HMAC_SECRET.as_bytes()).expect("HMAC accepts any key length");
    mac.update(b"SMARTCAST-PRO:");
    mac.update(base32_payload.as_bytes());
    let digest = mac.finalize().into_bytes();
    encode_base32_first_5_bytes(&digest)
}

/// Matches `^SMARTCAST[\s-]*PRO[\s-]*([A-Z2-7]{8})[\s-]*([A-Z2-7]{8})$` on an already
/// trimmed and uppercased string, returning `(payload, provided_sig)`.
fn parse_offline_key_parts(normalized: &str) -> Option<(&str, &str)> {
    let bytes = normalized.as_bytes();
    let mut pos = 0usize;

    if !bytes[pos..].starts_with(b"SMARTCAST") {
        return None;
    }
    pos += "SMARTCAST".len();

    while pos < bytes.len() && is_key_separator(bytes[pos]) {
        pos += 1;
    }

    if !bytes[pos..].starts_with(b"PRO") {
        return None;
    }
    pos += "PRO".len();

    while pos < bytes.len() && is_key_separator(bytes[pos]) {
        pos += 1;
    }

    if pos + 8 > bytes.len() || !bytes[pos..pos + 8].iter().copied().all(is_base32_byte) {
        return None;
    }
    let payload = &normalized[pos..pos + 8];
    pos += 8;

    while pos < bytes.len() && is_key_separator(bytes[pos]) {
        pos += 1;
    }

    if pos + 8 != bytes.len() || !bytes[pos..pos + 8].iter().copied().all(is_base32_byte) {
        return None;
    }
    let provided_sig = &normalized[pos..pos + 8];

    Some((payload, provided_sig))
}

pub fn generate_offline_key(payload: &str) -> String {
    let base32_payload = normalize_payload_to_base32(payload);
    let sig = compute_signature(&base32_payload);
    format!("SMARTCAST-PRO-{base32_payload}-{sig}")
}

pub fn verify_offline_key(raw_key: &str) -> LicenseVerificationResult {
    if raw_key.trim().is_empty() {
        return LicenseVerificationResult::Invalid {
            reason: "License key is blank.".to_string(),
        };
    }

    let normalized_input = raw_key.trim().to_uppercase();
    let Some((payload, provided_sig)) = parse_offline_key_parts(&normalized_input) else {
        return LicenseVerificationResult::Invalid {
            reason: "Malformed SmartCast Pro license key format.".to_string(),
        };
    };

    let expected_sig = compute_signature(payload);
    if constant_time_eq(expected_sig.as_bytes(), provided_sig.as_bytes()) {
        LicenseVerificationResult::Valid {
            normalized_key: format!("SMARTCAST-PRO-{payload}-{provided_sig}"),
            payload: payload.to_string(),
            is_cloud_key: false,
            expires_at_epoch_ms: 0,
        }
    } else {
        LicenseVerificationResult::Invalid {
            reason: "Invalid SmartCast Pro license signature.".to_string(),
        }
    }
}

pub fn normalize_smart_system_key(raw_key: &str) -> String {
    raw_key
        .trim()
        .to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

/// Matches `^(SC|SS)-[A-Z0-9]+-[A-Z0-9]+-[A-F0-9]{6,}$` after normalization.
pub fn looks_like_smart_system_key(raw_key: &str) -> bool {
    let normalized = normalize_smart_system_key(raw_key);
    let mut parts = normalized.split('-');
    let (Some(prefix), Some(tier), Some(duration), Some(code), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };

    matches!(prefix, "SC" | "SS")
        && !tier.is_empty()
        && tier
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'0'..=b'9'))
        && !duration.is_empty()
        && duration
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'0'..=b'9'))
        && code.len() >= 6
        && code
            .bytes()
            .all(|b| matches!(b, b'A'..=b'F' | b'0'..=b'9'))
}

fn read_firestore_string<'a>(
    fields: &'a serde_json::Map<String, serde_json::Value>,
    field_name: &str,
) -> &'a str {
    fields
        .get(field_name)
        .and_then(|v| v.as_object())
        .and_then(|obj| obj.get("stringValue"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn parse_expiration_epoch_ms(raw: &str) -> Option<i64> {
    if raw.is_empty() || raw.eq_ignore_ascii_case("lifetime") || raw.eq_ignore_ascii_case("null") {
        return Some(0);
    }
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

pub fn parse_firestore_license_document(
    raw_json: &str,
    requested_key: &str,
    now_epoch_ms: i64,
) -> CloudLicenseResult {
    let normalized_requested = normalize_smart_system_key(requested_key);
    let root = match serde_json::from_str::<serde_json::Value>(raw_json) {
        Ok(val) if val.is_object() => val,
        _ => {
            return CloudLicenseResult::Invalid {
                reason: "Invalid response from Smart System.".to_string(),
            }
        }
    };

    let Some(fields) = root.get("fields").and_then(|v| v.as_object()) else {
        return CloudLicenseResult::Invalid {
            reason: "Malformed Smart System license record.".to_string(),
        };
    };

    let doc_key = read_firestore_string(fields, "license_key").to_uppercase();
    if doc_key != normalized_requested {
        return CloudLicenseResult::Invalid {
            reason: "License key mismatch in Smart System record.".to_string(),
        };
    }

    let status = read_firestore_string(fields, "status").to_lowercase();
    if status != "active" {
        let reason = match status.as_str() {
            "revoked" => "This Smart System license key has been revoked.".to_string(),
            "expired" => "This Smart System license key has expired.".to_string(),
            other => format!("This license key is currently inactive ({other})."),
        };
        return CloudLicenseResult::Invalid { reason };
    }

    let app_id = read_firestore_string(fields, "app_id").to_lowercase();
    let scope = read_firestore_string(fields, "scope").to_lowercase();
    let is_master_flag = fields
        .get("is_master")
        .and_then(|v| v.as_object())
        .and_then(|obj| obj.get("booleanValue"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // Strict Smart System app-scope validation: cross-app access requires explicit server-issued
    // `app_id == "smartstudio" | "all"`, `scope == "all"`, or `is_master == true` (never a raw key prefix alone).
    let is_master_pass =
        app_id == "smartstudio" || app_id == "all" || scope == "all" || is_master_flag;
    if app_id != "smartcast" && !is_master_pass {
        return CloudLicenseResult::Invalid {
            reason: format!("This license key belongs to another SmartStudio app ({app_id})."),
        };
    }

    let expires_at_raw = read_firestore_string(fields, "expires_at").trim();
    let Some(expires_at_epoch_ms) = parse_expiration_epoch_ms(expires_at_raw) else {
        return CloudLicenseResult::Invalid {
            reason: "Unrecognized expiration date on license key.".to_string(),
        };
    };

    if expires_at_epoch_ms > 0 && now_epoch_ms >= expires_at_epoch_ms {
        return CloudLicenseResult::Invalid {
            reason: "This Smart System license key has expired.".to_string(),
        };
    }

    let tier_raw = read_firestore_string(fields, "tier").trim();
    let tier = if tier_raw.is_empty() {
        "pro".to_string()
    } else {
        tier_raw.to_lowercase()
    };

    let recipient_raw = read_firestore_string(fields, "recipient_name").trim();
    let recipient_name = if recipient_raw.is_empty() {
        "SmartCast Pro Creator".to_string()
    } else {
        recipient_raw.to_string()
    };

    CloudLicenseResult::Valid {
        normalized_key: normalized_requested,
        expires_at_epoch_ms,
        tier,
        recipient_name,
    }
}

fn percent_encode_path_segment(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    encoded
}

pub async fn verify_cloud_key(raw_key: &str, now_epoch_ms: i64) -> CloudLicenseResult {
    let normalized = normalize_smart_system_key(raw_key);
    if !looks_like_smart_system_key(&normalized) {
        return CloudLicenseResult::Invalid {
            reason: "Key format must be SC-PRO-3650D-XXXXXX (Smart System / Paystack) or SMARTCAST-PRO-XXXXXXXX-XXXXXXXX.".to_string(),
        };
    }

    let encoded_key = percent_encode_path_segment(&normalized);
    let endpoint = format!("{FIRESTORE_COLLECTION_URL}/{encoded_key}");

    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(CLOUD_TIMEOUT_SECS))
        .timeout(Duration::from_secs(CLOUD_TIMEOUT_SECS))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return CloudLicenseResult::Invalid {
                reason: "Could not initialize secure Smart System client.".to_string(),
            }
        }
    };

    let response = match client
        .get(&endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(_) => {
            return CloudLicenseResult::Invalid {
                reason: "Could not reach Smart System. Check your internet connection and try again."
                    .to_string(),
            }
        }
    };

    match response.status() {
        reqwest::StatusCode::OK => match response.text().await {
            Ok(body) => parse_firestore_license_document(&body, &normalized, now_epoch_ms),
            Err(_) => CloudLicenseResult::Invalid {
                reason: "Invalid response from Smart System.".to_string(),
            },
        },
        reqwest::StatusCode::NOT_FOUND => CloudLicenseResult::Invalid {
            reason: "License key not found in Smart System. Double-check your key and try again."
                .to_string(),
        },
        status => CloudLicenseResult::Invalid {
            reason: format!(
                "Smart System returned status {}. Please try again shortly.",
                status.as_u16()
            ),
        },
    }
}

/// Resolves the canonical `firstLaunchEpochMs` anchor from `%APPDATA%\SmartCast\settings.json`
/// and Windows Registry `HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs`.
/// Always preserves the earliest positive anchor so deleting or editing `settings.json` cannot
/// extend or reset the 3-day free trial.
pub fn resolve_first_launch_epoch_ms(
    settings_ts: i64,
    registry_ts: Option<i64>,
    now_epoch_ms: i64,
) -> i64 {
    let settings_valid = (settings_ts > 0).then_some(settings_ts);
    let registry_valid = registry_ts.filter(|&ts| ts > 0);
    match (settings_valid, registry_valid) {
        (Some(s), Some(r)) => s.min(r),
        (Some(s), None) => s,
        (None, Some(r)) => r,
        (None, None) => now_epoch_ms.max(0),
    }
}

pub fn compute_trial_remaining_ms(first_launch_epoch_ms: i64, now_epoch_ms: i64) -> i64 {
    if first_launch_epoch_ms <= 0 {
        return 0;
    }
    // Guard against manual backward device clock tampering (> 5 min before install timestamp)
    if now_epoch_ms < first_launch_epoch_ms.saturating_sub(CLOCK_ROLLBACK_GRACE_MS) {
        return 0;
    }
    let elapsed = now_epoch_ms.saturating_sub(first_launch_epoch_ms).max(0);
    TRIAL_DURATION_MS.saturating_sub(elapsed).max(0)
}

pub fn format_trial_remaining(remaining_ms: i64) -> String {
    if remaining_ms <= 0 {
        return "Trial ended".to_string();
    }
    let total_minutes = (remaining_ms.saturating_add(59_999) / 60_000).max(1);
    let days = total_minutes / (24 * 60);
    let hours = (total_minutes % (24 * 60)) / 60;
    let mins = total_minutes % 60;
    if days > 0 {
        format!("{days}d {hours}h left")
    } else if hours > 0 {
        format!("{hours}h {mins}m left")
    } else {
        format!("{mins}m left")
    }
}

fn build_entitlements(
    is_pro: bool,
    access_tier: AccessTier,
    trial_remaining_ms: i64,
    is_cloud_license: bool,
) -> ProEntitlements {
    ProEntitlements {
        is_pro,
        can_use_phone_camera_bridges: true,
        can_use_all_capture_modes: true,
        can_use_reaction_camera: is_pro,
        can_use_ai_background_removal: is_pro,
        can_use_advanced_text_animations: is_pro,
        can_use_tajweed_gold_theme: is_pro,
        can_use_app_lock: is_pro,
        access_tier,
        trial_remaining_ms,
        trial_remaining_label: format_trial_remaining(trial_remaining_ms),
        is_cloud_license,
        pro_price_display: PRO_PRICE_DISPLAY.to_string(),
        paystack_purchase_url: PAYSTACK_PURCHASE_URL.to_string(),
    }
}

pub fn resolve_entitlements(
    settings: &AppSettings,
    anchor_epoch_ms: i64,
    now_epoch_ms: i64,
) -> ProEntitlements {
    // 1. Offline HMAC Pro key
    if matches!(
        verify_offline_key(&settings.pro_license_key),
        LicenseVerificationResult::Valid { .. }
    ) {
        return build_entitlements(true, AccessTier::PaidPro, 0, false);
    }

    // Resolve earliest dual-anchored launch timestamp for both trial and clock-rollback guards
    let effective_anchor = resolve_first_launch_epoch_ms(
        settings.first_launch_epoch_ms,
        (anchor_epoch_ms > 0).then_some(anchor_epoch_ms),
        0,
    );
    let clock_rolled_back = effective_anchor > 0
        && now_epoch_ms < effective_anchor.saturating_sub(CLOCK_ROLLBACK_GRACE_MS);

    // 2. Cached Smart System Cloud key (`SC-...` or `SS-...` master pass)
    let cloud_key = settings.cached_cloud_license_key.trim();
    if !cloud_key.is_empty() && looks_like_smart_system_key(cloud_key) {
        let exp = settings.cached_cloud_expires_at_epoch_ms;
        let not_expired = (exp == 0) || (!clock_rolled_back && now_epoch_ms < exp);
        if not_expired {
            return build_entitlements(true, AccessTier::PaidPro, 0, true);
        }
    }

    // 3. 3-Day (72-hour) Free Trial from earliest dual-anchored launch timestamp
    let trial_remaining = compute_trial_remaining_ms(effective_anchor, now_epoch_ms);
    if trial_remaining > 0 {
        return build_entitlements(true, AccessTier::FreeTrial, trial_remaining, false);
    }

    build_entitlements(false, AccessTier::FreeExpired, 0, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firestore_doc(
        license_key: &str,
        status: &str,
        app_id: &str,
        expires_at: &str,
        tier: &str,
        recipient_name: &str,
    ) -> String {
        format!(
            r#"{{
                "name": "projects/the-reading-blueprints-3745d/databases/(default)/documents/smart_system_licenses/{license_key}",
                "fields": {{
                    "license_key": {{ "stringValue": "{license_key}" }},
                    "status": {{ "stringValue": "{status}" }},
                    "app_id": {{ "stringValue": "{app_id}" }},
                    "expires_at": {{ "stringValue": "{expires_at}" }},
                    "tier": {{ "stringValue": "{tier}" }},
                    "recipient_name": {{ "stringValue": "{recipient_name}" }}
                }}
            }}"#
        )
    }

    #[test]
    fn test_offline_hmac_matches_android_vector() {
        // Exact Android vector generated by ProLicenseManager.kt for payload "Y4V3LZ44"
        let android_vector = "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7";
        assert_eq!(generate_offline_key("Y4V3LZ44"), android_vector);
        assert_eq!(
            verify_offline_key(android_vector),
            LicenseVerificationResult::Valid {
                normalized_key: android_vector.to_string(),
                payload: "Y4V3LZ44".to_string(),
                is_cloud_key: false,
                expires_at_epoch_ms: 0,
            }
        );

        // Case-insensitive and whitespace/hyphen-tolerant input normalizes cleanly
        assert_eq!(
            verify_offline_key("  smartcast pro y4v3lz44  e5g2qfp7 "),
            LicenseVerificationResult::Valid {
                normalized_key: android_vector.to_string(),
                payload: "Y4V3LZ44".to_string(),
                is_cloud_key: false,
                expires_at_epoch_ms: 0,
            }
        );

        // Non-Base32 payload ("OWNER") hashes via SHA-256 -> first 5 bytes Base32 -> 8 chars
        let owner_key = generate_offline_key("OWNER");
        assert!(owner_key.starts_with("SMARTCAST-PRO-"));
        assert_eq!(owner_key.len(), "SMARTCAST-PRO-XXXXXXXX-XXXXXXXX".len());
        assert!(matches!(
            verify_offline_key(&owner_key),
            LicenseVerificationResult::Valid { .. }
        ));
        // Empty payload defaults to "OWNER"
        assert_eq!(generate_offline_key("   "), owner_key);

        // Reject tampered signature, malformed key, and blank key
        assert!(matches!(
            verify_offline_key("SMARTCAST-PRO-Y4V3LZ44-E5G2QFP6"),
            LicenseVerificationResult::Invalid { .. }
        ));
        assert!(matches!(
            verify_offline_key("NOT-A-VALID-KEY"),
            LicenseVerificationResult::Invalid { .. }
        ));
        assert!(matches!(
            verify_offline_key("   "),
            LicenseVerificationResult::Invalid { .. }
        ));
    }

    #[test]
    fn test_firestore_parser_handles_active_revoked_expired_wrong_app_and_master_pass() {
        let now_ms = 1_780_000_000_000i64; // 2026-05-29

        // Key normalization & detection
        assert_eq!(
            normalize_smart_system_key("  sc pro 3650d abc123 "),
            "SC-PRO-3650D-ABC123"
        );
        assert!(looks_like_smart_system_key("SC-PRO-3650D-ABC123"));
        assert!(looks_like_smart_system_key("SS-MASTER-3650D-ABCDEF"));
        assert!(!looks_like_smart_system_key(
            "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7"
        ));
        assert!(!looks_like_smart_system_key("SC-PRO-3650D-12345")); // < 6 hex chars

        // 1. Active lifetime smartcast key
        let active_doc = firestore_doc(
            "SC-PRO-3650D-ABCDEF",
            "active",
            "smartcast",
            "Lifetime",
            "pro",
            "Ustadh Bilal",
        );
        assert_eq!(
            parse_firestore_license_document(&active_doc, "sc-pro-3650d-abcdef", now_ms),
            CloudLicenseResult::Valid {
                normalized_key: "SC-PRO-3650D-ABCDEF".to_string(),
                expires_at_epoch_ms: 0,
                tier: "pro".to_string(),
                recipient_name: "Ustadh Bilal".to_string(),
            }
        );

        // 2. Active SmartStudio Master Pass (`SS-*` with `app_id = "smartstudio"`)
        let master_doc = firestore_doc(
            "SS-MASTER-3650D-ABCDEF",
            "active",
            "smartstudio",
            "2030-01-01T00:00:00Z",
            "master",
            "Founder",
        );
        match parse_firestore_license_document(&master_doc, "SS-MASTER-3650D-ABCDEF", now_ms) {
            CloudLicenseResult::Valid {
                normalized_key,
                expires_at_epoch_ms,
                tier,
                recipient_name,
            } => {
                assert_eq!(normalized_key, "SS-MASTER-3650D-ABCDEF");
                assert!(expires_at_epoch_ms > now_ms);
                assert_eq!(tier, "master");
                assert_eq!(recipient_name, "Founder");
            }
            other => panic!("expected Valid master pass, got {other:?}"),
        }

        // 3. Revoked key
        let revoked_doc = firestore_doc(
            "SC-PRO-3650D-ABCDEF",
            "revoked",
            "smartcast",
            "Lifetime",
            "pro",
            "Test",
        );
        match parse_firestore_license_document(&revoked_doc, "SC-PRO-3650D-ABCDEF", now_ms) {
            CloudLicenseResult::Invalid { reason } => {
                assert!(reason.to_lowercase().contains("revoked"), "reason: {reason}");
            }
            other => panic!("expected Invalid revoked, got {other:?}"),
        }

        // 4. Expired RFC3339 date
        let expired_doc = firestore_doc(
            "SC-PRO-3650D-ABCDEF",
            "active",
            "smartcast",
            "2025-01-01T00:00:00Z",
            "pro",
            "Test",
        );
        match parse_firestore_license_document(&expired_doc, "SC-PRO-3650D-ABCDEF", now_ms) {
            CloudLicenseResult::Invalid { reason } => {
                assert!(reason.to_lowercase().contains("expired"), "reason: {reason}");
            }
            other => panic!("expected Invalid expired, got {other:?}"),
        }

        // 5. Wrong app (`siteest`) — even with an `SS-` prefix, without explicit master scope/flag it MUST be rejected
        let wrong_app_doc = firestore_doc(
            "SC-PRO-3650D-ABCDEF",
            "active",
            "siteest",
            "Lifetime",
            "pro",
            "Test",
        );
        match parse_firestore_license_document(&wrong_app_doc, "SC-PRO-3650D-ABCDEF", now_ms) {
            CloudLicenseResult::Invalid { reason } => {
                assert!(reason.contains("siteest"), "reason: {reason}");
            }
            other => panic!("expected Invalid wrong app, got {other:?}"),
        }

        let rogue_ss_doc = firestore_doc(
            "SS-PRO-3650D-ABCDEF",
            "active",
            "smartvoice",
            "Lifetime",
            "pro",
            "Test",
        );
        match parse_firestore_license_document(&rogue_ss_doc, "SS-PRO-3650D-ABCDEF", now_ms) {
            CloudLicenseResult::Invalid { reason } => {
                assert!(reason.contains("smartvoice"), "reason: {reason}");
            }
            other => panic!("expected Invalid rogue SS key for another app, got {other:?}"),
        }

        // 6. Mismatched key inside document
        match parse_firestore_license_document(&active_doc, "SC-PRO-3650D-999999", now_ms) {
            CloudLicenseResult::Invalid { reason } => {
                assert!(
                    reason.to_lowercase().contains("mismatch"),
                    "reason: {reason}"
                );
            }
            other => panic!("expected Invalid mismatch, got {other:?}"),
        }

        // 7. Empty/null expires_at defaults to lifetime (0) & blank tier/recipient use defaults
        let defaults_doc = firestore_doc("SC-PRO-3650D-ABCDEF", "active", "smartcast", "null", "", "");
        assert_eq!(
            parse_firestore_license_document(&defaults_doc, "SC-PRO-3650D-ABCDEF", now_ms),
            CloudLicenseResult::Valid {
                normalized_key: "SC-PRO-3650D-ABCDEF".to_string(),
                expires_at_epoch_ms: 0,
                tier: "pro".to_string(),
                recipient_name: "SmartCast Pro Creator".to_string(),
            }
        );

        // 8. Corrupt JSON and malformed expiration
        assert!(matches!(
            parse_firestore_license_document("{broken", "SC-PRO-3650D-ABCDEF", now_ms),
            CloudLicenseResult::Invalid { .. }
        ));
        let bad_date_doc = firestore_doc(
            "SC-PRO-3650D-ABCDEF",
            "active",
            "smartcast",
            "not-a-date",
            "pro",
            "Test",
        );
        assert!(matches!(
            parse_firestore_license_document(&bad_date_doc, "SC-PRO-3650D-ABCDEF", now_ms),
            CloudLicenseResult::Invalid { .. }
        ));
    }

    #[test]
    fn test_trial_active_expired_and_backward_clock_tampering() {
        let first = 1_780_000_000_000i64;
        let hour_ms = 3_600_000i64;
        let min_ms = 60_000i64;

        // 24h after first launch -> 48h remaining, FreeTrial
        let rem_24h = compute_trial_remaining_ms(first, first + 24 * hour_ms);
        assert_eq!(rem_24h, 48 * hour_ms);
        assert_eq!(format_trial_remaining(rem_24h), "2d 0h left");
        assert_eq!(format_trial_remaining(2 * hour_ms + 15 * min_ms), "2h 15m left");
        assert_eq!(format_trial_remaining(5 * min_ms), "5m left");

        let mut settings = AppSettings::default();
        settings.first_launch_epoch_ms = first;
        let ent_active = resolve_entitlements(&settings, first, first + 24 * hour_ms);
        assert_eq!(ent_active.access_tier, AccessTier::FreeTrial);
        assert!(ent_active.is_pro);
        assert_eq!(ent_active.trial_remaining_ms, 48 * hour_ms);
        assert_eq!(ent_active.trial_remaining_label, "2d 0h left");

        // 73h after first launch -> 0 remaining, FreeExpired
        let rem_73h = compute_trial_remaining_ms(first, first + 73 * hour_ms);
        assert_eq!(rem_73h, 0);
        assert_eq!(format_trial_remaining(rem_73h), "Trial ended");
        let ent_expired = resolve_entitlements(&settings, first, first + 73 * hour_ms);
        assert_eq!(ent_expired.access_tier, AccessTier::FreeExpired);
        assert!(!ent_expired.is_pro);

        // Minor 2-min backward NTP drift (within 5-min grace) still allowed
        assert_eq!(
            compute_trial_remaining_ms(first, first - 2 * min_ms),
            TRIAL_DURATION_MS
        );

        // 10-min backward clock tampering (exceeds 5-min grace) -> 0 remaining, FreeExpired
        assert_eq!(compute_trial_remaining_ms(first, first - 10 * min_ms), 0);
        let ent_tampered = resolve_entitlements(&settings, first, first - 10 * min_ms);
        assert_eq!(ent_tampered.access_tier, AccessTier::FreeExpired);
        assert!(!ent_tampered.is_pro);
    }

    #[test]
    fn test_trial_anchor_survives_deleted_settings_json() {
        let old_ts = 1_780_000_000_000i64;
        let four_days_later = old_ts + 4 * 24 * 3_600_000i64;

        // settings.json deleted -> settings_ts == 0, registry still holds old_ts
        let resolved = resolve_first_launch_epoch_ms(0, Some(old_ts), four_days_later);
        assert_eq!(resolved, old_ts);

        // Entitlements resolved with deleted settings + preserved registry anchor must stay expired
        let deleted_settings = AppSettings::default(); // first_launch_epoch_ms == 0
        let ent = resolve_entitlements(&deleted_settings, resolved, four_days_later);
        assert_eq!(ent.access_tier, AccessTier::FreeExpired);
        assert!(!ent.is_pro);

        // If settings.json was tampered forward, earliest anchor still wins
        let tampered_forward = old_ts + 3 * 24 * 3_600_000i64;
        assert_eq!(
            resolve_first_launch_epoch_ms(tampered_forward, Some(old_ts), four_days_later),
            old_ts
        );

        // Brand-new launch (neither settings nor registry) initializes to now
        assert_eq!(
            resolve_first_launch_epoch_ms(0, None, four_days_later),
            four_days_later
        );
    }

    #[test]
    fn test_entitlements_parity_free_vs_pro() {
        let first = 1_780_000_000_000i64;
        let expired_now = first + TRIAL_DURATION_MS + 60_000;

        // FreeExpired: exact 5 Pro gates false, Phone Camera Bridges + All Capture Modes remain true
        let mut free_settings = AppSettings::default();
        free_settings.first_launch_epoch_ms = first;
        let free_ent = resolve_entitlements(&free_settings, first, expired_now);
        assert_eq!(free_ent.access_tier, AccessTier::FreeExpired);
        assert!(!free_ent.is_pro);
        assert!(free_ent.can_use_phone_camera_bridges);
        assert!(free_ent.can_use_all_capture_modes);
        assert!(!free_ent.can_use_reaction_camera);
        assert!(!free_ent.can_use_ai_background_removal);
        assert!(!free_ent.can_use_advanced_text_animations);
        assert!(!free_ent.can_use_tajweed_gold_theme);
        assert!(!free_ent.can_use_app_lock);
        assert_eq!(free_ent.pro_price_display, PRO_PRICE_DISPLAY);
        assert_eq!(free_ent.paystack_purchase_url, PAYSTACK_PURCHASE_URL);

        // Verify serde wire format (camelCase fields + snake_case enum variants)
        let json = serde_json::to_string(&free_ent).expect("serialize entitlements");
        assert!(json.contains("\"accessTier\":\"free_expired\""));
        assert!(json.contains("\"canUsePhoneCameraBridges\":true"));
        assert!(json.contains("\"canUseReactionCamera\":false"));

        // PaidPro via offline HMAC key unlocks all 5 Pro gates even after trial expiry
        let mut offline_pro = free_settings.clone();
        offline_pro.pro_license_key = "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7".to_string();
        let offline_ent = resolve_entitlements(&offline_pro, first, expired_now);
        assert_eq!(offline_ent.access_tier, AccessTier::PaidPro);
        assert!(offline_ent.is_pro);
        assert!(!offline_ent.is_cloud_license);
        assert!(offline_ent.can_use_phone_camera_bridges);
        assert!(offline_ent.can_use_all_capture_modes);
        assert!(offline_ent.can_use_reaction_camera);
        assert!(offline_ent.can_use_ai_background_removal);
        assert!(offline_ent.can_use_advanced_text_animations);
        assert!(offline_ent.can_use_tajweed_gold_theme);
        assert!(offline_ent.can_use_app_lock);

        // PaidPro via cached Smart System cloud key (lifetime)
        let mut cloud_pro = free_settings.clone();
        cloud_pro.cached_cloud_license_key = "SC-PRO-3650D-ABCDEF".to_string();
        cloud_pro.cached_cloud_expires_at_epoch_ms = 0;
        let cloud_ent = resolve_entitlements(&cloud_pro, first, expired_now);
        assert_eq!(cloud_ent.access_tier, AccessTier::PaidPro);
        assert!(cloud_ent.is_pro);
        assert!(cloud_ent.is_cloud_license);

        // Expired cached cloud key falls back to FreeExpired
        let mut cloud_expired = free_settings.clone();
        cloud_expired.cached_cloud_license_key = "SC-PRO-3650D-ABCDEF".to_string();
        cloud_expired.cached_cloud_expires_at_epoch_ms = expired_now - 1_000;
        let cloud_exp_ent = resolve_entitlements(&cloud_expired, first, expired_now);
        assert_eq!(cloud_exp_ent.access_tier, AccessTier::FreeExpired);
        assert!(!cloud_exp_ent.is_pro);
    }
}
