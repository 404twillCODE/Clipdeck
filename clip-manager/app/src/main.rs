#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod edit;
mod library;
mod obs;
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
    preview: Mutex<Option<(PathBuf, PathBuf)>>,
    worker: Mutex<Option<mpsc::Sender<Event>>>,
}
enum Event {
    Change,
    Stop,
}
fn folders(source: String, library: String) -> Result<(PathBuf, PathBuf)> {
    let a = PathBuf::from(source);
    let b = PathBuf::from(library);
    ensure!(
        a.is_absolute() && b.is_absolute() && a.is_dir() && b.is_dir(),
        "Choose two existing absolute folder paths"
    );
    clip_core::separate(&a, &b)?;
    Ok((a.canonicalize()?, b.canonicalize()?))
}
fn candidates(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if e.file_type()?.is_file() && clip_core::video(&e.path()) {
            paths.push(e.path())
        }
    }
    paths.sort();
    Ok(paths)
}
#[tauri::command]
fn preview(source: String, library: String, state: State<Session>) -> Result<String, String> {
    (move || -> Result<String> {
        let (a, b) = folders(source, library)?;
        let files = candidates(&a)?;
        let text = format!(
            "{} videos in {}. Copy to {} using numbered names.\n{}",
            files.len(),
            a.display(),
            b.display(),
            files
                .iter()
                .take(100)
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        );
        *state.preview.lock().unwrap() = Some((a, b));
        Ok(text)
    })()
    .map_err(|e| e.to_string())
}
fn monitor(
    source: PathBuf,
    library: PathBuf,
    data: PathBuf,
    rx: mpsc::Receiver<Event>,
    sender: mpsc::Sender<Event>,
) -> Result<()> {
    let mut watcher = notify::recommended_watcher(move |_: notify::Result<notify::Event>| {
        let _ = sender.send(Event::Change);
    })?;
    watcher.watch(&source, RecursiveMode::NonRecursive)?;
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let mut previous = HashMap::new();
    let mut processed = HashMap::new();
    loop {
        let mut pending = false;
        for p in candidates(&source)? {
            let m = fs::metadata(&p)?;
            let sig = (m.len(), m.modified()?);
            if processed.get(&p) == Some(&sig) {
                continue;
            }
            if previous.insert(p.clone(), sig) == Some(sig) {
                match clip_core::copy_numbered(&mut db, &p, &library, false) {
                    Ok(_) => {
                        processed.insert(p, sig);
                    }
                    Err(_) => pending = true,
                }
            } else {
                pending = true
            }
        }
        let wait = Duration::from_secs(if pending { 3 } else { 300 });
        match rx.recv_timeout(wait) {
            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            _ => {}
        }
    }
}
#[tauri::command]
fn start(source: String, library: String, state: State<Session>) -> Result<String, String> {
    (move || -> Result<String> {
        let pair = folders(source, library)?;
        ensure!(
            state.preview.lock().unwrap().as_ref() == Some(&pair),
            "Preview these folders first"
        );
        let mut worker = state.worker.lock().unwrap();
        if let Some(old) = worker.take() {
            let _ = old.send(Event::Stop);
        }
        let (tx, rx) = mpsc::channel();
        *worker = Some(tx.clone());
        let data = state.data.clone();
        thread::spawn(move || {
            if let Err(e) = monitor(pair.0, pair.1, data.clone(), rx, tx) {
                let _ = fs::write(data.join("watcher-error.log"), e.to_string());
            }
        });
        Ok("Watching for finished videos.".into())
    })()
    .map_err(|e| e.to_string())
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
            preview,
            start,
            stop,
            recent,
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
