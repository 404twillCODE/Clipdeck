#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod actions;
mod agent;
mod analyze;
mod art;
mod cuts;
mod desktop;
mod edit;
mod library;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
mod media_server;
mod names;
mod notes;
mod obs;
mod peer;
mod picks;
mod playable;
mod preferences;
mod remote;
mod remote_settings;
mod retention;
mod role;
mod selftest;
mod share;
mod shell;
mod thumbnail;
mod tracks;
mod trim;
mod update;
mod watch;
mod window;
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
/// A path written with Windows' backslashes, in this computer's own style.
pub fn native(path: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(windows) {
        path.into()
    } else {
        path.replace('\\', "/").into()
    }
}
/// A folder followed by this computer's separator, so `Clips` never matches `Clips2`.
pub fn folder_prefix(folder: &Path) -> String {
    format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR)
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
/// Opened by Windows at sign-in: stay in the tray until asked for.
fn started_quietly(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--autostart") && role::chosen() {
        if let Some(window) = app.get_webview_window("main") {
            window.destroy()?;
        }
    } else if let Some(window) = app.get_webview_window("main") {
        window::restore(&window);
        // The on-screen tests keep their window out of the way, where a stray click or
        // another window taking focus cannot disturb them.
        let testing = std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_some();
        if !(testing && std::env::var_os("CLIPDECK_TEST_HIDDEN").is_some()) {
            window.show()?;
        }
        if !testing {
            desktop::bring_forward(&window);
        }
    }
    Ok(())
}
fn start_library(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    desktop::tray(app)?;
    clip_core::games::watch();
    // A trim cut off by a crash or power cut is put right before anything else happens.
    let data = app.state::<Session>().data.clone();
    if let Err(e) = trim::recover(&data) {
        desktop::record(&data, &format!("Trim recovery: {e:#}"));
    }
    // Before anything listens, so two connections cannot race over an old pairing.
    let peer_folder = app.state::<Session>().data.join("peer");
    if let Err(e) = clip_peer::adopt_single_pairing(&peer_folder) {
        desktop::record(&app.state::<Session>().data, &format!("Pairing: {e:#}"));
    }
    if role::chosen() {
        peer::enable(app.handle().clone());
    }
    let state = app.state::<Session>();
    let cfg = clip_core::settings::load(&state.data);
    if let (Some(src), Some(lib)) = (cfg["source"].as_str(), cfg["library"].as_str()) {
        let opt = cfg["options"].to_string();
        if let Ok(p) = clip_core::profile::Profile::parse(src, lib, &opt) {
            *state.preview.lock().unwrap() = Some(p);
            let _ = watch::start(app.handle().clone(), src.into(), lib.into(), opt, state);
            // Not during the self-test or the smoke test, which count what runs.
            if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
                analyze::catch_up(app.handle());
            }
        }
    }
    Ok(())
}
fn main() {
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_notification::init());
    // On Linux the shortcut needs an X server (also XWayland); without one it is left out.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if cfg!(target_os = "macos") || std::env::var_os("DISPLAY").is_some() {
        builder = builder.plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }
    if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show_window(app);
        }));
    }
    let local: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            shell::app_mode,
            shell::choose_role,
            shell::computers,
            shell::forget_computer,
            shell::allow_computer,
            shell::forget_library,
            shell::window_action,
            update::check_update,
            notes::patch_notes,
            notes::whats_new,
            notes::notes_seen,
            update::install_update,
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
            media_server::media_base,
            library::frame_interval,
            library::favorite,
            library::index_library,
            edit::export_clip,
            edit::export_status,
            trim::trim_clip,
            names::rename_game,
            picks::game_now,
            picks::name_game,
            picks::not_a_game,
            peer::enable,
            peer::status,
            obs::replay,
            obs::connect_obs,
            selftest::selftest_log,
            selftest::selftest_info,
            selftest::selftest_done,
            selftest::selftest_sql,
            selftest::selftest_exec,
            selftest::selftest_fs,
            selftest::selftest_ffmpeg,
            selftest::selftest_resize,
            selftest::selftest_window,
            selftest::selftest_shot
        ]);
    builder
        .on_page_load(selftest::on_page_load)
        .register_asynchronous_uri_scheme_protocol("clipdeck", |context, request, responder| {
            let app = context.app_handle().clone();
            thread::spawn(move || responder.respond(remote::media_response(&app, request)));
        })
        .setup(|app| {
            let (data, parent) = match test_data()? {
                Some(path) => (path, None),
                None => {
                    let path = app.path().app_local_data_dir()?;
                    let parent = path.parent().context("Missing data parent")?.to_owned();
                    clip_core::migration::migrate(&parent)?;
                    (path, Some(parent))
                }
            };
            fs::create_dir_all(&data)?;
            let role = if remote::testing() {
                Some(role::Role::Viewer)
            } else {
                match &parent {
                    Some(parent) => role::decide(&data, parent)?,
                    None => role::load(&data),
                }
            };
            if role.is_some() {
                role::mark_chosen();
            }
            clip_core::games::set_choices(picks::load(&data));
            app.manage(session(data));
            if role == Some(role::Role::Viewer) {
                shell::start_viewer(app.handle())?;
            } else {
                start_library(app)?;
            }
            if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
                update::watch(app.handle().clone());
            }
            started_quietly(app)
        })
        .invoke_handler(move |invoke| {
            if remote::active() && !shell::LOCAL.contains(&invoke.message.command()) {
                let app = invoke.message.webview_ref().app_handle().clone();
                remote::forward(app, invoke);
                return true;
            }
            local(invoke)
        })
        .build(tauri::generate_context!())
        .expect("Could not start Clipdeck")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                window::remember(app);
            }
            // With no window the app keeps sorting, sharing and reporting until Quit.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
                if role::chosen() && code.is_none() {
                    api.prevent_exit();
                }
            }
            // Clicking Clipdeck in the Dock opens the window again.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                desktop::show_window(app);
            }
        });
}
