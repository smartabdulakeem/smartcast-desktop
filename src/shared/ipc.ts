import { invoke } from '@tauri-apps/api/core';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AnnotationTool,
  AppSettings,
  ArabicFontStyle,
  CalloutAnimation,
  CalloutCard,
  CalloutDeck,
  CameraLayoutMode,
  CaptureTargetMode,
  ProEntitlements,
  ReactContentFit,
  ReactLayout,
  SfxStyle,
  StudioMode,
} from '../core/types';

// ---------------------------------------------------------------------------
// Wire Types Mirroring Rust Backend Commands & Events
// ---------------------------------------------------------------------------

export interface ScreenRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PhysicalRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CropRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface MonitorInfo {
  id: string;
  name: string;
  hmonitor: number;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  isPrimary: boolean;
}

export interface WindowTargetInfo {
  hwnd: number;
  title: string;
  processName: string;
  rect: PhysicalRect;
}

export type AffinityStatus =
  | { status: 'excluded_from_capture' }
  | { status: 'fallback_auto_hide'; reason: string };

export interface OverlayArmResult {
  armed: boolean;
  monitor: MonitorInfo;
  affinityStatus: AffinityStatus;
}

export interface OverlayStatePayload {
  armed: boolean;
  monitor: MonitorInfo | null;
  affinityStatus: AffinityStatus;
}

export type HotkeyAction =
  | 'toggle_record'
  | 'toggle_pause'
  | 'toggle_draw'
  | 'open_live_writer'
  | 'toggle_camera'
  | 'toggle_camera_half_screen'
  | 'clear_annotations'
  | 'next_deck_card'
  | 'prev_deck_card';

export interface HotkeyBinding {
  action: HotkeyAction;
  modifiers: number;
  vk: number;
  label: string;
}

export interface HotkeyEventPayload {
  action: HotkeyAction;
}

export interface TrayActionPayload {
  action: string;
}

export type RecordingState = 'idle' | 'recording' | 'paused';

export interface StartRecordingRequest {
  monitorId: string | null;
  targetMode: CaptureTargetMode;
  windowHwnd: number | null;
  customRegion: CropRect | null;
  studioMode?: StudioMode;
  reactLayout?: ReactLayout;
  reactSplitFraction?: number;
  reactSwapPanes?: boolean;
  reactContentFit?: ReactContentFit;
}

export interface DrawPointerPayload {
  phase: 'down' | 'move' | 'up';
  x: number;
  y: number;
}

export interface HoldDrawStatePayload {
  active: boolean;
}

export interface SplitCamFeedInfo {
  ingestWsUrl: string;
  previewWsUrl: string;
}

export interface RecordingStatusPayload {
  state: RecordingState;
  elapsedMs: number;
  outputPath: string | null;
  hardwareEncoder: boolean;
  targetNotice?: string | null;
}

export interface MicRmsPayload {
  rms: number;
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  isDefault: boolean;
}

export type PhoneBridgeMode = 'wifi_qr' | 'usb_bridge';

export interface PhoneSessionInfo {
  mode: PhoneBridgeMode;
  url: string;
  qrSvg: string;
  token: string;
  port: number;
  lanIp: string | null;
  deviceSerial: string | null;
  phoneConnected: boolean;
  nativeStream: boolean;
  viewerWsUrl: string | null;
}

export interface PhoneCamStatusPayload {
  connected: boolean;
  mode: PhoneBridgeMode | null;
  deviceLabel: string | null;
  nativeStream: boolean;
  viewerWsUrl: string | null;
}

export type AdbDeviceState = 'device' | 'offline' | 'unauthorized' | { other: string };

export interface AdbDevice {
  serial: string;
  state: AdbDeviceState;
  model: string | null;
}

export interface UsbAndroidDevicesResult {
  adbAvailable: boolean;
  adbPath: string | null;
  devices: AdbDevice[];
}

export interface LegalDocuments {
  policyVersion: number;
  termsTitle: string;
  termsBody: string;
  privacyTitle: string;
  privacyBody: string;
}

export interface LegalInfo {
  documents: LegalDocuments;
  acceptedVersion: number;
  requiresAcceptance: boolean;
}

