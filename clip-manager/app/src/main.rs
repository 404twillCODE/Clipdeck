#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod agent;
mod analyze;
mod art;
mod desktop;
mod edit;
mod library;
mod obs;
mod peer;
mod preferences;
mod remote;
mod retention;
mod share;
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
    /// Audio previews a paired PC may stream, by number.
    tracks: Mutex<std::collections::VecDeque<(u64, PathBuf)>>,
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
        let mut q =
            db.prepare("SELECT path FROM clips WHERE path<>'' ORDER BY id DESC LIMIT 100")?;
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
#[tauri::command]
fn app_mode() -> &'static str {
    "local"
}
/// A fresh session: nothing watching, nothing connected.
fn session(data: PathBuf) -> Session {
    Session {
        tracks: Default::default(),
        peer: Default::default(),
        retention: Mutex::new(None),
        client: Mutex::new(None),
        obs: Mutex::new(None),
        data,
        preview: Mutex::new(None),
        worker: Mutex::new(None),
    }
}
/// The UI test keeps its data in TEMP; everyone else uses the app's own folder.
fn test_data() -> Result<Option<PathBuf>> {
    let Some(path) = std::env::var_os("CLIP_MANAGER_SMOKE_DATA") else {
        return Ok(None);
    };
    let path = PathBuf::from(path).canonicalize()?;
    ensure!(
        path.starts_with(std::env::temp_dir().canonicalize()?),
        "Smoke data must be inside TEMP"
    );
    Ok(Some(path))
}
fn start_remote(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data = match test_data()? {
        Some(path) => path,
        None => {
            let path = app.path().app_local_data_dir()?;
            clip_core::migration::migrate_companion(path.parent().context("Missing data parent")?)?;
            path
        }
    };
    fs::create_dir_all(&data)?;
    app.manage(session(data));
    desktop::remote_tray(app)?;
    if std::env::args().any(|a| a == "--autostart") {
        if let Some(window) = app.get_webview_window("main") {
            window.destroy()?;
        }
    }
    remote::begin(app.handle());
    Ok(())
}
fn main() {
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_notification::init());
    if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show_window(app);
        }));
    }
    let local: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            app_mode,
            library::categories,
            preferences::preferences,
            preferences::set_preference,
            analyze::crop_detect,
            analyze::filmstrip,
            desktop::window_fullscreen,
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
        ]);
    builder
        .register_asynchronous_uri_scheme_protocol("clipdeck", |context, request, responder| {
            let app = context.app_handle().clone();
            thread::spawn(move || responder.respond(remote::media_response(&app, request)));
        })
        .setup(|app| {
            if remote::detect(app) {
                return start_remote(app);
            }
            let data = match test_data()? {
                Some(path) => path,
                None => {
                    let path = app.path().app_local_data_dir()?;
                    clip_core::migration::migrate(path.parent().context("Missing data parent")?)?;
                    path
                }
            };
            fs::create_dir_all(&data)?;
            let paired = data.join("peer/trusted.peer").is_file();
            app.manage(session(data));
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
        .invoke_handler(move |invoke| {
            if remote::active() {
                let app = invoke.message.webview_ref().app_handle().clone();
                remote::forward(app, invoke);
                return true;
            }
            local(invoke)
        })
        .build(tauri::generate_context!())
        .expect("Could not start Clipdeck")
        .run(|_, event| {
            // With no window the gaming PC keeps reporting games until Quit is chosen.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if remote::active() && code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
