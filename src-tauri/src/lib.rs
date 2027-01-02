pub mod audio;
pub mod capture;
pub mod phone_cam;
pub mod security;
pub mod storage;
pub mod win32;

use crate::audio::mixer::PcmAudioMixer;
use crate::audio::sfx::synthesize_sfx;
use crate::audio::wasapi::{list_capture_microphones, play_sfx_local, AudioDeviceInfo};
use crate::capture::split_cam::{
    SplitCamFeedInfo, SplitCameraFeedManager, SplitCameraFrame, EVENT_SPLIT_CAM_FEED,
};
use crate::capture::{
    resolve_recordings_dir, should_inject_direct_sfx, ReactLiveLayout, RecordingController,
    RecordingStatusPayload, StartRecordingRequest,
};
use crate::phone_cam::usb_bridge::{find_adb_binary, list_adb_devices};
use crate::phone_cam::{PhoneCamManager, PhoneSessionInfo, UsbAndroidDevicesResult};
use crate::security::legal::{
    get_legal_documents, hash_pin, verify_pin, LegalInfo, CURRENT_POLICY_VERSION,
};
use crate::security::license::{
    looks_like_smart_system_key, resolve_entitlements, verify_cloud_key, verify_offline_key,
    AccessTier, CloudLicenseResult, LicenseActivationOutcome, LicenseVerificationResult,
    ProEntitlements, TrialAnchor,
};
use crate::storage::decks::{CalloutDeck, DeckStore};
use crate::storage::settings::{AppSettings, SettingsStore, SfxStyle, StudioMode};
use crate::win32::affinity::AffinityStatus;
use crate::win32::draw_hook::DrawHookState;
use crate::win32::hit_test::{apply_overlay_styles, HitTestRouter, ScreenRect};
use crate::win32::hotkeys::{default_hotkey_bindings, HotkeyBinding};
use crate::win32::monitors::{
    enumerate_capturable_windows, enumerate_monitors, MonitorInfo, WindowTargetInfo,
};
use crate::win32::{OverlayArmResult, OverlayManager};
use chrono::Utc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};

pub struct AppState {
    pub app_data_dir: std::path::PathBuf,
    pub settings_store: Mutex<SettingsStore>,
    pub deck_store: Mutex<DeckStore>,
    pub overlay_manager: Mutex<OverlayManager>,
    pub recording_controller: Mutex<RecordingController>,
    pub phone_cam_manager: PhoneCamManager,
    pub split_cam_manager: SplitCameraFeedManager,
    pub split_cam_frame: Arc<Mutex<Option<SplitCameraFrame>>>,
    pub react_live_layout: Arc<Mutex<ReactLiveLayout>>,
    pub recording_active: Arc<AtomicBool>,
    pub recording_paused: Arc<AtomicBool>,
    pub recording_loopback_active: Arc<AtomicBool>,
    pub recording_mixer: Arc<PcmAudioMixer>,
    pub hit_test_router: Arc<Mutex<HitTestRouter>>,
    pub draw_hook_state: Arc<DrawHookState>,
    pub overlay_armed: Arc<AtomicBool>,
    pub hud_hwnd: Arc<AtomicIsize>,
    pub stage_hwnd: Arc<AtomicIsize>,
    pub hit_test_resync: Arc<AtomicBool>,
    pub affinity_status: Arc<Mutex<AffinityStatus>>,
}

