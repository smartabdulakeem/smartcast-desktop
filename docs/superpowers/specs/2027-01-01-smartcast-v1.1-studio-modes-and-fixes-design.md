# SmartCast Desktop v1.1.0 — Studio Modes, App-Locked Capture & Core Fixes Design

**Date:** 2027-01-01
**Status:** Ready for Approval (Builder-Checked)
**Target Repo:** `C:\Users\HomePC\.gemini\antigravity\scratch\smartcast-desktop` (builds on `v1.0.1` commit `09a3c0c`)
**Companion Repo:** `C:\Users\HomePC\.gemini\antigravity\scratch\presenter-recorder-android` (wire-compatible, no breaking protocol changes)

---

## 1. Intent & Why

Real-world testing of SmartCast Desktop `v1.0.1` exposed three friction points during live tutorial recording and surfaced two high-value studio capabilities:

1. **Phone Camera pairing confusion & blank circle in recordings:** Scanning the Wi-Fi QR code with a phone's default camera opens Chrome, which hits a self-signed TLS warning (`NET::ERR_CERT_AUTHORITY_INVALID`) and then fails with Android's `"This site can't ask for your permission — Close any bubbles or overlays"` error when any floating app bubble is active. Meanwhile, `viewer-stage` keeps rendering the `"Waiting for Wi-Fi / Hotspot Phone…"` circle directly inside the recorded video.
2. **Mouse highlighting text instead of drawing:** Even with Draw Mode enabled, dragging on a webpage selects browser text because Windows DWM/WebView2 passes clicks through `alpha == 0` pixels of a transparent window, and the existing `Alt+Shift` hold-to-draw listener inside `viewer-stage` never fires because `viewer-stage` is `WS_EX_NOACTIVATE`.
3. **Window recording leaks other apps on Alt+Tab:** `CaptureTargetMode::Window` currently runs `CreateForMonitor` and crops to the window rectangle, so switching to another window records whatever covers that area.
4. **Two distinct recording workflows — Tutorial vs. React / Podcast:** Presenters want both the existing **Tutorial Mode** (annotations, callouts, floating camera over an app or full desktop) and a dedicated **React / Podcast Mode** where you react to a social media or local video with **true non-overlapping split-screen output** — either **Side-by-Side (`16:9`)** like a podcast or **Stacked Top/Bottom (`9:16`)** with the camera below the video, without your camera covering the video while you watch it.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Zero blank/waiting camera bubbles ever baked into recordings:** Presenter sees waiting status in invisible `presenter-hud`; `viewer-stage` only displays the camera when live video frames exist.
- **Clear zero-warning Android Phone Cam path + resilient browser fallback:** Put **SmartCast Android → Use as PC Camera → Scan QR** front-and-center (zero cert warnings, zero Chrome overlay-bubble blocks) and upgrade `mobile_page.html` error recovery for iOS/browser users.
- **Rock-solid drawing with zero leaked text selection:** Add an invisible `1/255` alpha hit-shield whenever drawing is active, plus global Rust `GetAsyncKeyState` Hold-to-Draw (`Shift` default, customizable in Settings to `Shift` / `Alt` / `Alt+Shift` / `Off`).
- **True App-Locked Window Recording:** Capture only the chosen app HWND via WGC `CreateForWindow` + Dual-WGC premultiplied alpha compositing of `viewer-stage` so Alt+Tabbing away never leaks other apps, while keeping **Full Desktop (`Monitor`)** for multi-app tutorials.
- **Native Split-Screen React / Podcast Mode (Approach A):** Compose non-overlapping `16:9` Side-by-Side and `9:16` Vertical Stacked MP4s directly in Rust/Media Foundation from any capture target + any of the 3 camera sources (System Webcam, Wi-Fi QR WebRTC, USB/Wi-Fi SmartCast Android + AI cutout), with unobstructed desktop viewing and an invisible HUD mini-preview.

### Non-Goals
- No bundled FFmpeg, Electron, Chromium, or C++ native webcam SDKs.
- No breaking changes to Android `v1` callout deck JSON, existing `settings.json` keys, or `/ws` / `/ws-native` phone bridge protocols.
- No multi-guest remote studio / cloud streaming (strictly 100% local offline recording).

