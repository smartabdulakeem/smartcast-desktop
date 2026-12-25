use serde::{Deserialize, Serialize};

/// Win32 `WDA_EXCLUDEFROMCAPTURE` flag (`0x00000011`), supported on Windows 10 2004 (Build 19041) and later.
///
/// SmartCast strictly enforces the Zero Black-Box Policy: we ONLY ever pass `WDA_EXCLUDEFROMCAPTURE`
/// (`0x11`) and NEVER fall back to `WDA_MONITOR` (`0x1`), which renders a solid black rectangle in recordings.
pub const WDA_EXCLUDEFROMCAPTURE_FLAG: u32 = 0x00000011;

/// Minimum Windows OS build number supporting `WDA_EXCLUDEFROMCAPTURE` (Windows 10 version 2004).
pub const MIN_EXCLUDE_FROM_CAPTURE_BUILD: u32 = 19041;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AffinityStatus {
    ExcludedFromCapture,
    #[serde(rename_all = "camelCase")]
    FallbackAutoHide { reason: String },
}

/// Returns true iff the Windows OS build supports true capture exclusion (`WDA_EXCLUDEFROMCAPTURE`).
pub fn is_build_eligible_for_exclude(build_number: u32) -> bool {
    build_number >= MIN_EXCLUDE_FROM_CAPTURE_BUILD
}

/// Reads the true Windows OS build number from the Registry (`HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber`).
///
/// Reading the registry directly avoids `GetVersionExW` compatibility-shim lies.
pub fn detect_windows_build_number() -> u32 {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let Ok(key) = hklm.open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
            return 0;
        };

        for value_name in ["CurrentBuildNumber", "CurrentBuild"] {
            if let Ok(raw) = key.get_value::<String, _>(value_name) {
                if let Ok(parsed) = raw.trim().parse::<u32>() {
                    if parsed > 0 {
                        return parsed;
                    }
                }
            }
            if let Ok(parsed) = key.get_value::<u32, _>(value_name) {
                if parsed > 0 {
                    return parsed;
                }
            }
        }
        0
    }

    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// Pure, testable core implementing the Zero Black-Box Policy:
/// - Rejects Windows builds `< 19041` without touching `SetWindowDisplayAffinity`.
/// - Rejects null `HWND` (`0`).
/// - Calls `set_affinity_fn` exclusively with `WDA_EXCLUDEFROMCAPTURE_FLAG` (`0x11`).
/// - On failure, returns `AffinityStatus::FallbackAutoHide` and NEVER falls back to `WDA_MONITOR` (`0x1`).
pub fn apply_exclude_from_capture_with_build<F>(
    hwnd: isize,
    build_number: u32,
    set_affinity_fn: F,
) -> AffinityStatus
where
    F: FnOnce(isize, u32) -> Result<(), String>,
{
    if !is_build_eligible_for_exclude(build_number) {
        return AffinityStatus::FallbackAutoHide {
            reason: format!(
                "Windows build {build_number} is below {MIN_EXCLUDE_FROM_CAPTURE_BUILD}; using auto-hide instead of WDA_MONITOR to guarantee zero black boxes"
            ),
        };
    }

    if hwnd == 0 {
        return AffinityStatus::FallbackAutoHide {
            reason: "Cannot apply capture exclusion to a null window handle (HWND == 0)".to_string(),
        };
    }

    match set_affinity_fn(hwnd, WDA_EXCLUDEFROMCAPTURE_FLAG) {
        Ok(()) => AffinityStatus::ExcludedFromCapture,
        Err(err) => AffinityStatus::FallbackAutoHide {
            reason: format!(
                "SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) failed ({err}); falling back to auto-hide"
            ),
        },
    }
}

