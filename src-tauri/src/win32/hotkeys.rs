use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

pub const MOD_ALT_FLAG: u32 = 0x0001;
pub const MOD_CONTROL_FLAG: u32 = 0x0002;
pub const MOD_SHIFT_FLAG: u32 = 0x0004;
pub const MOD_WIN_FLAG: u32 = 0x0008;
pub const MOD_NOREPEAT_FLAG: u32 = 0x4000;

/// Internal shortcut ID reserved for reopening/focusing the Dashboard (`Ctrl+Shift+M`).
pub const OPEN_DASHBOARD_HOTKEY_ID: i32 = 9001;
pub const OPEN_DASHBOARD_CHORD: &str = "Ctrl+Shift+M";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    ToggleRecord,
    TogglePause,
    ToggleDraw,
    OpenLiveWriter,
    ToggleCamera,
    ToggleCameraHalfScreen,
    ClearAnnotations,
    NextDeckCard,
    PrevDeckCard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyBinding {
    pub action: HotkeyAction,
    pub modifiers: u32,
    pub vk: u32,
    pub label: String,
}

/// Returns the 9 default SmartCast presenter global hotkey bindings.
pub fn default_hotkey_bindings() -> Vec<HotkeyBinding> {
    let specs: [(HotkeyAction, &str); 9] = [
        (HotkeyAction::ToggleRecord, "Ctrl+Shift+R"),
        (HotkeyAction::TogglePause, "Ctrl+Shift+P"),
        (HotkeyAction::ToggleDraw, "Ctrl+Shift+D"),
        (HotkeyAction::OpenLiveWriter, "Ctrl+Shift+T"),
        (HotkeyAction::ToggleCamera, "Ctrl+Shift+C"),
        (HotkeyAction::ToggleCameraHalfScreen, "Ctrl+Shift+H"),
        (HotkeyAction::ClearAnnotations, "Ctrl+Shift+X"),
        (HotkeyAction::NextDeckCard, "Ctrl+Shift+Right"),
        (HotkeyAction::PrevDeckCard, "Ctrl+Shift+Left"),
    ];

    specs
        .into_iter()
        .map(|(action, label)| {
            let (modifiers, vk) =
                parse_hotkey_chord(label).expect("built-in default hotkey chord must be valid");
            HotkeyBinding {
                action,
                modifiers,
                vk,
                label: label.to_string(),
            }
        })
        .collect()
}

/// Parses a human-readable hotkey chord (e.g. `"Ctrl+Shift+R"`, `"Alt+Shift+F9"`, `"Ctrl+Shift+Right"`)
/// into Win32 `(modifiers, vk)` flags.
pub fn parse_hotkey_chord(chord: &str) -> Result<(u32, u32), String> {
    let trimmed = chord.trim();
    if trimmed.is_empty() {
        return Err("Hotkey chord cannot be empty".to_string());
    }

    let mut modifiers = 0u32;
    let mut primary_vk: Option<u32> = None;

    for raw_part in trimmed.split('+') {
        let token = raw_part.trim();
        if token.is_empty() {
            return Err(format!("Hotkey chord '{chord}' contains an empty token"));
        }

        let upper = token.to_ascii_uppercase();
        match upper.as_str() {
            "CTRL" | "CONTROL" => {
                if (modifiers & MOD_CONTROL_FLAG) != 0 {
                    return Err(format!("Duplicate Ctrl modifier in '{chord}'"));
                }
                modifiers |= MOD_CONTROL_FLAG;
            }
            "SHIFT" => {
                if (modifiers & MOD_SHIFT_FLAG) != 0 {
                    return Err(format!("Duplicate Shift modifier in '{chord}'"));
                }
                modifiers |= MOD_SHIFT_FLAG;
            }
            "ALT" => {
                if (modifiers & MOD_ALT_FLAG) != 0 {
                    return Err(format!("Duplicate Alt modifier in '{chord}'"));
                }
                modifiers |= MOD_ALT_FLAG;
            }
            "WIN" | "SUPER" | "META" => {
                if (modifiers & MOD_WIN_FLAG) != 0 {
                    return Err(format!("Duplicate Win modifier in '{chord}'"));
                }
                modifiers |= MOD_WIN_FLAG;
            }
            _ => {
                if primary_vk.is_some() {
                    return Err(format!(
                        "Hotkey chord '{chord}' specifies more than one primary key"
                    ));
                }
                let vk = parse_virtual_key(&upper)
                    .ok_or_else(|| format!("Unrecognized key '{token}' in hotkey '{chord}'"))?;
                primary_vk = Some(vk);
            }
        }
    }

    let vk = primary_vk
        .ok_or_else(|| format!("Hotkey chord '{chord}' is missing a primary key"))?;

    let is_function_key = (0x70..=0x87).contains(&vk);
    if modifiers == 0 && !is_function_key {
        return Err(format!(
            "Global hotkey '{chord}' must include at least one modifier (Ctrl, Shift, Alt, or Win)"
        ));
    }

    Ok((modifiers, vk))
}

