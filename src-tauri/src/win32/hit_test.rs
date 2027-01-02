use serde::{Deserialize, Serialize};

/// Logical CSS rectangle relative to the overlay window's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Physical Win32 desktop coordinates in screen pixels (supports negative origins on secondary monitors).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PhysicalRect {
    /// Builds a `PhysicalRect` from Win32 `(left, top, right, bottom)` edges, clamping inverted edges to `0`.
    pub fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        let width = (right as i64 - left as i64).clamp(0, u32::MAX as i64) as u32;
        let height = (bottom as i64 - top as i64).clamp(0, u32::MAX as i64) as u32;
        Self {
            x: left,
            y: top,
            width,
            height,
        }
    }

    /// Converts a logical CSS rect inside an overlay positioned at `monitor_origin` with `scale_factor`
    /// into physical Win32 screen coordinates.
    pub fn from_logical(
        rect: ScreenRect,
        monitor_origin: (i32, i32),
        scale_factor: f64,
    ) -> Self {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };

        if !rect.x.is_finite()
            || !rect.y.is_finite()
            || !rect.width.is_finite()
            || !rect.height.is_finite()
        {
            return Self {
                x: monitor_origin.0,
                y: monitor_origin.1,
                width: 0,
                height: 0,
            };
        }

        let px_x = (monitor_origin.0 as i64)
            .saturating_add((rect.x * scale).round() as i64)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let px_y = (monitor_origin.1 as i64)
            .saturating_add((rect.y * scale).round() as i64)
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let px_w = (rect.width.max(0.0) * scale)
            .round()
            .clamp(0.0, u32::MAX as f64) as u32;
        let px_h = (rect.height.max(0.0) * scale)
            .round()
            .clamp(0.0, u32::MAX as f64) as u32;

        Self {
            x: px_x,
            y: px_y,
            width: px_w,
            height: px_h,
        }
    }

    /// Half-open hit test: `[x, x + width) x [y, y + height)`.
    pub fn contains(&self, px: i32, py: i32) -> bool {
        if self.width == 0 || self.height == 0 {
            return false;
        }
        let x0 = self.x as i64;
        let y0 = self.y as i64;
        let x1 = x0 + self.width as i64;
        let y1 = y0 + self.height as i64;
        let cx = px as i64;
        let cy = py as i64;
        cx >= x0 && cx < x1 && cy >= y0 && cy < y1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassthroughDecision {
    pub hud_transparent: bool,
    pub stage_transparent: bool,
    pub hud_activatable: bool,
}

/// Routes pointer and activation state across the 2-window overlay stack (`presenter-hud` above `viewer-stage`).
#[derive(Debug, Default)]
pub struct HitTestRouter {
    hud_rects: Vec<ScreenRect>,
    stage_interactive_rects: Vec<ScreenRect>,
    draw_mode: bool,
    live_writer_focused: bool,
}

impl HitTestRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update_hud_rects(&mut self, rects: Vec<ScreenRect>) {
        self.hud_rects = rects;
    }

    pub fn update_stage_interactive_rects(&mut self, rects: Vec<ScreenRect>) {
        self.stage_interactive_rects = rects;
    }

    pub fn set_draw_mode(&mut self, enabled: bool) {
        self.draw_mode = enabled;
    }

    pub fn set_live_writer_focused(&mut self, focused: bool) {
        self.live_writer_focused = focused;
    }

    pub fn reset(&mut self) {
        self.hud_rects.clear();
        self.stage_interactive_rects.clear();
        self.draw_mode = false;
        self.live_writer_focused = false;
    }

    pub fn is_over_hud(
        &self,
        cursor_x: i32,
        cursor_y: i32,
        monitor_origin: (i32, i32),
        scale_factor: f64,
    ) -> bool {
        self.hud_rects.iter().any(|rect| {
            PhysicalRect::from_logical(*rect, monitor_origin, scale_factor)
                .contains(cursor_x, cursor_y)
        })
    }

    pub fn is_over_stage_interactive(
        &self,
        cursor_x: i32,
        cursor_y: i32,
        monitor_origin: (i32, i32),
        scale_factor: f64,
    ) -> bool {
        self.stage_interactive_rects.iter().any(|rect| {
            PhysicalRect::from_logical(*rect, monitor_origin, scale_factor)
                .contains(cursor_x, cursor_y)
        })
    }

    /// Computes exact click-through and activation flags for both overlay windows given the physical Win32 cursor.
    ///
    /// Note: Screen drawing is intercepted at the OS level by `win32::draw_hook` (`WH_MOUSE_LL`)
    /// so `viewer-stage` stays click-through except when hovering draggable stage elements
    /// (camera bubble or callout card), avoiding transparent WebView2 alpha hit-test leakage.
    pub fn resolve_window_passthrough(
        &self,
        cursor_x: i32,
        cursor_y: i32,
        monitor_origin: (i32, i32),
        scale_factor: f64,
    ) -> PassthroughDecision {
        let over_hud = self.is_over_hud(cursor_x, cursor_y, monitor_origin, scale_factor);

        if over_hud {
            return PassthroughDecision {
                hud_transparent: false,
                stage_transparent: true,
                hud_activatable: self.live_writer_focused,
            };
        }

        let over_stage_interactive =
            self.is_over_stage_interactive(cursor_x, cursor_y, monitor_origin, scale_factor);

        PassthroughDecision {
            hud_transparent: true,
            stage_transparent: !over_stage_interactive,
            hud_activatable: self.live_writer_focused,
        }
    }
}

