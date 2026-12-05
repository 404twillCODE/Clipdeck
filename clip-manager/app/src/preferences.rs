//! Small on/off choices from the Settings screen.
use super::*;
use serde_json::{json, Value};

const KEYS: [&str; 3] = ["notify", "remote_delete", remote_settings::ALLOW];

/// All default to on.
pub fn enabled(data: &Path, key: &str) -> bool {
    clip_core::settings::load(data)["preferences"][key]
        .as_bool()
        .unwrap_or(true)
}

#[cfg(target_os = "macos")]
fn starts_with_windows(name: &str) -> bool {
    mac::starts_at_login(name)
}
#[cfg(target_os = "linux")]
fn starts_with_windows(name: &str) -> bool {
    linux::starts_at_login(name)
}
#[cfg(windows)]
fn starts_with_windows(name: &str) -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .and_then(|key| key.get_value::<String, _>(name))
        .is_ok()
}

pub fn current(data: &Path, startup_name: &str) -> Value {
    json!({
        "notify": enabled(data, "notify"),
        "remote_delete": enabled(data, "remote_delete"),
        "remote_settings": enabled(data, remote_settings::ALLOW),
        "startup": starts_with_windows(startup_name),
    })
}

#[tauri::command]
pub fn preferences(state: State<Session>) -> Value {
    current(&state.data, "Clipdeck")
}

#[tauri::command]
pub fn set_preference(state: State<Session>, key: String, value: bool) -> Result<(), String> {
    if !KEYS.contains(&key.as_str()) {
        return Err("Unknown setting".into());
    }
    let mut settings = clip_core::settings::load(&state.data);
    settings["preferences"][key] = value.into();
    clip_core::settings::save(&state.data, &settings).map_err(|e| e.to_string())
}