fn parse_virtual_key(upper: &str) -> Option<u32> {
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u32);
        }
    }

    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x70 + (n - 1));
            }
        }
    }

    match upper {
        "LEFT" | "ARROWLEFT" => Some(0x25),
        "UP" | "ARROWUP" => Some(0x26),
        "RIGHT" | "ARROWRIGHT" => Some(0x27),
        "DOWN" | "ARROWDOWN" => Some(0x28),
        "SPACE" => Some(0x20),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "TAB" => Some(0x09),
        "BACKSPACE" => Some(0x08),
        "DELETE" | "DEL" => Some(0x2E),
        "INSERT" | "INS" => Some(0x2D),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        _ => None,
    }
}

/// Manages a background Win32 message-loop thread that registers global hotkeys via `RegisterHotKey`
/// and cleanly unregisters all hotkeys when stopped or dropped.
pub struct HotkeyManager {
    thread_id: Option<u32>,
    join_handle: Option<JoinHandle<()>>,
    registered_count: usize,
}

impl HotkeyManager {
    /// Starts the global hotkey listener for `bindings`, invoking `on_hotkey` when a presenter hotkey
    /// fires and optional `on_dashboard_shortcut` when `Ctrl+Shift+M` fires.
    pub fn start<F, D>(
        bindings: Vec<HotkeyBinding>,
        on_hotkey: F,
        on_dashboard_shortcut: Option<D>,
    ) -> Result<Self, String>
    where
        F: Fn(HotkeyAction) + Send + 'static,
        D: Fn() + Send + 'static,
    {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::System::Threading::GetCurrentThreadId;
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
            };
            use windows::Win32::UI::WindowsAndMessaging::{
                GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_HOTKEY,
            };

            let (ready_tx, ready_rx) = mpsc::sync_channel::<(u32, usize)>(1);

