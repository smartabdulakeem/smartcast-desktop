/**
 * Shared SmartCast Desktop TypeScript wire types and core presenter domain models.
 * Mirrors Rust `src-tauri/src/storage/{settings,decks}.rs`, `src-tauri/src/security/license.rs`,
 * and Android `AnnotationModels.kt` / `CameraLayoutGeometry.kt` 1:1.
 *
 * Pure TypeScript — zero DOM dependencies.
 */

// ---------------------------------------------------------------------------
// Settings Enums (snake_case wire strings matching Rust #[serde(rename_all = "snake_case")])
// ---------------------------------------------------------------------------

export type TrailFeel = 'off' | 'subtle' | 'silky';

export type CardTheme = 'dark_glass' | 'light_card' | 'accent_pill' | 'tajweed_gold';

export type ArabicFontStyle =
  | 'amiri_quran'
  | 'amiri_bold'
  | 'scheherazade_new'
  | 'system_default';

export type CalloutAnimation =
  | 'pop'
  | 'typewriter'
  | 'word_spotlight'
  | 'pulse_loop'
  | 'float_bounce'
  | 'kinetic_drop'
  | 'focus_part';

export type CameraLayoutMode = 'bubble' | 'half_top' | 'half_bottom' | 'corner_large';

export type CardPosition = 'top' | 'center' | 'bottom';

export type SfxStyle = 'crisp_pop' | 'soft_pop' | 'whoosh' | 'off';

export type CameraShape = 'circle' | 'box' | 'portrait_capsule' | 'borderless_cutout';

export type CameraSizePreset = 'small' | 'medium' | 'large';

export type CameraRingStyle = 'none' | 'solid' | 'gradient_glow' | 'voice_reactive';

export type BackgroundMode = 'original' | 'cutout' | 'solid_color' | 'blur';

export type CameraResolution = 'p480' | 'p720';

export type OrientationMode = 'lock_current' | 'force_portrait' | 'force_landscape';

export type VideoResolution = 'p720' | 'p1080' | 'native';

export type BitratePreset = 'light' | 'balanced' | 'crisp';

export type AudioMode =
  | 'mic_internal_sfx'
  | 'mic_sfx'
  | 'mic_only'
  | 'internal_only'
  | 'mute';

export type EdgeSide = 'left' | 'right';

export type CaptureTargetMode = 'monitor' | 'window' | 'region';

export type CameraSourceMode = 'system' | 'wifi_qr' | 'usb_bridge';

export type DrawTriggerMode = 'hold_key_while_draw_on' | 'toggle_lock_or_hold_key';

export type HoldToDrawKey = 'shift' | 'alt' | 'alt_shift' | 'off';

export type StudioMode = 'tutorial' | 'react_podcast';

export type ReactLayout = 'side_by_side' | 'stacked_vertical' | 'overlay_pip';

export type ReactContentFit = 'fit' | 'fill';

// ---------------------------------------------------------------------------
// AppSettings (camelCase wire fields matching Rust storage::settings::AppSettings)
// ---------------------------------------------------------------------------

export interface AppSettings {
  // 1. Arrows & Gestures
  fadeHoldSeconds: number;
  trailFeel: TrailFeel;
  smartAutoGestureEnabled: boolean;
  autoAttachArrowToSmartCircle: boolean;
  pinModeEnabled: boolean;
  defaultStrokeColorArgb: number;
  defaultStrokeWidthDp: number;
  gestureSnapSfxEnabled: boolean;

  // 2. Pop-Up Writer & Decks
  autoPauseWhileTyping: boolean;
  autoPauseOnMenu: boolean;
  calloutHoldSeconds: number;
  calloutManualDismiss: boolean;
  defaultCardTheme: CardTheme;
  defaultCardPosition: CardPosition;
  popSfxStyle: SfxStyle;
  popSfxVolume: number;

  // 3. Camera & Background
  useFrontCamera: boolean;
  cameraMirror: boolean;
  cameraShape: CameraShape;
  cameraSizePreset: CameraSizePreset;
  cameraRingStyle: CameraRingStyle;
  cameraRingColorArgb: number;
  cameraRingWidthDp: number;
  presenterLabelEnabled: boolean;
  presenterLabel: string;
  cameraBackgroundMode: BackgroundMode;
  cameraSolidBgColorArgb: number;
  cameraResolution: CameraResolution;
  cameraFpsCap: number;

  // 4. Recording & Overlay
  orientationMode: OrientationMode;
  videoResolution: VideoResolution;
  videoFps: number;
  bitratePreset: BitratePreset;
  audioMode: AudioMode;
  includeAppSfxInRecording: boolean;
  edgePillOpacity: number;
  edgePillSide: EdgeSide;
  countdownSeconds: number;

