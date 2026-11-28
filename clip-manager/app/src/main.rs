#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod art;
mod desktop;
mod edit;
mod library;
mod obs;
mod peer;
mod retention;
mod thumbnail;
mod tracks;
mod watch;
use anyhow::{ensure, Context, Result};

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
    peer: peer::Service,
    retention: Mutex<Option<Vec<retention::Candidate>>>,
    client: Mutex<Option<std::sync::Arc<obws::Client>>>,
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
fn stop(app: tauri::AppHandle, state: State<Session>) -> String {
    if let Some(tx) = state.worker.lock().unwrap().take() {
        let _ = tx.send(Event::Stop);
    }
    desktop::update_icon(&app, "paused");
    desktop::notify_state(&app);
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
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_notification::init());
    if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }));
    }
    builder
        .setup(|app| {
            let data = match std::env::var_os("CLIP_MANAGER_SMOKE_DATA") {
                Some(path) => {
                    let path = PathBuf::from(path).canonicalize()?;
                    if !path.starts_with(std::env::temp_dir().canonicalize()?) {
                        return Err("Smoke data must be inside TEMP".into());
                    }
                    path
                }
                None => {
                    let path = app.path().app_local_data_dir()?;
                    clip_core::migration::migrate(path.parent().context("Missing data parent")?)?;
                    path
                }
            };
            fs::create_dir_all(&data)?;
            let paired = data.join("peer/trusted.peer").is_file();
            app.manage(Session {
                peer: Default::default(),
                retention: Mutex::new(None),
                client: Mutex::new(None),
                obs: Mutex::new(None),
                data,
                preview: Mutex::new(None),
                worker: Mutex::new(None),
            });
            desktop::tray(app)?;
            if paired {
                peer::enable(app.handle().clone());
            }
            {
                let state = app.state::<Session>();
                let cfg = clip_core::settings::load(&state.data);
                if let (Some(src), Some(lib)) = (cfg["source"].as_str(), cfg["library"].as_str()) {
                    let opt = cfg["options"].to_string();
                    if let Ok(p) = clip_core::profile::Profile::parse(src, lib, &opt) {
                        *state.preview.lock().unwrap() = Some(p);
                        let _ =
                            watch::start(app.handle().clone(), src.into(), lib.into(), opt, state);
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            watch::configuration,
            watch::preview,
            watch::test_filename,
            watch::suggest_folders,
            watch::start,
            stop,
            recent,
            desktop::logs,
            desktop::health,
            art::game_icon,
            retention::retention,
            desktop::startup,
            desktop::pick_folder,
            desktop::capture_folders,
            desktop::network_settings,
            thumbnail::thumbnail,
            tracks::track_mix,
            actions::manage,
            actions::drag_clip,
            actions::undo,
            library::browse,
            library::overview,
            library::playback,
            library::frame_interval,
            library::favorite,
            library::index_library,
            edit::export_clip,
            edit::export_status,
            peer::enable,
            peer::devices,
            peer::status,
            obs::replay,
            obs::connect_obs
        ])
        .run(tauri::generate_context!())
        .expect("Could not start SpliceWren");
}
