pub mod affinity;
pub mod draw_hook;
pub mod hit_test;
pub mod hotkeys;
pub mod monitors;

use crate::storage::settings::{DrawTriggerMode, HoldToDrawKey};
use crate::win32::affinity::{apply_exclude_from_capture, AffinityStatus};
use crate::win32::draw_hook::{
    query_modifier_keys, DrawHookManager, DrawHookState, HoldDrawStatePayload, EVENT_DRAW_POINTER,
    EVENT_HOLD_DRAW_STATE,
};
use crate::win32::hit_test::{
    apply_overlay_styles, enforce_overlay_z_order, get_cursor_pos, set_window_physical_bounds,
    should_apply_overlay_decision, HitTestRouter, PassthroughDecision, PhysicalRect, ScreenRect,
};
use crate::win32::hotkeys::{default_hotkey_bindings, HotkeyAction, HotkeyManager};
use crate::win32::monitors::{enumerate_monitors, MonitorInfo};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const VIEWER_STAGE_LABEL: &str = "viewer-stage";
pub const PRESENTER_HUD_LABEL: &str = "presenter-hud";

pub const TRAY_ID: &str = "smartcast-tray";
pub const TRAY_MENU_OPEN_DASHBOARD: &str = "open_dashboard";
pub const TRAY_MENU_TOGGLE_OVERLAY: &str = "toggle_overlay";
pub const TRAY_MENU_TOGGLE_RECORD: &str = "toggle_record";
pub const TRAY_MENU_PHONE_CAMERA_QR: &str = "phone_camera_qr";
pub const TRAY_MENU_QUIT: &str = "quit";