#[cfg(target_os = "windows")]
fn win32_set_window_display_affinity(hwnd: isize, affinity_flag: u32) -> Result<(), String> {
    use core::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WINDOW_DISPLAY_AFFINITY,
    };

    // Guardrail: never permit WDA_MONITOR (0x1) to be passed through this wrapper.
    if affinity_flag != WDA_EXCLUDEFROMCAPTURE_FLAG {
        return Err(format!(
            "Refusing disallowed display affinity flag 0x{affinity_flag:08x}"
        ));
    }

    let handle = HWND(hwnd as *mut c_void);
    unsafe { SetWindowDisplayAffinity(handle, WINDOW_DISPLAY_AFFINITY(affinity_flag)) }
        .map_err(|err| err.to_string())
}

#[cfg(not(target_os = "windows"))]
fn win32_set_window_display_affinity(_hwnd: isize, _affinity_flag: u32) -> Result<(), String> {
    Err("SetWindowDisplayAffinity is only available on Windows".to_string())
}

/// Applies `WDA_EXCLUDEFROMCAPTURE` (`0x11`) to the presenter HUD `HWND` on Windows 10 2004+ / Windows 11.
/// Returns `AffinityStatus::FallbackAutoHide` whenever unsupported or rejected by DWM.
pub fn apply_exclude_from_capture(hwnd: isize) -> AffinityStatus {
    apply_exclude_from_capture_with_build(
        hwnd,
        detect_windows_build_number(),
        win32_set_window_display_affinity,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn test_build_eligibility_for_exclude_from_capture() {
        // Eligible builds: Windows 10 2004 (19041) and Windows 11 (22621, 26100)
        assert!(is_build_eligible_for_exclude(19041));
        assert!(is_build_eligible_for_exclude(22621));
        assert!(is_build_eligible_for_exclude(26100));

        // Ineligible builds must return false
        assert!(!is_build_eligible_for_exclude(18363));
        assert!(!is_build_eligible_for_exclude(17763));
        assert!(!is_build_eligible_for_exclude(0));

        // Zero Black-Box Policy: build < 19041 MUST fall back to auto-hide and NEVER call WDA_MONITOR (0x1)
        let called = Cell::new(false);
        let status_old = apply_exclude_from_capture_with_build(0x1234, 18363, |_hwnd, _flag| {
            called.set(true);
            Ok(())
        });
        assert!(
            !called.get(),
            "must never invoke SetWindowDisplayAffinity below build 19041"
        );
        assert!(matches!(
            status_old,
            AffinityStatus::FallbackAutoHide { .. }
        ));

        // Eligible build MUST pass exact WDA_EXCLUDEFROMCAPTURE_FLAG (0x11), never WDA_MONITOR (0x1)
        let captured_flag = Cell::new(0u32);
        let status_ok = apply_exclude_from_capture_with_build(0x1234, 22621, |_hwnd, flag| {
            captured_flag.set(flag);
            Ok(())
        });
        assert_eq!(captured_flag.get(), WDA_EXCLUDEFROMCAPTURE_FLAG);
        assert_eq!(status_ok, AffinityStatus::ExcludedFromCapture);

        // When SetWindowDisplayAffinity returns error on an eligible build, fall back to auto-hide (never WDA_MONITOR)
        let call_count = Cell::new(0u32);
        let status_err = apply_exclude_from_capture_with_build(0x1234, 26100, |_hwnd, flag| {
            call_count.set(call_count.get() + 1);
            assert_eq!(flag, WDA_EXCLUDEFROMCAPTURE_FLAG);
            Err("Access denied".to_string())
        });
        assert_eq!(call_count.get(), 1, "must not retry with WDA_MONITOR");
        assert!(matches!(
            status_err,
            AffinityStatus::FallbackAutoHide { .. }
        ));

        // Null HWND falls back safely without calling Win32
        let null_called = Cell::new(false);
        let status_null = apply_exclude_from_capture_with_build(0, 26100, |_hwnd, _flag| {
            null_called.set(true);
            Ok(())
        });
        assert!(!null_called.get());
        assert!(matches!(
            status_null,
            AffinityStatus::FallbackAutoHide { .. }
        ));

        // Current Windows host detection must return a plausible Windows build number
        let host_build = detect_windows_build_number();
        #[cfg(target_os = "windows")]
        assert!(
            host_build >= 10240,
            "expected real Windows build number, got {host_build}"
        );
    }
}