### Anti-Goals (Failure Conditions)
- Never fall back to `WDA_MONITOR` (strict Zero Black-Box policy — `presenter-hud` stays `WDA_EXCLUDEFROMCAPTURE` or `fallback_auto_hide`).
- Never break normal typing (e.g., capitalizing letters with `Shift+A` in Chrome/VS Code) when Hold-to-Draw is set to `Shift`.
- Never require MSVC, OpenSSL, or `aws-lc-rs` (must compile cleanly on `x86_64-pc-windows-gnu` MinGW64 and keep installer size ultra-lightweight ~3–4 MB).
- Never gate Tutorial Mode, App-Locked Capture, Hold-to-Draw, or any Phone Camera bridge behind Pro.

---

## 3. Architectural Approaches Considered

For **React / Podcast Mode**, two approaches were evaluated:

1. **Approach A — Native Split-Screen Frame Compositor (Selected):**
   - Top-level **Studio Mode** switch (`Tutorial` vs. `React / Podcast`).
   - In `React / Podcast` split layouts (`side_by_side` `16:9` and `stacked_vertical` `9:16`), `viewer-stage` hides the floating camera bubble so the desktop video is 100% unobstructed, streams live camera frames (from any of the 3 sources + mirror + AI cutout + name badge) over a localhost-only binary WebSocket to Rust, and the Rust recording worker composites **Content Pane + Camera Pane + Callouts/Annotations** directly into the H.264 MP4.
   - *Trade-off:* Slightly more Rust compositor & loopback pipe code, but delivers true `16:9` podcast side-by-side and native `9:16` Shorts/Reels/TikTok stacked exports with zero window-snapping hassle and zero external dependencies.
2. **Approach B — Overlay-Only Half-Screen Split (Rejected):**
   - Add left/right half-screen CSS modes to `viewer-stage` and require the user to manually resize their browser window into the uncovered half of the monitor.
   - *Trade-off:* Fast to implement, but awkward for YouTube/TikTok playback (fullscreen fights the overlay) and cannot output native `9:16` vertical reaction videos from a `16:9` monitor.

---

## 4. Detailed Component Design

### 4.1 Fix 1 — Phone Camera UX & Zero Blank Camera in Recordings

#### A. Hide Unconnected Camera in `viewer-stage` During Recording
- In `src/windows/viewer-stage/camera-stage.ts`:
  - Track `hasLiveFrame: boolean` (initially `false`).
  - Set `hasLiveFrame = true` ONLY when:
    - System webcam or WebRTC `<video>` has live frames (`loadeddata` / `playing` with `videoWidth > 0 && videoHeight > 0`), OR
    - First decoded JPEG bitmap draws onto `nativeCanvasEl`.
  - Reset `hasLiveFrame = false` on `teardownSources()`, WebRTC `disconnected`/`failed`, or native socket disconnect.
  - Listen to `RUST_EVENTS.RECORDING_STATUS` to track `recordingActive = (state === 'recording' || state === 'paused')`.
  - **Visibility invariant:**
    - When `this.visible && this.recordingActive && !this.hasLiveFrame`, keep the underlying media/socket receiver alive, set `this.shellEl.style.opacity = '0'` and `this.shellEl.style.pointerEvents = 'none'` (or `visibility: hidden`) so **`viewer-stage` renders zero blank circle in the recorded MP4** until real video pixels arrive.
    - When `hasLiveFrame` becomes `true`, immediately restore opacity `1` and publish state.
    - When `this.visible && !this.recordingActive && !this.hasLiveFrame`, hide the baked-in `.stage-camera-placeholder` inside `viewer-stage` as well and render the waiting indicator exclusively inside invisible `presenter-hud` so even pre-recording arming never risks a flash frame of `"Waiting for…"` on frame 0.
- Extend `CameraRectSync` in `src/shared/ipc.ts`:
  ```ts
  export interface CameraRectSync {
    visible: boolean;
    hasLiveFrame: boolean;
    waitingLabel: string | null;
    rect: ScreenRect | null;
    layoutMode: CameraLayoutMode;
    scale: number;
    splitFraction: number;
  }
  ```
- In `src/windows/presenter-hud/synced-controls.ts`:
  - Render an invisible-to-capture `.hud-cam-waiting-badge` anchored to `sync.rect` whenever `sync.visible && !sync.hasLiveFrame && sync.waitingLabel` (e.g., `"⏳ Waiting for Wi-Fi / Hotspot Phone…"`), plus a compact dismiss (`✕`) or quick-open Phone Cam button. Because it lives in `presenter-hud` (`WDA_EXCLUDEFROMCAPTURE`), the presenter always knows the camera status while the recording stays 100% clean.

