# SmartCast Desktop (`v1.0.0`) — Full Design Specification

> [!NOTE]
> **Target Project Directory (post-approval):** `C:\Users\HomePC\.gemini\antigravity\scratch\smartcast-desktop`  
> **Companion Android Repo:** [presenter-recorder-android](file:///C:/Users/HomePC/.gemini/antigravity/scratch/presenter-recorder-android) (`v1.1.2`)  
> **Distribution & Licensing:** SmartStudioVault (`smartcast`) · Smart System Firestore (`SC-*` / `SS-*`) · Paystack (`₦20,000` Lifetime Pro + 3-Day Free Trial)

---

## 1. Intent & Why

SmartCast Desktop brings SmartCast's ultra-lightweight teaching screen recorder, Smart Auto-Gesture arrows, Quranic Arabic & multilingual animated callout decks, and reaction camera to **Windows 10/11 (64-bit)**—while solving every limitation imposed by Android:

1. **Truly Invisible Presenter Controls (Zero Black Box):** Every presenter-only control (Slim Edge Pill, Side Quick Panel, Live Text Composer + Arabic/Harakat Keypad, Floating Word Control Strip, Camera Resize Arrow `⤢`, Split Drag Handle, and Countdown/Timer HUD) is visible to the presenter on screen and **100% invisible to viewers in the recorded video** via Win32 `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`.
2. **Ultra-Lightweight Footprint:** Built with **Rust + Tauri v2** (reusing Windows' built-in Edge WebView2 instead of bundling Chromium) and native Windows GPU capture/encoding so it stays fast and cool without eating RAM.
3. **Multi-Mode Phone Camera Access:** Lets creators use their high-quality **Android or iPhone camera** on Desktop via **Instant Wi-Fi QR Browser Link (zero app install)**, **Wired USB Android Bridge (zero-lag `adb reverse`)**, or any **System / Virtual Webcam** (laptop cam, USB webcam, Android 14 USB Webcam, Windows Phone Link, Camo, Iriun, DroidCam).
4. **Unified SmartCast Ecosystem:** Shares the exact same `v1` JSON callout deck format, bundled Quranic Arabic fonts, 13 annotation tools, procedural SFX, and **₦20,000 SmartCast Pro license key** (`SC-*` / `SS-*` / offline HMAC) with SmartCast Android.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Ultra-lightweight performance (measured honestly across both Rust core and WebView2 tree):**
  - **`smartcast.exe` (Rust native engine):** **≤ 25 MB** idle (overlay armed, camera off) · **≤ 70 MB** active 1080p recording
  - **Full process tree (`smartcast.exe` + Windows' shared `msedgewebview2.exe`):** **≤ 130 MB** idle (dashboard closed to tray, 2 overlay stages armed) · **≤ 230 MB** active 1080p30/60 recording with direct camera *(3×–4× lighter than Electron/OBS, with `main` dashboard WebView destroyed whenever closed to tray)*
  - **Base Windows installer (per-user NSIS `.exe`):** **≤ 25 MB** (zero bundled Chromium, zero bundled 90 MB FFmpeg)
- **Full feature parity with SmartCast Android `v1.1.2`**, upgraded for desktop workflows (global hotkeys, click-through drawing, no auto-pause needed for typing, flexible capture targets: Full Monitor, Single Window, Custom Region).
- **100% invisible presenter-only UI** in recordings on Windows 10 2004+ / Windows 11, with clean graceful fallback (auto-hide, never black box) on unsupported builds.
- **3 working Phone/Camera paths in v1:** System/Virtual webcams, Instant Wi-Fi QR WebRTC Browser Link (Android + iPhone), and Wired USB Android Bridge.
- **100% offline operation** after optional one-time Smart System cloud key activation; zero telemetry, zero watermarks.

### Non-Goals (Deferred to v1.1+)
- macOS and Linux builds (architecture stays cross-platform friendly, but v1 targets Windows 10/11 64-bit exclusively).
- Dedicated "Stream Camera to PC" mode inside the Android APK and simultaneous 2nd Overhead Desk Camera switcher (camera source abstraction will leave clean slots for them in v1.1).
- Post-recording timeline editor, Cursor Zoom Magnifier, Teleprompter bar, and 9:16 social preset frame helper (v1 includes custom region capture; dedicated presets/teleprompter/zoom can layer cleanly in v1.1).
- Live streaming (RTMP/YouTube Live) or cloud video uploads.

### Anti-Goals (What Would Make This a Failure)
- Bundling Electron/Chromium or consuming 300+ MB idle RAM.
- Showing a black box where presenter controls sit in the recorded MP4.
- Breaking Arabic cursive ligatures or misplacing Quranic Harakat during animations.
- Requiring users to install external dependencies (FFmpeg, OBS, virtual camera drivers, or phone apps) just to record or connect a phone camera.

---

## 3. Technical Approaches Considered

| Approach | Summary | Trade-offs | Decision |
| :--- | :--- | :--- | :--- |
| **Approach 1: Rust + Tauri v2 Hybrid** | Native Rust/Win32 backend (`WDA_EXCLUDEFROMCAPTURE`, `Windows.Graphics.Capture`, Media Foundation H.264, WASAPI, local LAN/USB camera server, global hotkeys) + Windows' built-in Edge WebView2 for crisp RTL Quranic Arabic shaping, animations, settings, and 2-window overlay stages. | ~15 MB installer, ~45–65 MB RAM, flawless HarfBuzz/DirectWrite Arabic + Harakat rendering, fast UI iteration, cross-platform ready. Requires Windows WebView2 (preinstalled on Win 11 and Win 10; verified v159 on host). | **Selected (User Approved)** |
| **Approach 2: Pure Rust Native (Win32 + Direct2D / egui)** | 100% native binary with zero WebView2. | Lowest ~25–35 MB RAM and ~10 MB exe, but hand-building RTL Arabic Harakat shaping, Tajweed spans, editable Arabic cursor keypad, and animated callouts in egui/Direct2D is slow and fragile. | Rejected |
| **Approach 3: Electron** | Chromium + Node.js desktop wrapper. | ~120+ MB installer, ~300–500 MB idle RAM. Directly violates ultra-lightweight core requirement. | Ruled Out |

**Host Toolchain Constraint (Verified):** The Windows build machine runs `rustc 1.99.0` (`x86_64-pc-windows-gnu` via WinLibs UCRT MinGW64), `Node v26.13.0`, WebView2 Runtime `159.0.4402.78`, and NVIDIA Quadro P520 + Intel UHD Graphics. All Rust crates and Windows API bindings (`windows` crate COM/Win32 bindings to `d3d11.dll`, `mfplat.dll`, `mfreadwrite.dll`, `user32.dll`, `ole32.dll`) will target `x86_64-pc-windows-gnu` cleanly with zero MSVC-only C++ static library dependencies.

---

## 4. Core Architecture: The 2-Window DWM Broadcast Split

To guarantee **both** ultra-low RAM (~45–65 MB instead of spawning 6+ separate WebViews) **and** pixel-perfect alignment between visible broadcast elements and invisible presenter controls, the floating overlay uses exactly **two synchronized transparent monitor-sized windows** plus a lazy on-demand Dashboard window:

```mermaid
flowchart LR
    subgraph Visible["Window 1: viewer-stage (CAPTURED IN VIDEO)"]
        A["13-Tool Annotation Canvas\n(Smart Auto-Gesture + Spring Trail)"]
        B["Clean Animated Callout Card\n(Text Only — Zero Buttons)"]
        C["Camera Bubble / Half-Screen Split\n(Direct GPU Video or Lazy AI Cutout)"]
    end

    subgraph Hidden["Window 2: presenter-hud (WDA_EXCLUDEFROMCAPTURE — 100% INVISIBLE IN VIDEO)"]
        D["Slim Edge Pill\n(Draw / Text / Cam / Rec)"]
        E["Side Quick Panel & Deck Drawer"]
        F["Live Writer + Arabic/Harakat Keypad"]
        G["Floating Word Control Bar\n(Synced Above Callout Card)"]
        H["Camera Corner Resize ⤢ & Split Handle\n(Synced to Camera Bounds)"]
        I["Countdown & Rec Status HUD"]
    end

    subgraph RustCore["Rust Native Core (Win32 + GPU + Audio)"]
        WGC["Windows.Graphics.Capture (D3D11)"]
        MF["Media Foundation H.264/AAC MP4"]
        WASAPI["WASAPI Loopback + Mic + SFX Mixer"]
        CAM["LAN QR WebRTC + USB ADB Phone Bridge"]
        HIT["Win32 Cursor Hit-Test & Hotkey Router"]
    end

    Visible --> WGC
    Hidden -. "Excluded by DWM\n(Zero Black Box)" .-> WGC
    WGC --> MF
    WASAPI --> MF
    CAM --> C
    HIT --> Visible
    HIT --> Hidden
```

### 4.1 Window Specifications & Hit-Testing Strategy
1. **`main` (Dashboard Window — Lazy / Tray-Resident):**
   - Houses **Home**, **Decks**, **Phone Camera QR**, **Settings**, and **Terms / License / App Lock**.
   - When the user clicks **Arm Presenter Overlay** or closes the window while armed, `main` hides (or unloads to tray) so it never clutters recordings or wastes RAM.
   - Accessible anytime via Windows System Tray icon or hotkey (`Ctrl+Shift+M`).
2. **`viewer-stage` (Broadcast Layer — Captured by Recorder):**
   - Full-target-monitor transparent frameless window (`WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), positioned over the selected capture monitor.
   - Contains **ONLY viewer-facing visuals**: Annotation Canvas, Clean Callout Card (text/theme/animation only, zero chrome), and Camera Feed (Circle/Box/Capsule/Cutout/Half-Top/Half-Bottom/Corner-Large with ring & optional presenter name badge).
   - **Zero UI chrome ever renders inside `viewer-stage`.**
   - Click-through (`WS_EX_TRANSPARENT`) whenever Draw Mode is OFF and cursor is not dragging the callout/camera; intercepts pointer events immediately when Draw Mode is ON (or hold-to-draw modifier is held) or when dragging the callout/camera directly.
3. **`presenter-hud` (Invisible Presenter Control Layer — Never Captured):**
   - Exact same monitor coordinate space as `viewer-stage`, z-ordered directly above `viewer-stage`.
   - Immediately upon creation, Rust calls `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` (`0x00000011`).
   - **Windows Version Safety Check:** If `SetWindowDisplayAffinity` returns `FALSE` (Windows 10 < Build 19041), SmartCast Desktop does **NOT** fall back to `WDA_MONITOR` (which causes a black box); instead it shows a one-time notice in Settings and enables Android-style auto-hide on controls.
   - **Dynamic Per-Widget Click-Through (`HitTestRouter` in Rust):** The frontend publishes an array of active interactive screen rectangles (e.g., Edge Pill rect, open Quick Panel rect, floating word control bar rect, camera resize `⤢` rect, live writer rect). A lightweight Rust cursor poll (`~60 Hz` only while overlay is armed, using `GetCursorPos` — `< 0.1%` CPU) toggles `WS_EX_TRANSPARENT` on `presenter-hud` when the pointer is outside those rects, so clicks outside controls fall straight through to `viewer-stage` or the target app (PDF/PowerPoint/Browser) underneath!
   - **Focus-Friendly Live Typing:** When the user opens **Live Writer** inside `presenter-hud`, Rust temporarily removes `WS_EX_NOACTIVATE` so physical keyboard typing (English & Arabic) goes directly into the invisible composer without ever pausing the recording; closing Live Writer restores `WS_EX_NOACTIVATE` and returns focus cleanly.

---

## 5. Subsystems Specification

### 5.1 Screen Capture, Hardware H.264 Encoding & Audio Engine (Pure Rust)
- **Capture Targets (Unified Single-WGC Pipeline):**
  - **Full Monitor** (supports multi-monitor selection; monitor picker in Dashboard & Quick Panel)
  - **Single App Window (Monitor-Stream Live Rect Crop):** Enumerates visible top-level HWNDs via `EnumWindows`, tracks the chosen window's live screen rect via `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`, and crops the monitor WGC stream cleanly to that window's bounds (letterboxing cleanly on resize if needed). This single-session design keeps `viewer-stage` arrows, callouts, and camera seamlessly composited over the target window while `presenter-hud` stays 100% DWM-excluded *(strict dual-WGC window isolation against overlapping third-party windows is deferred to v1.1)*.
  - **Custom Crop Region:** Interactive translucent crop rectangle inside `presenter-hud`, cropped cleanly before H.264 encoding (supports freeform drag plus quick 16:9 / 9:16 / 1:1 aspect ratio snaps).
- **Video Pipeline:**
  - **Capture:** `Windows.Graphics.Capture` (`Direct3D11CaptureFramePool`, BGRA8 on D3D11 device).
  - **Encoding:** Windows **Media Foundation `IMFSinkWriter`** (`MFVideoFormat_H264` + `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS = TRUE` → automatically accelerates on NVIDIA NVENC, Intel QuickSync, AMD AMF, with automatic built-in Windows software H.264 fallback).
  - **Presets (matching Android):** Resolution (`720p`, `1080p`, or `Native`), FPS (`30`, `60`), Bitrate (`LIGHT` 4 Mbps, `BALANCED` 8 Mbps, `CRISP` 14 Mbps), Countdown (`0s`, `3s`, `5s`).
  - **Output Path:** `%USERPROFILE%\Videos\SmartCast\SmartCast_YYYYMMDD_HHMMSS.mp4` (user-configurable folder in Settings, with 1-click "Open Folder" & toast notification on stop).
  - **Seamless Pause/Resume:** Port `PauseOffsetClock` 1:1 from Android so paused durations subtract cleanly from video & audio PTS timestamps (zero frozen frames or A/V drift).
- **Audio Pipeline:**
  - **WASAPI Loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`)**: Captures system/desktop audio from *any* Windows app (browser, YouTube, PDF reader, Zoom, etc.) at 48 kHz.
  - **WASAPI Mic Capture**: Captures selected system microphone (device picker in Settings) at 48 kHz.
  - **Procedural SFX (`SfxSynthesizer` ported 1:1 to Rust)**: 48 kHz mono Int16 PCM (`CRISP_POP`, `SOFT_POP`, `WHOOSH`, `OFF`), played locally via WASAPI render AND mixed into the recorded AAC track when `includeAppSfxInRecording` is enabled.
  - **5 Audio Modes:** `MIC_INTERNAL_SFX`, `MIC_SFX`, `MIC_ONLY`, `INTERNAL_ONLY`, `MUTE`, plus live mic RMS amplitude streamed at 20 Hz to `viewer-stage` to drive the `VOICE_REACTIVE` camera ring.

### 5.2 13-Tool Annotation & Smart Auto-Gesture Engine
- Port `SmartGestureClassifier`, `SpringTrailFilter`, and `AnnotationStateController` 1:1 (in TypeScript/Rust shared unit-tested module so gesture thresholds match Android exactly):
  - **13 Tools:** `SMART_AUTO`, `STRAIGHT_ARROW`, `CURVED_ARROW`, `CIRCLE_ARROW`, `CIRCLE_OVAL`, `UNDERLINE`, `HIGHLIGHTER`, `BOX`, `DOUBLE_ARROW`, `SPOTLIGHT`, `STEP_BADGE`, `CHECK_STAMP`, `CROSS_STAMP`.
  - **Smart Auto-Gesture:** Closed loop → `CircleWithArrow` (or `CircleOval`), 4-corner loop → `HighlightBox`, horizontal swipe → `Underline`, curved drag → `CurvedArrow`, straight drag → `StraightArrow`, tap → `PulseRing`.
  - **Trail Feel (`OFF` / `SUBTLE` 45ms / `SILKY` 110ms)**, configurable fade hold (`1.0–10.0s`, default `2.0s`), **Pin mode**, stroke color & width, undo/clear, snap SFX.
  - **Desktop Ergonomics:**
    - Toggle Draw Mode via Edge Pill `✎` OR global hotkey `Ctrl+Shift+D`.
    - **Hold-to-Draw:** Holding `Alt+Shift` (configurable) while dragging temporarily enables drawing over any app and releases straight back to click-through when lifted.
    - Works with mouse, trackpad, touchscreens, and stylus/drawing tablets (Pointer Events API).

### 5.3 Multilingual & Quranic Arabic Animated Callouts + Portable Decks
- **Exact Parity with Android `v1.1.2`:**
  - Bundle the exact 5 SIL OFL font files from Android (`amiri_quran.ttf`, `amiri_regular.ttf`, `amiri_bold.ttf`, `scheherazade_new_regular.ttf`, `scheherazade_new_bold.ttf`).
  - Full RTL auto-detection (`ArabicTypography`) + `dir="auto"` + crisp Harakat stacking.
  - **Portable `v1` JSON Decks (`schemaVersion = 1`):** Import/Export `.json` decks directly compatible with SmartCast Android (`CalloutDeck` + `CalloutCard` schema).
  - **4 Themes:** `DARK_GLASS`, `LIGHT_CARD`, `ACCENT_PILL`, `TAJWEED_GOLD` (Pro).
  - **7 60fps Animations (`CalloutTextAnimator` ported 1:1):** `POP` (Free), plus 6 Pro animations (`TYPEWRITER` with whole-word Arabic ligature-safe reveal, `WORD_SPOTLIGHT`, `PULSE_LOOP`, `FLOAT_BOUNCE`, `KINETIC_DROP`, `FOCUS_PART` pulsing `**marked**` spans), optional loop toggle, hold timer (`2–10s`, default `5.0s`) or manual dismiss.
  - **Built-In Arabic + Harakat Keypad (`ArabicKeypadLayout`):** All 3 Arabic letter rows + 12 Harakat + 4 Tajweed presets + 1-tap `**focus**` wrapper right inside the invisible Live Writer panel (so presenters without an Arabic hardware keyboard can still type full vocalized Arabic in seconds, AND users *with* an Arabic keyboard can type directly!).
  - **Invisible Control Strip Split:** Clean animated card renders in `viewer-stage`; its mini toolbar (`⋮⋮ Drag`, `Anim`, `↻ Replay`, `📌 Pin`, `✎ Edit`, `✕ Close`) hovers directly above it in `presenter-hud` (`WDA_EXCLUDEFROMCAPTURE`) — always usable by the presenter, **never visible to viewers!**

### 5.4 Camera Bubble, Reaction Split & Multi-Mode Phone Camera Pipeline
- **Layouts, Shapes & Styling (matching Android `v1.1.2`):**
  - Shapes: `CIRCLE`, `BOX`, `PORTRAIT_CAPSULE`, `BORDERLESS_CUTOUT`.
  - Layouts: `BUBBLE` (Free), `HALF_TOP`, `HALF_BOTTOM` (draggable `30–65%` split bar in `presenter-hud`), `CORNER_LARGE` (Pro).
  - Rings: `NONE`, `SOLID`, `GRADIENT_GLOW`, `VOICE_REACTIVE` + custom color/width + Presenter Name Badge + Mirror toggle.
  - Drag anywhere on camera to move; drag `⤢` corner handle (inside invisible `presenter-hud`!) to resize smoothly (`0.5×–2.2×`); quick-tap `⤢` to toggle Half-Screen reaction split.
- **Thermal-Safe Rendering & Lazy AI Background Removal:**
  - `ORIGINAL` mode: Zero-copy GPU `<video>` element clipped with CSS/Canvas mask — zero ML overhead.
  - `CUTOUT`, `SOLID_COLOR`, `BLUR` (Pro): Lazy-loads on-demand WebGL2 MediaPipe Selfie Segmenter (`selfie_segmenter.tflite`, ~250 KB, reused directly from Android assets!) inside `viewer-stage` ONLY when enabled — runs smoothly at 30fps on Desktop GPU without heating or bloating RAM when unused.
- **3 Camera Source Modes in v1:**
  1. **System & Virtual Webcams (Instant Default):** Enumerated via WebView2 `navigator.mediaDevices.enumerateDevices()` / `getUserMedia` — automatically discovers laptop webcams, USB webcams, DSLR capture cards, **Android 14+ native USB Webcam**, **Windows Phone Link**, DroidCam, Iriun, and Camo.
  2. **Instant Wi-Fi QR Browser Link (Zero-App — Android & iPhone):**
     - Rust runs a tiny embedded `axum` + `rustls` HTTPS + WebSocket signaling server on LAN (ephemeral port, auto-generated self-signed local TLS cert cached in `%APPDATA%\SmartCast\certs\`, binding local LAN IPv4).
     - Dashboard displays a clean **QR Code** (e.g., `https://192.168.1.42:54321/cam?token=<session_pin>`).
     - Scanning on any iPhone or Android opens a single lightweight mobile web page (`~15 KB` HTML/JS) with Front/Back lens toggle, Resolution selector (`720p`/`1080p`), Torch toggle (where supported), and Dim Screen button → establishes direct peer-to-peer **WebRTC** video stream to SmartCast Desktop's `viewer-stage` (~40–80ms latency, 100% private local LAN, zero internet needed!).
     - Pairing token is rotated per session so unauthorized devices on the same Wi-Fi cannot hijack the camera feed.
  3. **Wired USB Android Bridge (Zero-Lag, Zero-Wi-Fi):**
     - When the user selects **USB Phone Camera** (or plugs in an Android phone with USB Debugging enabled), Rust checks for `adb.exe` (auto-detecting Android SDK / PATH or an optional tiny bundled `adb.exe` helper), runs `adb reverse tcp:<http_port> tcp:<http_port>`, and opens `http://127.0.0.1:<http_port>/cam?token=<session_pin>` on the phone's browser automatically (via `adb shell am start`) — OR displays a 1-tap launch button!
     - Because `127.0.0.1` is a **trusted secure context** in Chrome Android, there is **zero self-signed certificate warning**, **zero Wi-Fi dependency**, ~15–30ms latency, and the phone stays charged while recording!

### 5.5 Global Hotkeys & System Tray
Default hotkeys (all customizable in Settings, registered via Win32 `RegisterHotKey`):
- `Ctrl + Shift + R` — Start / Stop Recording
- `Ctrl + Shift + P` — Pause / Resume Recording
- `Ctrl + Shift + D` — Toggle Draw Mode (Click-Through ↔ Annotate)
- `Ctrl + Shift + T` — Open Invisible Live Writer (Arabic/English)
- `Ctrl + Shift + C` — Toggle Camera Bubble On/Off
- `Ctrl + Shift + H` — Toggle Camera Bubble ↔ Half-Screen Reaction Split
- `Ctrl + Shift + X` — Clear All Pinned Annotations & Active Callout
- `Ctrl + Shift + Right / Left` — Pop Next / Previous Card in Active Deck

### 5.6 Security, Licensing, Free vs. Pro Parity & Release Scope
- **Launch Terms & Privacy Gate:** Bundled offline Terms of Use & Privacy Policy (`CURRENT_POLICY_VERSION = 1`), adapted for Desktop permissions & local LAN phone camera privacy.
- **Free vs. Pro Entitlements (Exact Parity with Android `v1.1.2`):**
  - **Always Free (even after 3-Day Trial expires):** Full Monitor / Single Window / Custom Region capture, 720p/1080p/Native & 30/60fps & all bitrate presets, 100% invisible presenter controls (`WDA_EXCLUDEFROMCAPTURE`), all 13 annotation tools & Smart Auto-Gesture, WASAPI audio + SFX, Portable `v1` JSON decks, Arabic/Harakat fonts & built-in keypad, `POP` callout animation, `DARK_GLASS` / `LIGHT_CARD` / `ACCENT_PILL` themes, Floating Camera Bubble (`ORIGINAL` lens), **AND all 3 Camera Sources (System/Virtual Webcams, Instant Wi-Fi QR Browser Link, Wired USB Android Bridge)**.
  - **Pro Features (unlocked during 3-Day Free Trial & permanently with Pro Key):**
    1. **Reaction Camera Split Layouts** (`HALF_TOP`, `HALF_BOTTOM`, `CORNER_LARGE`)
    2. **AI Camera Background Removal** (`CUTOUT`, `SOLID_COLOR`, `BLUR`)
    3. **6 Advanced Callout Animations + Loop** (`TYPEWRITER`, `WORD_SPOTLIGHT`, `PULSE_LOOP`, `FLOAT_BOUNCE`, `KINETIC_DROP`, `FOCUS_PART`)
    4. **`TAJWEED_GOLD` Callout Card Theme**
    5. **App PIN Lock**
  - On trial expiry without an active key, `reset_pro_only_fields()` reverts those exact 5 Pro settings cleanly to Free defaults (mirroring `AppSettings.resetProOnlyFields()` on Android).
- **Unified SmartCast Pro Licensing (`ProLicenseManager` + `SmartSystemLicenseClient` 1:1 Port to Rust):**
  - **3-Day (72h) Full-Pro Free Trial:** Starts on first launch; install timestamp stored in `%APPDATA%\SmartCast\settings.json` AND mirrored in `HKCU\Software\SmartStudio\SmartCast\FirstLaunchEpochMs` (with 5-minute backward-clock tampering guard).
  - **Smart System Cloud Keys (`SC-*` / `SS-*`):** Exact read-only Firestore REST `GET` port of Android's `SmartSystemLicenseClient.kt` against `https://firestore.googleapis.com/v1/projects/the-reading-blueprints-3745d/databases/(default)/documents/smart_system_licenses/{KEY}` (validating `status == "active"`, `app_id == "smartcast"` or `SS-*` Master Pass, and `expires_at`), cached locally for 100% offline use after one-time activation. *(Matches Android's read-only check—no invasive hardware fingerprinting or Firestore write-rules changes in v1.)*
  - **Offline HMAC-SHA256 Fallback (`SMARTCAST-PRO-...`):** Identical HMAC-SHA256 + Base32 verification as Android.
  - **Automated Paystack Upgrade (`₦20,000`):** "Upgrade to Pro (₦20,000)" button opens `https://smartstudioo.vercel.app/app.html?slug=smartcast` where Paystack already auto-issues `SC-PRO-3650D-XXXXXX` keys unlocking both Android & Desktop.
- **Optional App Lock (Pro):** Local PIN lock screen on Dashboard launch (SHA-256 salted hash stored locally).
- **v1.0.0 Installer, Firewall, Updates & Publishing Scope:**
  - **Installer:** **Per-user NSIS `.exe` installer** built via Tauri bundler (no UAC admin prompt required to install; ships unsigned in v1.0.0 with SHA-256 checksum on GitHub Release).
  - **Firewall:** Zero installer-level firewall changes; Windows Defender shows its standard 1-time prompt only if/when the user turns on the Wi-Fi QR Phone Camera server (USB Bridge & webcam users never see a firewall prompt).
  - **Updates:** Manual update links to SmartStudioVault / GitHub Releases in v1.0.0 (no `tauri-plugin-updater` key overhead in v1).
  - **Distribution:** Push `smartcast-desktop` repo + GitHub Release `v1.0.0` (`.exe` installer) and add a `"windows"` platform card to SmartStudioVault's existing `smartcast` app entry (`apps.json`).

---

## 6. Project Structure & Testing Strategy

```text
smartcast-desktop/
├── src-tauri/                  # Pure Rust native backend
│   ├── src/
│   │   ├── main.rs             # App bootstrap, System Tray, 2-window orchestration
│   │   ├── win32/
│   │   │   ├── affinity.rs     # WDA_EXCLUDEFROMCAPTURE + Win10 build detection
│   │   │   ├── hit_test.rs     # Dynamic WS_EX_TRANSPARENT & WS_EX_NOACTIVATE router
│   │   │   ├── hotkeys.rs      # Global Win32 RegisterHotKey dispatcher
│   │   │   └── monitors.rs     # Multi-monitor & window enumeration
│   │   ├── capture/
│   │   │   ├── wgc.rs          # Windows.Graphics.Capture D3D11 frame pool
│   │   │   ├── encoder.rs      # Media Foundation H.264/AAC IMFSinkWriter
│   │   │   ├── pause_clock.rs  # PauseOffsetClock (1:1 port from Android)
│   │   │   └── region.rs       # Monitor / Window / Region crop math
│   │   ├── audio/
│   │   │   ├── wasapi.rs       # WASAPI loopback + mic capture + RMS meter
│   │   │   ├── mixer.rs        # Lock-free 48kHz PCM mixer
│   │   │   └── sfx.rs          # Procedural 48kHz Crisp Pop / Soft Pop / Whoosh
│   │   ├── phone_cam/
│   │   │   ├── server.rs       # Embedded Axum + Rustls LAN HTTPS + WS signaling
│   │   │   ├── qr.rs           # SVG QR generator + session token rotation
│   │   │   ├── usb_bridge.rs   # ADB detection + adb reverse + auto-launch
│   │   │   └── mobile_page.html# Embedded ~15KB zero-app WebRTC phone sender UI
│   │   ├── security/
│   │   │   ├── license.rs      # Smart System Firestore REST + Offline HMAC + 3-day trial
│   │   │   └── legal.rs        # Offline Terms & Privacy + PIN lock hash
│   │   └── storage/
│   │       ├── settings.rs     # AppSettings JSON persistence + clamping
│   │       └── decks.rs        # Portable v1 CalloutDeck JSON codec & repo
│   └── tauri.conf.json
├── src/                        # Lean TypeScript + Vite frontend (zero heavy frameworks)
│   ├── windows/
│   │   ├── dashboard/          # Home, Decks, Phone QR, Settings, Security/License
│   │   ├── viewer-stage/       # Annotation Canvas, Clean Callout Card, Camera+AI Cutout
│   │   └── presenter-hud/      # Invisible Edge Pill, Quick Panel, Live Writer, Synced Controls
│   ├── core/
│   │   ├── gesture-classifier.ts   # 1:1 port of SmartGestureClassifier.kt
│   │   ├── spring-trail.ts         # 1:1 port of SpringTrailFilter.kt
│   │   ├── callout-animator.ts     # 1:1 port of CalloutTextAnimator.kt
│   │   ├── arabic-keypad.ts        # 1:1 port of ArabicKeypadLayout.kt
│   │   └── camera-geometry.ts      # 1:1 port of CameraLayoutGeometry.kt
│   └── assets/
│       ├── fonts/              # 5 SIL OFL Arabic/Quranic fonts from Android
│       └── models/             # selfie_segmenter.tflite (~250 KB, lazy-loaded)
└── docs/superpowers/specs/
```

**Verification & Quality Gates:**
- **Rust unit tests (`cargo test`):** `PauseOffsetClock`, `SfxSynthesizer`, `PcmAudioMixer`, `ProLicenseManager` (HMAC + Smart System JSON parser + 3-day trial & rollback guard), `CalloutDeck` v1 JSON cross-compatibility with Android, `HitTestRouter`, `RegionCrop`.
- **Frontend unit tests (`vitest`):** `SmartGestureClassifier`, `SpringTrailFilter`, `CalloutTextAnimator` (Arabic whole-word reveal + `**focus**` spans), `ArabicKeypadLayout`, `CameraLayoutGeometry`.
- **Live Windows Verification:** Verify actual recorded `.mp4` frame confirms **zero black boxes and zero visible presenter controls** while `presenter-hud` is open on screen; verify idle & recording RAM (`Get-Process`) stay within targets; verify Wi-Fi QR & USB phone stream render inside camera bubble.

---

## 7. Decisions Left to the Builder

- Exact choice of lightweight frontend UI layer inside Vite (Preact/Vanilla TS + CSS modules vs React) to keep bundle size and memory minimal.
- Exact Rust crate versions compatible with `rustc 1.99.0` on `x86_64-pc-windows-gnu` (e.g., `tauri 2`, `windows 0.58+`, `axum`, `rcgen`, `rustls`, `qrcode`).
- Exact bundling choice for the optional `adb.exe` helper (either detect existing Android SDK / system PATH + offer 1-click download of Google Platform Tools into `%APPDATA%\SmartCast\tools\`, or bundle minimal `adb.exe` + `AdbWinApi.dll` ~6 MB).