export interface LicenseActivationOutcome {
  activated: boolean;
  normalizedKey: string;
  isCloudKey: boolean;
  expiresAtEpochMs: number;
  tier: string;
  recipientName: string;
  message: string;
  entitlements: ProEntitlements;
}

// ---------------------------------------------------------------------------
// Cross-Window Sync Events (main <-> viewer-stage <-> presenter-hud)
// ---------------------------------------------------------------------------

export const RUST_EVENTS = {
  HOTKEY: 'smartcast://hotkey',
  TRAY_ACTION: 'smartcast://tray-action',
  OVERLAY_STATE: 'smartcast://overlay-state',
  RECORDING_STATUS: 'smartcast://recording-status',
  MIC_RMS: 'smartcast://mic-rms',
  WEBRTC_SIGNAL: 'smartcast://webrtc-signal',
  PHONE_CAM_STATUS: 'smartcast://phone-cam-status',
  DRAW_POINTER: 'smartcast://draw-pointer',
  HOLD_DRAW_STATE: 'smartcast://hold-draw-state',
  SPLIT_CAM_FEED: 'smartcast://split-cam-feed',
} as const;

export const SYNC_EVENTS = {
  SETTINGS_UPDATED: 'smartcast://sync/settings',
  ENTITLEMENTS_UPDATED: 'smartcast://sync/entitlements',
  DECKS_UPDATED: 'smartcast://sync/decks',
  DRAW_STATE: 'smartcast://sync/draw-state',
  ANNOTATION_CMD: 'smartcast://sync/annotation-cmd',
  CALLOUT_SHOW: 'smartcast://sync/callout-show',
  CALLOUT_CMD: 'smartcast://sync/callout-cmd',
  CALLOUT_RECT: 'smartcast://sync/callout-rect',
  CAMERA_STATE: 'smartcast://sync/camera-state',
  CAMERA_CMD: 'smartcast://sync/camera-cmd',
  CAMERA_RECT: 'smartcast://sync/camera-rect',
  CAPTURE_CONFIG: 'smartcast://sync/capture-config',
  REGION_PICK_OPEN: 'smartcast://sync/region-pick-open',
  REGION_SELECTED: 'smartcast://sync/region-selected',
  RECORD_TOGGLE_REQUEST: 'smartcast://sync/record-toggle-request',
  REQUEST_STAGE_STATE: 'smartcast://sync/request-stage-state',
} as const;

export interface DrawStateSync {
  enabled: boolean;
  tool: AnnotationTool;
  colorArgb: number;
  strokeWidthDp: number;
  pinned: boolean;
}

export type AnnotationCmdSync =
  | { type: 'undo' }
  | { type: 'clear' }
  | { type: 'set_tool'; tool: AnnotationTool }
  | { type: 'set_color'; colorArgb: number }
  | { type: 'set_width'; strokeWidthDp: number }
  | { type: 'set_pin'; pinned: boolean };

export interface CalloutRectSync {
  visible: boolean;
  rect: ScreenRect | null;
  card: CalloutCard | null;
  pinned: boolean;
  animation: CalloutAnimation;
}

export type CalloutCmdSync =
  | { type: 'dismiss' }
  | { type: 'replay' }
  | { type: 'toggle_pin' }
  | { type: 'cycle_animation' }
  | { type: 'move_delta'; dx: number; dy: number }
  | { type: 'edit_in_writer'; card: CalloutCard };

export interface CameraRectSync {
  visible: boolean;
  hasLiveFrame?: boolean;
  waitingLabel?: string | null;
  rect: ScreenRect | null;
  layoutMode: CameraLayoutMode;
  scale: number;
  splitFraction: number;
}

export type CameraCmdSync =
  | { type: 'set_visible'; visible: boolean }
  | { type: 'toggle_visible' }
  | { type: 'set_scale'; scale: number }
  | { type: 'set_layout'; layoutMode: CameraLayoutMode }
  | { type: 'toggle_half_screen' }
  | { type: 'set_split_fraction'; splitFraction: number }
  | { type: 'refresh_source' };

