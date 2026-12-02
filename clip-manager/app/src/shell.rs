//! Commands that always run on this computer, whichever job it has: its role, the other
//! computers, and the window's own title bar.
use super::*;
use role::Role;
use serde_json::{json, Value};
use tauri::AppHandle;

/// Never carried across to the library computer.
pub const LOCAL: [&str; 16] = [
    "media_base",
    "app_mode",
    "choose_role",
    "computers",
    "forget_computer",
    "allow_computer",
    "forget_library",
    "window_action",
    "check_update",
    "install_update",
    "game_now",
    "name_game",
    "not_a_game",
    "patch_notes",
    "whats_new",
    "notes_seen",
];

/// "local" keeps the clips, "remote" watches them, "new" has not chosen.
#[tauri::command]
pub fn app_mode() -> &'static str {
    if remote::active() {
        "remote"
    } else if role::chosen() {
        "local"
    } else {
        "new"
    }
}

#[tauri::command]
pub fn choose_role(app: AppHandle, role: String) -> Result<(), String> {
    let wanted = Role::parse(&role).ok_or("Unknown choice")?;
    let data = app.state::<Session>().data.clone();
    let first = !role::chosen();
    role::save(&data, wanted).map_err(|e| e.to_string())?;
    if first {
        role::mark_chosen();
        match wanted {
            Role::Viewer => {
                app.remove_tray_by_id("main");
                start_viewer(&app).map_err(|e| e.to_string())?;
            }
            Role::Library => {
                peer::enable(app);
            }
        }
    } else if (wanted == Role::Viewer) != remote::active() {
        // A new job must not inherit whom the old one trusted.
        let peer = data.join("peer");
        for name in ["trusted.peer", "library-address.txt"] {
            let _ = fs::remove_file(peer.join(name));
        }
        // Changing jobs later is simplest from a clean start.
        app.restart();
    }
    Ok(())
}

pub fn start_viewer(app: &AppHandle) -> tauri::Result<()> {
    remote::set_active(true);
    desktop::remote_tray(app)?;
    remote::begin(app);
    Ok(())
}

#[tauri::command]
pub fn computers(app: AppHandle) -> Value {
    let this = json!({
        "name": clip_peer::local_name(),
        "version": env!("CARGO_PKG_VERSION"),
    });
    if remote::active() {
        let data = app.state::<Session>().data.clone();
        json!({
            "this": this,
            "connected": remote::library().is_some() && remote::reachable(),
            "library": remote::library(),
            "address": agent::saved_address(&data),
        })
    } else {
        json!({
            "this": this,
            "sharing": peer::status(app.clone()),
            "others": peer::trusted_computers(&app),
        })
    }
}

#[tauri::command]
pub fn forget_computer(app: AppHandle, key: String) -> Result<(), String> {
    peer::forget(&app.state::<Session>().data, &key).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn allow_computer(app: AppHandle, key: String) -> Result<(), String> {
    peer::allow(&app.state::<Session>().data, &key).map_err(|e| e.to_string())
}

/// On a viewing computer: connect to a different library next time.
#[tauri::command]
pub fn forget_library(app: AppHandle) -> Result<(), String> {
    if !remote::active() {
        return Err("This computer keeps its own clips".into());
    }
    let peer = app.state::<Session>().data.join("peer");
    for name in ["trusted.peer", "library-address.txt"] {
        if let Err(e) = fs::remove_file(peer.join(name)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.to_string());
            }
        }
    }
    app.restart();
}

/// The title bar is drawn by the app, so its buttons come through here.
#[tauri::command]
pub fn window_action(app: AppHandle, action: String) -> Result<(), String> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    match action.as_str() {
        "minimize" => window.minimize(),
        "maximize" if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        "maximize" => window.maximize(),
        // Hidden to the tray once a job is chosen; the app keeps working.
        "close" => window.close(),
        _ => Ok(()),
    }
    .map_err(|e| e.to_string())
}