pub const EVENT_HOTKEY: &str = "smartcast://hotkey";
pub const EVENT_TRAY_ACTION: &str = "smartcast://tray-action";
pub const EVENT_OVERLAY_STATE: &str = "smartcast://overlay-state";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyEventPayload {
    pub action: HotkeyAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayActionPayload {
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayArmResult {
    pub armed: bool,
    pub monitor: MonitorInfo,
    pub affinity_status: AffinityStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStatePayload {
    pub armed: bool,
    pub monitor: Option<MonitorInfo>,
    pub affinity_status: AffinityStatus,
}

/// Manages the 2-window DWM overlay stack (`viewer-stage` + `presenter-hud`),
/// the 60 Hz Win32 `GetCursorPos` hit-test thread (active ONLY while armed),
/// and the background `HotkeyManager`.
pub struct OverlayManager {
    router: Arc<Mutex<HitTestRouter>>,
    draw_hook_state: Arc<DrawHookState>,
    armed: Arc<AtomicBool>,
    hud_hwnd: Arc<AtomicIsize>,
    stage_hwnd: Arc<AtomicIsize>,
    hit_test_resync: Arc<AtomicBool>,
    affinity_status: Arc<Mutex<AffinityStatus>>,
    hit_test_stop: Arc<AtomicBool>,
    hit_test_thread: Option<JoinHandle<()>>,
    draw_hook_manager: Option<DrawHookManager>,
    hotkey_manager: Option<HotkeyManager>,
    active_monitor: Option<MonitorInfo>,
}

impl Default for OverlayManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayManager {
    pub fn new() -> Self {
        Self {
            router: Arc::new(Mutex::new(HitTestRouter::new())),
            draw_hook_state: Arc::new(DrawHookState::new()),
            armed: Arc::new(AtomicBool::new(false)),
            hud_hwnd: Arc::new(AtomicIsize::new(0)),
            stage_hwnd: Arc::new(AtomicIsize::new(0)),
            hit_test_resync: Arc::new(AtomicBool::new(false)),
            affinity_status: Arc::new(Mutex::new(AffinityStatus::FallbackAutoHide {
                reason: "Overlay is not armed yet".to_string(),
            })),
            hit_test_stop: Arc::new(AtomicBool::new(false)),
            hit_test_thread: None,
            draw_hook_manager: None,
            hotkey_manager: None,
            active_monitor: None,
        }
    }

    pub fn router_handle(&self) -> Arc<Mutex<HitTestRouter>> {
        Arc::clone(&self.router)
    }

    pub fn draw_hook_state_handle(&self) -> Arc<DrawHookState> {
        Arc::clone(&self.draw_hook_state)
    }

    pub fn armed_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.armed)
    }

    pub fn hud_hwnd_handle(&self) -> Arc<AtomicIsize> {
        Arc::clone(&self.hud_hwnd)
    }

    pub fn stage_hwnd_handle(&self) -> Arc<AtomicIsize> {
        Arc::clone(&self.stage_hwnd)
    }

    pub fn set_draw_trigger_config(&self, mode: DrawTriggerMode, key: HoldToDrawKey) {
        self.draw_hook_state.set_config(mode, key);
    }

    pub fn hit_test_resync_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.hit_test_resync)
    }

    pub fn affinity_status_handle(&self) -> Arc<Mutex<AffinityStatus>> {
        Arc::clone(&self.affinity_status)
    }

    pub fn is_armed(&self) -> bool {
        self.armed.load(Ordering::Acquire)
    }

    pub fn affinity_status(&self) -> AffinityStatus {
        self.affinity_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| AffinityStatus::FallbackAutoHide {
                reason: "Affinity status lock poisoned".to_string(),
            })
    }

    pub fn update_hud_rects(&self, rects: Vec<ScreenRect>) -> Result<(), String> {
        let mut router = self
            .router
            .lock()
            .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
        router.update_hud_rects(rects);
        Ok(())
    }

    pub fn update_stage_interactive_rects(&self, rects: Vec<ScreenRect>) -> Result<(), String> {
        let mut router = self
            .router
            .lock()
            .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
        router.update_stage_interactive_rects(rects);
        Ok(())
    }

    pub fn set_draw_mode(&self, enabled: bool) -> Result<(), String> {
        self.draw_hook_state.set_draw_mode(enabled);
        let mut router = self
            .router
            .lock()
            .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
        router.set_draw_mode(enabled);
        Ok(())
    }

    pub fn set_live_writer_focused(&self, focused: bool) -> Result<(), String> {
        self.draw_hook_state.set_live_writer_focused(focused);
        let mut router = self
            .router
            .lock()
            .map_err(|_| "HitTestRouter lock poisoned".to_string())?;
        router.set_live_writer_focused(focused);
        Ok(())
    }

    /// Arms the 2-window overlay on the requested monitor (or primary monitor when `None`):
    /// 1. Resolves physical bounds & DPI scale factor for the target monitor.
    /// 2. Creates `viewer-stage` (`viewer.html`) and `presenter-hud` (`hud.html`) offscreen/hidden.
    /// 3. Applies `WDA_EXCLUDEFROMCAPTURE` (`0x11`) to `presenter-hud` BEFORE showing it.
    /// 4. Positions both windows at exact physical monitor bounds and enforces z-order (`presenter-hud` above `viewer-stage`).
    /// 5. Spawns the 60 Hz `GetCursorPos` hit-test loop and global `HotkeyManager`.
    pub fn arm(
        &mut self,
        app: &AppHandle,
        monitor_id: Option<String>,
    ) -> Result<OverlayArmResult, String> {
        let monitors = enumerate_monitors();
        let target_monitor = resolve_target_monitor(&monitors, monitor_id.as_deref())
            .ok_or_else(|| "No active display monitor found".to_string())?;

        // Cleanly tear down any existing overlay before re-arming.
        if self.is_armed() {
            self.disarm(app)?;
        }

        let target_rect = PhysicalRect {
            x: target_monitor.x,
            y: target_monitor.y,
            width: target_monitor.width,
            height: target_monitor.height,
        };

        // 1. Create viewer-stage (captured by screen recorders: annotations, callout cards, camera bubble)
        let stage_window = create_overlay_window(
            app,
            VIEWER_STAGE_LABEL,
            "SmartCast Viewer Stage",
            "viewer.html",
        )?;
        let stage_hwnd = extract_hwnd(&stage_window)?;

        // 2. Create presenter-hud (invisible to screen recorders via WDA_EXCLUDEFROMCAPTURE)
        let hud_window = match create_overlay_window(
            app,
            PRESENTER_HUD_LABEL,
            "SmartCast Presenter HUD",
            "hud.html",
        ) {
            Ok(win) => win,
            Err(err) => {
                let _ = stage_window.destroy();
                return Err(err);
            }
        };
        let hud_hwnd = match extract_hwnd(&hud_window) {
            Ok(h) => h,
            Err(err) => {
                let _ = hud_window.destroy();
                let _ = stage_window.destroy();
                return Err(err);
            }
        };

        // 3. Apply DWM capture exclusion to presenter-hud BEFORE showing it (Zero Black-Box Policy)
        let affinity_status = apply_exclude_from_capture(hud_hwnd);

        // 4. Configure initial overlay styles & exact physical monitor bounds
        let _ = apply_overlay_styles(stage_hwnd, true, false);
        let _ = apply_overlay_styles(hud_hwnd, true, false);
        if let Err(err) = set_window_physical_bounds(stage_hwnd, target_rect, true, true) {
            let _ = hud_window.destroy();
            let _ = stage_window.destroy();
            return Err(err);
        }
        if let Err(err) = set_window_physical_bounds(hud_hwnd, target_rect, true, true) {
            let _ = hud_window.destroy();
            let _ = stage_window.destroy();
            return Err(err);
        }
        let _ = enforce_overlay_z_order(stage_hwnd, hud_hwnd);

        // 5. Start 60 Hz GetCursorPos hit-test + hold-draw indicator thread (runs ONLY while armed)
        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop_flag);
        let thread_router = Arc::clone(&self.router);
        let thread_draw_state = Arc::clone(&self.draw_hook_state);
        let thread_resync = Arc::clone(&self.hit_test_resync);
        let app_for_hold_state = app.clone();
        thread_resync.store(false, Ordering::Release);
        let monitor_origin = (target_monitor.x, target_monitor.y);
        let monitor_scale = target_monitor.scale_factor;

        let hit_test_thread = thread::Builder::new()
            .name("smartcast-hit-test".to_string())
            .spawn(move || {
                let mut last_decision: Option<PassthroughDecision> = None;
                let mut last_hold_armed = false;

                while !thread_stop.load(Ordering::Acquire) {
                    let (shift, alt, ctrl) = query_modifier_keys();
                    let next_hold_armed =
                        thread_draw_state.is_currently_armed_for_keys(shift, alt, ctrl);
                    if next_hold_armed != last_hold_armed {
                        last_hold_armed = next_hold_armed;
                        let _ = app_for_hold_state.emit(
                            EVENT_HOLD_DRAW_STATE,
                            HoldDrawStatePayload {
                                active: next_hold_armed,
                            },
                        );
                    }

                    if let Some((cx, cy)) = get_cursor_pos() {
                        let decision = thread_router
                            .lock()
                            .map(|router| {
                                router.resolve_window_passthrough(
                                    cx,
                                    cy,
                                    monitor_origin,
                                    monitor_scale,
                                )
                            })
                            .ok();

                        if let Some(decision) = decision {
                            let force_resync = thread_resync.swap(false, Ordering::AcqRel);
                            if should_apply_overlay_decision(
                                &mut last_decision,
                                decision,
                                force_resync,
                            ) {
                                let _ = apply_overlay_styles(
                                    hud_hwnd,
                                    decision.hud_transparent,
                                    decision.hud_activatable,
                                );
                                let _ = apply_overlay_styles(
                                    stage_hwnd,
                                    decision.stage_transparent,
                                    false,
                                );
                            }
                        }
                    }

                    thread::sleep(Duration::from_millis(16));
                }
            })
            .map_err(|err| {
                let _ = hud_window.destroy();
                let _ = stage_window.destroy();
                format!("Failed to start hit-test thread: {err}")
            })?;

        // 5b. Start OS-level WH_MOUSE_LL drawing intercept (0% leaked clicks to underlying apps)
        let app_for_draw_ptr = app.clone();
        let draw_hook_manager = match DrawHookManager::start(
            Arc::clone(&self.draw_hook_state),
            Arc::clone(&self.router),
            target_rect,
            monitor_scale,
            move |ev| {
                let _ = app_for_draw_ptr.emit(EVENT_DRAW_POINTER, ev);
            },
        ) {
            Ok(mgr) => Some(mgr),
            Err(err) => {
                stop_flag.store(true, Ordering::Release);
                let _ = hit_test_thread.join();
                let _ = hud_window.destroy();
                let _ = stage_window.destroy();
                return Err(err);
            }
        };

        // 6. Start global Win32 hotkey manager (`Ctrl+Shift+*` + `Ctrl+Shift+M` dashboard opener)
        let app_for_hotkeys = app.clone();
        let app_for_dashboard = app.clone();
        let hotkey_manager = match HotkeyManager::start(
            default_hotkey_bindings(),
            move |action| {
                let _ = app_for_hotkeys.emit(EVENT_HOTKEY, HotkeyEventPayload { action });
            },
            Some(move || {
                let handle = app_for_dashboard.clone();
                thread::spawn(move || {
                    let _ = ensure_main_window(&handle);
                });
            }),
        ) {
            Ok(manager) => manager,
            Err(err) => {
                // Roll back threads, hook & windows cleanly so nothing leaks on hotkey startup failure.
                if let Some(mut hook) = draw_hook_manager {
                    hook.stop();
                }
                stop_flag.store(true, Ordering::Release);
                let _ = hit_test_thread.join();
                let _ = hud_window.destroy();
                let _ = stage_window.destroy();
                return Err(err);
            }
        };

        self.hit_test_stop = stop_flag;
        self.hit_test_thread = Some(hit_test_thread);
        self.draw_hook_manager = draw_hook_manager;
        self.hotkey_manager = Some(hotkey_manager);
        if let Ok(mut guard) = self.affinity_status.lock() {
            *guard = affinity_status.clone();
        }
        self.active_monitor = Some(target_monitor.clone());
        self.hud_hwnd.store(hud_hwnd, Ordering::Release);
        self.stage_hwnd.store(stage_hwnd, Ordering::Release);
        self.armed.store(true, Ordering::Release);

        let _ = app.emit(
            EVENT_OVERLAY_STATE,
            OverlayStatePayload {
                armed: true,
                monitor: Some(target_monitor.clone()),
                affinity_status: affinity_status.clone(),
            },
        );

        Ok(OverlayArmResult {
            armed: true,
            monitor: target_monitor,
            affinity_status,
        })
    }

    /// Disarms the overlay: stops the 60 Hz hit-test thread, mouse hook & global hotkeys, and destroys both overlay windows.
    pub fn disarm(&mut self, app: &AppHandle) -> Result<(), String> {
        self.hit_test_stop.store(true, Ordering::Release);
        self.armed.store(false, Ordering::Release);
        self.hud_hwnd.store(0, Ordering::Release);
        self.stage_hwnd.store(0, Ordering::Release);

        if let Some(mut hook) = self.draw_hook_manager.take() {
            hook.stop();
        }

        if let Some(handle) = self.hit_test_thread.take() {
            let _ = handle.join();
        }

        if let Some(mut hk) = self.hotkey_manager.take() {
            hk.stop();
        }

        if let Some(hud) = app.get_webview_window(PRESENTER_HUD_LABEL) {
            let _ = hud.destroy();
        }
        if let Some(stage) = app.get_webview_window(VIEWER_STAGE_LABEL) {
            let _ = stage.destroy();
        }

        if let Ok(mut router) = self.router.lock() {
            router.reset();
        }
        self.draw_hook_state.reset_session();

        self.active_monitor = None;

        let _ = app.emit(
            EVENT_OVERLAY_STATE,
            OverlayStatePayload {
                armed: false,
                monitor: None,
                affinity_status: self.affinity_status(),
            },
        );

        Ok(())
    }
}