export interface CaptureConfigSync {
  monitorId: string | null;
  targetMode: CaptureTargetMode;
  windowHwnd: number | null;
  customRegion: CropRect | null;
}

// ---------------------------------------------------------------------------
// Typed Rust Tauri Command Wrappers
// ---------------------------------------------------------------------------

export const api = {
  getSettings: () => invoke<AppSettings>('get_settings'),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>('save_settings', { settings }),
  resetSettings: () => invoke<AppSettings>('reset_settings'),

  listDecks: () => invoke<CalloutDeck[]>('list_decks'),
  saveDeck: (deck: CalloutDeck) => invoke<CalloutDeck>('save_deck', { deck }),
  deleteDeck: (deckId: string) => invoke<boolean>('delete_deck', { deckId }),
  importDeckJson: (rawJson: string) => invoke<CalloutDeck>('import_deck_json', { rawJson }),
  exportDeckJson: (deckId: string) => invoke<string>('export_deck_json', { deckId }),

  getEntitlements: () => invoke<ProEntitlements>('get_entitlements'),
  activateLicenseKey: (rawKey: string) =>
    invoke<LicenseActivationOutcome>('activate_license_key', { rawKey }),
  deactivateLicenseKey: () => invoke<ProEntitlements>('deactivate_license_key'),

  getLegalInfo: () => invoke<LegalInfo>('get_legal_info'),
  acceptLegalTerms: () => invoke<LegalInfo>('accept_legal_terms'),
  setAppPin: (pin: string) => invoke<AppSettings>('set_app_pin', { pin }),
  verifyAppPin: (pin: string) => invoke<boolean>('verify_app_pin', { pin }),
  clearAppPin: () => invoke<AppSettings>('clear_app_pin'),

  armOverlay: (monitorId: string | null = null) =>
    invoke<OverlayArmResult>('arm_overlay', { monitorId }),
  disarmOverlay: () => invoke<void>('disarm_overlay'),
  isOverlayArmed: () => invoke<boolean>('is_overlay_armed'),
  updateHudHitRects: (rects: ScreenRect[]) => invoke<void>('update_hud_hit_rects', { rects }),
  updateStageInteractiveRects: (rects: ScreenRect[]) =>
    invoke<void>('update_stage_interactive_rects', { rects }),
  setDrawMode: (enabled: boolean) => invoke<void>('set_draw_mode', { enabled }),
  setLiveWriterFocus: (focused: boolean) => invoke<void>('set_live_writer_focus', { focused }),
  listMonitors: () => invoke<MonitorInfo[]>('list_monitors'),
  listWindows: () => invoke<WindowTargetInfo[]>('list_windows'),
  getAffinityStatus: () => invoke<AffinityStatus>('get_affinity_status'),
  getDefaultHotkeys: () => invoke<HotkeyBinding[]>('get_default_hotkeys'),

  startRecording: (request: StartRecordingRequest) =>
    invoke<RecordingStatusPayload>('start_recording', { request }),
  pauseRecording: () => invoke<RecordingStatusPayload>('pause_recording'),
  resumeRecording: () => invoke<RecordingStatusPayload>('resume_recording'),
  stopRecording: () => invoke<string>('stop_recording'),
  getRecordingStatus: () => invoke<RecordingStatusPayload>('get_recording_status'),
  playSfx: (style: SfxStyle) => invoke<void>('play_sfx', { style }),
  listAudioDevices: () => invoke<AudioDeviceInfo[]>('list_audio_devices'),
  openRecordingsFolder: () => invoke<string>('open_recordings_folder'),

  startPhoneWifiBridge: () => invoke<PhoneSessionInfo>('start_phone_wifi_bridge'),
  stopPhoneWifiBridge: () => invoke<void>('stop_phone_wifi_bridge'),
  rotatePhoneBridgeToken: () => invoke<PhoneSessionInfo>('rotate_phone_bridge_token'),
  listUsbAndroidDevices: () => invoke<UsbAndroidDevicesResult>('list_usb_android_devices'),
  startPhoneUsbBridge: (serial: string | null = null) =>
    invoke<PhoneSessionInfo>('start_phone_usb_bridge', { serial }),
  stopPhoneUsbBridge: () => invoke<void>('stop_phone_usb_bridge'),
  getPhoneBridgeStatus: () => invoke<PhoneSessionInfo | null>('get_phone_bridge_status'),
  sendWebrtcSignal: (payload: Record<string, unknown>) =>
    invoke<void>('send_webrtc_signal', { payload }),

  startSplitCamFeed: () => invoke<SplitCamFeedInfo>('start_split_cam_feed'),
  stopSplitCamFeed: () => invoke<void>('stop_split_cam_feed'),
  getSplitCamFeed: () => invoke<SplitCamFeedInfo | null>('get_split_cam_feed'),

  openDashboard: () => invoke<void>('open_dashboard'),
  openExternalUrl: (url: string) => invoke<void>('open_external_url', { url }),
};

