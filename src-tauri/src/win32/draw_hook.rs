//! OS-level Win32 `WH_MOUSE_LL` drawing intercept active ONLY while the SmartCast overlay is armed.
//!
//! Guarantees 0% leaked clicks or accidental text selection in underlying apps (Chrome, Word, PDF,
//! VS Code, etc.) by swallowing `WM_LBUTTONDOWN` and `WM_LBUTTONUP` directly at the Windows input
//! hook level whenever drawing is triggered, while letting `WM_MOUSEMOVE` pass through so the
//! system cursor glides smoothly and keyboard typing (`Shift+A`, `Ctrl+Shift+*`) stays untouched.

use crate::storage::settings::{DrawTriggerMode, HoldToDrawKey};
use crate::win32::hit_test::{HitTestRouter, PhysicalRect};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock, RwLock};
use std::thread::{self, JoinHandle};

pub const EVENT_DRAW_POINTER: &str = "smartcast://draw-pointer";
pub const EVENT_HOLD_DRAW_STATE: &str = "smartcast://hold-draw-state";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawPointerPhase {
    Down,
    Move,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawPointerEvent {
    pub phase: DrawPointerPhase,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldDrawStatePayload {
    pub active: bool,
}

#[inline]
fn encode_trigger_mode(mode: DrawTriggerMode) -> u8 {
    match mode {
        DrawTriggerMode::HoldKeyWhileDrawOn => 0,
        DrawTriggerMode::ToggleLockOrHoldKey => 1,
    }
}

#[inline]
fn decode_trigger_mode(v: u8) -> DrawTriggerMode {
    match v {
        1 => DrawTriggerMode::ToggleLockOrHoldKey,
        _ => DrawTriggerMode::HoldKeyWhileDrawOn,
    }
}

#[inline]
fn encode_hold_key(key: HoldToDrawKey) -> u8 {
    match key {
        HoldToDrawKey::Shift => 0,
        HoldToDrawKey::Alt => 1,
        HoldToDrawKey::AltShift => 2,
        HoldToDrawKey::Off => 3,
    }
}

#[inline]
fn decode_hold_key(v: u8) -> HoldToDrawKey {
    match v {
        1 => HoldToDrawKey::Alt,
        2 => HoldToDrawKey::AltShift,
        3 => HoldToDrawKey::Off,
        _ => HoldToDrawKey::Shift,
    }
}

/// Evaluates whether the configured Hold-to-Draw modifier key is currently active.
/// Always returns `false` when `Ctrl` is pressed so `Ctrl+Shift+*` global hotkeys never clash.
pub fn evaluate_hold_draw_key(
    key: HoldToDrawKey,
    shift_down: bool,
    alt_down: bool,
    ctrl_down: bool,
) -> bool {
    if ctrl_down {
        return false;
    }
    match key {
        HoldToDrawKey::Shift => shift_down && !alt_down,
        HoldToDrawKey::Alt => alt_down && !shift_down,
        HoldToDrawKey::AltShift => shift_down && alt_down,
        HoldToDrawKey::Off => false,
    }
}

/// Determines whether the current Draw Mode + Hold Key state makes drawing ready to intercept clicks.
pub fn is_draw_intercept_armed(
    draw_mode: bool,
    trigger_mode: DrawTriggerMode,
    hold_key: HoldToDrawKey,
    shift_down: bool,
    alt_down: bool,
    ctrl_down: bool,
    live_writer_focused: bool,
) -> bool {
    if live_writer_focused {
        return false;
    }
    let hold_active = evaluate_hold_draw_key(hold_key, shift_down, alt_down, ctrl_down);
    // Guardrail: if user disables Hold Key while in HoldKeyWhileDrawOn, let Draw toggle still work.
    let effective_mode =
        if hold_key == HoldToDrawKey::Off && trigger_mode == DrawTriggerMode::HoldKeyWhileDrawOn {
            DrawTriggerMode::ToggleLockOrHoldKey
        } else {
            trigger_mode
        };

    match effective_mode {
        DrawTriggerMode::HoldKeyWhileDrawOn => draw_mode && hold_active,
        DrawTriggerMode::ToggleLockOrHoldKey => draw_mode || hold_active,
    }
}

/// Full decision gate for swallowing a `WM_LBUTTONDOWN` click into SmartCast drawing.
#[allow(clippy::too_many_arguments)]
pub fn should_intercept_draw_click(
    draw_mode: bool,
    trigger_mode: DrawTriggerMode,
    hold_key: HoldToDrawKey,
    shift_down: bool,
    alt_down: bool,
    ctrl_down: bool,
    live_writer_focused: bool,
    over_hud: bool,
    over_stage_interactive: bool,
    in_armed_monitor: bool,
) -> bool {
    if !in_armed_monitor || live_writer_focused || over_hud {
        return false;
    }
    let hold_active = evaluate_hold_draw_key(hold_key, shift_down, alt_down, ctrl_down);
    // Let the user still drag camera bubble / callout card when not explicitly holding the draw key.
    if over_stage_interactive && !hold_active {
        return false;
    }
    is_draw_intercept_armed(
        draw_mode,
        trigger_mode,
        hold_key,
        shift_down,
        alt_down,
        ctrl_down,
        live_writer_focused,
    )
}

/// Converts physical Win32 screen coordinates `(px, py)` into logical CSS pixels relative to the
/// armed monitor's `viewer-stage` origin.
pub fn physical_to_stage_css(
    px: i32,
    py: i32,
    monitor_origin: (i32, i32),
    scale_factor: f64,
) -> (f64, f64) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let x = ((px as i64 - monitor_origin.0 as i64) as f64) / scale;
    let y = ((py as i64 - monitor_origin.1 as i64) as f64) / scale;
    (x, y)
}

/// Reads current global modifier key states (`Shift`, `Alt`, `Ctrl`) via Win32 `GetAsyncKeyState`.
pub fn query_modifier_keys() -> (bool, bool, bool) {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
        };
        unsafe {
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let alt = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
            let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            (shift, alt, ctrl)
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        (false, false, false)
    }
}

