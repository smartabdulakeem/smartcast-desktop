use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdbDeviceState {
    Device,
    Offline,
    Unauthorized,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdbDevice {
    pub serial: String,
    pub state: AdbDeviceState,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbAndroidDevicesResult {
    pub adb_available: bool,
    pub adb_path: Option<String>,
    pub devices: Vec<AdbDevice>,
}

fn adb_executable_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "adb.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "adb"
    }
}

fn run_adb_command(adb_path: &Path, args: &[&str]) -> Result<Output, String> {
    let mut cmd = Command::new(adb_path);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
        .map_err(|e| format!("Failed to execute ADB ({}): {e}", adb_path.display()))
}

/// Locates `adb.exe` across standard Android SDK directories, `%APPDATA%\SmartCast\tools\`, and `PATH`.
pub fn find_adb_binary() -> Option<PathBuf> {
    let exe = adb_executable_name();
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        if !base.as_os_str().is_empty() {
            candidates.push(base.join("Android").join("Sdk").join("platform-tools").join(exe));
        }
    }

    if let Some(android_home) = std::env::var_os("ANDROID_HOME") {
        let base = PathBuf::from(android_home);
        if !base.as_os_str().is_empty() {
            candidates.push(base.join("platform-tools").join(exe));
        }
    }

    if let Some(android_sdk_root) = std::env::var_os("ANDROID_SDK_ROOT") {
        let base = PathBuf::from(android_sdk_root);
        if !base.as_os_str().is_empty() {
            candidates.push(base.join("platform-tools").join(exe));
        }
    }

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let base = PathBuf::from(appdata);
        if !base.as_os_str().is_empty() {
            candidates.push(base.join("SmartCast").join("tools").join(exe));
        }
    }

    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Parses raw stdout from `adb devices -l` into structured `AdbDevice` entries.
pub fn parse_adb_devices_output(raw: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('*')
            || trimmed
                .to_ascii_lowercase()
                .starts_with("list of devices attached")
        {
            continue;
        }

        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(raw_state) = parts.next() else {
            continue;
        };

        let state = match raw_state {
            "device" => AdbDeviceState::Device,
            "offline" => AdbDeviceState::Offline,
            "unauthorized" => AdbDeviceState::Unauthorized,
            other => AdbDeviceState::Other(other.to_string()),
        };

        let mut model: Option<String> = None;
        for token in parts {
            if let Some(raw_model) = token.strip_prefix("model:") {
                let cleaned = raw_model.replace('_', " ").trim().to_string();
                if !cleaned.is_empty() {
                    model = Some(cleaned);
                }
            }
        }

        devices.push(AdbDevice {
            serial: serial.to_string(),
            state,
            model,
        });
    }

    devices
}

/// Runs `adb devices -l` and returns connected Android devices.
pub fn list_adb_devices(adb_path: &Path) -> Result<Vec<AdbDevice>, String> {
    let output = run_adb_command(adb_path, &["devices", "-l"])?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("ADB failed to list devices: {stderr}"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_adb_devices_output(&stdout))
}

/// Sets up USB reverse port forwarding (`adb -s <serial> reverse tcp:<port> tcp:<port>`).
pub fn setup_usb_reverse(adb_path: &Path, serial: &str, port: u16) -> Result<(), String> {
    let spec = format!("tcp:{port}");
    let output = run_adb_command(adb_path, &["-s", serial, "reverse", &spec, &spec])?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!(
            "Failed to establish USB tunnel for device {serial} on port {port}: {detail}"
        ));
    }
    Ok(())
}

/// Removes a previously created USB reverse tunnel (best-effort cleanup).
pub fn remove_usb_reverse(adb_path: &Path, serial: &str, port: u16) {
    let spec = format!("tcp:{port}");
    let _ = run_adb_command(adb_path, &["-s", serial, "reverse", "--remove", &spec]);
}

/// Attempts to launch SmartCast Android's native `PcCameraActivity` directly with the USB pairing URL
/// (zero browser permission prompts, zero Chrome overlay block). Falls back to `launch_phone_browser`
/// if SmartCast Android v1.2.0+ is not installed on the connected phone.
pub fn launch_smartcast_android_pc_cam(
    adb_path: &Path,
    serial: &str,
    url: &str,
) -> Result<(), String> {
    if url.contains('\'') || url.contains('\n') || url.contains('\r') {
        return Err("Refusing to launch unsafe URL on Android device".to_string());
    }
    let quoted_url = format!("'{url}'");
    if let Ok(output) = run_adb_command(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "am",
            "start",
            "-n",
            "com.presentercast/.pccam.PcCameraActivity",
            "--es",
            "pc_url",
            &quoted_url,
        ],
    ) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if output.status.success() && !stdout.contains("Error:") && !stderr.contains("Error:") {
            return Ok(());
        }
    }
    launch_phone_browser(adb_path, serial, url)
}

/// Opens the local SmartCast camera bridge URL in Android's default browser via ADB Intent.
pub fn launch_phone_browser(adb_path: &Path, serial: &str, url: &str) -> Result<(), String> {
    if url.contains('\'') || url.contains('\n') || url.contains('\r') {
        return Err("Refusing to launch unsafe URL on Android device".to_string());
    }
    // Single-quote the URL inside `adb shell` so Android's `/system/bin/sh` does not treat `?` as a glob.
    let quoted_url = format!("'{url}'");
    let output = run_adb_command(
        adb_path,
        &[
            "-s",
            serial,
            "shell",
            "am",
            "start",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            &quoted_url,
        ],
    )?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "Failed to launch browser on Android device {serial}: {stderr}"
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    if stdout.contains("Error:") {
        return Err(format!(
            "Android failed to open browser intent on {serial}: {}",
            stdout.trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_adb_devices_output() {
        let raw = "\
* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
R5CW10ABCD1            device product:dm3qxxx model:SM_S918B device:dm3q transport_id:2
emulator-5554          offline transport_id:3
192837465              unauthorized usb:1-4 transport_id:4
ZY22558899             recovery model:Pixel_8_Pro

";
        let devices = parse_adb_devices_output(raw);
        assert_eq!(devices.len(), 4);

        assert_eq!(devices[0].serial, "R5CW10ABCD1");
        assert_eq!(devices[0].state, AdbDeviceState::Device);
        assert_eq!(devices[0].model.as_deref(), Some("SM S918B"));

        assert_eq!(devices[1].serial, "emulator-5554");
        assert_eq!(devices[1].state, AdbDeviceState::Offline);
        assert_eq!(devices[1].model, None);

        assert_eq!(devices[2].serial, "192837465");
        assert_eq!(devices[2].state, AdbDeviceState::Unauthorized);
        assert_eq!(devices[2].model, None);

        assert_eq!(devices[3].serial, "ZY22558899");
        assert_eq!(
            devices[3].state,
            AdbDeviceState::Other("recovery".to_string())
        );
        assert_eq!(devices[3].model.as_deref(), Some("Pixel 8 Pro"));
    }

    #[test]
    fn test_usb_devices_result_wire_format() {
        let result = UsbAndroidDevicesResult {
            adb_available: true,
            adb_path: Some(r"C:\Android\platform-tools\adb.exe".to_string()),
            devices: vec![AdbDevice {
                serial: "ABC123".to_string(),
                state: AdbDeviceState::Device,
                model: Some("Pixel 8".to_string()),
            }],
        };
        let json = serde_json::to_string(&result).expect("serialize UsbAndroidDevicesResult");
        assert!(json.contains("\"adbAvailable\":true"));
        assert!(json.contains("\"adbPath\":"));
        assert!(json.contains("\"state\":\"device\""));
    }
}