            let join_handle = thread::Builder::new()
                .name("smartcast-hotkeys".to_string())
                .spawn(move || {
                    let tid = unsafe { GetCurrentThreadId() };

                    // Force Windows to create the thread's message queue before signaling readiness
                    // so `PostThreadMessageW(WM_QUIT)` can never race startup.
                    let mut init_msg = MSG::default();
                    unsafe {
                        let _ = PeekMessageW(&mut init_msg, None, 0, 0, PM_NOREMOVE);
                    }

                    let mut id_to_action: HashMap<i32, HotkeyAction> = HashMap::new();
                    let mut registered_ids: Vec<i32> = Vec::new();

                    for (idx, binding) in bindings.iter().enumerate() {
                        let id = (idx as i32) + 1;
                        let mods = HOT_KEY_MODIFIERS(binding.modifiers | MOD_NOREPEAT_FLAG);
                        if unsafe { RegisterHotKey(None, id, mods, binding.vk) }.is_ok() {
                            id_to_action.insert(id, binding.action);
                            registered_ids.push(id);
                        }
                    }

                    let mut dashboard_registered = false;
                    if on_dashboard_shortcut.is_some() {
                        if let Ok((mods, vk)) = parse_hotkey_chord(OPEN_DASHBOARD_CHORD) {
                            if unsafe {
                                RegisterHotKey(
                                    None,
                                    OPEN_DASHBOARD_HOTKEY_ID,
                                    HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT_FLAG),
                                    vk,
                                )
                            }
                            .is_ok()
                            {
                                dashboard_registered = true;
                                registered_ids.push(OPEN_DASHBOARD_HOTKEY_ID);
                            }
                        }
                    }

                    let _ = ready_tx.send((tid, registered_ids.len()));

                    let mut msg = MSG::default();
                    loop {
                        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                        if ret.0 <= 0 {
                            break;
                        }
                        if msg.message == WM_HOTKEY {
                            let id = msg.wParam.0 as i32;
                            if dashboard_registered && id == OPEN_DASHBOARD_HOTKEY_ID {
                                if let Some(ref cb) = on_dashboard_shortcut {
                                    cb();
                                }
                            } else if let Some(&action) = id_to_action.get(&id) {
                                on_hotkey(action);
                            }
                        }
                    }

                    for id in registered_ids {
                        unsafe {
                            let _ = UnregisterHotKey(None, id);
                        }
                    }
                })
                .map_err(|err| format!("Failed to spawn hotkey thread: {err}"))?;

            let (thread_id, registered_count) = ready_rx
                .recv()
                .map_err(|_| "Hotkey thread terminated before signaling readiness".to_string())?;

            Ok(Self {
                thread_id: Some(thread_id),
                join_handle: Some(join_handle),
                registered_count,
            })
        }

        #[cfg(not(target_os = "windows"))]
        {
            let _ = (bindings, on_hotkey, on_dashboard_shortcut, mpsc::channel::<()>(), HashMap::<i32, HotkeyAction>::new(), thread::current());
            Ok(Self {
                thread_id: None,
                join_handle: None,
                registered_count: 0,
            })
        }
    }

    pub fn registered_count(&self) -> usize {
        self.registered_count
    }

    pub fn stop(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(tid) = self.thread_id.take() {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};

            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }

        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_default_hotkeys_unique_and_parseable() {
        let bindings = default_hotkey_bindings();
        assert_eq!(
            bindings.len(),
            9,
            "expected exactly 9 default hotkey bindings"
        );

        let mut combos = HashSet::new();
        let mut actions = HashSet::new();
        for b in &bindings {
            assert!(
                combos.insert((b.modifiers, b.vk)),
                "duplicate hotkey combo for {:?}",
                b.action
            );
            assert!(actions.insert(b.action), "duplicate action {:?}", b.action);

            let parsed = parse_hotkey_chord(&b.label)
                .unwrap_or_else(|e| panic!("failed to parse {}: {e}", b.label));
            assert_eq!(
                parsed,
                (b.modifiers, b.vk),
                "label {} should round-trip to binding",
                b.label
            );
        }

        // Valid custom chords
        assert!(parse_hotkey_chord("Alt+Shift+F9").is_ok());
        assert!(parse_hotkey_chord("ctrl + shift + right").is_ok());
        assert!(parse_hotkey_chord("F12").is_ok());
        assert!(parse_hotkey_chord(OPEN_DASHBOARD_CHORD).is_ok());

        // Invalid chords must be rejected
        assert!(parse_hotkey_chord("").is_err());
        assert!(parse_hotkey_chord("Ctrl+").is_err());
        assert!(parse_hotkey_chord("Ctrl+Shift").is_err());
        assert!(parse_hotkey_chord("Ctrl+NotAKey").is_err());
        assert!(parse_hotkey_chord("R").is_err());
        assert!(parse_hotkey_chord("Ctrl+A+B").is_err());
        assert!(parse_hotkey_chord("Ctrl+Ctrl+R").is_err());
    }

    #[test]
    fn test_hotkey_manager_starts_and_stops_cleanly() {
        // Start with an empty binding list (plus no dashboard shortcut) so the test
        // never collides with another app's shortcuts, then verify clean thread teardown.
        let mut manager = HotkeyManager::start(Vec::new(), |_action| {}, Option::<fn()>::None)
            .expect("start hotkey manager");
        assert_eq!(manager.registered_count(), 0);
        manager.stop();
    }
}