  // 5. SmartCast v1.1 Styling, Animations, Camera Split, Security & Pro
  arabicFontStyle: ArabicFontStyle;
  defaultCalloutAnimation: CalloutAnimation;
  calloutLoopAnimation: boolean;
  cameraLayoutMode: CameraLayoutMode;
  cameraSplitFraction: number;
  termsAcceptedVersion: number;
  appLockEnabled: boolean;
  appLockPinHash: string;
  proLicenseKey: string;
  firstLaunchEpochMs: number;
  cachedCloudLicenseKey: string;
  cachedCloudExpiresAtEpochMs: number;

  // 6. SmartCast Desktop Capture & Device Routing
  captureTargetMode: CaptureTargetMode;
  cameraSourceMode: CameraSourceMode;
  selectedCameraDeviceId: string;
  selectedMicDeviceId: string;
  recordingsDir: string;

  // 7. SmartCast v1.1.0 Hold-to-Draw & React / Podcast Studio Mode
  drawTriggerMode: DrawTriggerMode;
  holdToDrawKey: HoldToDrawKey;
  studioMode: StudioMode;
  reactLayout: ReactLayout;
  reactSplitFraction: number;
  reactSwapPanes: boolean;
  reactContentFit: ReactContentFit;
}

// ---------------------------------------------------------------------------
// Portable v1 Callout Decks (matching Rust storage::decks)
// ---------------------------------------------------------------------------

export interface CalloutCard {
  id: string;
  text: string;
  position: CardPosition;
  theme: CardTheme;
  holdSeconds?: number | null;
  badge?: string | null;
  animation: CalloutAnimation;
  loopAnimation: boolean;
}

export interface CalloutDeck {
  schemaVersion: number;
  deckId: string;
  title: string;
  updatedAt: string;
  cards: CalloutCard[];
}

// ---------------------------------------------------------------------------
// Pro Licensing & Entitlements (matching Rust security::license)
// ---------------------------------------------------------------------------

export type AccessTier = 'paid_pro' | 'free_trial' | 'free_expired';

export interface ProEntitlements {
  isPro: boolean;
  canUsePhoneCameraBridges: boolean;
  canUseAllCaptureModes: boolean;
  canUseReactionCamera: boolean;
  canUseAiBackgroundRemoval: boolean;
  canUseAdvancedTextAnimations: boolean;
  canUseTajweedGoldTheme: boolean;
  canUseAppLock: boolean;
  accessTier: AccessTier;
  trialRemainingMs: number;
  trialRemainingLabel: string;
  isCloudLicense: boolean;
  proPriceDisplay: string;
  paystackPurchaseUrl: string;
}

// ---------------------------------------------------------------------------
// Annotation Engine Models (1:1 port of Android AnnotationModels.kt)
// ---------------------------------------------------------------------------

export type AnnotationTool =
  | 'smart_auto'
  | 'straight_arrow'
  | 'curved_arrow'
  | 'circle_arrow'
  | 'circle_oval'
  | 'underline'
  | 'highlighter'
  | 'box'
  | 'double_arrow'
  | 'spotlight'
  | 'step_badge'
  | 'check_stamp'
  | 'cross_stamp';

export interface StrokePoint {
  x: number;
  y: number;
  timeMs: number;
}

export interface BoundsF {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export type RecognizedShape =
  | { kind: 'pulse_ring'; cx: number; cy: number; radius: number }
  | { kind: 'circle_oval'; bounds: BoundsF }
  | {
      kind: 'circle_with_arrow';
      bounds: BoundsF;
      arrowStartX: number;
      arrowStartY: number;
      arrowTipX: number;
      arrowTipY: number;
    }
  | { kind: 'highlight_box'; bounds: BoundsF }
  | { kind: 'underline'; startX: number; endX: number; y: number }
  | {
      kind: 'straight_arrow';
      startX: number;
      startY: number;
      endX: number;
      endY: number;
    }
  | {
      kind: 'curved_arrow';
      startX: number;
      startY: number;
      controlX: number;
      controlY: number;
      endX: number;
      endY: number;
    }
  | {
      kind: 'double_arrow';
      startX: number;
      startY: number;
      endX: number;
      endY: number;
    }
  | { kind: 'highlighter_stroke'; points: StrokePoint[] }
  | { kind: 'spotlight'; cx: number; cy: number; radius: number }
  | { kind: 'step_badge'; x: number; y: number; stepNumber: number }
  | { kind: 'check_stamp'; x: number; y: number; size: number }
  | { kind: 'cross_stamp'; x: number; y: number; size: number }
  | { kind: 'freehand_stroke'; points: StrokePoint[] };

export interface RenderableAnnotation {
  id: number;
  shape: RecognizedShape;
  colorArgb: number;
  strokeWidthPx: number;
  alpha: number;
  pinned: boolean;
  createdAtMs: number;
}

// ---------------------------------------------------------------------------
// Camera Layout Geometry Model (1:1 port of Android CameraLayoutGeometry.kt)
// ---------------------------------------------------------------------------

export interface CameraWindowRect {
  x: number;
  y: number;
  width: number;
  height: number;
}