#### B. Zero-Warning Android Guidance & Browser Overlay-Block Recovery
- In `src/windows/dashboard/phone-cam-tab.ts` (Wi-Fi QR sub-tab):
  - Present two clearly tiered pairing badges next to the QR code:
    1. **Recommended (Android — Zero Warnings):** *"Open **SmartCast Android → Use as PC Camera → Scan QR**. Connects natively with zero browser certificate warnings and zero overlay-bubble blocks."*
    2. **Browser / iPhone Fallback:** *"Scan with your phone camera. Tap **Advanced → Proceed** once on the local HTTPS prompt. On Android, hide any floating screen bubbles if Chrome blocks camera permission."*
- In `src-tauri/src/phone_cam/mobile_page.html`:
  - Inspect `err.name` in `startCamera()`:
    - On `NotAllowedError` / `PermissionDeniedError` / `SecurityError`, display a structured notice card:
      - Title: `"Camera Permission Blocked"`
      - Body: Explicit 2-step recovery: (1) Close/hide any floating bubbles, accessibility buttons, or screen overlays on your phone, then tap **Try Again**; (2) Or on Android, use **SmartCast Android → Use as PC Camera** for instant native connection.

---

### 4.2 Fix 2 — Bulletproof OS-Level Drawing Intercept (`WH_MOUSE_LL`) & Customizable Draw Trigger + Hold Key

#### A. Why Previous Overlay Drawing Highlighted Browser Text
- Transparent WebView2 (`DirectComposition`) windows pass clicks through `alpha == 0` pixels (`HTTRANSPARENT`) to underlying apps even when `WS_EX_TRANSPARENT` is cleared, and polling `GetCursorPos` at 60 Hz leaves up to a 16 ms race window on the initial `mousedown`.
- Furthermore, presenters frequently want to keep Draw tools armed while still clicking, scrolling, or editing text on the webpage — holding a key (like `Shift`) only during the moment they want to circle or point at text, then releasing it to return immediately to normal mouse control.

#### B. Bulletproof OS-Level Mouse Intercept (`src-tauri/src/win32/draw_hook.rs`)
To guarantee **0.000% leaked clicks or accidental text selection** over Chrome, Word, PDFs, IDEs, or any Windows app — with zero WebView2 alpha hacks and zero screen darkening:
- While the overlay is armed, spawn a dedicated lightweight Win32 low-level mouse hook thread (`SetWindowsHookExW(WH_MOUSE_LL)` + `GetMessageW` pump, cleanly unhooked via `UnhookWindowsHookEx` on `disarm()` and `Drop`).
- Keep the hook callback **strictly non-blocking (< 10 µs)**: read mode flags via atomics (`draw_mode_enabled`, `draw_trigger_mode`, `hold_draw_key`, `live_writer_focused`, `stroke_captured`), check `GetAsyncKeyState` synchronously inside the exact `WM_LBUTTONDOWN` event (zero 16 ms race condition!), and check `HitTestRouter` via `try_lock()` so clicks on `presenter-hud` widgets or `viewer-stage` draggable callouts/camera bubbles still work normally.
- **Exact Intercept Behavior:**
  1. **`WM_LBUTTONDOWN`:** If `(px, py)` is inside the armed monitor, NOT over any `presenter-hud` rect, NOT over a draggable `viewer-stage` bubble/callout (unless holding the Hold-to-Draw key), NOT in Live Writer focus, and `should_intercept_draw(...)` is `true`:
     - Set `stroke_captured = true`.
     - Convert physical `(px, py)` → `viewer-stage` logical CSS `(css_x, css_y)` using `(monitor_origin, scale_factor)`.
     - Enqueue `DrawPointerEvent { phase: "down", x, y }` on an unbounded channel whose helper thread emits `RUST_EVENTS.DRAW_POINTER` (`smartcast://draw-pointer`) to `viewer-stage`.
     - Return `LRESULT(1)` — **swallows the click completely at the OS level so the underlying app NEVER sees a mouse press and NEVER highlights text!**
  2. **`WM_MOUSEMOVE`:** If `stroke_captured == true`, enqueue `DrawPointerEvent { phase: "move", x, y }` and still call `CallNextHookEx` so the visible Windows mouse cursor glides smoothly while drawing (because `WM_LBUTTONDOWN` was swallowed, Chrome/Word/PDF does not know the button is down and highlights nothing).
  3. **`WM_LBUTTONUP`:** If `stroke_captured == true` (even if the user released `Shift` before releasing the mouse button!), set `stroke_captured = false`, enqueue `DrawPointerEvent { phase: "up", x, y }`, and return `LRESULT(1)` so no stray click reaches the app underneath.
  4. **Keyboard typing unaffected:** `WH_MOUSE_LL` never intercepts keyboard events, so typing capital letters (`Shift+A`) in Chrome/Word/VS Code continues to work 100% normally. Holding `Ctrl` (`Ctrl+Shift+*` hotkeys) suppresses `Shift`-only hold-draw cleanly.
