pub mod security;
pub mod storage;

use crate::security::legal::{
    get_legal_documents, hash_pin, verify_pin, LegalInfo, CURRENT_POLICY_VERSION,
};
use crate::security::license::{
    looks_like_smart_system_key, resolve_entitlements, verify_cloud_key, verify_offline_key,
    AccessTier, CloudLicenseResult, LicenseActivationOutcome, LicenseVerificationResult,
    ProEntitlements, TrialAnchor,
};
use crate::storage::decks::{CalloutDeck, DeckStore};
use crate::storage::settings::{AppSettings, SettingsStore};
use chrono::Utc;
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    pub settings_store: Mutex<SettingsStore>,
    pub deck_store: Mutex<DeckStore>,
}

impl AppState {
    pub fn from_default_dirs() -> Self {
        let root = storage::default_app_data_dir();
        Self {
            settings_store: Mutex::new(SettingsStore::new(root.clone())),
            deck_store: Mutex::new(DeckStore::new(root.join("decks"))),
        }
    }
}

fn current_epoch_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn resolve_and_sync_entitlements(
    store: &SettingsStore,
    now_epoch_ms: i64,
    anchor_fn: impl FnOnce(i64, i64) -> i64,
) -> Result<ProEntitlements, String> {
    let mut settings = store.load();
    let anchor = anchor_fn(settings.first_launch_epoch_ms, now_epoch_ms);
    let mut dirty = false;

    if anchor > 0 && settings.first_launch_epoch_ms != anchor {
        settings.first_launch_epoch_ms = anchor;
        dirty = true;
    }

    let entitlements = resolve_entitlements(&settings, anchor, now_epoch_ms);
    if entitlements.access_tier == AccessTier::FreeExpired {
        let cleaned = settings.reset_pro_only_fields();
        if cleaned != settings {
            settings = cleaned;
            dirty = true;
        }
    }

    if dirty {
        store.save(&settings)?;
    }

    Ok(entitlements)
}

fn apply_verified_offline_license(
    store: &SettingsStore,
    normalized_key: String,
    payload: String,
    now_epoch_ms: i64,
    anchor_fn: impl FnOnce(i64, i64) -> i64,
) -> Result<LicenseActivationOutcome, String> {
    let mut settings = store.load();
    let anchor = anchor_fn(settings.first_launch_epoch_ms, now_epoch_ms);
    if anchor > 0 {
        settings.first_launch_epoch_ms = anchor;
    }
    settings.pro_license_key = normalized_key.clone();
    settings.cached_cloud_license_key.clear();
    settings.cached_cloud_expires_at_epoch_ms = 0;
    store.save(&settings)?;

    let entitlements = resolve_entitlements(&settings, anchor, now_epoch_ms);
    Ok(LicenseActivationOutcome {
        activated: true,
        normalized_key,
        is_cloud_key: false,
        expires_at_epoch_ms: 0,
        tier: "pro".to_string(),
        recipient_name: payload,
        message: "SmartCast Pro activated offline!".to_string(),
        entitlements,
    })
}

fn apply_verified_cloud_license(
    store: &SettingsStore,
    normalized_key: String,
    expires_at_epoch_ms: i64,
    tier: String,
    recipient_name: String,
    now_epoch_ms: i64,
    anchor_fn: impl FnOnce(i64, i64) -> i64,
) -> Result<LicenseActivationOutcome, String> {
    let mut settings = store.load();
    let anchor = anchor_fn(settings.first_launch_epoch_ms, now_epoch_ms);
    if anchor > 0 {
        settings.first_launch_epoch_ms = anchor;
    }
    settings.pro_license_key.clear();
    settings.cached_cloud_license_key = normalized_key.clone();
    settings.cached_cloud_expires_at_epoch_ms = expires_at_epoch_ms;
    store.save(&settings)?;

    let entitlements = resolve_entitlements(&settings, anchor, now_epoch_ms);
    Ok(LicenseActivationOutcome {
        activated: true,
        normalized_key,
        is_cloud_key: true,
        expires_at_epoch_ms,
        tier,
        recipient_name,
        message: "SmartCast Pro activated via Smart System!".to_string(),
        entitlements,
    })
}

fn deactivate_license_in_store(
    store: &SettingsStore,
    now_epoch_ms: i64,
    anchor_fn: impl FnOnce(i64, i64) -> i64,
) -> Result<ProEntitlements, String> {
    let mut settings = store.load();
    let anchor = anchor_fn(settings.first_launch_epoch_ms, now_epoch_ms);
    if anchor > 0 {
        settings.first_launch_epoch_ms = anchor;
    }
    settings.pro_license_key.clear();
    settings.cached_cloud_license_key.clear();
    settings.cached_cloud_expires_at_epoch_ms = 0;

    let entitlements = resolve_entitlements(&settings, anchor, now_epoch_ms);
    if entitlements.access_tier == AccessTier::FreeExpired {
        settings = settings.reset_pro_only_fields();
    }
    store.save(&settings)?;
    Ok(entitlements)
}

