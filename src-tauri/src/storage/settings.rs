use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrailFeel {
    Off,
    Subtle,
    Silky,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardTheme {
    DarkGlass,
    LightCard,
    AccentPill,
    TajweedGold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArabicFontStyle {
    AmiriQuran,
    AmiriBold,
    ScheherazadeNew,
    SystemDefault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalloutAnimation {
    Pop,
    Typewriter,
    WordSpotlight,
    PulseLoop,
    FloatBounce,
    KineticDrop,
    FocusPart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraLayoutMode {
    Bubble,
    HalfTop,
    HalfBottom,
    CornerLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardPosition {
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SfxStyle {
    CrispPop,
    SoftPop,
    Whoosh,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraShape {
    Circle,
    Box,
    PortraitCapsule,
    BorderlessCutout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraSizePreset {
    Small,
    Medium,
    Large,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraRingStyle {
    None,
    Solid,
    GradientGlow,
    VoiceReactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    Original,
    Cutout,
    SolidColor,
    Blur,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraResolution {
    P480,
    P720,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrientationMode {
    LockCurrent,
    ForcePortrait,
    ForceLandscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoResolution {
    P720,
    P1080,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BitratePreset {
    Light,
    Balanced,
    Crisp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    MicInternalSfx,
    MicSfx,
    MicOnly,
    InternalOnly,
    Mute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureTargetMode {
    Monitor,
    Window,
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraSourceMode {
    System,
    WifiQr,
    UsbBridge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawTriggerMode {
    HoldKeyWhileDrawOn,
    ToggleLockOrHoldKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldToDrawKey {
    Shift,
    Alt,
    AltShift,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioMode {
    Tutorial,
    ReactPodcast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactLayout {
    SideBySide,
    StackedVertical,
    OverlayPip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactContentFit {
    Fit,
    Fill,
}

/// Complete SmartCast Desktop settings model with 1:1 parity to Android `AppSettings.kt`
/// plus Desktop capture target, camera source, device routing, and local PIN hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    // 1. Arrows & Gestures
    pub fade_hold_seconds: f32,
    pub trail_feel: TrailFeel,
    pub smart_auto_gesture_enabled: bool,
    pub auto_attach_arrow_to_smart_circle: bool,
    pub pin_mode_enabled: bool,
    pub default_stroke_color_argb: u32,
    pub default_stroke_width_dp: f32,
    pub gesture_snap_sfx_enabled: bool,

    // 2. Pop-Up Writer & Decks
    pub auto_pause_while_typing: bool,
    pub auto_pause_on_menu: bool,
    pub callout_hold_seconds: f32,
    pub callout_manual_dismiss: bool,
    pub default_card_theme: CardTheme,
    pub default_card_position: CardPosition,
    pub pop_sfx_style: SfxStyle,
    pub pop_sfx_volume: f32,

    // 3. Camera & Background
    pub use_front_camera: bool,
    pub camera_mirror: bool,
    pub camera_shape: CameraShape,
    pub camera_size_preset: CameraSizePreset,
    pub camera_ring_style: CameraRingStyle,
    pub camera_ring_color_argb: u32,
    pub camera_ring_width_dp: f32,
    pub presenter_label_enabled: bool,
    pub presenter_label: String,
    pub camera_background_mode: BackgroundMode,
    pub camera_solid_bg_color_argb: u32,
    pub camera_resolution: CameraResolution,
    pub camera_fps_cap: i32,

    // 4. Recording & Overlay
    pub orientation_mode: OrientationMode,
    pub video_resolution: VideoResolution,
    pub video_fps: i32,
    pub bitrate_preset: BitratePreset,
    pub audio_mode: AudioMode,
    pub include_app_sfx_in_recording: bool,
    pub edge_pill_opacity: f32,
    pub edge_pill_side: EdgeSide,
    pub countdown_seconds: i32,

    // 5. SmartCast v1.1 Styling, Animations, Camera Split, Security & Pro
    pub arabic_font_style: ArabicFontStyle,
    pub default_callout_animation: CalloutAnimation,
    pub callout_loop_animation: bool,
    pub camera_layout_mode: CameraLayoutMode,
    pub camera_split_fraction: f32,
    pub terms_accepted_version: i32,
    pub app_lock_enabled: bool,
    pub app_lock_pin_hash: String,
    pub pro_license_key: String,
    pub first_launch_epoch_ms: i64,
    pub cached_cloud_license_key: String,
    pub cached_cloud_expires_at_epoch_ms: i64,

    // 6. SmartCast Desktop Capture & Device Routing
    pub capture_target_mode: CaptureTargetMode,
    pub camera_source_mode: CameraSourceMode,
    pub selected_camera_device_id: String,
    pub selected_mic_device_id: String,
    pub recordings_dir: String,

    // 7. SmartCast v1.1.0 Hold-to-Draw & React / Podcast Studio Mode
    pub draw_trigger_mode: DrawTriggerMode,
    pub hold_to_draw_key: HoldToDrawKey,
    pub studio_mode: StudioMode,
    pub react_layout: ReactLayout,
    pub react_split_fraction: f32,
    pub react_swap_panes: bool,
    pub react_content_fit: ReactContentFit,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            // 1. Arrows & Gestures
            fade_hold_seconds: 2.0,
            trail_feel: TrailFeel::Silky,
            smart_auto_gesture_enabled: true,
            auto_attach_arrow_to_smart_circle: true,
            pin_mode_enabled: false,
            default_stroke_color_argb: 0xFFFF_3B30,
            default_stroke_width_dp: 4.0,
            gesture_snap_sfx_enabled: true,

            // 2. Pop-Up Writer & Decks
            auto_pause_while_typing: true,
            auto_pause_on_menu: false,
            callout_hold_seconds: 5.0,
            callout_manual_dismiss: false,
            default_card_theme: CardTheme::DarkGlass,
            default_card_position: CardPosition::Bottom,
            pop_sfx_style: SfxStyle::CrispPop,
            pop_sfx_volume: 0.8,

            // 3. Camera & Background
            use_front_camera: true,
            camera_mirror: true,
            camera_shape: CameraShape::Circle,
            camera_size_preset: CameraSizePreset::Medium,
            camera_ring_style: CameraRingStyle::GradientGlow,
            camera_ring_color_argb: 0xFF00_D4FF,
            camera_ring_width_dp: 3.0,
            presenter_label_enabled: false,
            presenter_label: String::new(),
            camera_background_mode: BackgroundMode::Original,
            camera_solid_bg_color_argb: 0xFF1A_1A2E,
            camera_resolution: CameraResolution::P480,
            camera_fps_cap: 30,

            // 4. Recording & Overlay
            orientation_mode: OrientationMode::LockCurrent,
            video_resolution: VideoResolution::P1080,
            video_fps: 30,
            bitrate_preset: BitratePreset::Balanced,
            audio_mode: AudioMode::MicInternalSfx,
            include_app_sfx_in_recording: true,
            edge_pill_opacity: 0.65,
            edge_pill_side: EdgeSide::Right,
            countdown_seconds: 3,

            // 5. SmartCast v1.1 Styling, Animations, Camera Split, Security & Pro
            arabic_font_style: ArabicFontStyle::AmiriQuran,
            default_callout_animation: CalloutAnimation::Pop,
            callout_loop_animation: false,
            camera_layout_mode: CameraLayoutMode::Bubble,
            camera_split_fraction: 0.45,
            terms_accepted_version: 0,
            app_lock_enabled: false,
            app_lock_pin_hash: String::new(),
            pro_license_key: String::new(),
            first_launch_epoch_ms: 0,
            cached_cloud_license_key: String::new(),
            cached_cloud_expires_at_epoch_ms: 0,

            // 6. SmartCast Desktop Capture & Device Routing
            capture_target_mode: CaptureTargetMode::Monitor,
            camera_source_mode: CameraSourceMode::System,
            selected_camera_device_id: String::new(),
            selected_mic_device_id: String::new(),
            recordings_dir: String::new(),

            // 7. SmartCast v1.1.0 Hold-to-Draw & React / Podcast Studio Mode
            draw_trigger_mode: DrawTriggerMode::HoldKeyWhileDrawOn,
            hold_to_draw_key: HoldToDrawKey::Shift,
            studio_mode: StudioMode::Tutorial,
            react_layout: ReactLayout::SideBySide,
            react_split_fraction: 0.50,
            react_swap_panes: false,
            react_content_fit: ReactContentFit::Fit,
        }
    }
}

const ALLOWED_CAMERA_FPS: [i32; 2] = [24, 30];
const ALLOWED_VIDEO_FPS: [i32; 2] = [30, 60];
const ALLOWED_COUNTDOWN_SECONDS: [i32; 3] = [0, 3, 5];

fn clamp_finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn snap_to_nearest(value: i32, allowed: &[i32]) -> i32 {
    allowed
        .iter()
        .copied()
        .min_by_key(|&candidate| (candidate as i64 - value as i64).abs())
        .unwrap_or(value)
}

impl AppSettings {
    /// Returns a copy whose numeric and discrete fields are clamped or snapped to valid spec bounds.
    pub fn clamped(&self) -> AppSettings {
        let mut copy = self.clone();
        copy.fade_hold_seconds = clamp_finite(copy.fade_hold_seconds, 1.0, 10.0, 2.0);
        copy.default_stroke_width_dp = clamp_finite(copy.default_stroke_width_dp, 1.0, 24.0, 4.0);
        copy.callout_hold_seconds = clamp_finite(copy.callout_hold_seconds, 2.0, 10.0, 5.0);
        copy.pop_sfx_volume = clamp_finite(copy.pop_sfx_volume, 0.0, 1.0, 0.8);
        copy.camera_ring_width_dp = clamp_finite(copy.camera_ring_width_dp, 0.5, 16.0, 3.0);
        copy.camera_fps_cap = snap_to_nearest(copy.camera_fps_cap, &ALLOWED_CAMERA_FPS);
        copy.video_fps = snap_to_nearest(copy.video_fps, &ALLOWED_VIDEO_FPS);
        copy.edge_pill_opacity = clamp_finite(copy.edge_pill_opacity, 0.2, 1.0, 0.65);
        copy.countdown_seconds = snap_to_nearest(copy.countdown_seconds, &ALLOWED_COUNTDOWN_SECONDS);
        copy.camera_split_fraction = clamp_finite(copy.camera_split_fraction, 0.30, 0.65, 0.45);
        copy.react_split_fraction = clamp_finite(copy.react_split_fraction, 0.30, 0.70, 0.50);
        copy.terms_accepted_version = copy.terms_accepted_version.max(0);
        copy.first_launch_epoch_ms = copy.first_launch_epoch_ms.max(0);
        copy.cached_cloud_expires_at_epoch_ms = copy.cached_cloud_expires_at_epoch_ms.max(0);
        copy
    }

    /// Clears active Pro license keys and reverts ONLY the 5 Android-parity Pro fields
    /// back to Free defaults while preserving all Free settings (including all 3 camera sources
    /// and all capture target modes).
    pub fn reset_pro_only_fields(&self) -> AppSettings {
        let mut copy = self.clone();
        copy.pro_license_key.clear();
        copy.cached_cloud_license_key.clear();
        copy.cached_cloud_expires_at_epoch_ms = 0;
        copy.app_lock_enabled = false;
        copy.camera_layout_mode = CameraLayoutMode::Bubble;
        copy.camera_background_mode = BackgroundMode::Original;
        copy.studio_mode = StudioMode::Tutorial;
        if copy.default_card_theme == CardTheme::TajweedGold {
            copy.default_card_theme = CardTheme::DarkGlass;
        }
        copy.default_callout_animation = CalloutAnimation::Pop;
        copy.callout_loop_animation = false;
        copy.clamped()
    }

    /// Resets user-configurable settings back to defaults while preserving license keys,
    /// trial anchor timestamp, accepted terms version, and local app-lock PIN hash.
    pub fn reset_configurable_preserving_license(&self) -> AppSettings {
        let mut defaults = AppSettings::default();
        defaults.first_launch_epoch_ms = self.first_launch_epoch_ms;
        defaults.pro_license_key = self.pro_license_key.clone();
        defaults.cached_cloud_license_key = self.cached_cloud_license_key.clone();
        defaults.cached_cloud_expires_at_epoch_ms = self.cached_cloud_expires_at_epoch_ms;
        defaults.terms_accepted_version = self.terms_accepted_version;
        defaults.app_lock_pin_hash = self.app_lock_pin_hash.clone();
        defaults.clamped()
    }
}

/// Atomic file-backed store for `settings.json`.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    dir: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: PathBuf) -> SettingsStore {
        SettingsStore { dir }
    }

    pub fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn load(&self) -> AppSettings {
        let path = self.settings_path();
        let raw = match fs::read_to_string(&path) {
            Ok(content) if !content.trim().is_empty() => content,
            _ => return AppSettings::default(),
        };
        serde_json::from_str::<AppSettings>(&raw)
            .unwrap_or_default()
            .clamped()
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), String> {
        let clamped = settings.clamped();
        let json = serde_json::to_string_pretty(&clamped)
            .map_err(|err| format!("Failed to serialize settings: {err}"))?;
        write_utf8_atomically(&self.dir, &self.settings_path(), "settings", &json)
    }
}

pub(crate) fn write_utf8_atomically(
    dir: &Path,
    target_path: &Path,
    prefix: &str,
    content: &str,
) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("Unable to create storage directory {}: {err}", dir.display()))?;

    let temp_path = dir.join(format!("{prefix}-{}.tmp", Uuid::new_v4()));
    if let Err(err) = fs::write(&temp_path, content.as_bytes()) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("Unable to write temporary file: {err}"));
    }

    // Rust's `std::fs::rename` on Windows already replaces an existing destination atomically.
    // Transient sharing locks (e.g. Defender or search indexer) can briefly fail the rename;
    // retry a few times without ever deleting `target_path` so existing data is never lost.
    const MAX_ATTEMPTS: usize = 4;
    let mut last_err = None;
    for attempt in 0..MAX_ATTEMPTS {
        match fs::rename(&temp_path, target_path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last_err = Some(err);
                if attempt + 1 < MAX_ATTEMPTS {
                    thread::sleep(Duration::from_millis(15 * (1u64 << attempt)));
                }
            }
        }
    }

    let _ = fs::remove_file(&temp_path);
    let err = last_err.expect("at least one rename attempt ran");
    Err(format!(
        "Unable to atomically replace {}: {err}",
        target_path.display()
    ))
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
    fn test_settings_defaults_and_clamping() {
        let defaults = AppSettings::default();
        assert!(!defaults.auto_pause_on_menu);
        assert!((defaults.fade_hold_seconds - 2.0).abs() < 1e-5);
        assert!((defaults.callout_hold_seconds - 5.0).abs() < 1e-5);
        assert_eq!(defaults.camera_background_mode, BackgroundMode::Original);
        assert_eq!(defaults.default_card_theme, CardTheme::DarkGlass);
        assert_eq!(defaults.default_card_position, CardPosition::Bottom);
        assert_eq!(defaults.default_callout_animation, CalloutAnimation::Pop);
        assert_eq!(defaults.camera_layout_mode, CameraLayoutMode::Bubble);
        assert!((defaults.camera_split_fraction - 0.45).abs() < 1e-5);
        assert_eq!(defaults.video_fps, 30);
        assert_eq!(defaults.countdown_seconds, 3);
        assert_eq!(defaults.capture_target_mode, CaptureTargetMode::Monitor);
        assert_eq!(defaults.camera_source_mode, CameraSourceMode::System);
        assert_eq!(defaults.app_lock_pin_hash, "");

        let mut high = AppSettings::default();
        high.fade_hold_seconds = 99.0;
        high.default_stroke_width_dp = 100.0;
        high.callout_hold_seconds = 0.2;
        high.pop_sfx_volume = 5.0;
        high.camera_ring_width_dp = 99.0;
        high.edge_pill_opacity = 0.05;
        high.camera_fps_cap = 120;
        high.video_fps = 15;
        high.countdown_seconds = 9;
        high.camera_split_fraction = 0.05;
        high.terms_accepted_version = -3;
        high.first_launch_epoch_ms = -50;
        high.cached_cloud_expires_at_epoch_ms = -10;

        let clamped_high = high.clamped();
        assert!((clamped_high.fade_hold_seconds - 10.0).abs() < 1e-5);
        assert!((clamped_high.default_stroke_width_dp - 24.0).abs() < 1e-5);
        assert!((clamped_high.callout_hold_seconds - 2.0).abs() < 1e-5);
        assert!((clamped_high.pop_sfx_volume - 1.0).abs() < 1e-5);
        assert!((clamped_high.camera_ring_width_dp - 16.0).abs() < 1e-5);
        assert!((clamped_high.edge_pill_opacity - 0.2).abs() < 1e-5);
        assert_eq!(clamped_high.camera_fps_cap, 30);
        assert_eq!(clamped_high.video_fps, 30);
        assert_eq!(clamped_high.countdown_seconds, 5);
        assert!((clamped_high.camera_split_fraction - 0.30).abs() < 1e-5);
        assert_eq!(clamped_high.terms_accepted_version, 0);
        assert_eq!(clamped_high.first_launch_epoch_ms, 0);
        assert_eq!(clamped_high.cached_cloud_expires_at_epoch_ms, 0);

        let mut low = AppSettings::default();
        low.fade_hold_seconds = 0.1;
        low.callout_hold_seconds = 25.0;
        low.edge_pill_opacity = 2.5;
        low.camera_fps_cap = 10;
        low.video_fps = 90;
        low.countdown_seconds = -2;
        low.camera_split_fraction = 0.95;

        let clamped_low = low.clamped();
        assert!((clamped_low.fade_hold_seconds - 1.0).abs() < 1e-5);
        assert!((clamped_low.callout_hold_seconds - 10.0).abs() < 1e-5);
        assert!((clamped_low.edge_pill_opacity - 1.0).abs() < 1e-5);
        assert_eq!(clamped_low.camera_fps_cap, 24);
        assert_eq!(clamped_low.video_fps, 60);
        assert_eq!(clamped_low.countdown_seconds, 0);
        assert!((clamped_low.camera_split_fraction - 0.65).abs() < 1e-5);

        let mut non_finite = AppSettings::default();
        non_finite.fade_hold_seconds = f32::NAN;
        non_finite.callout_hold_seconds = f32::INFINITY;
        non_finite.edge_pill_opacity = f32::NEG_INFINITY;
        non_finite.camera_split_fraction = f32::NAN;
        non_finite.default_stroke_width_dp = f32::NAN;
        non_finite.pop_sfx_volume = f32::INFINITY;
        non_finite.camera_ring_width_dp = f32::NEG_INFINITY;

        let clamped_nf = non_finite.clamped();
        assert!((clamped_nf.fade_hold_seconds - 2.0).abs() < 1e-5);
        assert!((clamped_nf.callout_hold_seconds - 5.0).abs() < 1e-5);
        assert!((clamped_nf.edge_pill_opacity - 0.65).abs() < 1e-5);
        assert!((clamped_nf.camera_split_fraction - 0.45).abs() < 1e-5);
        assert!((clamped_nf.default_stroke_width_dp - 4.0).abs() < 1e-5);
        assert!((clamped_nf.pop_sfx_volume - 0.8).abs() < 1e-5);
        assert!((clamped_nf.camera_ring_width_dp - 3.0).abs() < 1e-5);
    }

    #[test]
    fn test_reset_pro_only_fields_preserves_free_and_resets_five_pro_gates() {
        let mut s = AppSettings::default();
        // Activate keys + all 5 Pro gates
        s.pro_license_key = "SMARTCAST-PRO-AAAAAAAA-BBBBBBBB".to_string();
        s.cached_cloud_license_key = "SC-PRO-3650D-123456".to_string();
        s.cached_cloud_expires_at_epoch_ms = 1_900_000_000_000;
        s.default_card_theme = CardTheme::TajweedGold;
        s.default_callout_animation = CalloutAnimation::Typewriter;
        s.callout_loop_animation = true;
        s.camera_layout_mode = CameraLayoutMode::HalfTop;
        s.camera_background_mode = BackgroundMode::Cutout;
        s.app_lock_enabled = true;
        // Set Free fields that MUST be preserved
        s.camera_source_mode = CameraSourceMode::WifiQr;
        s.capture_target_mode = CaptureTargetMode::Window;
        s.video_resolution = VideoResolution::Native;
        s.video_fps = 60;
        s.presenter_label = "Ustadh Bilal".to_string();
        s.arabic_font_style = ArabicFontStyle::ScheherazadeNew;

        let reset = s.reset_pro_only_fields();
        // License keys cleared
        assert_eq!(reset.pro_license_key, "");
        assert_eq!(reset.cached_cloud_license_key, "");
        assert_eq!(reset.cached_cloud_expires_at_epoch_ms, 0);
        // 5 Pro fields reverted to Free defaults
        assert_eq!(reset.default_card_theme, CardTheme::DarkGlass);
        assert_eq!(reset.default_callout_animation, CalloutAnimation::Pop);
        assert!(!reset.callout_loop_animation);
        assert_eq!(reset.camera_layout_mode, CameraLayoutMode::Bubble);
        assert_eq!(reset.camera_background_mode, BackgroundMode::Original);
        assert!(!reset.app_lock_enabled);
        // Free fields preserved
        assert_eq!(reset.camera_source_mode, CameraSourceMode::WifiQr);
        assert_eq!(reset.capture_target_mode, CaptureTargetMode::Window);
        assert_eq!(reset.video_resolution, VideoResolution::Native);
        assert_eq!(reset.video_fps, 60);
        assert_eq!(reset.presenter_label, "Ustadh Bilal");
        assert_eq!(reset.arabic_font_style, ArabicFontStyle::ScheherazadeNew);

        // Non-Pro card theme (LightCard) should stay LightCard on Pro reset
        let mut light = AppSettings::default();
        light.default_card_theme = CardTheme::LightCard;
        assert_eq!(
            light.reset_pro_only_fields().default_card_theme,
            CardTheme::LightCard
        );
    }

    #[test]
    fn test_reset_configurable_preserving_license() {
        let mut s = AppSettings::default();
        s.fade_hold_seconds = 7.5;
        s.camera_shape = CameraShape::Box;
        s.camera_source_mode = CameraSourceMode::UsbBridge;
        s.capture_target_mode = CaptureTargetMode::Region;
        s.presenter_label = "Custom Name".to_string();
        s.first_launch_epoch_ms = 1_750_000_000_000;
        s.pro_license_key = "SMARTCAST-PRO-12345678-87654321".to_string();
        s.cached_cloud_license_key = "SC-PRO-3650D-ABCDEF".to_string();
        s.cached_cloud_expires_at_epoch_ms = 1_999_999_999_999;
        s.terms_accepted_version = 1;
        s.app_lock_pin_hash = "salt$deadbeef".to_string();

        let reset = s.reset_configurable_preserving_license();
        // Configurable settings returned to defaults
        assert!((reset.fade_hold_seconds - 2.0).abs() < 1e-5);
        assert_eq!(reset.camera_shape, CameraShape::Circle);
        assert_eq!(reset.camera_source_mode, CameraSourceMode::System);
        assert_eq!(reset.capture_target_mode, CaptureTargetMode::Monitor);
        assert_eq!(reset.presenter_label, "");
        // License, trial, terms, and PIN hash preserved
        assert_eq!(reset.first_launch_epoch_ms, 1_750_000_000_000);
        assert_eq!(reset.pro_license_key, "SMARTCAST-PRO-12345678-87654321");
        assert_eq!(reset.cached_cloud_license_key, "SC-PRO-3650D-ABCDEF");
        assert_eq!(reset.cached_cloud_expires_at_epoch_ms, 1_999_999_999_999);
        assert_eq!(reset.terms_accepted_version, 1);
        assert_eq!(reset.app_lock_pin_hash, "salt$deadbeef");
    }

    #[test]
    fn test_settings_store_atomic_round_trip() {
        let tmp = TempDirGuard::new("smartcast-settings");
        let store = SettingsStore::new(tmp.0.clone());

        // Missing file loads defaults cleanly
        assert_eq!(store.load(), AppSettings::default());

        let mut updated = AppSettings::default();
        updated.fade_hold_seconds = 4.5;
        updated.camera_shape = CameraShape::PortraitCapsule;
        updated.camera_layout_mode = CameraLayoutMode::HalfTop;
        updated.default_card_theme = CardTheme::TajweedGold;
        updated.camera_source_mode = CameraSourceMode::WifiQr;
        updated.capture_target_mode = CaptureTargetMode::Window;
        updated.presenter_label = "Dr. Amina".to_string();
        updated.edge_pill_opacity = 5.0; // should clamp to 1.0 on save/load
        updated.app_lock_pin_hash = "abc$123".to_string();

        store.save(&updated).expect("save settings");

        // Verify wire format uses camelCase keys & snake_case enum values
        let raw = fs::read_to_string(tmp.0.join("settings.json")).expect("read settings.json");
        assert!(raw.contains("\"defaultCardTheme\": \"tajweed_gold\""));
        assert!(raw.contains("\"cameraLayoutMode\": \"half_top\""));
        assert!(raw.contains("\"cameraSourceMode\": \"wifi_qr\""));
        assert!(raw.contains("\"appLockPinHash\": \"abc$123\""));

        let reloaded = store.load();
        assert!((reloaded.fade_hold_seconds - 4.5).abs() < 1e-5);
        assert_eq!(reloaded.camera_shape, CameraShape::PortraitCapsule);
        assert_eq!(reloaded.camera_layout_mode, CameraLayoutMode::HalfTop);
        assert_eq!(reloaded.default_card_theme, CardTheme::TajweedGold);
        assert_eq!(reloaded.camera_source_mode, CameraSourceMode::WifiQr);
        assert_eq!(reloaded.presenter_label, "Dr. Amina");
        assert!((reloaded.edge_pill_opacity - 1.0).abs() < 1e-5);
        assert_eq!(reloaded.app_lock_pin_hash, "abc$123");

        // Second save atomically replaces existing settings.json cleanly
        updated.presenter_label = "Ustadh Tariq".to_string();
        store.save(&updated).expect("overwrite settings atomically");
        assert_eq!(store.load().presenter_label, "Ustadh Tariq");

        // Failed rename leaves target untouched and cleans up temp files
        let dir_target = tmp.0.join("protected-target");
        fs::create_dir(&dir_target).expect("create blocking directory target");
        let err = write_utf8_atomically(&tmp.0, &dir_target, "settings", "{\"test\":true}")
            .expect_err("rename over directory must fail");
        assert!(err.contains("Unable to atomically replace"));
        assert!(dir_target.is_dir(), "target must remain untouched on error");
        let leftover_tmps: Vec<_> = fs::read_dir(&tmp.0)
            .expect("read tmp dir")
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| ext == "tmp")
                    .unwrap_or(false)
            })
            .collect();
        assert!(leftover_tmps.is_empty(), "temp files must be cleaned up");

        // Corrupt JSON falls back cleanly to defaults
        fs::write(tmp.0.join("settings.json"), "{not-valid-json").expect("write corrupt json");
        assert_eq!(store.load(), AppSettings::default());
    }

    #[test]
    fn test_settings_v1_1_defaults_clamping_backward_compat_and_pro_reset() {
        // Old v1.0.1 JSON without v1.1.0 fields must deserialize cleanly with new defaults
        let legacy_json = r#"{
            "fadeHoldSeconds": 3.5,
            "captureTargetMode": "window",
            "cameraSourceMode": "wifi_qr"
        }"#;
        let parsed = serde_json::from_str::<AppSettings>(legacy_json)
            .expect("legacy v1.0.1 settings must deserialize")
            .clamped();
        assert!((parsed.fade_hold_seconds - 3.5).abs() < 1e-5);
        assert_eq!(parsed.capture_target_mode, CaptureTargetMode::Window);
        assert_eq!(parsed.draw_trigger_mode, DrawTriggerMode::HoldKeyWhileDrawOn);
        assert_eq!(parsed.hold_to_draw_key, HoldToDrawKey::Shift);
        assert_eq!(parsed.studio_mode, StudioMode::Tutorial);
        assert_eq!(parsed.react_layout, ReactLayout::SideBySide);
        assert!((parsed.react_split_fraction - 0.50).abs() < 1e-5);
        assert!(!parsed.react_swap_panes);
        assert_eq!(parsed.react_content_fit, ReactContentFit::Fit);

        // Clamping for react_split_fraction
        let mut s = AppSettings::default();
        s.react_split_fraction = 0.95;
        assert!((s.clamped().react_split_fraction - 0.70).abs() < 1e-5);
        s.react_split_fraction = 0.05;
        assert!((s.clamped().react_split_fraction - 0.30).abs() < 1e-5);
        s.react_split_fraction = f32::NAN;
        assert!((s.clamped().react_split_fraction - 0.50).abs() < 1e-5);

        // Pro reset reverts studio_mode to Tutorial while preserving Free hold-to-draw settings
        s.studio_mode = StudioMode::ReactPodcast;
        s.react_layout = ReactLayout::StackedVertical;
        s.draw_trigger_mode = DrawTriggerMode::ToggleLockOrHoldKey;
        s.hold_to_draw_key = HoldToDrawKey::Alt;
        let after_pro_reset = s.reset_pro_only_fields();
        assert_eq!(after_pro_reset.studio_mode, StudioMode::Tutorial);
        assert_eq!(
            after_pro_reset.draw_trigger_mode,
            DrawTriggerMode::ToggleLockOrHoldKey
        );
        assert_eq!(after_pro_reset.hold_to_draw_key, HoldToDrawKey::Alt);
    }
}