/// Determines whether the 60 Hz hit-test loop must push styles to the overlay HWNDs.
///
/// Returns `true` when the resolved decision changed OR `force_resync` was signaled
/// (e.g., after `set_live_writer_focus` mutated the HUD HWND directly out-of-band).
pub fn should_apply_overlay_decision(
    last_decision: &mut Option<PassthroughDecision>,
    next: PassthroughDecision,
    force_resync: bool,
) -> bool {
    if force_resync || *last_decision != Some(next) {
        *last_decision = Some(next);
        true
    } else {
        false
    }
}

/// Computes the target Win32 `GWL_EXSTYLE` bitmask for an overlay window.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn compute_overlay_ex_style(
    current: isize,
    transparent: bool,
    activatable: bool,
) -> isize {
    const WS_EX_TOPMOST_BIT: isize = 0x0000_0008;
    const WS_EX_TRANSPARENT_BIT: isize = 0x0000_0020;
    const WS_EX_TOOLWINDOW_BIT: isize = 0x0000_0080;
    const WS_EX_LAYERED_BIT: isize = 0x0008_0000;
    const WS_EX_NOACTIVATE_BIT: isize = 0x0800_0000;

    let mut desired = current | WS_EX_LAYERED_BIT | WS_EX_TOOLWINDOW_BIT | WS_EX_TOPMOST_BIT;
    if transparent {
        desired |= WS_EX_TRANSPARENT_BIT;
    } else {
        desired &= !WS_EX_TRANSPARENT_BIT;
    }
    if activatable {
        desired &= !WS_EX_NOACTIVATE_BIT;
    } else {
        desired |= WS_EX_NOACTIVATE_BIT;
    }
    desired
}

/// Reads the current physical Win32 cursor position (`GetCursorPos`).
pub fn get_cursor_pos() -> Option<(i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) }.ok()?;
        Some((pt.x, pt.y))
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Manages `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` plus conditional `WS_EX_TRANSPARENT`
/// and `WS_EX_NOACTIVATE`. Only writes `SetWindowLongPtrW` when the bitmask actually changes.
///
/// Returns `Ok(true)` if the style was updated, `Ok(false)` if already up to date.
pub fn apply_overlay_styles(
    hwnd: isize,
    transparent: bool,
    activatable: bool,
) -> Result<bool, String> {
    if hwnd == 0 {
        return Err("Invalid window handle (HWND == 0)".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
            SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOZORDER,
        };

        let handle = HWND(hwnd as *mut c_void);
        let current = unsafe { GetWindowLongPtrW(handle, GWL_EXSTYLE) };
        let desired = compute_overlay_ex_style(current, transparent, activatable);

        if desired == current {
            return Ok(false);
        }

        const WS_EX_TOPMOST_BIT: isize = 0x0000_0008;
        let needs_topmost = (current & WS_EX_TOPMOST_BIT) == 0;
        let mut swp_flags =
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS;
        if !needs_topmost {
            swp_flags |= SWP_NOZORDER;
        }

        unsafe {
            SetWindowLongPtrW(handle, GWL_EXSTYLE, desired);
            let _ = SetWindowPos(handle, Some(HWND_TOPMOST), 0, 0, 0, 0, swp_flags);
        }
        Ok(true)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (transparent, activatable);
        Ok(false)
    }
}