/// Lock-free atomic state shared between `OverlayManager`, `AppState`, and the `WH_MOUSE_LL` hook.
pub struct DrawHookState {
    draw_mode: AtomicBool,
    trigger_mode: AtomicU8,
    hold_key: AtomicU8,
    live_writer_focused: AtomicBool,
    stroke_captured: AtomicBool,
}

impl Default for DrawHookState {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawHookState {
    pub fn new() -> Self {
        Self {
            draw_mode: AtomicBool::new(false),
            trigger_mode: AtomicU8::new(encode_trigger_mode(
                DrawTriggerMode::HoldKeyWhileDrawOn,
            )),
            hold_key: AtomicU8::new(encode_hold_key(HoldToDrawKey::Shift)),
            live_writer_focused: AtomicBool::new(false),
            stroke_captured: AtomicBool::new(false),
        }
    }

    pub fn set_draw_mode(&self, enabled: bool) {
        self.draw_mode.store(enabled, Ordering::Release);
    }

    pub fn is_draw_mode(&self) -> bool {
        self.draw_mode.load(Ordering::Acquire)
    }

    pub fn set_config(&self, trigger_mode: DrawTriggerMode, hold_key: HoldToDrawKey) {
        self.trigger_mode
            .store(encode_trigger_mode(trigger_mode), Ordering::Release);
        self.hold_key
            .store(encode_hold_key(hold_key), Ordering::Release);
    }

    pub fn trigger_mode(&self) -> DrawTriggerMode {
        decode_trigger_mode(self.trigger_mode.load(Ordering::Acquire))
    }

    pub fn hold_key(&self) -> HoldToDrawKey {
        decode_hold_key(self.hold_key.load(Ordering::Acquire))
    }