export async function emitSync<T>(eventName: string, payload: T): Promise<void> {
  try {
    await emit(eventName, payload);
  } catch {
    // Safe no-op if running outside Tauri runtime (e.g., plain browser preview).
  }
}

export async function listenEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  try {
    return await listen<T>(eventName, (ev) => handler(ev.payload));
  } catch {
    return () => {};
  }
}

// ---------------------------------------------------------------------------
// Color, Typography & Formatting Helpers
// ---------------------------------------------------------------------------

export function argbToRgba(argb: number, overrideAlpha?: number): string {
  const u = argb >>> 0;
  const a = overrideAlpha !== undefined ? overrideAlpha : ((u >>> 24) & 0xff) / 255;
  const r = (u >>> 16) & 0xff;
  const g = (u >>> 8) & 0xff;
  const b = u & 0xff;
  return `rgba(${r}, ${g}, ${b}, ${a.toFixed(3)})`;
}

export function argbToHex(argb: number): string {
  const u = argb >>> 0;
  const r = ((u >>> 16) & 0xff).toString(16).padStart(2, '0');
  const g = ((u >>> 8) & 0xff).toString(16).padStart(2, '0');
  const b = (u & 0xff).toString(16).padStart(2, '0');
  return `#${r}${g}${b}`;
}

export function hexToArgb(hex: string, alphaByte = 0xff): number {
  const clean = hex.replace('#', '').trim();
  if (!/^[0-9a-fA-F]{6}$/.test(clean)) return 0xffff3b30;
  const rgb = parseInt(clean, 16);
  return (((alphaByte & 0xff) << 24) | rgb) >>> 0;
}

export function fontFamilyForArabicStyle(style: ArabicFontStyle): string {
  switch (style) {
    case 'amiri_quran':
      return "var(--font-amiri-quran, 'Amiri Quran', 'Amiri', serif)";
    case 'amiri_bold':
      return "var(--font-amiri-bold, 'Amiri Bold', 'Amiri', serif)";
    case 'scheherazade_new':
      return "var(--font-scheherazade, 'Scheherazade New', 'Amiri', serif)";
    case 'system_default':
      return 'var(--font-ui)';
  }
}