- In `src/windows/viewer-stage/annotation-canvas.ts`:
  - Remove the broken DOM `keydown` hold-to-draw listener.
  - Drive strokes directly from `RUST_EVENTS.DRAW_POINTER` (`down` / `move` / `up`) using the exact same `SpringTrailFilter`, 13-tool `classifySmartGesture` / `buildExplicitShape`, and snap SFX pipeline.
  - Also keep `viewer-stage` 100% `WS_EX_TRANSPARENT` for drawing (it only clears `WS_EX_TRANSPARENT` when hovering a draggable camera bubble or callout card!), eliminating any transparent-window hit-test fighting completely!

#### C. Two Customizable Settings (`DrawTriggerMode` + `HoldToDrawKey`)
- **Settings Wire Model (`src-tauri/src/storage/settings.rs` & `src/core/types.ts`):**
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "snake_case")]
  pub enum DrawTriggerMode {
      /// Mouse stays normal for clicking/scrolling/text even when Draw is ON;
      /// hold the chosen key (e.g. Shift) while dragging to draw with 100% app lock-out.
      HoldKeyWhileDrawOn,
      /// When Draw is ON, every drag draws continuously (no key needed, 100% app lock-out);
      /// when Draw is OFF, holding the chosen key still quick-draws on the fly.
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
  ```
  - Fields on `AppSettings`:
    - `pub draw_trigger_mode: DrawTriggerMode` (`drawTriggerMode`, default: **`HoldKeyWhileDrawOn`** — matches the exact safe text-working workflow: arm Draw, work freely on text, hold `Shift` whenever you want to circle/point at text, release `Shift` to return immediately to normal mouse!).
    - `pub hold_to_draw_key: HoldToDrawKey` (`holdToDrawKey`, default: **`HoldToDrawKey::Shift`**).
  - Both are **100% Free** (preserved on `reset_pro_only_fields()`, reset to defaults on `reset_configurable_preserving_license()`).
  - Guardrail: If the user sets `holdToDrawKey = Off` while `drawTriggerMode = HoldKeyWhileDrawOn`, `Draw` button automatically behaves as `ToggleLockOrHoldKey` so Draw Mode can never become unusable.
- **Customizable UI Controls:**
  1. **Dashboard → Settings → `1. Arrows & Gestures`:**
     - **Drawing Mouse Behavior:**
       - `Draw ON + Hold Key (Default — keeps text/apps clickable until you hold key)`
       - `Draw ON locks screen + Hold Key works anytime`
     - **Hold-to-Draw Key:**
       - `Shift (Default)` | `Alt` | `Alt + Shift` | `Off`
  2. **Presenter HUD → Quick Panel → Annotation Tools:**
     - Compact inline controls (`Mode: Hold Key | Lock` + `Key: Shift ▾`) so you can switch mid-recording in 1 click without opening Dashboard.
  3. **Invisible HUD Active Indicator:**
     - When `hold_draw_active` or locked drawing is ready, show a subtle invisible-to-capture badge in `presenter-hud` (`✎ Shift Held — Drawing Locked`) so you have instant visual confirmation.

---

### 4.3 Fix 3 — True App-Locked Window Recording (`CreateForWindow`) + Dual-WGC Overlay Compositor

#### A. Unified `WgcCapture` in `src-tauri/src/capture/wgc.rs`
- Refactor `WgcMonitorCapture` → `WgcCapture` (keeping a type alias or clean constructors):
  - `WgcCapture::start_for_monitor(hmonitor: isize)` → calls `interop.CreateForMonitor(HMONITOR)`.
  - `WgcCapture::start_for_window(hwnd: isize)` → calls `interop.CreateForWindow(HWND)`.
  - Both share the exact same `Direct3D11CaptureFramePool::CreateFreeThreaded` + staging texture `poll_frame` pipeline and strict `Drop` order before `RoUninitialize()`.
  - Add `is_window_minimized(hwnd: isize) -> bool` (`IsIconic`) and `is_window_valid(hwnd: isize) -> bool` (`IsWindow`) helpers in `win32/monitors.rs`.

#### B. Dual-WGC Recording in `CaptureTargetMode::Window`
- Store `stage_hwnd: Arc<AtomicIsize>` in `OverlayManager` and expose `stage_hwnd_handle()` on `AppState` (exact mirror of `hud_hwnd`).
- Pass `stage_hwnd: isize` into `RecordingController::start(...)` and `WorkerParams`.
- Recording capture strategy by `CaptureTargetMode`:
  1. **`Monitor` (Full Desktop):**
     - Single `WgcCapture::start_for_monitor(hmonitor)`.
     - Captures everything visible on that monitor (including switching between apps) + `viewer-stage` naturally via DWM, with `presenter-hud` excluded via `WDA_EXCLUDEFROMCAPTURE`.
  2. **`Region` (Custom Crop):**
     - Single `WgcCapture::start_for_monitor(hmonitor)`, cropped to `custom_region`.
  3. **`Window` (App-Locked Window):**
     - Primary capture: `WgcCapture::start_for_window(target_hwnd)`.
     - Secondary capture (when `stage_hwnd != 0` — active in BOTH Tutorial Mode AND React/Podcast Mode so annotations/callouts over the target window behave identically across `Window`, `Monitor`, and `Region` targets): `WgcCapture::start_for_window(stage_hwnd)`.
     - On each frame tick:
       - **Minimized or Closed Target App Handling *(Builder-check call)*:** If `is_window_minimized(target_hwnd)` OR `!is_window_valid(target_hwnd)` (user closed the app mid-recording), do not overwrite `app_frame_bgra`; cleanly re-encode the last valid frame until the user either restores the app or presses Stop (emitting a one-time HUD status notice `"Target app minimized/closed — holding last frame"` on `smartcast://recording-status` / HUD toast so the recording state machine stays 100% consistent and the MP4 never corrupts).
       - Otherwise, poll `app_wgc.poll_frame(&mut app_frame_bgra)` and `stage_wgc.poll_frame(&mut stage_frame_bgra)`.
       - If `stage_frame_bgra` is present, compute the app's monitor-local offset from `get_window_live_rect(target_hwnd)` relative to `monitor_rect`, and run our pure-Rust premultiplied-alpha blender `blend_stage_overlay_onto_window_bgra(...)`:
         - Reads `(stage_x + x, stage_y + y)` from `stage_frame_bgra` (clamped safely to stage bounds).
         - Treats `alpha <= 2` as `0` (completely skipping the `1/255` draw hit-shield!).
         - Blends premultiplied BGRA (`out_c = min(255, src_c + (dst_c * (255 - a)) / 255)`) directly onto a scratch copy of `app_frame_bgra`.
       - In Tutorial Mode (or `OverlayPip`), pass the composed app frame to `blit_crop_letterbox_bgra(...)` → locked H.264 output dimensions. In React Split Mode (`SideBySide` / `StackedVertical`), pass that same composed app frame as the Content Pane input to `composite_split_frame_bgra(...)` so arrows and callouts stay aligned to the content pane with zero double-rendering!
     - **Result:** Alt+Tabbing to WhatsApp, Explorer, Slack, or notes **never leaks those apps into the recording**, while annotations, callout cards, and the camera bubble drawn over the target app are cleanly composited into the video!
     - **Fallback safety:** If `CreateForWindow(stage_hwnd)` fails on an unusual GPU driver, degrade gracefully to encoding `target_hwnd` cleanly without crashing the recording.
- **UI Clarity (`home-tab.ts` & `quick-panel.ts`):**
  - Label the target modes clearly:
    - `🖥 Full Desktop` — *"Records everything on screen as you switch between apps."*
    - `🔒 App-Locked` — *"Stays locked inside one chosen app — switching to other apps is never recorded."*
    - `✂ Region` — *"Records a custom cropped area of your screen."*

---

### 4.4 Feature 4 — Studio Modes: `Tutorial` vs. `React / Podcast` (Approach A)

#### A. New Settings & Wire Types (`settings.rs` & `types.ts`)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioMode {
    Tutorial,
    ReactPodcast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactLayout {
    SideBySide,       // 16:9 Landscape: Content Left | Camera Right (swappable)
    StackedVertical,  // 9:16 Portrait: Content Top / Camera Bottom (swappable)
    OverlayPip,       // Full Content + Large Corner / Cutout Camera overlay
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactContentFit {
    Fit,   // Aspect-preserving inside pane (full video visible, dark studio matte)
    Fill,  // Center-cropped edge-to-edge fill
}
```
Fields added to `AppSettings` (with `#[serde(default)]` for 100% backward compatibility with existing `settings.json`):
- `studio_mode: StudioMode` (`studioMode`, default `Tutorial`)
- `react_layout: ReactLayout` (`reactLayout`, default `SideBySide`)
- `react_split_fraction: f32` (`reactSplitFraction`, default `0.50`, clamped `0.30..=0.70` — share given to the Content/Video pane)
- `react_swap_panes: bool` (`reactSwapPanes`, default `false`)
- `react_content_fit: ReactContentFit` (`reactContentFit`, default `Fit`)

#### B. Pro Entitlement Alignment
- **Free Forever:** `Tutorial` mode, `App-Locked` window capture, `Full Desktop`, `Custom Region`, `Hold-to-Draw`, all 13 annotation tools, all 3 Phone Camera bridges, and basic `Bubble` camera.
- **Pro (`canUseReactionCamera`, unlocked during 3-Day Free Trial + Pro key):** `React / Podcast` split-screen studio (`side_by_side` `16:9`, `stacked_vertical` `9:16`, `overlay_pip`) alongside existing Half-Top / Half-Bottom / Corner Large layouts.
- On `reset_pro_only_fields()`, `studio_mode` resets to `StudioMode::Tutorial`.
- **Server-Side Gate *(Builder-check call)*:** Both the Dashboard/HUD UI AND `RecordingController::start(...)` enforce `canUseReactionCamera`: if a Free/expired-trial user attempts to start a `ReactPodcast` recording, `start_recording` returns a clear explicit error (`"React / Podcast Mode requires SmartCast Pro (or an active Free Trial)."`) rather than silently downgrading a `9:16` split request into a `16:9` tutorial video.

#### C. Auto-Arm / Auto-Camera Lifecycle, `OverlayPip` Semantics & Localhost Camera Frame Pipe (`src-tauri/src/capture/split_cam.rs`)
- **Seamless Auto-Arm & Auto-Camera on Split Recording *(Builder-check call)*:**
  - Because `split-cam-ingest` pulls frames from `viewer-stage`'s `camera-stage.ts` (giving zero-dependency access to System Webcam, Browser WebRTC Phone, SmartCast Android Native, AND Lazy AI Background Cutout/Blur/Solid + Mirror + Name Badge), clicking **Start Recording** in `React / Podcast` split mode (`side_by_side` / `stacked_vertical`) automatically:
    1. Arms the overlay if it is not yet armed,
    2. Starts the `SplitCameraFeed` loopback server and emits `smartcast://split-cam-feed` (`{ ingestWsUrl, previewWsUrl }`) to both `viewer-stage` and `presenter-hud`,
    3. Auto-enables the camera feed in `viewer-stage` (hidden from the desktop so the video is unobstructed) if it wasn't toggled on yet, so the camera pane is never accidentally blank.
  - While in split mode, toggling the Edge Pill Camera button cleanly pauses/blanks the camera pane (dark studio slate) without breaking the split layout.
- **`OverlayPip` Behavior *(Builder-check call)*:**
  - `ReactLayout::OverlayPip` reuses `viewer-stage`'s existing overlay camera pipeline and standard target dimensions (`resolve_output_dimensions`), automatically switches `cameraLayoutMode` to `corner_large` while active (remembering and restoring the user's previous Tutorial `cameraLayoutMode` when switching back to `Tutorial` mode), and hides the Split Ratio / Swap Panes / Content Fit / HUD Split Preview controls since those apply strictly to `SideBySide` and `StackedVertical`.
- **Loopback WebSocket Server (`src-tauri/src/capture/split_cam.rs`):**
  - Loopback-only Axum server bound to `127.0.0.1:0` (ephemeral port), authenticated by a per-session 128-bit random token, exposing two routes:
    1. `ws://127.0.0.1:<port>/split-cam-ingest?token=<token>` — receives binary RGBA frames `[width_u32_le (4B)][height_u32_le (4B)][rgba_pixels]` (validated `<= 1280×1280`) from `viewer-stage`, updates `Arc<Mutex<SplitCameraFrame>>`, and publishes a throttled copy to a `broadcast::channel(1)` for live preview.
    2. `ws://127.0.0.1:<port>/split-cam-preview?token=<token>` — fans out the exact same frames (throttled ~15 fps) to `presenter-hud`'s invisible **React Studio Live Mini-Preview** `<canvas>` so the presenter gets a **real live self-view** (including Phone Cam & AI cutout!) with zero conflicting `getUserMedia` calls!
- In `src/windows/viewer-stage/camera-stage.ts`:
  - Expose `setSplitFeedTarget(wsUrl: string | null)`:
    - When active (`studioMode === 'react_podcast'` and `reactLayout !== 'overlay_pip'` and camera is enabled):
      - Hide the desktop floating `.stage-camera-shell` visually so **nothing covers the video you're reacting to**!
      - Run a throttled loop at `cameraFpsCap` (24 or 30 fps) drawing the active live source (`aiCanvasEl` if AI bg active, else `nativeCanvasEl` if Android native active, else `videoEl`) — with mirror transform & optional presenter name badge — onto a small offscreen canvas (max edge `640px` for 480p setting, `720px` for 720p setting), reading `getImageData`, prepending `[w, h]` LE header, and sending binary buffer over `/split-cam-ingest` (dropping frames if `ws.bufferedAmount > 0` so latency stays < 35 ms).
    - Immediately closes the socket and frees the offscreen canvas when switching back to `Tutorial` mode or disarming.

#### D. Pure-Rust Split-Screen Compositor (`src-tauri/src/capture/compositor.rs`) & Live Mid-Recording Adjustments
- **Live Mid-Recording Split Controls *(Builder-check call)*:**
  - `studio_mode` and `react_layout` (`16:9` vs `9:16` output dimensions) lock once recording starts (buttons disabled while recording is active, since H.264 stream dimensions cannot change mid-file).
  - `react_split_fraction`, `react_swap_panes`, and `react_content_fit` live in a shared `Arc<Mutex<ReactLiveLayout>>` in `AppState` updated immediately by `save_settings` and read every video frame in `run_recording_worker`, so clicking **`⇄ Swap`**, adjusting the **Split Ratio**, or toggling **Fit/Fill** on the invisible HUD takes effect **live mid-recording**!
- Pure, allocation-free-per-frame, 100% unit-testable functions:
  1. **`resolve_react_output_dimensions(layout: ReactLayout, preset: VideoResolution) -> (u32, u32)`:**
     - `SideBySide`: `P720` → `1280×720`; `P1080` / `Native` → `1920×1080`.
     - `StackedVertical`: `P720` → `720×1280`; `P1080` / `Native` → `1080×1920`.
  2. **`compute_split_panes(layout: ReactLayout, split_fraction: f32, swap_panes: bool, out_w: u32, out_h: u32) -> SplitPaneLayout`:**
     - Clamps `split_fraction` to `0.30..=0.70`, computes even-aligned pixel rects for `content_rect`, `camera_rect`, and a 2px `divider_rect`.
     - `SideBySide`: Left = Content, Right = Camera (flipped when `swap_panes = true`).
     - `StackedVertical`: Top = Content, Bottom = Camera (flipped when `swap_panes = true`).
  3. **`composite_split_frame_bgra(...)`:**
     - Fills canvas with deep studio slate (`#0B1120`, BGRA `(32, 17, 11, 255)`).
     - Blits Content (which already has any annotations/callouts pre-blended in `Window` mode or captured naturally in `Monitor`/`Region` mode — zero double-rendering!) into `content_rect` using `Fit` (aspect-preserving letterbox) or `Fill` (aspect-preserving center-crop).
     - Blits latest `SplitCameraFrame` (converting RGBA → BGRA) into `camera_rect` using **center-crop (`cover`)** so your camera fills the pane edge-to-edge with zero awkward letterboxing! If no camera frame has arrived yet, keeps the camera pane clean dark studio slate (`#0F172A`) — zero ugly error text burned into the MP4.
     - Draws a crisp 2px subtle divider (`#1E293B`) between the panes.

#### E. Studio Mode UI & Invisible HUD Live Mini-Preview
1. **Dashboard → Home (`home-tab.ts`):**
   - Top **Studio Mode Selector** (2 large visual cards):
     - **`🎓 Tutorial Mode`** *(Free)* — Screen/App teaching with 13-tool annotations, callout decks & floating camera.
     - **`🎙️ React / Podcast Mode`** *(Pro ★ / Free Trial)* — Side-by-Side (`16:9`) or Stacked (`9:16`) split-screen reaction studio.
   - When `React / Podcast` is selected, show a clean **React Layout Controls** strip right in Home (and Quick Panel):
     - Layout buttons: `▥ Side-by-Side (16:9)` | `▤ Stacked Vertical (9:16)` | `▣ Overlay PiP`
     - Split Ratio slider (`30%` – `70%`, e.g. `50 / 50` or `60 / 40`) — hidden in `OverlayPiP`
     - `⇄ Swap Panes` toggle (e.g. Video Top / You Bottom ↔ You Top / Video Bottom) — hidden in `OverlayPiP`
     - Content Fit toggle: `Fit Full Video` vs `Fill Pane` — hidden in `OverlayPiP`
   - **Smart Audio Assist:** Switching into `React / Podcast` mode checks `audioMode`; if it is `mic_only` or `mic_sfx`, auto-switches to `mic_internal_sfx` (`Mic + Desktop Audio + Pop SFX`) and shows a toast so the reaction video's sound is captured immediately.
2. **Invisible Presenter HUD Live Mini-Preview (`presenter-hud`):**
   - While armed in `React / Podcast` split mode (`SideBySide` or `StackedVertical`), `presenter-hud` (`WDA_EXCLUDEFROMCAPTURE`) displays a compact, draggable, collapsible **React Studio Live Preview** card showing:
     - A **live mini-video `<canvas>`** of your camera feed (sourced from `/split-cam-preview`, reflecting Phone Cam / Webcam / AI cutout & mirroring!) alongside the active split layout badge (`16:9 Side-by-Side` or `9:16 Stacked`, ratio %, target name, and green/amber status dot).
     - Live `⇄ Swap` and ratio (`50/50`, `60/40`, `40/60`) buttons right on the invisible HUD that update the split recording in real time.
   - Because the camera bubble is hidden from `viewer-stage` in split mode, you watch the YouTube/TikTok/local video completely unobstructed while still seeing your own live face framing in the invisible corner preview!

#### F. Bonus Polish from Screenshot 3
- In `src/windows/presenter-hud/quick-panel.ts`, strip `**` focus markers when displaying saved deck card previews (`c.text.replace(/\*\*/g, '')`) while preserving the raw `**` string when popping the card onto `viewer-stage`.

---

## 5. Testing & Verification Plan

### Rust Unit Tests (`cargo test --manifest-path src-tauri/Cargo.toml`)
- `test_draw_hook_intercept_decision_matrix`: Tests `DrawTriggerMode` (`HoldKeyWhileDrawOn` vs `ToggleLockOrHoldKey`), all `HoldToDrawKey` variants (`Shift`, `Alt`, `AltShift`, `Off`), `Ctrl` exclusion (never clashes with `Ctrl+Shift+*`), HUD rect exclusion, armed-monitor bounds check, `live_writer_focused` suppression, and physical→CSS coordinate scaling on negative/150%-DPI monitors.
- `test_settings_v1_1_defaults_clamping_and_pro_reset`: Verifies `draw_trigger_mode` defaults to `HoldKeyWhileDrawOn`, `hold_to_draw_key` defaults to `Shift` (both preserved on Pro reset), `studio_mode` / `react_layout` / `react_split_fraction` clamping, backward-compatible deserialization of old `v1.0.1` `settings.json` files missing the new fields, and Pro reset reverting `studio_mode` to `Tutorial`.
- `test_blend_stage_overlay_premultiplied_and_shield_skip`: Verifies `alpha <= 2` (`1/255` hit-shield) produces bit-identical destination pixels while opaque and semi-transparent annotations composite accurately at arbitrary monitor-local offsets.
- `test_split_pane_geometry_and_compositor`: Verifies `SideBySide` (`1920×1080`, `1280×720`) and `StackedVertical` (`1080×1920`, `720×1280`), `swap_panes`, `30%–70%` clamping, `Fit` vs `Fill`, camera `cover` crop RGBA→BGRA blitting, and clean dark slate fallback when camera frame is missing.
- `test_split_cam_feed_ws_roundtrip`: Verifies loopback WebSocket token auth rejection + valid binary RGBA frame ingestion into `SplitCameraFrame`.

### Frontend Unit Tests (`npx vitest run`)
- `synced-controls.test.ts`: Verifies `hud-cam-waiting-badge` placement when `visible && !hasLiveFrame`, hidden when `hasLiveFrame === true`.
- `camera-stage` / `annotation-canvas` logic tests: Verifies `hasLiveFrame` visibility suppression while recording, `**` stripping in Quick Panel preview helper, and Hold-to-Draw shield state transitions.

### Build & Live Smoke Checks
- `npx vitest run` (all passing)
- `cargo test --manifest-path src-tauri/Cargo.toml` (all passing)
- `npx tauri build --bundles nsis` (clean GNU MinGW64 release build)

---

## 6. Left to the Builder (Implementation Discretion)
- Exact CSS spacing, icon choices, and subtle micro-animations on the Studio Mode cards and HUD mini-preview card.
- Exact throttling heuristic for the `split-cam-ingest` frame pump (e.g., skipping frames while `ws.bufferedAmount > 0`).
- Helper decomposition inside `capture/compositor.rs` and `capture/split_cam.rs`.