fn build_legal_info(accepted_version: i32) -> LegalInfo {
    LegalInfo {
        documents: get_legal_documents(),
        accepted_version,
        requires_acceptance: accepted_version < CURRENT_POLICY_VERSION,
    }
}

fn set_app_pin_in_store(
    store: &SettingsStore,
    pin: &str,
    now_epoch_ms: i64,
    anchor_fn: impl FnOnce(i64, i64) -> i64,
) -> Result<AppSettings, String> {
    let mut settings = store.load();
    let anchor = anchor_fn(settings.first_launch_epoch_ms, now_epoch_ms);
    if anchor > 0 && settings.first_launch_epoch_ms != anchor {
        settings.first_launch_epoch_ms = anchor;
    }
    let entitlements = resolve_entitlements(&settings, anchor, now_epoch_ms);
    if !entitlements.can_use_app_lock {
        return Err(
            "App PIN Lock is a SmartCast Pro feature. Activate a Pro license to enable App Lock."
                .to_string(),
        );
    }

    let pin_hash = hash_pin(pin)?;
    settings.app_lock_pin_hash = pin_hash;
    settings.app_lock_enabled = true;
    store.save(&settings)?;
    Ok(settings)
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    Ok(store.load())
}

#[tauri::command]
fn save_settings(settings: AppSettings, state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let clamped = settings.clamped();
    store.save(&clamped)?;
    Ok(clamped)
}

#[tauri::command]
fn reset_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let current = store.load();
    let reset = current.reset_configurable_preserving_license();
    store.save(&reset)?;
    Ok(reset)
}

#[tauri::command]
fn list_decks(state: State<'_, AppState>) -> Result<Vec<CalloutDeck>, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    Ok(store.load_all())
}

#[tauri::command]
fn save_deck(deck: CalloutDeck, state: State<'_, AppState>) -> Result<CalloutDeck, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.save_deck(deck)
}

#[tauri::command]
fn delete_deck(deck_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.delete_deck(&deck_id)
}

#[tauri::command]
fn import_deck_json(raw_json: String, state: State<'_, AppState>) -> Result<CalloutDeck, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.import_json(&raw_json)
}

#[tauri::command]
fn export_deck_json(deck_id: String, state: State<'_, AppState>) -> Result<String, String> {
    let store = state
        .deck_store
        .lock()
        .map_err(|_| "Deck store lock poisoned".to_string())?;
    store.export_json(&deck_id)
}

#[tauri::command]
fn get_entitlements(state: State<'_, AppState>) -> Result<ProEntitlements, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    resolve_and_sync_entitlements(&store, current_epoch_ms(), TrialAnchor::read_or_init)
}

#[tauri::command]
async fn activate_license_key(
    raw_key: String,
    state: State<'_, AppState>,
) -> Result<LicenseActivationOutcome, String> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return Err("Please enter a SmartCast Pro license key.".to_string());
    }

    let now = current_epoch_ms();

    // 1. Offline HMAC key verification (zero network needed)
    let offline_result = verify_offline_key(trimmed);
    if let LicenseVerificationResult::Valid {
        normalized_key,
        payload,
        ..
    } = offline_result
    {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        return apply_verified_offline_license(
            &store,
            normalized_key,
            payload,
            now,
            TrialAnchor::read_or_init,
        );
    }

    // 2. Smart System cloud verification (`SC-*` / `SS-*` Master Pass) without holding any lock across .await
    if looks_like_smart_system_key(trimmed) {
        return match verify_cloud_key(trimmed, now).await {
            CloudLicenseResult::Valid {
                normalized_key,
                expires_at_epoch_ms,
                tier,
                recipient_name,
            } => {
                let store = state
                    .settings_store
                    .lock()
                    .map_err(|_| "Settings store lock poisoned".to_string())?;
                apply_verified_cloud_license(
                    &store,
                    normalized_key,
                    expires_at_epoch_ms,
                    tier,
                    recipient_name,
                    now,
                    TrialAnchor::read_or_init,
                )
            }
            CloudLicenseResult::Invalid { reason } => Err(reason),
        };
    }

    // 3. Surface exact offline reason if user attempted a SMARTCAST-PRO key, otherwise format guide
    if trimmed.to_ascii_uppercase().starts_with("SMARTCAST") {
        if let LicenseVerificationResult::Invalid { reason } = offline_result {
            return Err(reason);
        }
    }

    Err(
        "Key format must be SC-PRO-3650D-XXXXXX (Smart System / Paystack) or SMARTCAST-PRO-XXXXXXXX-XXXXXXXX."
            .to_string(),
    )
}

