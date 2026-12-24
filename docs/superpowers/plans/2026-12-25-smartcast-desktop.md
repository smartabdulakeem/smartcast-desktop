# SmartCast Desktop (`v1.0.0`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and ship **SmartCast Desktop v1.0.0** for Windows 10/11 (64-bit)—an ultra-lightweight teaching screen recorder with 100% DWM-invisible presenter controls (`WDA_EXCLUDEFROMCAPTURE`), 13 Smart Auto-Gesture annotation tools, Quranic Arabic & Harakat animated callouts/decks, and multi-mode Phone Camera input (System/Virtual webcams, Instant Wi-Fi QR WebRTC Browser Link, Wired USB Android Bridge) sharing Android's `₦20,000` Smart System Pro license.

**Architecture:** Rust + Tauri v2 hybrid app targeting `x86_64-pc-windows-gnu` (WinLibs UCRT MinGW64) with Windows' built-in Edge WebView2 (zero bundled Chromium, zero bundled FFmpeg). The floating overlay splits cleanly into two monitor-sized transparent windows: `viewer-stage` (captured in video: annotations, clean text-only callouts, camera bubble/reaction split with lazy WebGL2 AI cutout) and `presenter-hud` (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`—100% visible to the presenter, 100% invisible with zero black box in recordings), backed by pure Rust `Windows.Graphics.Capture` + Media Foundation hardware H.264/AAC encoding + WASAPI audio mixing + embedded Axum/Rustls LAN/USB phone camera server.

**Tech Stack:** Rust (`rustc 1.99.0`, `x86_64-pc-windows-gnu`), Tauri v2, `windows` crate (Win32/COM/WGC/MediaFoundation/WASAPI), `axum`, `tokio`, `rustls`, `rcgen`, `qrcode`, `hmac`/`sha2`, `serde`, Vite + TypeScript (zero heavy UI framework), Vitest, MediaPipe Selfie Segmenter WebGL2 (`selfie_segmenter.tflite`), NSIS per-user bundler.

