use super::*;
use tauri::{menu::MenuBuilder, AppHandle};
use tauri_plugin_notification::NotificationExt;
pub fn tray(app: &tauri::App) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text("open", "Open SpliceWren")
        .text("pause", "Pause sorting")
        .separator()
        .text("quit", "Quit")
        .build()?;
    tauri::tray::TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("SpliceWren")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "pause" => {
                super::stop(app.state::<Session>());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}
#[tauri::command]
pub fn startup(enable: bool) -> Result<String, String> {
    (|| -> Result<String> {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")?;
        if enable {
            key.set_value(
                "SpliceWren",
                &format!("\"{}\" --autostart", std::env::current_exe()?.display()),
            )?;
        } else if let Err(e) = key.delete_value("SpliceWren") {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        Ok(if enable {
            "Starts with Windows."
        } else {
            "Startup disabled."
        }
        .into())
    })()
    .map_err(|e| e.to_string())
}
pub fn sorted(app: &AppHandle, p: &Path) {
    let _ = app
        .notification()
        .builder()
        .title("Clip sorted")
        .body(p.file_name().unwrap_or_default().to_string_lossy())
        .show();
}
#[tauri::command]
pub fn logs(state: State<Session>) -> String {
    fs::read_to_string(state.data.join("activity.log"))
        .unwrap_or_else(|_| "No activity recorded yet.".into())
}

#[tauri::command]
pub async fn pick_folder() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|d| d.path().display().to_string())
}

pub fn record(data: &Path, message: &str) {
    use std::io::Write;
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let log = data.join("activity.log");
    if log.metadata().is_ok_and(|m| m.len() >= 1024 * 1024) {
        let previous = data.join("activity.1.log");
        if previous.exists() {
            let _ = fs::remove_file(&previous);
        }
        let _ = fs::rename(&log, previous);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "{} {}", chrono::Local::now().to_rfc3339(), message);
    }
}
