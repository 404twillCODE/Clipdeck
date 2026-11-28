#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod edit;
mod library;
mod obs;
mod thumbnail;
mod watch;
use anyhow::{ensure, Context, Result};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    thread,
    time::Duration,
};
use tauri::{Manager, State};
struct Session {
    obs: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    data: PathBuf,
    preview: Mutex<Option<clip_core::profile::Profile>>,
    worker: Mutex<Option<mpsc::Sender<Event>>>,
}
enum Event {
    Change,
    Stop,
}
#[tauri::command]
fn stop(state: State<Session>) -> String {
    if let Some(tx) = state.worker.lock().unwrap().take() {
        let _ = tx.send(Event::Stop);
    }
    "Pausing after the current scan.".into()
}
#[tauri::command]
fn recent(state: State<Session>) -> Result<String, String> {
    (|| -> Result<String> {
        let db = clip_core::open_db(&state.data.join("library.sqlite"))?;
        let mut q = db.prepare("SELECT path FROM clips ORDER BY id DESC LIMIT 100")?;
        let paths = q
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(if paths.is_empty() {
            "No clips yet.".into()
        } else {
            paths.join("\n")
        })
    })()
    .map_err(|e| e.to_string())
}
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .setup(|app| {
            let data = app.path().app_local_data_dir()?;
            fs::create_dir_all(&data)?;
            app.manage(Session {
                obs: Mutex::new(None),
                data,
                preview: Mutex::new(None),
                worker: Mutex::new(None),
            });
            let icon = app.default_window_icon().context("Missing icon")?.clone();
            tauri::tray::TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Clip Manager")
                .build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            watch::configuration,
            watch::preview,
            watch::start,
            stop,
            recent,
            thumbnail::thumbnail,
            actions::manage,
            actions::undo,
            library::browse,
            library::playback,
            library::favorite,
            library::index_library,
            edit::export_clip,
            obs::connect_obs
        ])
        .run(tauri::generate_context!())
        .expect("Could not start Clip Manager");
}
