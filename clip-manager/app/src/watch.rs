use super::*;
use chrono::{DateTime, Local};
use clip_core::profile::{category, expand, Options, Profile};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::time::Instant;
fn route(
    profile: &Profile,
    p: &Path,
    probe: &Path,
    db: Option<&rusqlite::Connection>,
) -> Result<(PathBuf, String)> {
    let name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Unsupported filename")?;
    let meta = if profile.options.classify {
        std::process::Command::new(probe)
            .creation_flags(0x08000000)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:format=duration",
                "-of",
                "json",
            ])
            .arg(p)
            .output()
            .ok()
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let stream = &meta["streams"][0];
    let (cat, override_dir) = category(
        &profile.options,
        name,
        stream["width"].as_u64().unwrap_or(0),
        stream["height"].as_u64().unwrap_or(0),
        meta["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0),
    );
    let time: DateTime<Local> = fs::metadata(p)?.modified()?.into();
    let date = time.format("%Y-%m-%d").to_string();
    let dir = match override_dir {
        Some(d) => d,
        None if profile.options.classify => profile.library.join(&cat),
        None => profile.library.clone(),
    };
    let dir = if profile.options.classify {
        dir.join(&date)
    } else {
        dir
    };
    let game = db
        .and_then(|db| {
            db.query_row(
                "SELECT game FROM captures WHERE path=? COLLATE NOCASE ORDER BY id DESC LIMIT 1",
                [dunce::simplified(p).to_string_lossy()],
                |r| r.get::<_, String>(0),
            )
            .ok()
        })
        .filter(|s| clip_core::profile::valid_label(s))
        .or_else(clip_core::events::foreground_game)
        .unwrap_or_else(|| "Unknown game".into());
    Ok((
        dir,
        expand(
            &profile.options.template,
            &game,
            &cat,
            name,
            &date,
            &time.format("%H-%M-%S").to_string(),
        ),
    ))
}
#[tauri::command]
pub async fn preview(
    app: tauri::AppHandle,
    source: String,
    library: String,
    options: String,
    state: State<'_, Session>,
) -> Result<String, String> {
    let profile = Profile::parse(&source, &library, &options).map_err(|e| e.to_string())?;
    let plan = profile.clone();
    let probe = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media/ffprobe.exe");
    let text = tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        let files = plan.files()?;
        let mut lines = vec![format!(
            "{} videos. {} verified files. First 30 destinations:",
            files.len(),
            if plan.options.move_files {
                "Move"
            } else {
                "Copy"
            }
        )];
        for p in files.iter().take(30) {
            if clip_core::exclusive(p).is_err() {
                lines.push(format!("Processing: {}", p.display()));
                continue;
            }
            let (d, name) = route(&plan, p, &probe, None)?;
            lines.push(format!(
                "{} → {}.{}",
                p.display(),
                d.join(name).display(),
                p.extension().unwrap().to_string_lossy()
            ));
        }
        Ok(lines.join("\n"))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    *state.preview.lock().unwrap() = Some(profile);
    Ok(text)
}
#[tauri::command]
pub fn configuration(state: State<Session>, legacy: bool) -> Result<Value, String> {
    if !legacy {
        return Ok(clip_core::settings::load(&state.data));
    }
    let path = PathBuf::from(std::env::var_os("APPDATA").ok_or("Missing AppData")?)
        .join("OBS File Sorter");
    let value = clip_core::settings::import(&path).map_err(|e| e.to_string())?;
    let mut opts: Options = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    opts.vault = value["vault_destination_folder"]
        .as_str()
        .unwrap_or("")
        .into();
    if value.get("rules").is_none() {
        for (label, key, word) in [
            ("Vertical clips", "backtrack_folder", "backtrack"),
            ("Clips", "replay_folder", "replay"),
            ("Recordings", "recording_folder", ""),
        ] {
            if let Some(d) = value[key].as_str().filter(|s| !s.is_empty()) {
                opts.rules.push(clip_core::profile::Rule {
                    name: label.into(),
                    keywords: word.into(),
                    enabled: true,
                    destination: d.into(),
                })
            }
        }
    }
    Ok(json!({"source":value["source_folder"],"library":value["recording_folder"],"options":opts}))
}
#[tauri::command]
pub fn start(
    app: tauri::AppHandle,
    source: String,
    library: String,
    options: String,
    state: State<Session>,
) -> Result<String, String> {
    (|| -> Result<String> {
        let profile = Profile::parse(&source, &library, &options)?;
        ensure!(
            state.preview.lock().unwrap().as_ref() == Some(&profile),
            "Preview these settings first"
        );
        let mut cfg = clip_core::settings::load(&state.data);
        cfg["source"] = source.into();
        cfg["library"] = library.into();
        cfg["options"] = serde_json::to_value(&profile.options)?;
        clip_core::settings::save(&state.data, &cfg)?;
        let mut worker = state.worker.lock().unwrap();
        if let Some(old) = worker.take() {
            let _ = old.send(Event::Stop);
        }
        let (tx, rx) = mpsc::channel();
        *worker = Some(tx.clone());
        let data = state.data.clone();
        let probe = app.path().resource_dir()?.join("media/ffprobe.exe");
        thread::spawn(move || loop {
            match monitor(&profile, &probe, &data, &rx, &tx, &app) {
                Ok(()) => break,
                Err(e) => {
                    let _ = fs::write(data.join("watcher-error.log"), e.to_string());
                    if matches!(
                        rx.recv_timeout(Duration::from_secs(30)),
                        Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected)
                    ) {
                        break;
                    }
                }
            }
        });
        Ok("Watching capture folders.".into())
    })()
    .map_err(|e| e.to_string())
}
fn monitor(
    profile: &Profile,
    probe: &Path,
    data: &Path,
    rx: &mpsc::Receiver<Event>,
    tx: &mpsc::Sender<Event>,
    app: &tauri::AppHandle,
) -> Result<()> {
    let sender = tx.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if event.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
            let _ = sender.send(Event::Change);
        }
    })?;
    for s in &profile.sources {
        watcher.watch(
            s,
            if profile.options.recursive {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            },
        )?;
    }
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let mut seen = HashMap::new();
    let mut processed = HashMap::new();
    loop {
        let mut pending = false;
        for p in profile.files()? {
            if matches!(rx.try_recv(), Ok(Event::Stop)) {
                return Ok(());
            }
            let Ok(m) = p.metadata() else { continue };
            let sig = (m.len(), m.modified()?);
            if processed.get(&p) == Some(&sig) {
                continue;
            }
            let observation = seen.entry(p.clone()).or_insert((sig, Instant::now()));
            if observation.0 != sig {
                *observation = (sig, Instant::now());
            }
            if observation.1.elapsed() < Duration::from_secs(2) || clip_core::exclusive(&p).is_err()
            {
                pending = true;
                continue;
            }
            let result = (|| -> Result<()> {
                let (d, pattern) = route(profile, &p, probe, Some(&db))?;
                let mut ancestor = d.as_path();
                while !ancestor.exists() {
                    ancestor = ancestor.parent().context("Destination unavailable")?;
                }
                let actual = ancestor.canonicalize()?;
                for s in &profile.sources {
                    clip_core::separate(s, &actual)?;
                }
                fs::create_dir_all(&d)?;
                let dest =
                    clip_core::copy_named(&mut db, &p, &d, profile.options.full_hash, &pattern)?;
                if profile
                    .options
                    .extra
                    .get("auto_remux")
                    .and_then(Value::as_bool)
                    == Some(true)
                    && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("mkv"))
                {
                    let raw = dest.to_string_lossy();
                    let done: bool = db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM renditions WHERE original=?)",
                        [raw.as_ref()],
                        |r| r.get(0),
                    )?;
                    if !done {
                        let message = edit::render(
                            &probe.with_file_name("ffmpeg.exe"),
                            &dest,
                            dest.parent().context("Missing folder")?,
                            0.0,
                            0.0,
                            "remux",
                        )?;
                        db.execute(
                            "INSERT OR IGNORE INTO renditions VALUES (?,?)",
                            rusqlite::params![
                                raw,
                                message.strip_prefix("Saved ").unwrap_or(&message)
                            ],
                        )?;
                    }
                }
                desktop::sorted(app, &dest);
                if profile.options.move_files {
                    clip_core::journal::finish_move(&p, &dest, profile.options.full_hash)?;
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    processed.insert(p, sig);
                }
                Err(e) => {
                    let _ = fs::write(
                        data.join("watcher-error.log"),
                        format!("{}: {e:#}", p.display()),
                    );
                }
            }
        }
        match rx.recv_timeout(Duration::from_secs(if pending { 3 } else { 300 })) {
            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            _ => {}
        }
    }
}