impl Drop for OverlayManager {
    fn drop(&mut self) {
        self.hit_test_stop.store(true, Ordering::Release);
        self.armed.store(false, Ordering::Release);
        self.hud_hwnd.store(0, Ordering::Release);
        self.stage_hwnd.store(0, Ordering::Release);
        if let Some(mut hook) = self.draw_hook_manager.take() {
            hook.stop();
        }
        if let Some(handle) = self.hit_test_thread.take() {
            let _ = handle.join();
        }
        if let Some(mut hk) = self.hotkey_manager.take() {
            hk.stop();
        }
    }
}

fn resolve_target_monitor(
    monitors: &[MonitorInfo],
    requested_id: Option<&str>,
) -> Option<MonitorInfo> {
    if let Some(id) = requested_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = monitors.iter().find(|m| m.id == id) {
            return Some(found.clone());
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
}

fn create_overlay_window(
    app: &AppHandle,
    label: &str,
    title: &str,
    html_entry: &str,
) -> Result<tauri::WebviewWindow, String> {
    if let Some(existing) = app.get_webview_window(label) {
        let _ = existing.destroy();
    }

    WebviewWindowBuilder::new(app, label, WebviewUrl::App(html_entry.into()))
        .title(title)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focused(false)
        .build()
        .map_err(|err| format!("Failed to create overlay window '{label}': {err}"))
}

fn extract_hwnd(window: &tauri::WebviewWindow) -> Result<isize, String> {
    #[cfg(target_os = "windows")]
    {
        let hwnd = window
            .hwnd()
            .map_err(|err| format!("Failed to read HWND for '{}': {err}", window.label()))?;
        Ok(hwnd.0 as isize)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(0)
    }
}

/// Ensures the `main` Dashboard window exists, recreating it lazily if it was destroyed to save RAM.
pub fn ensure_main_window(app: &AppHandle) -> Result<(), String> {
    if let Some(main) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW_LABEL, WebviewUrl::App("index.html".into()))
        .title("SmartCast Desktop")
        .inner_size(1120.0, 760.0)
        .resizable(true)
        .build()
        .map_err(|err| format!("Failed to recreate Dashboard window: {err}"))?;
    let _ = window.set_focus();
    Ok(())
}

