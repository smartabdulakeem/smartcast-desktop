use crate::win32::hit_test::PhysicalRect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub hmonitor: isize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowTargetInfo {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
    pub rect: PhysicalRect,
}

/// Enumerates all active display monitors with physical screen bounds (including negative coordinates
/// for monitors left/above primary) and per-monitor DPI scale factors.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    #[cfg(target_os = "windows")]
    {
        use core::mem::size_of;
        use windows::core::BOOL;
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::Win32::Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
        };
        use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

        const MONITORINFOF_PRIMARY_FLAG: u32 = 0x0000_0001;

        unsafe extern "system" fn monitor_enum_proc(
            hmonitor: HMONITOR,
            _hdc: HDC,
            _lprc: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let monitors = &mut *(lparam.0 as *mut Vec<MonitorInfo>);

            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;

            let ok = GetMonitorInfoW(hmonitor, (&mut info.monitorInfo) as *mut MONITORINFO);
            if !ok.as_bool() {
                return BOOL(1);
            }

            let rc = info.monitorInfo.rcMonitor;
            let phys = PhysicalRect::from_edges(rc.left, rc.top, rc.right, rc.bottom);
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY_FLAG) != 0;

            let device_len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let device_name = String::from_utf16_lossy(&info.szDevice[..device_len])
                .trim()
                .to_string();

            let id = if device_name.is_empty() {
                format!("monitor-{}", monitors.len() + 1)
            } else {
                device_name.clone()
            };

            let friendly_base = device_name
                .strip_prefix(r"\\.\DISPLAY")
                .map(|n| format!("Display {n}"))
                .unwrap_or_else(|| id.clone());
            let name = if is_primary {
                format!("{friendly_base} (Primary)")
            } else {
                friendly_base
            };

            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let scale_factor =
                match GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) {
                    Ok(()) if dpi_x > 0 => (dpi_x as f64) / 96.0,
                    _ => 1.0,
                };

            monitors.push(MonitorInfo {
                id,
                name,
                hmonitor: hmonitor.0 as isize,
                x: phys.x,
                y: phys.y,
                width: phys.width,
                height: phys.height,
                scale_factor,
                is_primary,
            });

            BOOL(1)
        }

        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let lparam = LPARAM((&mut monitors as *mut Vec<MonitorInfo>) as isize);
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(monitor_enum_proc), lparam);
        }

        monitors.sort_by(|a, b| {
            b.is_primary
                .cmp(&a.is_primary)
                .then_with(|| a.x.cmp(&b.x))
                .then_with(|| a.y.cmp(&b.y))
        });

        monitors
    }

    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Returns a window's visible physical bounds using `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`