#[tauri::command]
fn deactivate_license_key(state: State<'_, AppState>) -> Result<ProEntitlements, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    deactivate_license_in_store(&store, current_epoch_ms(), TrialAnchor::read_or_init)
}

#[tauri::command]
fn get_legal_info(state: State<'_, AppState>) -> Result<LegalInfo, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let settings = store.load();
    Ok(build_legal_info(settings.terms_accepted_version))
}

#[tauri::command]
fn accept_legal_terms(state: State<'_, AppState>) -> Result<LegalInfo, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let mut settings = store.load();
    settings.terms_accepted_version = CURRENT_POLICY_VERSION;
    store.save(&settings)?;
    Ok(build_legal_info(settings.terms_accepted_version))
}

#[tauri::command]
fn set_app_pin(pin: String, state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    set_app_pin_in_store(&store, &pin, current_epoch_ms(), TrialAnchor::read_or_init)
}

#[tauri::command]
fn verify_app_pin(pin: String, state: State<'_, AppState>) -> Result<bool, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let settings = store.load();
    Ok(verify_pin(&pin, &settings.app_lock_pin_hash))
}

#[tauri::command]
fn clear_app_pin(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let store = state
        .settings_store
        .lock()
        .map_err(|_| "Settings store lock poisoned".to_string())?;
    let mut settings = store.load();
    settings.app_lock_pin_hash.clear();
    settings.app_lock_enabled = false;
    store.save(&settings)?;
    Ok(settings)
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::from_default_dirs())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            reset_settings,
            list_decks,
            save_deck,
            delete_deck,
            import_deck_json,
            export_deck_json,
            get_entitlements,
            activate_license_key,
            deactivate_license_key,
            get_legal_info,
            accept_legal_terms,
            set_app_pin,
            verify_app_pin,
            clear_app_pin,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SmartCast Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::license::{resolve_first_launch_epoch_ms, TRIAL_DURATION_MS};
    use crate::storage::settings::{
        BackgroundMode, CalloutAnimation, CameraLayoutMode, CameraSourceMode, CaptureTargetMode,
        CardTheme,
    };
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let path = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_security_command_workflows_with_isolated_store() {
        let tmp = TempDirGuard::new("smartcast-security-cmds");
        let store = SettingsStore::new(tmp.0.clone());
        let t0 = 1_780_000_000_000i64;

        // 1. First launch anchors trial and unlocks Pro features during 3-day trial
        let ent_first = resolve_and_sync_entitlements(&store, t0, |s, n| {
            resolve_first_launch_epoch_ms(s, None, n)
        })
        .expect("first launch entitlements");
        assert_eq!(ent_first.access_tier, AccessTier::FreeTrial);
        assert!(ent_first.is_pro);
        assert_eq!(store.load().first_launch_epoch_ms, t0);

        // 2. Setting PIN during trial succeeds and verifies cleanly
        let with_pin = set_app_pin_in_store(&store, "481516", t0 + 10_000, |s, n| {
            resolve_first_launch_epoch_ms(s, Some(t0), n)
        })
        .expect("set PIN during trial");
        assert!(with_pin.app_lock_enabled);
        assert!(verify_pin("481516", &with_pin.app_lock_pin_hash));

        // 3. Configure both Pro and Free settings, then simulate trial expiry
        let mut s = store.load();
        s.default_card_theme = CardTheme::TajweedGold;
        s.default_callout_animation = CalloutAnimation::Typewriter;
        s.camera_layout_mode = CameraLayoutMode::HalfTop;
        s.camera_background_mode = BackgroundMode::Cutout;
        s.camera_source_mode = CameraSourceMode::WifiQr;
        s.capture_target_mode = CaptureTargetMode::Window;
        store.save(&s).expect("save configured settings");

        let expired_now = t0 + TRIAL_DURATION_MS + 60_000;
        let ent_expired = resolve_and_sync_entitlements(&store, expired_now, |s, n| {
            resolve_first_launch_epoch_ms(s, Some(t0), n)
        })
        .expect("expired entitlements");
        assert_eq!(ent_expired.access_tier, AccessTier::FreeExpired);
        assert!(!ent_expired.is_pro);

        // Only Pro fields reset; Free settings (WifiQr, Window) and anchor remain intact
        let after_expiry = store.load();
        assert_eq!(after_expiry.default_card_theme, CardTheme::DarkGlass);
        assert_eq!(after_expiry.default_callout_animation, CalloutAnimation::Pop);
        assert_eq!(after_expiry.camera_layout_mode, CameraLayoutMode::Bubble);
        assert_eq!(
            after_expiry.camera_background_mode,
            BackgroundMode::Original
        );
        assert!(!after_expiry.app_lock_enabled);
        assert_eq!(after_expiry.camera_source_mode, CameraSourceMode::WifiQr);
        assert_eq!(after_expiry.capture_target_mode, CaptureTargetMode::Window);
        assert_eq!(after_expiry.first_launch_epoch_ms, t0);

        // 4. Attempting to set App PIN while expired is rejected
        assert!(set_app_pin_in_store(&store, "1234", expired_now, |s, n| {
            resolve_first_launch_epoch_ms(s, Some(t0), n)
        })
        .is_err());

        // 5. Activating valid offline Pro key unlocks PaidPro permanently
        let outcome = apply_verified_offline_license(
            &store,
            "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7".to_string(),
            "Y4V3LZ44".to_string(),
            expired_now,
            |s, n| resolve_first_launch_epoch_ms(s, Some(t0), n),
        )
        .expect("activate offline license");
        assert!(outcome.activated);
        assert_eq!(outcome.entitlements.access_tier, AccessTier::PaidPro);
        assert!(outcome.entitlements.can_use_app_lock);

        // 6. Deactivating after trial expiry clears key and drops back to FreeExpired cleanly
        let after_deact = deactivate_license_in_store(&store, expired_now, |s, n| {
            resolve_first_launch_epoch_ms(s, Some(t0), n)
        })
        .expect("deactivate license");
        assert_eq!(after_deact.access_tier, AccessTier::FreeExpired);
        assert_eq!(store.load().pro_license_key, "");
    }

    #[test]
    fn test_switching_between_offline_and_cloud_licenses_clears_prior_key() {
        let tmp = TempDirGuard::new("smartcast-license-switch");
        let store = SettingsStore::new(tmp.0.clone());
        let t0 = 1_780_000_000_000i64;
        let expired_now = t0 + TRIAL_DURATION_MS + 60_000;
        let cloud_exp = expired_now + 86_400_000; // +1 day

        // 1. Activate offline key first
        let offline1 = apply_verified_offline_license(
            &store,
            "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7".to_string(),
            "Y4V3LZ44".to_string(),
            expired_now,
            |s, n| resolve_first_launch_epoch_ms(s, Some(t0), n),
        )
        .expect("activate offline license");
        assert!(!offline1.is_cloud_key);
        assert!(!offline1.entitlements.is_cloud_license);
        let s1 = store.load();
        assert_eq!(s1.pro_license_key, "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7");
        assert_eq!(s1.cached_cloud_license_key, "");
        assert_eq!(s1.cached_cloud_expires_at_epoch_ms, 0);

        // 2. Switch offline -> cloud: old offline key must be cleared and entitlements must report cloud
        let cloud = apply_verified_cloud_license(
            &store,
            "SC-PRO-3650D-ABCDEF".to_string(),
            cloud_exp,
            "pro".to_string(),
            "Ustadh Bilal".to_string(),
            expired_now,
            |s, n| resolve_first_launch_epoch_ms(s, Some(t0), n),
        )
        .expect("switch to cloud license");
        assert!(cloud.is_cloud_key);
        assert!(cloud.entitlements.is_cloud_license);
        assert_eq!(cloud.entitlements.access_tier, AccessTier::PaidPro);
        let s2 = store.load();
        assert_eq!(s2.pro_license_key, "");
        assert_eq!(s2.cached_cloud_license_key, "SC-PRO-3650D-ABCDEF");
        assert_eq!(s2.cached_cloud_expires_at_epoch_ms, cloud_exp);

        // Once the cloud key expires, the cleared offline key must NOT keep PaidPro active
        let after_cloud_exp = resolve_entitlements(&s2, t0, cloud_exp + 1_000);
        assert_eq!(after_cloud_exp.access_tier, AccessTier::FreeExpired);
        assert!(!after_cloud_exp.is_pro);

        // 3. Switch cloud -> offline: stale cloud key & expiration must be cleared
        let offline2 = apply_verified_offline_license(
            &store,
            "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7".to_string(),
            "Y4V3LZ44".to_string(),
            expired_now,
            |s, n| resolve_first_launch_epoch_ms(s, Some(t0), n),
        )
        .expect("switch back to offline license");
        assert!(!offline2.is_cloud_key);
        assert!(!offline2.entitlements.is_cloud_license);
        assert_eq!(offline2.entitlements.access_tier, AccessTier::PaidPro);
        let s3 = store.load();
        assert_eq!(s3.pro_license_key, "SMARTCAST-PRO-Y4V3LZ44-E5G2QFP7");
        assert_eq!(s3.cached_cloud_license_key, "");
        assert_eq!(s3.cached_cloud_expires_at_epoch_ms, 0);
    }
}