/// Moves and resizes a window to exact physical Win32 pixel coordinates without activating it.
///
/// Performs a two-step `SetWindowPos` so moving across mixed-DPI monitors first lets Windows/tao
/// process `WM_DPICHANGED` while hidden, and then locks the exact target physical pixel bounds
/// before optionally revealing the window.
pub fn set_window_physical_bounds(
    hwnd: isize,
    rect: PhysicalRect,
    topmost: bool,
    show: bool,
) -> Result<(), String> {
    if hwnd == 0 {
        return Err("Invalid window handle (HWND == 0)".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        };

        let handle = HWND(hwnd as *mut c_void);
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };

        // Step 1: move hidden window to target monitor so WM_DPICHANGED settles on the target DPI.
        unsafe {
            SetWindowPos(
                handle,
                Some(insert_after),
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                SWP_NOACTIVATE,
            )
        }
        .map_err(|err| format!("SetWindowPos (step 1) failed: {err}"))?;

        // Step 2: re-apply exact physical bounds after WM_DPICHANGED and reveal if requested.
        let mut final_flags = SWP_NOACTIVATE;
        if show {
            final_flags |= SWP_SHOWWINDOW;
        }
        unsafe {
            SetWindowPos(
                handle,
                Some(insert_after),
                rect.x,
                rect.y,
                rect.width as i32,
                rect.height as i32,
                final_flags,
            )
        }
        .map_err(|err| format!("SetWindowPos (step 2) failed: {err}"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (rect, topmost, show);
        Ok(())
    }
}

/// Enforces z-order so `presenter-hud` always sits strictly above `viewer-stage` in the topmost band.
pub fn enforce_overlay_z_order(stage_hwnd: isize, hud_hwnd: isize) -> Result<(), String> {
    if stage_hwnd == 0 || hud_hwnd == 0 {
        return Err("Both stage and HUD HWNDs must be non-zero".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };

        let stage = HWND(stage_hwnd as *mut c_void);
        let hud = HWND(hud_hwnd as *mut c_void);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;

        unsafe {
            SetWindowPos(stage, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)
                .map_err(|err| format!("SetWindowPos(stage) failed: {err}"))?;
            SetWindowPos(hud, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)
                .map_err(|err| format!("SetWindowPos(hud) failed: {err}"))?;
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hit_test_router_negative_monitor_and_150_dpi() {
        let mut router = HitTestRouter::new();
        let origin = (-1920, -200);
        let scale = 1.5;

        // Edge Pill CSS rect (10, 100, 48, 220) -> physical (-1905, -50, 72, 330) -> x in [-1905, -1833), y in [-50, 280)
        router.update_hud_rects(vec![ScreenRect {
            x: 10.0,
            y: 100.0,
            width: 48.0,
            height: 220.0,
        }]);
        // Camera bubble stage rect (400, 300, 160, 160) -> physical (-1320, 250, 240, 240)
        router.update_stage_interactive_rects(vec![ScreenRect {
            x: 400.0,
            y: 300.0,
            width: 160.0,
            height: 160.0,
        }]);

        // 1. Cursor inside scaled Edge Pill rect -> HUD catches clicks, stage passes through
        let over_pill = router.resolve_window_passthrough(-1880, 50, origin, scale);
        assert_eq!(
            over_pill,
            PassthroughDecision {
                hud_transparent: false,
                stage_transparent: true,
                hud_activatable: false,
            }
        );

        // 2. Cursor outside all rects with draw_mode = false -> both windows pass through
        let outside_idle = router.resolve_window_passthrough(-1500, 0, origin, scale);
        assert_eq!(
            outside_idle,
            PassthroughDecision {
                hud_transparent: true,
                stage_transparent: true,
                hud_activatable: false,
            }
        );

        // 3. Cursor outside HUD with draw_mode = true -> stage stays click-through because
        //    OS-level WH_MOUSE_LL (`draw_hook`) owns stroke capture without alpha leakage
        router.set_draw_mode(true);
        let outside_drawing = router.resolve_window_passthrough(-1500, 0, origin, scale);
        assert_eq!(
            outside_drawing,
            PassthroughDecision {
                hud_transparent: true,
                stage_transparent: true,
                hud_activatable: false,
            }
        );
        assert!(!router.is_over_hud(-1500, 0, origin, scale));
        assert!(router.is_over_hud(-1880, 50, origin, scale));
        assert!(router.is_over_stage_interactive(-1200, 350, origin, scale));

        // 4. Cursor over stage camera rect with draw_mode = false -> HUD passes through, stage catches drag
        router.set_draw_mode(false);
        let over_camera = router.resolve_window_passthrough(-1200, 350, origin, scale);
        assert_eq!(
            over_camera,
            PassthroughDecision {
                hud_transparent: true,
                stage_transparent: false,
                hud_activatable: false,
            }
        );
    }

    #[test]
    fn test_live_writer_focus_lock() {
        let mut router = HitTestRouter::new();
        router.update_hud_rects(vec![ScreenRect {
            x: 200.0,
            y: 400.0,
            width: 520.0,
            height: 180.0,
        }]);
        router.set_live_writer_focused(true);

        let over_writer = router.resolve_window_passthrough(300, 460, (0, 0), 1.0);
        assert!(over_writer.hud_activatable);
        assert!(!over_writer.hud_transparent);
        assert!(over_writer.stage_transparent);

        // Unfocusing returns HUD to non-activatable
        router.set_live_writer_focused(false);
        let after_blur = router.resolve_window_passthrough(300, 460, (0, 0), 1.0);
        assert!(!after_blur.hud_activatable);
        assert!(!after_blur.hud_transparent);
    }

    #[test]
    fn test_overlay_ex_style_bitmask_transitions() {
        let passthrough = compute_overlay_ex_style(0, true, false);
        assert_ne!(passthrough & 0x0008_0000, 0, "WS_EX_LAYERED must be set");
        assert_ne!(passthrough & 0x0000_0080, 0, "WS_EX_TOOLWINDOW must be set");
        assert_ne!(passthrough & 0x0000_0008, 0, "WS_EX_TOPMOST must be set");
        assert_ne!(
            passthrough & 0x0000_0020,
            0,
            "WS_EX_TRANSPARENT must be set"
        );
        assert_ne!(
            passthrough & 0x0800_0000,
            0,
            "WS_EX_NOACTIVATE must be set"
        );

        let writer_active = compute_overlay_ex_style(passthrough, false, true);
        assert_eq!(
            writer_active & 0x0000_0020,
            0,
            "WS_EX_TRANSPARENT must clear when interactive"
        );
        assert_eq!(
            writer_active & 0x0800_0000,
            0,
            "WS_EX_NOACTIVATE must clear when activatable"
        );
    }

    #[test]
    fn test_live_writer_rapid_toggle_resync_prevents_clickthrough_freeze() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let mut router = HitTestRouter::new();
        router.update_hud_rects(vec![ScreenRect {
            x: 100.0,
            y: 100.0,
            width: 300.0,
            height: 120.0,
        }]);

        let resync = AtomicBool::new(false);
        let mut last_decision: Option<PassthroughDecision> = None;

        // Cursor is outside HUD rects: initial tick applies passthrough styles
        let idle = router.resolve_window_passthrough(20, 20, (0, 0), 1.0);
        assert!(idle.hud_transparent && !idle.hud_activatable);
        assert!(should_apply_overlay_decision(
            &mut last_decision,
            idle,
            resync.swap(false, Ordering::AcqRel),
        ));

        // Next idle tick with no state change skips redundant Win32 calls
        assert!(!should_apply_overlay_decision(
            &mut last_decision,
            idle,
            resync.swap(false, Ordering::AcqRel),
        ));

        // Simulate rapid set_live_writer_focus(true) -> out-of-band HWND mutation ->
        // set_live_writer_focus(false) before the next 16ms hit-test tick fires.
        router.set_live_writer_focused(true);
        resync.store(true, Ordering::Release);
        router.set_live_writer_focused(false);
        resync.store(true, Ordering::Release);

        // Resolved decision matches cached `last_decision`, yet `resync` MUST force style re-apply
        // so the out-of-band non-transparent HUD HWND cannot remain frozen blocking clicks!
        let after_rapid_toggle = router.resolve_window_passthrough(20, 20, (0, 0), 1.0);
        assert_eq!(Some(after_rapid_toggle), last_decision);
        assert!(
            should_apply_overlay_decision(
                &mut last_decision,
                after_rapid_toggle,
                resync.swap(false, Ordering::AcqRel),
            ),
            "resync flag must force re-applying styles even when resolved decision equals last_decision"
        );

        // Once resync is consumed, steady-state ticks return to skipping redundant writes
        assert!(!should_apply_overlay_decision(
            &mut last_decision,
            after_rapid_toggle,
            resync.swap(false, Ordering::AcqRel),
        ));
    }
}
