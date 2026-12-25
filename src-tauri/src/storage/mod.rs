pub mod decks;
pub mod settings;

use std::path::PathBuf;

/// Resolves the SmartCast Desktop application data root (`%APPDATA%\SmartCast` on Windows).
pub fn default_app_data_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let path = PathBuf::from(appdata);
        if !path.as_os_str().is_empty() {
            return path.join("SmartCast");
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let path = PathBuf::from(profile);
        if !path.as_os_str().is_empty() {
            return path.join("AppData").join("Roaming").join("SmartCast");
        }
    }
    std::env::temp_dir().join("SmartCast")
}