impl AppState {
    pub fn from_default_dirs() -> Self {
        let root = storage::default_app_data_dir();
        let settings_store = SettingsStore::new(root.clone());
        let initial_settings = settings_store.load();
        let overlay = OverlayManager::new();
        overlay.set_draw_trigger_config(
            initial_settings.draw_trigger_mode,
            initial_settings.hold_to_draw_key,
        );
        let recorder = RecordingController::new();
        let split_cam_manager = SplitCameraFeedManager::new();
        let split_cam_frame = split_cam_manager.latest_frame_handle();
        let react_live_layout = Arc::new(Mutex::new(ReactLiveLayout {
            split_fraction: initial_settings.react_split_fraction,
            swap_panes: initial_settings.react_swap_panes,
            content_fit: initial_settings.react_content_fit,
        }));
        let recording_active = recorder.active_flag();
        let recording_paused = recorder.paused_flag();
        let recording_loopback_active = recorder.loopback_active_flag();
        let recording_mixer = recorder.mixer_handle();
        let hit_test_router = overlay.router_handle();
        let draw_hook_state = overlay.draw_hook_state_handle();
        let overlay_armed = overlay.armed_flag();
        let hud_hwnd = overlay.hud_hwnd_handle();
        let stage_hwnd = overlay.stage_hwnd_handle();
        let hit_test_resync = overlay.hit_test_resync_handle();
        let affinity_status = overlay.affinity_status_handle();
        Self {
            app_data_dir: root.clone(),
            settings_store: Mutex::new(settings_store),
            deck_store: Mutex::new(DeckStore::new(root.join("decks"))),
            overlay_manager: Mutex::new(overlay),
            recording_controller: Mutex::new(recorder),
            phone_cam_manager: PhoneCamManager::new(),
            split_cam_manager,
            split_cam_frame,
            react_live_layout,
            recording_active,
            recording_paused,
            recording_loopback_active,
            recording_mixer,
            hit_test_router,
            draw_hook_state,
            overlay_armed,
            hud_hwnd,
            stage_hwnd,
            hit_test_resync,
            affinity_status,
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

fn save_settings_preserving_security(
    store: &SettingsStore,
    incoming: AppSettings,
) -> Result<AppSettings, String> {
    let existing = store.load();
    let mut merged = incoming.clamped();
    merged.first_launch_epoch_ms = existing.first_launch_epoch_ms;
    merged.pro_license_key = existing.pro_license_key;
    merged.cached_cloud_license_key = existing.cached_cloud_license_key;
    merged.cached_cloud_expires_at_epoch_ms = existing.cached_cloud_expires_at_epoch_ms;
    merged.terms_accepted_version = existing.terms_accepted_version;
    merged.app_lock_pin_hash = existing.app_lock_pin_hash;
    store.save(&merged)?;
    Ok(merged)
}

#[tauri::command]
fn save_settings(settings: AppSettings, state: State<'_, AppState>) -> Result<AppSettings, String> {
    let saved = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        save_settings_preserving_security(&store, settings)?
    };
    state
        .draw_hook_state
        .set_config(saved.draw_trigger_mode, saved.hold_to_draw_key);
    if let Ok(mut live) = state.react_live_layout.lock() {
        live.split_fraction = saved.react_split_fraction;
        live.swap_panes = saved.react_swap_panes;
        live.content_fit = saved.react_content_fit;
    }
    Ok(saved)
}

#[tauri::command]
fn reset_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let reset = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        let current = store.load();
        let reset = current.reset_configurable_preserving_license();
        store.save(&reset)?;
        reset
    };
    state
        .draw_hook_state
        .set_config(reset.draw_trigger_mode, reset.hold_to_draw_key);
    if let Ok(mut live) = state.react_live_layout.lock() {
        live.split_fraction = reset.react_split_fraction;
        live.swap_panes = reset.react_swap_panes;
        live.content_fit = reset.react_content_fit;
    }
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

#[tauri::command]
async fn arm_overlay(
    monitor_id: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayArmResult, String> {
    let (trigger_mode, hold_key) = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        let s = store.load();
        (s.draw_trigger_mode, s.hold_to_draw_key)
    };
    let mut overlay = state
        .overlay_manager
        .lock()
        .map_err(|_| "Overlay manager lock poisoned".to_string())?;
    overlay.set_draw_trigger_config(trigger_mode, hold_key);
    overlay.arm(&app, monitor_id)
}

#[tauri::command]
async fn disarm_overlay(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.split_cam_manager.stop();
    let _ = app.emit(EVENT_SPLIT_CAM_FEED, Option::<SplitCamFeedInfo>::None);
    let mut overlay = state
        .overlay_manager
        .lock()
        .map_err(|_| "Overlay manager lock poisoned".to_string())?;
    overlay.disarm(&app)
}

#[tauri::command]
fn is_overlay_armed(state: State<'_, AppState>) -> bool {
    state.overlay_armed.load(Ordering::Acquire)
}

#[tauri::command]
fn update_hud_hit_rects(
    rects: Vec<ScreenRect>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut router = state
        .hit_test_router
        .lock()
        .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
    router.update_hud_rects(rects);
    Ok(())
}

#[tauri::command]
fn update_stage_interactive_rects(
    rects: Vec<ScreenRect>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut router = state
        .hit_test_router
        .lock()
        .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
    router.update_stage_interactive_rects(rects);
    Ok(())
}

#[tauri::command]
fn set_draw_mode(enabled: bool, state: State<'_, AppState>) -> Result<(), String> {
    state.draw_hook_state.set_draw_mode(enabled);
    let mut router = state
        .hit_test_router
        .lock()
        .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
    router.set_draw_mode(enabled);
    Ok(())
}

#[tauri::command]
fn set_live_writer_focus(
    focused: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.draw_hook_state.set_live_writer_focused(focused);
    {
        let mut router = state
            .hit_test_router
            .lock()
            .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
        router.set_live_writer_focused(focused);
    }

    // Immediately unlock HUD activation & focus before returning so `input.focus()` works
    // without waiting for the next 16 ms hit-test poll tick.
    let hud_hwnd = state.hud_hwnd.load(Ordering::Acquire);
    if focused && hud_hwnd != 0 {
        let _ = apply_overlay_styles(hud_hwnd, false, true);
        if let Some(hud) = app.get_webview_window(win32::PRESENTER_HUD_LABEL) {
            let _ = hud.set_focus();
        }
    }

    // Signal the 60 Hz hit-test loop AFTER any out-of-band HWND mutation so the next tick
    // always resyncs styles even if a rapid true -> false toggle matches `last_decision`.
    state.hit_test_resync.store(true, Ordering::Release);
    Ok(())
}

#[tauri::command]
fn list_monitors() -> Vec<MonitorInfo> {
    enumerate_monitors()
}

#[tauri::command]
fn list_windows() -> Vec<WindowTargetInfo> {
    enumerate_capturable_windows(std::process::id())
}

#[tauri::command]
fn get_affinity_status(state: State<'_, AppState>) -> Result<AffinityStatus, String> {
    let status = state
        .affinity_status
        .lock()
        .map_err(|_| "Affinity status lock poisoned".to_string())?;
    Ok(status.clone())
}

#[tauri::command]
fn get_default_hotkeys() -> Vec<HotkeyBinding> {
    default_hotkey_bindings()
}

#[tauri::command]
async fn start_recording(
    request: StartRecordingRequest,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RecordingStatusPayload, String> {
    let (settings, entitlements) = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        let ent =
            resolve_and_sync_entitlements(&store, current_epoch_ms(), TrialAnchor::read_or_init)?;
        (store.load(), ent)
    };
    let effective_studio_mode = request.studio_mode.unwrap_or(settings.studio_mode);
    if effective_studio_mode == StudioMode::ReactPodcast && !entitlements.can_use_reaction_camera {
        return Err(
            "React / Podcast Studio Mode requires SmartCast Pro (or an active 3-Day Free Trial)."
                .to_string(),
        );
    }

    let effective_react_layout = request.react_layout.unwrap_or(settings.react_layout);
    if effective_studio_mode == StudioMode::ReactPodcast
        && effective_react_layout != crate::storage::settings::ReactLayout::OverlayPip
    {
        let feed_info = state.split_cam_manager.ensure_started()?;
        let _ = app.emit(EVENT_SPLIT_CAM_FEED, Some(feed_info));
    }

    let stage_hwnd = state.stage_hwnd.load(Ordering::Acquire);
    let mut controller = state
        .recording_controller
        .lock()
        .map_err(|_| "Recording controller lock poisoned".to_string())?;
    controller.start(
        &app,
        request,
        settings,
        stage_hwnd,
        Arc::clone(&state.split_cam_frame),
        Arc::clone(&state.react_live_layout),
    )
}

#[tauri::command]
fn pause_recording(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RecordingStatusPayload, String> {
    let mut controller = state
        .recording_controller
        .lock()
        .map_err(|_| "Recording controller lock poisoned".to_string())?;
    controller.pause(&app)
}

#[tauri::command]
fn resume_recording(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RecordingStatusPayload, String> {
    let mut controller = state
        .recording_controller
        .lock()
        .map_err(|_| "Recording controller lock poisoned".to_string())?;
    controller.resume(&app)
}

#[tauri::command]
async fn stop_recording(app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let mut controller = state
        .recording_controller
        .lock()
        .map_err(|_| "Recording controller lock poisoned".to_string())?;
    let path = controller.stop(&app)?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
fn get_recording_status(state: State<'_, AppState>) -> Result<RecordingStatusPayload, String> {
    let controller = state
        .recording_controller
        .lock()
        .map_err(|_| "Recording controller lock poisoned".to_string())?;
    Ok(controller.status())
}

#[tauri::command]
fn play_sfx(style: SfxStyle, state: State<'_, AppState>) -> Result<(), String> {
    let samples = synthesize_sfx(style);
    if samples.is_empty() {
        return Ok(());
    }
    let (volume, include_in_recording, audio_mode) = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        let s = store.load();
        (s.pop_sfx_volume, s.include_app_sfx_in_recording, s.audio_mode)
    };

    if should_inject_direct_sfx(
        audio_mode,
        include_in_recording,
        state.recording_active.load(Ordering::Acquire),
        state.recording_paused.load(Ordering::Acquire),
        state.recording_loopback_active.load(Ordering::Acquire),
    ) {
        state.recording_mixer.enqueue_sfx(samples.clone(), volume);
    }
    play_sfx_local(samples, volume);
    Ok(())
}

#[tauri::command]
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    list_capture_microphones()
}

#[tauri::command]
fn open_recordings_folder(state: State<'_, AppState>) -> Result<String, String> {
    let configured_dir = {
        let store = state
            .settings_store
            .lock()
            .map_err(|_| "Settings store lock poisoned".to_string())?;
        store.load().recordings_dir
    };
    let dir = resolve_recordings_dir(&configured_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create recordings folder {}: {e}", dir.display()))?;

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open Explorer at {}: {e}", dir.display()))?;
    }

    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command]
async fn start_phone_wifi_bridge(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PhoneSessionInfo, String> {
    let cert_dir = state.app_data_dir.join("certs");
    state.phone_cam_manager.start_wifi_https(&app, &cert_dir)
}

#[tauri::command]
async fn stop_phone_wifi_bridge(state: State<'_, AppState>) -> Result<(), String> {
    state.phone_cam_manager.stop();
    Ok(())
}

#[tauri::command]
async fn rotate_phone_bridge_token(
    state: State<'_, AppState>,
) -> Result<PhoneSessionInfo, String> {
    state.phone_cam_manager.rotate_token()
}

#[tauri::command]
async fn list_usb_android_devices() -> UsbAndroidDevicesResult {
    match find_adb_binary() {
        Some(adb_path) => {
            let devices = list_adb_devices(&adb_path).unwrap_or_default();
            UsbAndroidDevicesResult {
                adb_available: true,
                adb_path: Some(adb_path.to_string_lossy().to_string()),
                devices,
            }
        }
        None => UsbAndroidDevicesResult {
            adb_available: false,
            adb_path: None,
            devices: Vec::new(),
        },
    }
}

#[tauri::command]
async fn start_phone_usb_bridge(
    serial: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PhoneSessionInfo, String> {
    state.phone_cam_manager.start_usb_http(&app, serial)
}

#[tauri::command]
async fn stop_phone_usb_bridge(state: State<'_, AppState>) -> Result<(), String> {
    state.phone_cam_manager.stop();
    Ok(())
}

#[tauri::command]
fn get_phone_bridge_status(state: State<'_, AppState>) -> Option<PhoneSessionInfo> {
    state.phone_cam_manager.status()
}

#[tauri::command]
fn send_webrtc_signal(
    payload: serde_json::Value,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.phone_cam_manager.send_signal_to_phone(payload)
}

#[tauri::command]
fn start_split_cam_feed(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SplitCamFeedInfo, String> {
    let info = state.split_cam_manager.ensure_started()?;
    let _ = app.emit(EVENT_SPLIT_CAM_FEED, Some(info.clone()));
    Ok(info)
}

#[tauri::command]
fn stop_split_cam_feed(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.split_cam_manager.stop();
    let _ = app.emit(EVENT_SPLIT_CAM_FEED, Option::<SplitCamFeedInfo>::None);
    Ok(())
}

#[tauri::command]
fn get_split_cam_feed(state: State<'_, AppState>) -> Option<SplitCamFeedInfo> {
    state.split_cam_manager.current_info()
}

#[tauri::command]
fn open_dashboard(app: AppHandle) -> Result<(), String> {
    win32::ensure_main_window(&app)
}

fn validate_external_https_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") || trimmed.len() <= "https://".len() || trimmed.len() > 512
    {
        return Err("Only valid https:// URLs are permitted.".to_string());
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|' | ';' | '^' | '$')
    }) {
        return Err("URL contains unsupported characters.".to_string());
    }
    Ok(trimmed)
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let safe_url = validate_external_https_url(&url)?;
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer.exe")
            .arg(safe_url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = safe_url;
    }
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(AppState::from_default_dirs())
        .setup(|app| {
            win32::setup_system_tray(app.handle())
                .map_err(|err| std::io::Error::new(std::io::ErrorKind::Other, err))?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == win32::MAIN_WINDOW_LABEL {
                if let WindowEvent::CloseRequested { .. } = event {
                    // RAM discipline: when overlay is armed, allow `main` Dashboard to destroy
                    // cleanly so its WebView2 RAM is freed while SmartCast stays alive in the
                    // System Tray (recreated lazily via Tray "Open Dashboard" or `Ctrl+Shift+M`).
                    // Never acquire blocking `overlay_manager.lock()` on the UI thread here to
                    // avoid lock-order inversion with `arm_overlay` / tray window creation.
                    let armed = window
                        .try_state::<AppState>()
                        .map(|s| s.overlay_armed.load(Ordering::Acquire))
                        .unwrap_or(false);
                    if !armed {
                        if let Some(state) = window.try_state::<AppState>() {
                            if let Ok(mut overlay) = state.overlay_manager.try_lock() {
                                let _ = overlay.disarm(window.app_handle());
                            }
                        }
                    }
                }
            }
        })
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
            arm_overlay,
            disarm_overlay,
            is_overlay_armed,
            update_hud_hit_rects,
            update_stage_interactive_rects,
            set_draw_mode,
            set_live_writer_focus,
            list_monitors,
            list_windows,
            get_affinity_status,
            get_default_hotkeys,
            start_recording,
            pause_recording,
            resume_recording,
            stop_recording,
            get_recording_status,
            play_sfx,
            list_audio_devices,
            open_recordings_folder,
            start_phone_wifi_bridge,
            stop_phone_wifi_bridge,
            rotate_phone_bridge_token,
            list_usb_android_devices,
            start_phone_usb_bridge,
            stop_phone_usb_bridge,
            get_phone_bridge_status,
            send_webrtc_signal,
            start_split_cam_feed,
            stop_split_cam_feed,
            get_split_cam_feed,
            open_dashboard,
            open_external_url,
        ])
        .build(tauri::generate_context!())
        .expect("error while building SmartCast Desktop");

    app.run(|app_handle, event| {
        match event {
            RunEvent::ExitRequested { api, code, .. } => {
                // Keep tray + armed overlay alive if `main` was closed to save RAM (code is None).
                // Explicit exit via Tray "Quit SmartCast" sets code = Some(0) and exits cleanly.
                if code.is_none() {
                    let keep_alive = app_handle
                        .try_state::<AppState>()
                        .map(|s| {
                            s.overlay_armed.load(Ordering::Acquire)
                                || s.recording_active.load(Ordering::Acquire)
                        })
                        .unwrap_or(false);
                    if keep_alive {
                        api.prevent_exit();
                        return;
                    }
                }
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.phone_cam_manager.stop();
                    state.split_cam_manager.stop();
                }
            }
            RunEvent::Exit => {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.phone_cam_manager.stop();
                    state.split_cam_manager.stop();
                }
            }
            _ => {}
        }
    });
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

    #[test]
    fn test_save_settings_preserves_backend_security_fields() {
        let dir = TempDirGuard::new("save-sec");
        let store = SettingsStore::new(dir.0.clone());

        let mut initial = AppSettings::default();
        initial.first_launch_epoch_ms = 1_766_000_000_000;
        initial.cached_cloud_license_key = "SC-PRO-3650D-7A9C4E".to_string();
        initial.cached_cloud_expires_at_epoch_ms = 1_900_000_000_000;
        initial.terms_accepted_version = 1;
        initial.app_lock_pin_hash = "v1:salt:hash".to_string();
        store.save(&initial).expect("seed initial settings");

        // Stale UI sends blank security fields alongside a legitimate UI tweak
        let mut stale_ui = AppSettings::default();
        stale_ui.fade_hold_seconds = 4.5;
        stale_ui.first_launch_epoch_ms = 0;
        stale_ui.cached_cloud_license_key.clear();
        stale_ui.terms_accepted_version = 0;
        stale_ui.app_lock_pin_hash.clear();

        let saved = save_settings_preserving_security(&store, stale_ui).expect("save settings");
        assert_eq!(saved.fade_hold_seconds, 4.5);
        assert_eq!(saved.first_launch_epoch_ms, 1_766_000_000_000);
        assert_eq!(saved.cached_cloud_license_key, "SC-PRO-3650D-7A9C4E");
        assert_eq!(saved.cached_cloud_expires_at_epoch_ms, 1_900_000_000_000);
        assert_eq!(saved.terms_accepted_version, 1);
        assert_eq!(saved.app_lock_pin_hash, "v1:salt:hash");
    }
}