/// with a `GetWindowRect` fallback. Returns `None` for invalid or zero-size windows.
pub fn get_window_live_rect(hwnd: isize) -> Option<PhysicalRect> {
    if hwnd == 0 {
        return None;
    }

    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use core::mem::size_of;
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

        let handle = HWND(hwnd as *mut c_void);
        let mut rect = RECT::default();

        let dwm_ok = unsafe {
            DwmGetWindowAttribute(
                handle,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut rect as *mut RECT) as *mut c_void,
                size_of::<RECT>() as u32,
            )
        }
        .is_ok();

        if !dwm_ok && unsafe { GetWindowRect(handle, &mut rect) }.is_err() {
            return None;
        }

        let phys = PhysicalRect::from_edges(rect.left, rect.top, rect.right, rect.bottom);
        if phys.width == 0 || phys.height == 0 {
            None
        } else {
            Some(phys)
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Returns `true` if the target HWND is currently minimized (`IsIconic`).
pub fn is_window_minimized(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsIconic;
        unsafe { IsIconic(HWND(hwnd as *mut c_void)).as_bool() }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Returns `true` if the target HWND still refers to an existing Windows window (`IsWindow`).
pub fn is_window_valid(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        unsafe { IsWindow(Some(HWND(hwnd as *mut c_void))).as_bool() }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Enumerates visible, non-cloaked, non-minimized, non-toolwindow top-level windows suitable
/// for window capture, skipping windows belonging to `exclude_pid` (SmartCast itself).
pub fn enumerate_capturable_windows(exclude_pid: u32) -> Vec<WindowTargetInfo> {
    #[cfg(target_os = "windows")]
    {
        use core::ffi::c_void;
        use core::mem::size_of;
        use std::path::Path;
        use windows::core::{BOOL, PWSTR};
        use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetShellWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
        };

        struct EnumCtx {
            exclude_pid: u32,
            shell_hwnd: HWND,
            results: Vec<WindowTargetInfo>,
        }

        fn query_process_name(pid: u32) -> String {
            let Ok(handle) =
                (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
            else {
                return format!("pid-{pid}");
            };

            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            let name = match unsafe {
                QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    PWSTR(buf.as_mut_ptr()),
                    &mut len,
                )
            } {
                Ok(()) if len > 0 => {
                    let full = String::from_utf16_lossy(&buf[..len as usize]);
                    Path::new(&full)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                        .unwrap_or(full)
                }
                _ => format!("pid-{pid}"),
            };
            unsafe {
                let _ = CloseHandle(handle);
            }
            name
        }

        unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut EnumCtx);

            if hwnd == ctx.shell_hwnd {
                return BOOL(1);
            }
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            if IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return BOOL(1);
            }

            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32) as *mut c_void,
                size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }

            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.exclude_pid {
                return BOOL(1);
            }

            let title_len = GetWindowTextLengthW(hwnd);
            if title_len <= 0 {
                return BOOL(1);
            }

            let mut title_buf = vec![0u16; (title_len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut title_buf);
            if copied <= 0 {
                return BOOL(1);
            }
            let title = String::from_utf16_lossy(&title_buf[..copied as usize])
                .trim()
                .to_string();
            if title.is_empty() {
                return BOOL(1);
            }

            let raw_hwnd = hwnd.0 as isize;
            let Some(rect) = get_window_live_rect(raw_hwnd) else {
                return BOOL(1);
            };

            let process_name = query_process_name(pid);
            ctx.results.push(WindowTargetInfo {
                hwnd: raw_hwnd,
                title,
                process_name,
                rect,
            });

            BOOL(1)
        }

        let shell_hwnd = unsafe { GetShellWindow() };
        let mut ctx = EnumCtx {
            exclude_pid,
            shell_hwnd,
            results: Vec::new(),
        };

        let lparam = LPARAM((&mut ctx as *mut EnumCtx) as isize);
        unsafe {
            let _ = EnumWindows(Some(enum_window_proc), lparam);
        }

        ctx.results.sort_by(|a, b| {
            a.title
                .to_ascii_lowercase()
                .cmp(&b.title.to_ascii_lowercase())
                .then_with(|| a.hwnd.cmp(&b.hwnd))
        });

        ctx.results
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = exclude_pid;
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_physical_rect_clamping_and_monitor_enumeration_smoke() {
        // Inverted or zero-size edges clamp cleanly to 0 width/height without underflow
        let clamped = PhysicalRect::from_edges(500, 300, 100, 200);
        assert_eq!(clamped.x, 500);
        assert_eq!(clamped.y, 300);
        assert_eq!(clamped.width, 0);
        assert_eq!(clamped.height, 0);

        // Negative monitor coordinates preserve exact origin & positive dimensions
        let neg = PhysicalRect::from_edges(-1920, -200, 0, 880);
        assert_eq!(neg.x, -1920);
        assert_eq!(neg.y, -200);
        assert_eq!(neg.width, 1920);
        assert_eq!(neg.height, 1080);

        // Live Windows host smoke check: at least 1 active monitor with valid geometry & DPI
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "expected at least one display monitor");
        for m in &monitors {
            assert!(m.width > 0, "monitor {} width must be positive", m.id);
            assert!(m.height > 0, "monitor {} height must be positive", m.id);
            assert!(
                m.scale_factor.is_finite() && m.scale_factor > 0.0,
                "monitor {} scale_factor must be positive",
                m.id
            );
        }
        assert!(
            monitors.iter().any(|m| m.is_primary),
            "at least one monitor should be marked primary"
        );

        // Window enumeration smoke check: never panics and excludes our own process ID
        let self_pid = std::process::id();
        let windows = enumerate_capturable_windows(self_pid);
        for w in &windows {
            assert!(!w.title.is_empty());
            assert!(w.rect.width > 0 && w.rect.height > 0);
        }

        // Null HWND returns None cleanly
        assert_eq!(get_window_live_rect(0), None);
    }
}
