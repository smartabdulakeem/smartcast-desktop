# SmartCast Desktop v1.1.0 Implementation Plan

> **For agentic workers:** Implementing directly in-session task-by-task with TDD verification on every step.

**Goal:** Deliver SmartCast Desktop `v1.1.0` fixing wireless phone-cam pairing UX & blank waiting circles in recordings, replacing transparent-window mouse drawing with an OS-level `WH_MOUSE_LL` intercept + customizable Hold-to-Draw settings, upgrading Window capture to true `CreateForWindow` App-Locked recording with Dual-WGC overlay compositing, and adding **Tutorial vs. React/Podcast Studio Modes** with native `16:9` Side-by-Side & `9:16` Stacked Vertical split-screen compositing.

**Architecture:** Zero new external crates (`windows` 0.62, `axum` 0.8, `tokio` 1, `tauri` 2 already cover `WH_MOUSE_LL`, `CreateForWindow`, and loopback WebSockets). All pixel composition (`blend_stage_overlay_onto_window_bgra`, `composite_split_frame_bgra`) and hit/hook decision logic (`should_intercept_draw_click`, `compute_split_panes`) are written as pure deterministic Rust functions with full unit tests before wiring into the Win32/WGC/MediaFoundation threads and TypeScript windows.

**Tech Stack:** Rust `1.99.0` (`x86_64-pc-windows-gnu`), Tauri v2, Win32 WGC + Media Foundation + `WH_MOUSE_LL`, Axum loopback WebSockets, Vite Vanilla TypeScript, Vitest.

**Spec:** `docs/superpowers/specs/2027-01-01-smartcast-v1.1-studio-modes-and-fixes-design.md`

## Global Constraints
- Must compile cleanly on `x86_64-pc-windows-gnu` (zero MSVC/OpenSSL/`aws-lc-rs`/FFmpeg/Electron).
- Zero black-box policy: never fall back to `WDA_MONITOR`; `presenter-hud` stays `WDA_EXCLUDEFROMCAPTURE` or `fallback_auto_hide`.
- Backward-compatible `settings.json` (`#[serde(default)]`) and Android `v1` callout deck JSON.
- Pro gate strictly aligned: `Tutorial`, `App-Locked Window`, `Hold-to-Draw`, 13 annotation tools, and all 3 Phone Camera bridges stay Free; `React / Podcast` split layouts sit under `can_use_reaction_camera` (unlocked in 3-Day Free Trial + Pro key).

## Review Focus
1. **Releasing Hold-to-Draw key mid-stroke:** If user releases `Shift` before `WM_LBUTTONUP`, the hook MUST still swallow `WM_LBUTTONUP` and finish the stroke cleanly without leaking a click to Chrome.
2. **Global hotkeys (`Ctrl+Shift+*`) vs `Shift` Hold-to-Draw:** Holding `Ctrl` MUST suppress `Shift`-only draw intercept so `Ctrl+Shift+D/R/P/T/C/H/X` never trigger stray strokes.
3. **Old `v1.0.1` `settings.json` deserialization:** Missing `drawTriggerMode`, `holdToDrawKey`, `studioMode`, `reactLayout`, `reactSplitFraction`, `reactSwapPanes`, `reactContentFit` fields MUST cleanly load defaults.
4. **Target app minimized or closed mid-recording in App-Locked mode:** Recording worker MUST hold the last valid frame cleanly without crashing or desyncing `RecordingController`.
5. **Dual-WGC overlay alpha skipping:** Premultiplied alpha blender MUST preserve clean edges and never double-render annotations in `Monitor`/`Region` React split modes.

---

### Task 1: Settings, Wire Types & IPC Contract
- **Files:** `src-tauri/src/storage/settings.rs`, `src/core/types.ts`, `src/shared/ipc.ts`
- Add `DrawTriggerMode`, `HoldToDrawKey`, `StudioMode`, `ReactLayout`, `ReactContentFit` to Rust `AppSettings` and TS types.
- Clamp `react_split_fraction` to `0.30..=0.70`, reset `studio_mode` to `Tutorial` on `reset_pro_only_fields()`, preserve `draw_trigger_mode` and `hold_to_draw_key` on Pro reset.
- Add `RUST_EVENTS` (`DRAW_POINTER`, `HOLD_DRAW_STATE`, `SPLIT_CAM_FEED`), `CameraRectSync` (`hasLiveFrame`, `waitingLabel`), `StartRecordingRequest` (`studioMode`, `reactLayout`, `reactSplitFraction`, `reactSwapPanes`, `reactContentFit`), and new `api` wrappers (`startSplitCamFeed`, `stopSplitCamFeed`, `getSplitCamFeed`).
- **Tests:** `cargo test --manifest-path src-tauri/Cargo.toml settings::tests`