/// Registers the SmartCast System Tray icon and context menu.
pub fn setup_system_tray(app: &AppHandle) -> Result<(), String> {
    let open_dashboard = MenuItem::with_id(
        app,
        TRAY_MENU_OPEN_DASHBOARD,
        "Open Dashboard",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let toggle_overlay = MenuItem::with_id(
        app,
        TRAY_MENU_TOGGLE_OVERLAY,
        "Arm / Disarm Overlay",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let toggle_record = MenuItem::with_id(
        app,
        TRAY_MENU_TOGGLE_RECORD,
        "Start / Stop Recording",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let phone_camera_qr = MenuItem::with_id(
        app,
        TRAY_MENU_PHONE_CAMERA_QR,
        "Phone Camera QR",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let quit = MenuItem::with_id(app, TRAY_MENU_QUIT, "Quit SmartCast", true, None::<&str>)
        .map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        app,
        &[
            &open_dashboard,
            &toggle_overlay,
            &toggle_record,
            &phone_camera_qr,
            &sep,
            &quit,
        ],
    )
    .map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("SmartCast")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app_handle, event| {
            let id = event.id.as_ref().to_string();
            let handle = app_handle.clone();
            // Dispatch off the Win32 tray callback thread so window creation/destruction never deadlocks the UI loop.
            thread::spawn(move || {
                handle_tray_menu_action(&handle, &id);
            });
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let handle = tray.app_handle().clone();
                thread::spawn(move || {
                    let _ = ensure_main_window(&handle);
                });
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .build(app)
        .map_err(|err| format!("Failed to initialize SmartCast System Tray: {err}"))?;

    Ok(())
}

fn handle_tray_menu_action(app: &AppHandle, action_id: &str) {
    match action_id {
        TRAY_MENU_OPEN_DASHBOARD => {
            let _ = ensure_main_window(app);
            let _ = app.emit(
                EVENT_TRAY_ACTION,
                TrayActionPayload {
                    action: TRAY_MENU_OPEN_DASHBOARD.to_string(),
                },
            );
        }
        TRAY_MENU_TOGGLE_OVERLAY => {
            if let Some(state) = app.try_state::<crate::AppState>() {
                if let Ok(mut overlay) = state.overlay_manager.lock() {
                    if overlay.is_armed() {
                        let _ = overlay.disarm(app);
                    } else {
                        let _ = overlay.arm(app, None);
                    }
                }
            }
            let _ = app.emit(
                EVENT_TRAY_ACTION,
                TrayActionPayload {
                    action: TRAY_MENU_TOGGLE_OVERLAY.to_string(),
                },
            );
        }
        TRAY_MENU_TOGGLE_RECORD => {
            let _ = app.emit(
                EVENT_TRAY_ACTION,
                TrayActionPayload {
                    action: TRAY_MENU_TOGGLE_RECORD.to_string(),
                },
            );
        }
        TRAY_MENU_PHONE_CAMERA_QR => {
            let _ = ensure_main_window(app);
            let _ = app.emit(
                EVENT_TRAY_ACTION,
                TrayActionPayload {
                    action: TRAY_MENU_PHONE_CAMERA_QR.to_string(),
                },
            );
        }
        TRAY_MENU_QUIT => {
            if let Some(state) = app.try_state::<crate::AppState>() {
                state.phone_cam_manager.stop();
                state.split_cam_manager.stop();
                if let Ok(mut recorder) = state.recording_controller.lock() {
                    recorder.stop_silently();
                }
                if let Ok(mut overlay) = state.overlay_manager.lock() {
                    let _ = overlay.disarm(app);
                }
            }
            app.exit(0);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo {
                id: r"\\.\DISPLAY1".to_string(),
                name: "Display 1 (Primary)".to_string(),
                hmonitor: 1001,
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
                is_primary: true,
            },
            MonitorInfo {
                id: r"\\.\DISPLAY2".to_string(),
                name: "Display 2".to_string(),
                hmonitor: 1002,
                x: -2560,
                y: -120,
                width: 2560,
                height: 1440,
                scale_factor: 1.5,
                is_primary: false,
            },
        ]
    }

    #[test]
    fn test_resolve_target_monitor_and_wire_serialization() {
        let monitors = sample_monitors();

        // Explicit secondary monitor ID resolves to negative-coordinate monitor
        let secondary = resolve_target_monitor(&monitors, Some(r"\\.\DISPLAY2")).expect("secondary");
        assert_eq!(secondary.x, -2560);
        assert_eq!(secondary.scale_factor, 1.5);

        // None or unknown ID falls back to primary monitor
        let primary = resolve_target_monitor(&monitors, None).expect("primary");
        assert!(primary.is_primary);
        let fallback = resolve_target_monitor(&monitors, Some("missing")).expect("fallback");
        assert!(fallback.is_primary);

        // Empty monitor list returns None
        assert_eq!(resolve_target_monitor(&[], None), None);

        // Verify serde wire format: snake_case enums & camelCase struct fields
        let status_json = serde_json::to_string(&AffinityStatus::FallbackAutoHide {
            reason: "build 18363".to_string(),
        })
        .expect("serialize affinity status");
        assert!(status_json.contains("\"status\":\"fallback_auto_hide\""));

        let hotkey_json = serde_json::to_string(&HotkeyEventPayload {
            action: HotkeyAction::ToggleCameraHalfScreen,
        })
        .expect("serialize hotkey payload");
        assert_eq!(hotkey_json, "{\"action\":\"toggle_camera_half_screen\"}");

        let decision_json = serde_json::to_string(&PassthroughDecision {
            hud_transparent: true,
            stage_transparent: false,
            hud_activatable: false,
        })
        .expect("serialize decision");
        assert!(decision_json.contains("\"hudTransparent\":true"));
        assert!(decision_json.contains("\"stageTransparent\":false"));
        assert!(decision_json.contains("\"hudActivatable\":false"));
    }
}