export function formatDurationMs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const hrs = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  const mm = String(mins).padStart(2, '0');
  const ss = String(secs).padStart(2, '0');
  return hrs > 0 ? `${hrs}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

export const ANNOTATION_TOOLS: ReadonlyArray<{
  id: AnnotationTool;
  name: string;
  shortLabel: string;
  hint: string;
  svg: string;
}> = [
  {
    id: 'smart_auto',
    name: 'Smart Auto',
    shortLabel: 'Auto',
    hint: 'Auto-snaps arrows, curves, circles, boxes & underlines',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 18L15 7"/><path d="M9 7h6v6"/><path d="M18 3v3M16.5 4.5h3M19 13v2M18 14h2"/></svg>',
  },
  {
    id: 'straight_arrow',
    name: 'Straight Arrow',
    shortLabel: 'Arrow',
    hint: 'Drag start to target point',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 19L19 5"/><path d="M10 5h9v9"/></svg>',
  },
  {
    id: 'curved_arrow',
    name: 'Curved Arrow',
    shortLabel: 'Curve',
    hint: 'Arc smoothly around content',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 17C6 7 14 5 19 9"/><path d="M14 6l5 3-4 4"/></svg>',
  },
  {
    id: 'circle_arrow',
    name: 'Circle + Arrow',
    shortLabel: 'Circ→',
    hint: 'Circles area and attaches pointer arrow',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="14.5" cy="14.5" r="5.5"/><path d="M4 4l6 6"/><path d="M6.5 10H10V6.5"/></svg>',
  },
  {
    id: 'circle_oval',
    name: 'Circle / Oval',
    shortLabel: 'Oval',
    hint: 'Clean ellipse callout',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><ellipse cx="12" cy="12" rx="8.5" ry="6"/></svg>',
  },
  {
    id: 'underline',
    name: 'Underline',
    shortLabel: 'Line',
    hint: 'Crisp horizontal emphasis line',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M4 17h16"/><path d="M7 13h10" stroke-opacity="0.45"/></svg>',
  },
  {
    id: 'highlighter',
    name: 'Highlighter',
    shortLabel: 'Hilite',
    hint: 'Translucent marker sweep',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="4.5" stroke-linecap="round" stroke-opacity="0.72"><path d="M4 15c4-4 12-4 16-6"/></svg>',
  },
  {
    id: 'box',
    name: 'Highlight Box',
    shortLabel: 'Box',
    hint: 'Rounded rectangle frame',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><rect x="4" y="6" width="16" height="12" rx="2.5"/></svg>',
  },
  {
    id: 'double_arrow',
    name: 'Double Arrow',
    shortLabel: '↔',
    hint: 'Connects two related items',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M9 8l-4 4 4 4"/><path d="M15 8l4 4-4 4"/></svg>',
  },
  {
    id: 'spotlight',
    name: 'Spotlight',
    shortLabel: 'Spot',
    hint: 'Dims surrounding screen to focus attention',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="5"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3" stroke-linecap="round"/></svg>',
  },
  {
    id: 'step_badge',
    name: 'Step Badge',
    shortLabel: '1-2-3',
    hint: 'Auto-incrementing numbered badge',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="8"/><text x="12" y="16" text-anchor="middle" fill="currentColor" stroke="none" font-size="11" font-weight="700">1</text></svg>',
  },
  {
    id: 'check_stamp',
    name: 'Check Stamp',
    shortLabel: '✓',
    hint: 'Crisp checkmark stamp',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 12.5l5 5L19.5 6.5"/></svg>',
  },
  {
    id: 'cross_stamp',
    name: 'Cross Stamp',
    shortLabel: '✕',
    hint: 'Crisp X rejection stamp',
    svg: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"><path d="M6 6l12 12M18 6L6 18"/></svg>',
  },
];

export const STROKE_COLOR_PRESETS: ReadonlyArray<{ label: string; argb: number; hex: string }> = [
  { label: 'Crimson', argb: 0xffff3b30, hex: '#ff3b30' },
  { label: 'Amber Gold', argb: 0xffffc107, hex: '#ffc107' },
  { label: 'Emerald', argb: 0xff10b981, hex: '#10b981' },
  { label: 'Cyan', argb: 0xff06b6d4, hex: '#06b6d4' },
  { label: 'Indigo', argb: 0xff6366f1, hex: '#6366f1' },
  { label: 'Magenta', argb: 0xffec4899, hex: '#ec4899' },
  { label: 'Pure White', argb: 0xffffffff, hex: '#ffffff' },
];

export const ALL_CALLOUT_ANIMATIONS: ReadonlyArray<{
  id: CalloutAnimation;
  label: string;
  proOnly: boolean;
}> = [
  { id: 'pop', label: 'Pop', proOnly: false },
  { id: 'typewriter', label: 'Typewriter', proOnly: true },
  { id: 'word_spotlight', label: 'Word Spotlight', proOnly: true },
  { id: 'pulse_loop', label: 'Pulse Loop', proOnly: true },
  { id: 'float_bounce', label: 'Float Bounce', proOnly: true },
  { id: 'kinetic_drop', label: 'Kinetic Drop', proOnly: true },
  { id: 'focus_part', label: 'Focus Part (**)', proOnly: true },
];