### Task 2: OS-Level `WH_MOUSE_LL` Drawing Intercept & Viewer Canvas
- **Files:** `src-tauri/src/win32/draw_hook.rs` (new), `src-tauri/src/win32/mod.rs`, `src-tauri/src/win32/hit_test.rs`, `src-tauri/src/lib.rs`, `src/windows/viewer-stage/annotation-canvas.ts`, `src/windows/viewer-stage/main.ts`
- Implement pure `evaluate_hold_draw_key`, `should_intercept_draw_click`, and `physical_to_stage_css`, plus `DrawHookManager` with `SetWindowsHookExW(WH_MOUSE_LL)` + non-blocking atomic state + channel emitter for `smartcast://draw-pointer` and `smartcast://hold-draw-state`.
- Keep `viewer-stage` click-through during drawing (only clearing `WS_EX_TRANSPARENT` over draggable camera bubble / callout card) so `WH_MOUSE_LL` owns 100% of stroke capture with zero click leakage.
- Update `AnnotationCanvasController` to process `handleExternalPointer(phase, x, y)` from `smartcast://draw-pointer` and remove the broken DOM `keydown` listener.
- **Tests:** `cargo test --manifest-path src-tauri/Cargo.toml draw_hook::tests` + `hit_test::tests`

### Task 3: True App-Locked Window Capture (`CreateForWindow`) + Pure-Rust Compositor
- **Files:** `src-tauri/src/capture/wgc.rs`, `src-tauri/src/capture/compositor.rs` (new), `src-tauri/src/win32/monitors.rs`, `src-tauri/src/win32/mod.rs`, `src-tauri/src/capture/mod.rs`
- Add `WgcCapture::start_for_window(hwnd)` alongside `start_for_monitor(hmonitor)`, plus `is_window_minimized` and `is_window_valid`.
- Implement `blend_stage_overlay_onto_window_bgra`, `resolve_react_output_dimensions`, `compute_split_panes`, and `composite_split_frame_bgra` in `capture/compositor.rs` with full unit tests.
- Track `stage_hwnd` in `OverlayManager` & `AppState`; wire Dual-WGC (`target_hwnd` + `stage_hwnd`) and minimized/closed frame-hold into `capture/mod.rs`.
- **Tests:** `cargo test --manifest-path src-tauri/Cargo.toml compositor::tests`

### Task 4: Loopback Split Camera Feed & Live React Recording Pipeline
- **Files:** `src-tauri/src/capture/split_cam.rs` (new), `src-tauri/src/capture/mod.rs`, `src-tauri/src/lib.rs`
- Implement `SplitCameraFeedManager` binding `127.0.0.1:0` with 128-bit token auth, `/split-cam-ingest` (binary `[w_u32_le][h_u32_le][rgba]`) updating `Arc<Mutex<SplitCameraFrame>>`, and `/split-cam-preview` fan-out for invisible HUD self-view.
- Add `ReactLiveLayout` (`Arc<Mutex<ReactLiveLayout>>`) in `AppState`, updated live on `save_settings` and read every frame in `run_recording_worker`.
- Enforce `can_use_reaction_camera` in `start_recording` for `StudioMode::ReactPodcast`.
- **Tests:** `cargo test --manifest-path src-tauri/Cargo.toml split_cam::tests`

### Task 5: Phone Camera Pairing UX & Zero Blank Camera in Recordings
- **Files:** `src/windows/viewer-stage/camera-stage.ts`, `src/windows/viewer-stage/main.ts`, `src/windows/dashboard/phone-cam-tab.ts`, `src-tauri/src/phone_cam/mobile_page.html`
- Track `hasLiveFrame` in `CameraStageController`; keep `.stage-camera-shell` hidden whenever `!hasLiveFrame` (zero blank circles ever baked into video!) while publishing `hasLiveFrame` and `waitingLabel` to invisible `presenter-hud`.
- Add unobstructed split-mode camera hiding + throttled RGBA frame pump to `/split-cam-ingest` in `camera-stage.ts`.
- Update `phone-cam-tab.ts` with clear Android App (zero warnings) vs Browser fallback cards, and upgrade `mobile_page.html` overlay-bubble permission recovery.

### Task 6: Dashboard & Invisible HUD Studio UI + Quick Panel Polish
- **Files:** `src/windows/dashboard/settings-tab.ts`, `src/windows/dashboard/home-tab.ts`, `src/windows/dashboard/main.ts`, `src/windows/presenter-hud/synced-controls.ts`, `src/windows/presenter-hud/quick-panel.ts`, `src/windows/presenter-hud/main.ts`, `src/windows/presenter-hud/hud.css`, `src/windows/__tests__/synced-controls.test.ts`
- Add customizable `DrawTriggerMode` + `HoldToDrawKey` controls in Settings and Quick Panel, plus dynamic hotkey text in Home.
- Add `🎓 Tutorial Mode` vs `🎙️ React / Podcast Mode` switcher, React Layout controls (`Side-by-Side 16:9`, `Stacked 9:16`, `Overlay PiP`, Split Ratio, Swap Panes, Fit/Fill), smart desktop-audio auto-routing, auto-arm & auto-camera on React split start, and clear `Full Desktop` vs `🔒 App-Locked` descriptions.
- Add invisible HUD `.hud-cam-waiting-badge`, Hold-Draw active pill, and draggable/collapsible **React Studio Live Mini-Preview** (`<canvas>` via `/split-cam-preview` + live `⇄ Swap` & ratio buttons).
- Strip raw `**` focus markers in Quick Panel deck card button labels.

### Task 7: Version Bump (`1.1.0`), Full Test Suite & NSIS Release Build
- Update `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` to `1.1.0`.
- Run `npx vitest run`, `cargo test --manifest-path src-tauri/Cargo.toml`, `npm run build`, and `npx tauri build --bundles nsis`.