    pub fn set_live_writer_focused(&self, focused: bool) {
        self.live_writer_focused.store(focused, Ordering::Release);
    }

    pub fn is_live_writer_focused(&self) -> bool {
        self.live_writer_focused.load(Ordering::Acquire)
    }

    pub fn reset_session(&self) {
        self.draw_mode.store(false, Ordering::Release);
        self.live_writer_focused.store(false, Ordering::Release);
        self.stroke_captured.store(false, Ordering::Release);
    }

    /// Evaluates whether drawing is currently armed given live Win32 modifier key states.
    pub fn is_currently_armed_for_keys(&self, shift: bool, alt: bool, ctrl: bool) -> bool {
        is_draw_intercept_armed(
            self.draw_mode.load(Ordering::Acquire),
            self.trigger_mode(),
            self.hold_key(),
            shift,
            alt,
            ctrl,
            self.live_writer_focused.load(Ordering::Acquire),
        )
    }
}

struct ActiveHookContext {
    state: Arc<DrawHookState>,
    router: Arc<Mutex<HitTestRouter>>,
    monitor_rect: PhysicalRect,
    scale_factor: f64,
    event_tx: mpsc::Sender<DrawPointerEvent>,
}

static ACTIVE_HOOK: OnceLock<RwLock<Option<Arc<ActiveHookContext>>>> = OnceLock::new();

fn active_hook_slot() -> &'static RwLock<Option<Arc<ActiveHookContext>>> {
    ACTIVE_HOOK.get_or_init(|| RwLock::new(None))
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: windows::Win32::Foundation::WPARAM,
    l_param: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    };

    if n_code >= 0 {
        let msg = w_param.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_MOUSEMOVE || msg == WM_LBUTTONUP {
            if let Ok(guard) = active_hook_slot().try_read() {
                if let Some(ctx) = guard.as_ref() {
                    let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
                    let px = info.pt.x;
                    let py = info.pt.y;
                    let origin = (ctx.monitor_rect.x, ctx.monitor_rect.y);

                    match msg {
                        WM_LBUTTONDOWN => {
                            let in_monitor = ctx.monitor_rect.contains(px, py);
                            let (shift, alt, ctrl) = query_modifier_keys();
                            let (over_hud, over_stage_interactive) = ctx
                                .router
                                .try_lock()
                                .map(|r| {
                                    (
                                        r.is_over_hud(px, py, origin, ctx.scale_factor),
                                        r.is_over_stage_interactive(
                                            px,
                                            py,
                                            origin,
                                            ctx.scale_factor,
                                        ),
                                    )
                                })
                                .unwrap_or((false, false));

                            let intercept = should_intercept_draw_click(
                                ctx.state.is_draw_mode(),
                                ctx.state.trigger_mode(),
                                ctx.state.hold_key(),
                                shift,
                                alt,
                                ctrl,
                                ctx.state.is_live_writer_focused(),
                                over_hud,
                                over_stage_interactive,
                                in_monitor,
                            );

                            if intercept {
                                ctx.state.stroke_captured.store(true, Ordering::Release);
                                let (x, y) = physical_to_stage_css(px, py, origin, ctx.scale_factor);
                                let _ = ctx.event_tx.send(DrawPointerEvent {
                                    phase: DrawPointerPhase::Down,
                                    x,
                                    y,
                                });
                                return LRESULT(1);
                            }
                        }
                        WM_MOUSEMOVE => {
                            if ctx.state.stroke_captured.load(Ordering::Acquire) {
                                let (x, y) = physical_to_stage_css(px, py, origin, ctx.scale_factor);
                                let _ = ctx.event_tx.send(DrawPointerEvent {
                                    phase: DrawPointerPhase::Move,
                                    x,
                                    y,
                                });
                                // Let WM_MOUSEMOVE pass through so the OS cursor moves smoothly!
                            }
                        }
                        WM_LBUTTONUP => {
                            if ctx.state.stroke_captured.swap(false, Ordering::AcqRel) {
                                let (x, y) = physical_to_stage_css(px, py, origin, ctx.scale_factor);
                                let _ = ctx.event_tx.send(DrawPointerEvent {
                                    phase: DrawPointerPhase::Up,
                                    x,
                                    y,
                                });
                                return LRESULT(1);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}

/// Lifecycle manager for the `WH_MOUSE_LL` drawing intercept thread + non-blocking event emitter.
pub struct DrawHookManager {
    hook_thread_id: Option<u32>,
    hook_thread: Option<JoinHandle<()>>,
    emitter_thread: Option<JoinHandle<()>>,
}

impl DrawHookManager {
    pub fn start<F>(
        state: Arc<DrawHookState>,
        router: Arc<Mutex<HitTestRouter>>,
        monitor_rect: PhysicalRect,
        scale_factor: f64,
        on_pointer: F,
    ) -> Result<Self, String>
    where
        F: Fn(DrawPointerEvent) + Send + 'static,
    {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::System::Threading::GetCurrentThreadId;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetMessageW, PeekMessageW, SetWindowsHookExW, UnhookWindowsHookEx, MSG,
                PM_NOREMOVE, WH_MOUSE_LL,
            };

            let (event_tx, event_rx) = mpsc::channel::<DrawPointerEvent>();
            let emitter_thread = thread::Builder::new()
                .name("smartcast-draw-emitter".to_string())
                .spawn(move || {
                    while let Ok(ev) = event_rx.recv() {
                        on_pointer(ev);
                    }
                })
                .map_err(|e| format!("Failed to spawn draw pointer emitter thread: {e}"))?;

            let ctx = Arc::new(ActiveHookContext {
                state: Arc::clone(&state),
                router,
                monitor_rect,
                scale_factor,
                event_tx,
            });

            if let Ok(mut slot) = active_hook_slot().write() {
                *slot = Some(ctx);
            }

            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);

            let hook_thread = thread::Builder::new()
                .name("smartcast-mouse-hook".to_string())
                .spawn(move || {
                    let tid = unsafe { GetCurrentThreadId() };
                    let mut init_msg = MSG::default();
                    unsafe {
                        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
                    }

                    let hook = match unsafe {
                        SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0)
                    } {
                        Ok(h) => h,
                        Err(e) => {
                            if let Ok(mut slot) = active_hook_slot().write() {
                                *slot = None;
                            }
                            let _ = ready_tx.send(Err(format!(
                                "SetWindowsHookExW(WH_MOUSE_LL) failed: {e}"
                            )));
                            return;
                        }
                    };

                    let _ = ready_tx.send(Ok(tid));

                    let mut msg = MSG::default();
                    loop {
                        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                        if ret.0 <= 0 {
                            break;
                        }
                    }

                    unsafe {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                    if let Ok(mut slot) = active_hook_slot().write() {
                        *slot = None;
                    }
                })
                .map_err(|e| {
                    if let Ok(mut slot) = active_hook_slot().write() {
                        *slot = None;
                    }
                    format!("Failed to spawn mouse hook thread: {e}")
                })?;

            match ready_rx.recv() {
                Ok(Ok(tid)) => Ok(Self {
                    hook_thread_id: Some(tid),
                    hook_thread: Some(hook_thread),
                    emitter_thread: Some(emitter_thread),
                }),
                Ok(Err(err)) => {
                    let _ = hook_thread.join();
                    let _ = emitter_thread.join();
                    Err(err)
                }
                Err(_) => {
                    let _ = hook_thread.join();
                    let _ = emitter_thread.join();
                    Err("Mouse hook thread exited before readiness".to_string())
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (state, router, monitor_rect, scale_factor, on_pointer);
            Ok(Self {
                hook_thread_id: None,
                hook_thread: None,
                emitter_thread: None,
            })
        }
    }

    pub fn stop(&mut self) {
        if let Ok(mut slot) = active_hook_slot().write() {
            if let Some(ctx) = slot.take() {
                ctx.state.stroke_captured.store(false, Ordering::Release);
            }
        }

        #[cfg(target_os = "windows")]
        if let Some(tid) = self.hook_thread_id.take() {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }

        if let Some(handle) = self.hook_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.emitter_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DrawHookManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_hook_intercept_decision_matrix() {
        // 1. Default mode: HoldKeyWhileDrawOn + Shift
        // Draw ON + Shift held -> intercepts (0% leaked clicks!)
        assert!(should_intercept_draw_click(
            true,
            DrawTriggerMode::HoldKeyWhileDrawOn,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            false,
            false,
            false,
            true,
        ));
        // Draw ON + Shift NOT held -> lets user click/scroll/work on text normally
        assert!(!should_intercept_draw_click(
            true,
            DrawTriggerMode::HoldKeyWhileDrawOn,
            HoldToDrawKey::Shift,
            false,
            false,
            false,
            false,
            false,
            false,
            true,
        ));
        // Draw OFF + Shift held -> does NOT hijack normal Shift+Click when Draw is OFF
        assert!(!should_intercept_draw_click(
            false,
            DrawTriggerMode::HoldKeyWhileDrawOn,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            false,
            false,
            false,
            true,
        ));

        // 2. Ctrl pressed suppresses Shift-only hold-draw so Ctrl+Shift+* hotkeys never clash
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::Shift, true, false, true));
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::Alt, false, true, true));
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::AltShift, true, true, true));

        // 3. Alt and Alt+Shift key options
        assert!(evaluate_hold_draw_key(HoldToDrawKey::Alt, false, true, false));
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::Alt, true, true, false));
        assert!(evaluate_hold_draw_key(HoldToDrawKey::AltShift, true, true, false));
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::AltShift, true, false, false));
        assert!(!evaluate_hold_draw_key(HoldToDrawKey::Off, true, true, false));

        // 4. ToggleLockOrHoldKey mode: Draw ON intercepts without key; Draw OFF + Shift quick-draws
        assert!(should_intercept_draw_click(
            true,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            false,
            false,
            false,
            false,
            false,
            false,
            true,
        ));
        assert!(should_intercept_draw_click(
            false,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            false,
            false,
            false,
            true,
        ));

        // 5. Guardrail: HoldKeyWhileDrawOn + HoldKey::Off falls back to Draw toggle working cleanly
        assert!(should_intercept_draw_click(
            true,
            DrawTriggerMode::HoldKeyWhileDrawOn,
            HoldToDrawKey::Off,
            false,
            false,
            false,
            false,
            false,
            false,
            true,
        ));

        // 6. Exclusions: HUD clicks, Live Writer focus, off-monitor clicks, and stage bubbles (without key)
        assert!(!should_intercept_draw_click(
            true,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            false,
            true, // over HUD
            false,
            true,
        ));
        assert!(!should_intercept_draw_click(
            true,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            true, // live writer focused
            false,
            false,
            true,
        ));
        assert!(!should_intercept_draw_click(
            true,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            true,
            false,
            false,
            false,
            false,
            false,
            false, // outside armed monitor
        ));
        assert!(!should_intercept_draw_click(
            true,
            DrawTriggerMode::ToggleLockOrHoldKey,
            HoldToDrawKey::Shift,
            false, // not holding key -> allow dragging camera bubble
            false,
            false,
            false,
            false,
            true, // over stage interactive bubble/callout
            true,
        ));

        // 7. Physical -> stage CSS coordinate transform on negative 150% DPI monitor
        let (x, y) = physical_to_stage_css(-1620, 100, (-1920, -200), 1.5);
        assert!((x - 200.0).abs() < 1e-6);
        assert!((y - 200.0).abs() < 1e-6);
    }
}