**Spec:** [2026-12-25-smartcast-desktop-design.md](file:///C:/Users/HomePC/.gemini/antigravity/scratch/smartcast-desktop/docs/superpowers/specs/2026-12-25-smartcast-desktop-design.md)

## Global Constraints

- **Target OS & Toolchain:** Windows 10 (Build 19041+) & Windows 11 (64-bit), compiling cleanly under `x86_64-pc-windows-gnu` with zero MSVC-only C++ static library dependencies.
- **Zero Black-Box Policy:** NEVER fall back to `WDA_MONITOR` (`0x1`) if `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` fails on pre-19041 Windows 10; fall back to auto-hide controls and surface a one-time Settings banner.
- **RAM & Size Budgets:** `smartcast.exe` ≤ 25 MB idle / ≤ 70 MB recording; full process tree (`smartcast.exe` + shared `msedgewebview2.exe`) ≤ 130 MB idle / ≤ 230 MB recording (destroy `main` Dashboard WebView when closed to tray); per-user NSIS `.exe` installer ≤ 25 MB.
- **Exact Android Parity Values:**
  - Trial: 3 days (`259_200_000 ms`), backward-clock grace 5 min (`300_000 ms`), dual-anchored in `%APPDATA%\SmartCast\settings.json` + `HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs`.
  - Offline HMAC: `HmacSHA256`, secret `"smartcast-v1.1-offline-hmac-2026-tajweed-pro"`, message `"SMARTCAST-PRO:<base32Payload>"`, Base32 alphabet `"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"`, key pattern `SMARTCAST-PRO-<8>-<8>`.
  - Cloud License: Read-only Firestore REST `GET` to `https://firestore.googleapis.com/v1/projects/the-reading-blueprints-3745d/databases/(default)/documents/smart_system_licenses/{KEY}` accepting `app_id == "smartcast"` or `SS-*` Master Pass.
  - Paystack URL & Price: `"https://smartstudioo.vercel.app/app.html?slug=smartcast"`, `"₦20,000"`.
  - Free vs. Pro Parity: All 3 Camera Sources (System, Wi-Fi QR, USB Bridge), Monitor/Window/Region capture, 720p/1080p/Native, 30/60fps, invisible controls, 13 tools, Arabic/Harakat fonts & keypad, `POP` text, `BUBBLE` camera stay **FREE**; ONLY the 5 Android Pro gates (`Reaction Camera`, `AI Background Removal`, `6 Advanced Text Animations + Loop`, `TAJWEED_GOLD`, `App PIN Lock`) require Pro/Trial.
- **External Repo Hygiene:** When updating SmartStudioVault in Task 8, NEVER revert or commit pre-existing local edits in `SmartStudioVault/server.js` or `SmartStudioVault/public/js/dashboard.js`. Never log or commit secrets/tokens.

## Review Focus

1. **High-DPI & Multi-Monitor Negative Coordinates:** Windows secondary monitors placed left/above the primary display have negative coordinates and mixed DPI scaling (e.g., 125%/150%); `HitTestRouter` and `RegionCrop` must convert logical CSS pixels ↔ physical Win32 pixels cleanly without offset clicks or out-of-bounds crops (pinned in Tasks 4 & 5).
2. **Odd Dimensions & Resizing During Window/Region Capture:** H.264 Media Foundation `IMFSinkWriter` rejects odd pixel widths/heights and crashes if input frame size changes mid-recording when a user resizes a Single App Window; `RegionCrop` must snap to even dimensions and letterbox cleanly into the locked encoder surface (pinned in Task 5).
3. **Unauthorized LAN Devices & Stale QR Tokens:** On public/office Wi-Fi, another device probing the LAN camera port must never hijack or view the stream; the embedded Axum server must reject missing/invalid/expired per-session tokens on both HTTP and WebSocket upgrade with HTTP 401/403 (pinned in Task 6).
4. **Arabic Harakat / Combining Marks & Surrogate Pair Splits:** Backspace and `TYPEWRITER` reveal on Arabic words with stacked Harakat (`نۡ`, `بً`) or emoji must never split UTF-16 surrogates or break Arabic cursive ligatures mid-word (pinned in Task 3).
5. **Windows 10 Pre-19041 Affinity & Trial Clock Tampering:** Calling `WDA_EXCLUDEFROMCAPTURE` on unsupported Windows builds must not apply `WDA_MONITOR`, and setting the PC clock backward >5 minutes or deleting `settings.json` must not infinitely extend the 3-day trial (pinned in Tasks 2 & 4).

---

### Task 1: Project Scaffold, Android Asset Import, Settings & Portable `v1` Callout Deck Store

**Files:**
- Create: `package.json`, `tsconfig.json`, `vite.config.ts`, `vitest.config.ts`
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`, `src-tauri/src/main.rs`
- Create: `src-tauri/src/storage/mod.rs`, `src-tauri/src/storage/settings.rs`, `src-tauri/src/storage/decks.rs`
- Import Assets: `src/assets/fonts/{amiri_quran,amiri_regular,amiri_bold,scheherazade_new_regular,scheherazade_new_bold}.ttf`, `src/assets/models/selfie_segmenter.tflite`, `src-tauri/icons/icon.png`, `src-tauri/icons/icon.ico` (copied/converted from `C:\Users\HomePC\.gemini\antigravity\scratch\presenter-recorder-android`)
- Test: `src-tauri/src/storage/settings.rs` (`#[cfg(test)]`), `src-tauri/src/storage/decks.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: Approved spec & Android repo assets (`presenter-recorder-android/app/src/main/res/font/*.ttf`, `drawable-nodpi/ic_smartcast_brand.png`, `assets/selfie_segmenter.tflite`).
- Produces:
  - `storage::settings::{AppSettings, TrailFeel, CardTheme, ArabicFontStyle, CalloutAnimation, CameraLayoutMode, CardPosition, SfxStyle, CameraShape, CameraSizePreset, CameraRingStyle, BackgroundMode, VideoResolution, BitratePreset, AudioMode, EdgeSide, CaptureTargetMode, CameraSourceMode, SettingsStore}`
  - `AppSettings::clamped(&self) -> AppSettings`
  - `AppSettings::reset_pro_only_fields(&self) -> AppSettings`
  - `AppSettings::reset_configurable_preserving_license(&self) -> AppSettings`
  - `SettingsStore::new(dir: PathBuf) -> SettingsStore`, `load(&self) -> AppSettings`, `save(&self, settings: &AppSettings) -> Result<(), String>`
  - `storage::decks::{CalloutDeck, CalloutCard, DeckStore}` with `DeckStore::load_all()`, `save_deck(&self, deck: CalloutDeck)`, `delete_deck(&self, deck_id: &str)`, `decode_v1_json(raw: &str) -> Result<CalloutDeck, String>`, `encode_v1_json(deck: &CalloutDeck) -> Result<String, String>`

- [ ] **Step 1: Initialize git repo, scaffold Tauri v2 + Vite + TypeScript project, and import Android assets**

Create `C:\Users\HomePC\.gemini\antigravity\scratch\smartcast-desktop` with `git init`, `package.json` (`vite`, `typescript`, `vitest`, `@tauri-apps/api`, `@tauri-apps/cli`), `src-tauri/Cargo.toml` (`tauri = "2"`, `serde`, `serde_json`, `thiserror`, `chrono`, `uuid`), and copy the 5 SIL OFL Arabic fonts, `selfie_segmenter.tflite`, and `ic_smartcast_brand.png` (generating `src-tauri/icons/icon.ico` via Python Pillow or PowerShell). Verify `cargo check` resolves cleanly on `x86_64-pc-windows-gnu`.

- [ ] **Step 2: Write failing Rust unit tests for `AppSettings` and `CalloutDeck` v1 compatibility**

In `src-tauri/src/storage/settings.rs` and `src-tauri/src/storage/decks.rs`, write tests:
- `test_settings_defaults_and_clamping`: asserts `auto_pause_on_menu == false`, `fade_hold_seconds == 2.0`, `callout_hold_seconds == 5.0`, `camera_background_mode == BackgroundMode::Original`; asserts `NaN`/out-of-range values clamp to `[1.0..=10.0]` (`fade_hold_seconds`), `[2.0..=10.0]` (`callout_hold_seconds`), `[0.30..=0.65]` (`camera_split_fraction`), and `video_fps` snaps to `{30, 60}`, `countdown_seconds` snaps to `{0, 3, 5}`.
- `test_reset_pro_only_fields_preserves_free_and_resets_five_pro_gates`: sets all 5 Pro fields (`TajweedGold`, `Typewriter`, `callout_loop_animation = true`, `HalfTop`, `Cutout`, `app_lock_enabled = true`) plus Free fields (`camera_source_mode = WifiQr`, `capture_target_mode = Window`); asserts `reset_pro_only_fields()` clears keys and resets ONLY the 5 Pro fields while preserving `WifiQr` and `Window`.
- `test_reset_configurable_preserving_license`: asserts trial timestamp, cloud key, offline key, and `terms_accepted_version` survive settings reset.
- `test_decode_android_v1_deck_json_round_trip`: decodes an exact Android `schemaVersion: 1` JSON payload containing Arabic text with Harakat (`"نۡ **تنوين**"`) and camelCase keys (`deckId`, `updatedAt`, `holdSeconds`, `loopAnimation`), verifies typed enum normalization, and rejects `schemaVersion: 2` or empty `cards` / invalid JSON with descriptive `Err`.

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml storage::`
Expected: FAIL (types/functions unimplemented).

- [ ] **Step 4: Implement `storage::settings` and `storage::decks`**

Implement `AppSettings` (using `#[serde(rename_all = "camelCase", default)]` for clean TS IPC), atomic write (`write temp + rename`) in `SettingsStore`, and wire-compatible `#[serde(rename_all = "camelCase")]` `CalloutDeck` / `CalloutCard` codec in `storage::decks` matching `CalloutDeckModels.kt` (`schemaVersion = 1`, `MIN_HOLD_SECONDS = 1.0`, `MAX_HOLD_SECONDS = 60.0`, default sample bilingual English + Quranic Arabic starter deck on first launch).

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml storage::`
Expected: PASS (all storage tests green, 0 warnings).

- [ ] **Step 6: Commit**

```powershell
git add .
git commit -m "chore: scaffold SmartCast Desktop v1.0.0 with Android assets, settings & v1 deck store"
```

---

### Task 2: Unified Security, 3-Day Free Trial, Smart System Cloud & Offline HMAC Licensing, Legal Gate & App PIN Lock

**Files:**
- Create: `src-tauri/src/security/mod.rs`, `src-tauri/src/security/license.rs`, `src-tauri/src/security/legal.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (add `hmac`, `sha2`, `reqwest` with `rustls-tls` + `json`, `winreg`)
- Test: `src-tauri/src/security/license.rs` (`#[cfg(test)]`), `src-tauri/src/security/legal.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `storage::settings::AppSettings`
- Produces:
  - `security::license::{AccessTier, ProEntitlements, LicenseVerificationResult, CloudLicenseResult, TrialAnchor}`
  - `verify_offline_key(raw_key: &str) -> LicenseVerificationResult`
  - `generate_offline_key(payload: &str) -> String`
  - `looks_like_smart_system_key(raw_key: &str) -> bool`
  - `parse_firestore_license_document(raw_json: &str, requested_key: &str, now_epoch_ms: i64) -> CloudLicenseResult`
  - `verify_cloud_key(raw_key: &str, now_epoch_ms: i64) -> CloudLicenseResult` (async)
  - `resolve_entitlements(settings: &AppSettings, anchor_epoch_ms: i64, now_epoch_ms: i64) -> ProEntitlements`
  - `resolve_first_launch_epoch_ms(settings_ts: i64, registry_ts: Option<i64>, now_epoch_ms: i64) -> i64`
  - `TrialAnchor::read_or_init(settings_ts: i64, now_epoch_ms: i64) -> i64` (reads/writes `HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs`)
  - `security::legal::{CURRENT_POLICY_VERSION, get_legal_documents, hash_pin, verify_pin}`

- [ ] **Step 1: Write failing Rust unit tests (including Review Focus #5 clock/anchor tamper tests)**

In `src-tauri/src/security/license.rs` and `legal.rs`, write tests:
- `test_offline_hmac_matches_android_vector`: verifies `generate_offline_key("OWNER")` produces the exact key format accepted by `ProLicenseManager.kt` (`SMARTCAST-PRO-<8>-<8>`) and verifies a known Android key vector, while rejecting tampered signature or malformed input.
- `test_firestore_parser_handles_active_revoked_expired_wrong_app_and_master_pass`: asserts `app_id = "smartcast"` + `status = "active"` + `expires_at = "Lifetime"` returns `Valid(expires_at = 0)`; `SS-MASTER-3650D-ABCDEF` with `app_id = "smartstudio"` returns `Valid`; `"revoked"`, past ISO date, or `app_id = "siteest"` return descriptive `Invalid`.
- `test_trial_active_expired_and_backward_clock_tampering`: asserts `now = first + 24h` grants `AccessTier::FreeTrial` with `48h` remaining; `now = first + 73h` returns `FreeExpired`; `now = first - 10min` (exceeding 5-min grace) returns `0` remaining (`FreeExpired`).
- `test_trial_anchor_survives_deleted_settings_json` *(Review Focus #5)*: asserts `resolve_first_launch_epoch_ms(settings_ts = 0, registry_ts = Some(old_ts), now = old_ts + 4 days)` returns `old_ts` so deleting `settings.json` cannot reset the 3-day trial.
- `test_entitlements_parity_free_vs_pro`: asserts `FreeExpired` sets the exact 5 Pro flags (`can_use_reaction_camera`, `can_use_ai_background_removal`, `can_use_advanced_text_animations`, `can_use_tajweed_gold_theme`, `can_use_app_lock`) to `false` while `can_use_phone_camera_bridges` and `can_use_all_capture_modes` remain `true`.
- `test_pin_hash_and_verify`: asserts salted SHA-256 hash verifies correct 4–8 digit PIN, rejects wrong PIN, and produces different salts for identical PINs.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml security::`
Expected: FAIL.

- [ ] **Step 3: Implement `security::license` and `security::legal`**

Port `ProLicenseManager.kt` and `SmartSystemLicenseClient.kt` byte-for-byte in algorithm (HMAC-SHA256 with `"smartcast-v1.1-offline-hmac-2026-tajweed-pro"`, 5-byte Base32 encoding, constant-time signature comparison, 8s timeout Firestore REST `GET` via `reqwest` with `rustls-tls`), add `winreg` `HKCU\Software\SmartStudio\SmartCast` trial anchor, and populate Desktop-tailored offline Terms & Privacy copy in `legal.rs`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml security::`
Expected: PASS.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/Cargo.toml src-tauri/src/lib.rs src-tauri/src/security
git commit -m "feat(security): add Smart System cloud/HMAC licensing, anchored 3-day trial & legal/PIN lock"
```

---

### Task 3: Shared Pure-TypeScript Presenter Core Engines (1:1 Android Parity + Vitest Suite)

**Files:**
- Create: `src/core/types.ts`
- Create: `src/core/gesture-classifier.ts`
- Create: `src/core/spring-trail.ts`
- Create: `src/core/callout-animator.ts`
- Create: `src/core/arabic-keypad.ts`
- Create: `src/core/camera-geometry.ts`
- Test: `src/core/__tests__/gesture-classifier.test.ts`, `src/core/__tests__/callout-animator.test.ts`, `src/core/__tests__/arabic-keypad.test.ts`, `src/core/__tests__/camera-geometry.test.ts`

**Interfaces:**
- Consumes: Settings/Deck JSON shapes matching Task 1 (`camelCase`).
- Produces:
  - `classifySmartGesture(points, screenW, screenH, dpr, autoAttachArrow): RecognizedShape`
  - `buildExplicitShape(tool, points, screenW, screenH, dpr, stepNumber, autoAttachArrow): RecognizedShape`
  - `SpringTrailFilter` (`reset(x, y, t)`, `advance(x, y, t): StrokePoint`)
  - `parseFocusSpans(rawText): ParsedCalloutText`, `computeTypewriterVisibleLength(parsed, progress): number`, `computeSpotlightWordIndex(wordCount, elapsedMs, stepMs, loop): number`, `computeFocusHighlightIntensity(elapsedMs, periodMs): number`, `resolveEffectiveAnimation(card, settings, isPro)`, `resolveEffectiveTheme(card, settings, isPro)`
  - `HARAKAT_STRIP`, `TAJWEED_PRESETS`, `ARABIC_LETTER_ROWS`, `insertAtCursor`, `backspaceAtCursor`, `wrapSelectionWithFocus`
  - `computeCameraRect(mode, splitFraction, screenW, screenH, dpr)`, `adjustSplitFractionByDrag(mode, current, dyPx, screenH)`, `nextToggleCameraLayout(current, lastReaction)`

- [ ] **Step 1: Write failing Vitest suites (including Review Focus #4 Arabic Harakat & surrogate tests)**

Write focused unit tests covering:
- All 13 annotation tools + Smart Auto-Gesture classification (tap → `PulseRing`, closed loop → `CircleWithArrow` / `CircleOval`, 4-corner loop → `HighlightBox`, horizontal stroke → `Underline`, curved stroke → `CurvedArrow`, straight stroke → `StraightArrow`, NaN/empty points resilience).
- `SpringTrailFilter` (`OFF` snaps immediately, `SILKY` lags smoothly without overshoot).
- `CalloutTextAnimator` *(Review Focus #4)*: verifies `parseFocusSpans("بِسْمِ **اللَّهِ** الرَّحْمَٰنِ")` preserves combining harakat inside focus ranges; verifies `computeTypewriterVisibleLength` on Arabic string ONLY stops on whole-word boundaries (never breaking cursive ligatures mid-word) and never splits UTF-16 emoji surrogate pairs on English/emoji strings; verifies Pro degradation to `POP` / `DARK_GLASS` when `isPro = false`.
- `ArabicKeypadLayout` *(Review Focus #4)*: verifies `backspaceAtCursor` deletes a single combining harakah or full emoji code point without leaving dangling UTF-16 half-surrogates, and `wrapSelectionWithFocus` toggles `**...**` idempotently.
- `CameraLayoutGeometry`: verifies `HALF_TOP`, `HALF_BOTTOM` (`0.30..0.65` clamp), `CORNER_LARGE`, and 1-tap `BUBBLE ↔ HALF` toggle.

- [ ] **Step 2: Run Vitest to verify tests fail**

Run: `npx vitest run`
Expected: FAIL (modules missing).

- [ ] **Step 3: Implement the 5 pure-TS core modules**

Port exact constants and geometry math from `SmartGestureClassifier.kt`, `SpringTrailFilter.kt`, `CalloutTextAnimator.kt`, `ArabicKeypadLayout.kt`, and `CameraLayoutGeometry.kt`.

- [ ] **Step 4: Run Vitest to verify all pass**

Run: `npx vitest run`
Expected: PASS (0 failures).

- [ ] **Step 5: Commit**

```powershell
git add src/core
git commit -m "feat(core): port Smart Auto-Gesture, SpringTrail, Arabic Callout Animator, Keypad & Camera Geometry"
```

---

### Task 4: Win32 Native Layer — 2-Window DWM Affinity (`WDA_EXCLUDEFROMCAPTURE`), Hit-Test Router, Multi-Monitor & Global Hotkeys

**Files:**
- Create: `src-tauri/src/win32/mod.rs`, `src-tauri/src/win32/affinity.rs`, `src-tauri/src/win32/hit_test.rs`, `src-tauri/src/win32/monitors.rs`, `src-tauri/src/win32/hotkeys.rs`
- Modify: `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (add `windows` crate with Win32 UI/Gdi/Dwm/System features), `src-tauri/tauri.conf.json`
- Test: `src-tauri/src/win32/affinity.rs`, `src-tauri/src/win32/hit_test.rs`, `src-tauri/src/win32/hotkeys.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `storage::settings::AppSettings`
- Produces:
  - `win32::affinity::{AffinityStatus, is_build_eligible_for_exclude(build: u32) -> bool, apply_exclude_from_capture(hwnd: isize) -> AffinityStatus}`
  - `win32::hit_test::{ScreenRect, HitTestRouter}` (`update_hud_rects(rects: Vec<ScreenRect>)`, `set_draw_mode(enabled: bool)`, `set_live_writer_focused(focused: bool)`, `resolve_window_passthrough(cursor_x: i32, cursor_y: i32, monitor_origin: (i32, i32), scale_factor: f64) -> (bool, bool)` returning `(hud_transparent, stage_transparent)`)
  - `win32::monitors::{MonitorInfo, WindowTargetInfo, enumerate_monitors() -> Vec<MonitorInfo>, enumerate_capturable_windows() -> Vec<WindowTargetInfo>, get_window_live_rect(hwnd: isize) -> Option<ScreenRect>}`
  - `win32::hotkeys::{HotkeyAction, HotkeyBinding, HotkeyManager}` (9 default shortcuts: `Ctrl+Shift+R/P/D/T/C/H/X/Right/Left`)
  - Tauri commands: `arm_overlay(monitor_id)`, `disarm_overlay()`, `update_hud_hit_rects(rects)`, `set_draw_mode(enabled)`, `set_live_writer_focus(focused)`, `list_monitors()`, `list_windows()`, `get_affinity_status()`
  - System Tray icon (`SmartCast`) with `Open Dashboard`, `Arm/Disarm Overlay`, `Start/Stop Recording`, `Phone Camera QR`, `Quit` — closing `main` while armed destroys/unloads `main` to keep idle RAM low.

- [ ] **Step 1: Write failing Rust unit tests (including Review Focus #1 DPI/negative coords & #5 Win10 build check)**

Write tests:
- `test_build_eligibility_for_exclude_from_capture` *(Review Focus #5)*: asserts builds `19041`, `22621`, `26100` return `true`; builds `18363`, `17763` return `false` and map to `AffinityStatus::FallbackAutoHide` (NEVER `WDA_MONITOR`).
- `test_hit_test_router_negative_monitor_and_150_dpi` *(Review Focus #1)*: configures a secondary monitor at origin `(-1920, -200)` with `scale_factor = 1.5` and an Edge Pill CSS rect `(10, 100, 48, 220)`; asserts physical cursor inside scaled rect yields `hud_transparent = false` (interactive), cursor outside with `draw_mode = false` yields `(true, true)` (click-through to underlying app), and cursor outside with `draw_mode = true` yields `(true, false)` (`viewer-stage` receives draw input).
- `test_live_writer_focus_lock`: asserts when `live_writer_focused = true`, `hud_transparent` stays `false` over the writer rect and requests activatable style (`!WS_EX_NOACTIVATE`).
- `test_default_hotkeys_unique_and_parseable`: asserts all 9 default bindings parse to distinct `(modifiers, vk)` pairs with zero conflicts.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml win32::`
Expected: FAIL.

- [ ] **Step 3: Implement `win32/{affinity,hit_test,monitors,hotkeys}.rs`, System Tray & 2-window Tauri orchestration**

Apply `SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(0x00000011))` immediately on `presenter-hud` creation; run lightweight 60 Hz `GetCursorPos` loop ONLY while overlay is armed (paused when disarmed) toggling `WS_EX_TRANSPARENT` only when state changes; keep `presenter-hud` z-ordered immediately above `viewer-stage` on the target monitor.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml win32::`
Expected: PASS.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/Cargo.toml src-tauri/tauri.conf.json src-tauri/src
git commit -m "feat(win32): add 2-window WDA_EXCLUDEFROMCAPTURE overlay, DPI hit-test router, tray & global hotkeys"
```

---

### Task 5: Native Recording Engine (`Windows.Graphics.Capture` + Media Foundation H.264/AAC) & WASAPI + Procedural SFX Audio

**Files:**
- Create: `src-tauri/src/capture/mod.rs`, `src-tauri/src/capture/pause_clock.rs`, `src-tauri/src/capture/region.rs`, `src-tauri/src/capture/wgc.rs`, `src-tauri/src/capture/encoder.rs`
- Create: `src-tauri/src/audio/mod.rs`, `src-tauri/src/audio/sfx.rs`, `src-tauri/src/audio/mixer.rs`, `src-tauri/src/audio/wasapi.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (add `windows` features for `Graphics_Capture`, `Graphics_DirectX_Direct3D11`, `Win32_Media_MediaFoundation`, `Win32_Media_Audio`, `Win32_System_Com`)
- Test: `src-tauri/src/capture/pause_clock.rs`, `src-tauri/src/capture/region.rs`, `src-tauri/src/audio/sfx.rs`, `src-tauri/src/audio/mixer.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `storage::settings::{AppSettings, AudioMode, BitratePreset, SfxStyle, VideoResolution}`, `win32::monitors::{MonitorInfo, get_window_live_rect}`
- Produces:
  - `capture::pause_clock::PauseOffsetClock` (`start(now_us)`, `pause(now_us)`, `resume(now_us)`, `adjusted_pts_us(raw_now_us) -> i64`)
  - `capture::region::{CropRect, resolve_even_crop(target: CropRect, monitor: CropRect) -> CropRect, fit_letterbox_rect(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> CropRect}`
  - `capture::RecordingController` (`start(config)`, `pause()`, `resume()`, `stop() -> Result<PathBuf, String>`, `status()`)
  - `audio::sfx::synthesize_sfx(style: SfxStyle) -> Vec<i16>` (48 kHz mono Int16 PCM matching `SfxSynthesizer.kt`)
  - `audio::mixer::PcmAudioMixer` (`mix_stereo_frame(mic: &[i16], loopback: &[i16], sfx: &[i16], mode: AudioMode, sfx_vol: f32, include_sfx: bool) -> (Vec<i16>, f32)` returning interleaved stereo + normalized mic RMS `0.0..=1.0`)
  - Tauri commands: `start_recording(request)`, `pause_recording()`, `resume_recording()`, `stop_recording()`, `play_sfx(style)`, `list_audio_devices()`, `open_recordings_folder()`

- [ ] **Step 1: Write failing Rust unit tests (including Review Focus #1 negative monitor & #2 odd/resized H.264 crop tests)**

Write tests:
- `test_pause_offset_clock_excises_multiple_pauses`: verifies raw PTS across start → pause 2s → resume → pause 3.5s → resume produces continuous zero-gap adjusted PTS.
- `test_region_crop_enforces_even_h264_dims_and_clamps_monitor` *(Review Focus #1 & #2)*: passes odd dimensions (`1281x721`) and partially off-monitor rects on a negative-origin monitor `(-1920, 0, 1920, 1080)`; asserts output `width % 2 == 0`, `height % 2 == 0`, `width >= 64`, `height >= 64`, strictly inside monitor bounds; verifies `fit_letterbox_rect` handles mid-recording window resizes without overflow.
- `test_sfx_synthesizer_matches_android_durations_and_zero_tail`: asserts `CrispPop` = 3360 samples (70ms @ 48kHz), `SoftPop` = 4320 samples (90ms), `Whoosh` = 6720 samples (140ms), `Off` = 0 samples, and final samples taper to zero (no click).
- `test_pcm_mixer_modes_clipping_and_rms`: verifies all 5 `AudioMode` variants (`MicInternalSfx`, `MicSfx`, `MicOnly`, `InternalOnly`, `Mute`), asserts loud inputs clamp safely to `[i16::MIN, i16::MAX]` without wrap-around, and verifies mic RMS stays in `0.0..=1.0`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml capture:: audio::`
Expected: FAIL.

- [ ] **Step 3: Implement `capture/*` and `audio/*`**

Implement WGC `Direct3D11CaptureFramePool` (monitor capture + live window/region crop via `D3D11` staging/copy with letterbox if window resizes), Media Foundation `IMFSinkWriter` (`MFVideoFormat_H264` with `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS = TRUE` + automatic software fallback, `MFAudioFormat_AAC` 48 kHz stereo 192 kbps) writing to `%USERPROFILE%\Videos\SmartCast\SmartCast_YYYYMMDD_HHMMSS.mp4`, WASAPI Loopback + Mic threads + local SFX playback, and 20 Hz `smartcast://mic-rms` event emission for the voice-reactive camera ring.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml capture:: audio::`
Expected: PASS.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/Cargo.toml src-tauri/src/lib.rs src-tauri/src/capture src-tauri/src/audio
git commit -m "feat(capture): add native WGC + Media Foundation H.264/AAC recorder & WASAPI/SFX audio engine"
```

---

### Task 6: Multi-Mode Phone Camera Bridge — Embedded LAN QR WebRTC Server & Wired USB Android Bridge

**Files:**
- Create: `src-tauri/src/phone_cam/mod.rs`, `src-tauri/src/phone_cam/qr.rs`, `src-tauri/src/phone_cam/server.rs`, `src-tauri/src/phone_cam/usb_bridge.rs`, `src-tauri/src/phone_cam/mobile_page.html`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (add `axum` with `ws`, `axum-server` with `tls-rustls`, `rcgen`, `qrcode`, `local-ip-address`, `rand`)
- Test: `src-tauri/src/phone_cam/qr.rs`, `src-tauri/src/phone_cam/server.rs`, `src-tauri/src/phone_cam/usb_bridge.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: Tokio runtime from Tauri
- Produces:
  - `phone_cam::qr::{PhoneSessionInfo, generate_session_token() -> String, pick_best_lan_ipv4(candidates: &[(&str, IpAddr)]) -> Option<Ipv4Addr>, render_qr_svg(url: &str) -> String}`
  - `phone_cam::server::{PhoneCamServer}` (`start_wifi_https() -> Result<PhoneSessionInfo, String>`, `start_usb_http() -> Result<PhoneSessionInfo, String>`, `rotate_token()`, `stop()`, `validate_token(expected: &str, provided: Option<&str>) -> bool`)
  - `phone_cam::usb_bridge::{AdbDevice, find_adb_binary(), parse_adb_devices_output(raw: &str) -> Vec<AdbDevice>, setup_usb_reverse(adb_path: &Path, serial: &str, port: u16) -> Result<(), String>, launch_phone_browser(adb_path: &Path, serial: &str, url: &str) -> Result<(), String>}`
  - Embedded `mobile_page.html` (~15 KB zero-dependency mobile WebRTC sender: Front/Back camera toggle, `720p`/`1080p` toggle, Torch toggle, Dim Screen overlay to keep phone cool, auto-reconnect).
  - Tauri commands: `start_phone_wifi_bridge()`, `stop_phone_wifi_bridge()`, `list_usb_android_devices()`, `start_phone_usb_bridge(serial)`, `stop_phone_usb_bridge()`, `send_webrtc_signal(payload)` (and emits `smartcast://webrtc-signal` to `viewer-stage`).

- [ ] **Step 1: Write failing Rust unit tests (including Review Focus #3 unauthorized LAN token rejection)**

Write tests:
- `test_token_validation_rejects_missing_wrong_or_rotated_tokens` *(Review Focus #3)*: asserts `validate_token` requires constant-time exact match, rejects empty/mismatched query tokens, and an Axum router test confirms `GET /cam` and `GET /ws` return `401 Unauthorized` without valid `?token=<session_token>` and `200 OK` with valid token.
- `test_pick_best_lan_ipv4_skips_loopback_apipa_and_virtual_adapters`: feeds `127.0.0.1`, `169.254.10.5`, `"vEthernet (WSL)" 172.24.0.1`, and `"Wi-Fi" 192.168.1.42`; asserts `192.168.1.42` is selected.
- `test_render_qr_svg_produces_valid_svg`: asserts generated SVG contains `<svg` and `</svg>` and encodes the full URL.
- `test_parse_adb_devices_output`: parses multi-line `adb devices -l` output containing `device`, `offline`, and `unauthorized` entries; returns statuses accurately so UI can guide the user if USB debugging needs approval.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --manifest-path src-tauri/Cargo.toml phone_cam::`
Expected: FAIL.

- [ ] **Step 3: Implement `phone_cam/{qr,server,usb_bridge}.rs` and `mobile_page.html`**

Generate/cache local self-signed TLS cert (`rcgen` with SAN covering detected LAN IP + `localhost`) in `%APPDATA%\SmartCast\certs\` for Wi-Fi HTTPS (`getUserMedia` secure context on iOS Safari & Android Chrome), serve plain HTTP on `127.0.0.1:<usb_port>` for USB `adb reverse` (zero certificate prompt on Chrome Android!), and relay WebRTC offer/answer/ICE JSON strictly between the single authenticated phone peer and `viewer-stage`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml phone_cam::`
Expected: PASS.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/Cargo.toml src-tauri/src/lib.rs src-tauri/src/phone_cam
git commit -m "feat(phone-cam): add Wi-Fi QR WebRTC server & wired USB Android ADB camera bridge"
```

---

### Task 7: Frontend Windows — `viewer-stage`, `presenter-hud` (Invisible Controls) & `dashboard`

**Files:**
- Create: `index.html`, `viewer.html`, `hud.html` (Vite multi-page entrypoints — each loads only its own minimal JS bundle!)
- Create: `src/shared/fonts.css`, `src/shared/ipc.ts`, `src/shared/styles.css`
- Create: `src/windows/viewer-stage/main.ts`, `src/windows/viewer-stage/annotation-canvas.ts`, `src/windows/viewer-stage/callout-stage.ts`, `src/windows/viewer-stage/camera-stage.ts`, `src/windows/viewer-stage/ai-segmenter.ts`
- Create: `src/windows/presenter-hud/main.ts`, `src/windows/presenter-hud/edge-pill.ts`, `src/windows/presenter-hud/quick-panel.ts`, `src/windows/presenter-hud/live-writer.ts`, `src/windows/presenter-hud/synced-controls.ts`, `src/windows/presenter-hud/region-selector.ts`
- Create: `src/windows/dashboard/main.ts`, `src/windows/dashboard/home-tab.ts`, `src/windows/dashboard/decks-tab.ts`, `src/windows/dashboard/phone-cam-tab.ts`, `src/windows/dashboard/settings-tab.ts`, `src/windows/dashboard/security-gate.ts`
- Test: `src/windows/__tests__/synced-controls.test.ts`

**Interfaces:**
- Consumes: All Rust Tauri commands from Tasks 1, 2, 4, 5, 6 and all pure-TS core modules from Task 3.
- Produces:
  - **`viewer-stage`:** Pure broadcast canvas (`AnnotationCanvas` 60fps with 13 tools, Smart Auto-Gesture, SpringTrail, fade/pin), pure clean `CalloutStage` (bundled `Amiri Quran` / `Amiri` / `Scheherazade New` fonts, 4 themes, 7 60fps animations, ZERO buttons/chrome), and `CameraStage` (direct `<video>` for System Webcams + WebRTC peer receiver for Wi-Fi QR / USB Bridge, Circle/Box/Capsule/Cutout shapes, Half-Top/Half-Bottom/Corner-Large reaction splits, Solid/Gradient/Voice-Reactive rings, Presenter Name Badge, lazy WebGL2 MediaPipe `selfie_segmenter.tflite` loaded ONLY when `BackgroundMode != ORIGINAL`).
  - **`presenter-hud` (`WDA_EXCLUDEFROMCAPTURE`):** Slim Edge Pill (1-tap `✎` Draw, `T` Live Text, `📷` Camera, `●` Record, Expand `▾`), expandable Side Quick Panel & Deck Drawer (Auto-Pause OFF by default), Live Writer with built-in Arabic + 12 Harakat + 4 Tajweed presets keypad (live typing without pausing!), Floating Word Control Strip positioned dynamically right above active callout (`⋮⋮`, `Anim`, `↻`, `📌`, `✎`, `✕`), Camera Resize Handle (`⤢`) & Half-Screen Split Bar synced to camera bounds, Custom Region Selector (`Free / 16:9 / 9:16 / 1:1`), Countdown & Timer HUD — publishing union of active interactive DOM `getBoundingClientRect()` rects to Rust `update_hud_hit_rects` on layout/state changes.
  - **`dashboard`:** Terms & Privacy Gate (`v1`), optional PIN Lock, Home (Arm Overlay, Monitor/Window/Region selector, Audio mode & Mic picker, 3-day trial / Pro badge), Decks (CRUD + Android `v1` JSON Import/Export), Phone Camera (System camera picker + live Wi-Fi QR SVG with clear 1-tap self-signed note + 1-click USB Android Bridge), visual icon-driven Settings (13-arrow SVG grid, live animated callout preview, hotkeys display, Pro unlock modal with `₦20,000` Paystack link + Smart System `SC-*` / offline key activator).

- [ ] **Step 1: Write failing Vitest tests for HUD/Stage coordinate synchronization & hit-rect emission**

In `src/windows/__tests__/synced-controls.test.ts`, test `computeSyncedWordBarRect(calloutRect, screenW, screenH)` and `computeSyncedCameraHandleRect(cameraRect, layoutMode)` ensuring the invisible Floating Word Control Strip stays clamped on-screen right above (or below if near top edge) the callout card, and the `⤢` resize handle stays anchored to the camera bubble corner across all 4 layouts.

- [ ] **Step 2: Run Vitest to verify test fails**

Run: `npx vitest run src/windows/__tests__/synced-controls.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `viewer-stage`, `presenter-hud`, and `dashboard` multi-page Vite bundles**

Wire Tauri event bus (`smartcast://state`, `smartcast://callout`, `smartcast://camera-bounds`, `smartcast://mic-rms`, `smartcast://webrtc-signal`, `smartcast://hotkey`) so `viewer-stage` and `presenter-hud` stay in sub-millisecond lockstep with zero layout jitter. Ensure `ai-segmenter.ts` dynamically imports the segmentation pipeline ONLY on `BackgroundMode != ORIGINAL` and disposes WebGL textures immediately when returning to `ORIGINAL`.

- [ ] **Step 4: Run TypeScript typecheck, Vitest suite, and Vite production build**

Run: `npx tsc --noEmit; npx vitest run; npm run build`
Expected: 0 TypeScript errors, all Vitest suites PASS, `dist/` builds cleanly with 3 slim HTML entrypoints (`index.html`, `viewer.html`, `hud.html`).

- [ ] **Step 5: Commit**

```powershell
git add index.html viewer.html hud.html src
git commit -m "feat(ui): implement viewer-stage, invisible presenter-hud & dashboard with Arabic keypad and lazy AI cutout"
```

---

### Task 8: End-to-End Windows Verification, RAM & DWM Exclusion Proof, Per-User NSIS Installer & GitHub / SmartStudioVault Release

**Files:**
- Modify: `src-tauri/tauri.conf.json` (NSIS per-user config, version `1.0.0`, product name `SmartCast`, bundle identifier `com.smartstudio.smartcast`)
- Create: `README.md` (Windows build, Phone Camera Wi-Fi QR & USB guide, hotkeys)
- Modify (External, staged explicitly): `C:\Users\HomePC\Documents\GitHub\SmartStudioVault\apps.json` (add `"windows"` platform card to existing `smartcast` entry)

**Interfaces:**
- Consumes: Complete Rust + Vite app from Tasks 1–7.
- Produces:
  - Per-user NSIS installer (`SmartCast_1.0.0_x64-setup.exe`, ≤ 25 MB) + SHA-256 digest
  - Verified live Windows test recording proving DWM exclusion (zero black boxes, zero presenter controls in recorded `.mp4`) & verified RAM measurement
  - Public GitHub repository `smartabdulakeem/smartcast-desktop` + Release `v1.0.0`
  - Updated SmartStudioVault `smartcast` page offering both Android `.apk` and Windows `.exe` downloads

- [ ] **Step 1: Run full Rust & Frontend test suites**

Run: `cargo test --manifest-path src-tauri/Cargo.toml` and `npx vitest run`
Expected: 100% PASS, 0 warnings, 0 failures.

- [ ] **Step 2: Build release binary & per-user NSIS Windows installer**

Run: `npx tauri build --bundles nsis`
Expected: `src-tauri/target/release/bundle/nsis/SmartCast_1.0.0_x64-setup.exe` generated, size ≤ 25 MB.

- [ ] **Step 3: Live Windows Verification (DWM Exclusion Proof, RAM Budget & Phone Server Check)**

Launch the compiled `smartcast.exe`, verify:
1. `Get-Process` reports `smartcast.exe` WorkingSet ≤ 25 MB idle (≤ 70 MB recording) and total process tree (`smartcast.exe` + `msedgewebview2.exe`) within spec targets (`≤ 130 MB` idle / `≤ 230 MB` recording).
2. `WDA_EXCLUDEFROMCAPTURE` status reports active on Windows 10/11.
3. Record a short test `.mp4` with the Quick Panel, Floating Word Control Strip, and Camera `⤢` visible on screen → extract a frame via `ffmpeg` and inspect with `read_file` to confirm **clean broadcast output with zero black boxes and zero visible controls**.
4. Verify Wi-Fi QR HTTPS endpoint returns `401` without token and `200` with session token.

- [ ] **Step 4: Publish `smartcast-desktop` `v1.0.0` to GitHub Releases & update SmartStudioVault**

Create GitHub repo `smartabdulakeem/smartcast-desktop`, push `main`, publish GitHub Release `v1.0.0` with `SmartCast_1.0.0_x64-setup.exe` + SHA-256, and add the `"windows"` platform entry inside `SmartStudioVault/apps.json` (`slug: "smartcast"`), staging ONLY `apps.json` (preserving user's local edits in `server.js` and `public/js/dashboard.js`) and pushing to `SmartStudioVault` `main`.

- [ ] **Step 5: Final verification & commit**

Verify `git status` is clean in `smartcast-desktop` and GitHub Release `v1.0.0` asset URL responds cleanly.
