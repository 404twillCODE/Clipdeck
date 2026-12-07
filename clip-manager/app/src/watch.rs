use super::*;
use chrono::{DateTime, Local};
use clip_core::profile::{category, expand, Options, Profile};
use serde_json::{json, Value};

use crate::names;
use std::time::Instant;

/// How long a video must stay unchanged before it is taken. Windows also refuses to open a
/// file that is still being written, so the wait can be short there. Mac and Linux cannot
/// tell, and keep the longer one.
const QUIET: Duration = Duration::from_millis(if cfg!(windows) { 350 } else { 2000 });

/// When to look again at a video that is not ready: as its quiet time ends, then often for
/// a moment while something still holds it, then now and then for a long recording.
fn again(unchanged: Duration) -> Duration {
    if unchanged < QUIET {
        QUIET - unchanged + Duration::from_millis(20)
    } else if unchanged < Duration::from_secs(15) {
        Duration::from_millis(250)
    } else {
        Duration::from_secs(3)
    }
}

struct Route {
    dir: PathBuf,
    name: String,
    date: String,
    game: String,
    seconds: i64,
}
/// Where a clip goes: the category's folder, then the day, then the game, as chosen.
fn place(options: &Options, base: PathBuf, date: &str, game: &str) -> PathBuf {
    let dir = if options.classify {
        base.join(date)
    } else {
        base
    };
    if options.game_folders {
        dir.join(game)
    } else {
        dir
    }
}
fn route(
    profile: &Profile,
    p: &Path,
    probe: &Path,
    db: Option<&rusqlite::Connection>,
    live_game: Option<String>,
    aliases: &names::Aliases,
) -> Result<Route> {
    let name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Unsupported filename")?;
    let meta = clip_media::metadata(probe, p);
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
    let game = db
        .and_then(|db| {
            db.query_row(
                "SELECT game FROM captures WHERE path=? COLLATE NOCASE ORDER BY id DESC LIMIT 1",
                [dunce::simplified(p).to_string_lossy()],
                |r| r.get::<_, String>(0),
            )
            .ok()
        })
        .or_else(|| {
            // Only a video that just finished can be matched to what is being played now.
            let fresh = time.signed_duration_since(Local::now()).num_seconds() > -300;
            live_game.filter(|_| fresh)
        })
        .map(|s| names::resolve(aliases, &s))
        .filter(|s| clip_core::events::is_game(s) && clip_core::profile::valid_label(s))
        .unwrap_or_else(|| "Unknown game".into());
    let base = match override_dir {
        Some(d) => d,
        None => profile.library.join(&cat),
    };
    let dir = place(&profile.options, base, &date, &game);
    Ok(Route {
        dir,
        name: expand(
            &profile.options.template,
            &game,
            &cat,
            name,
            &date,
            &time.format("%H-%M-%S").to_string(),
        ),
        seconds: meta["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or_default() as i64,
        date,
        game,
    })
}
#[tauri::command]
pub async fn preview(
    app: tauri::AppHandle,
    source: String,
    library: String,
    options: String,
    state: State<'_, Session>,
) -> Result<String, String> {
    let (profile, text) = plan(app, source, library, options).await?;
    *state.preview.lock().unwrap() = Some(profile);
    Ok(text)
}
/// What these settings would do, without changing anything.
pub async fn plan(
    app: tauri::AppHandle,
    source: String,
    library: String,
    options: String,
) -> Result<(Profile, String), String> {
    let profile = Profile::parse(&source, &library, &options).map_err(|e| e.to_string())?;
    let plan = profile.clone();
    let probe = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media")
        .join(clip_media::program("ffprobe"));
    let text = tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        let files = plan.files()?;
        let verb = if plan.options.move_files {
            "moved"
        } else {
            "copied"
        };
        let mut lines = vec![match files.len() {
            0 => format!("Nothing is waiting right now. New videos will be {verb} as they appear."),
            1 => format!("1 video will be {verb}:"),
            n if n > 30 => format!("{n} videos will be {verb}. The first 30:"),
            n => format!("{n} videos will be {verb}:"),
        }];
        for p in files.iter().take(30) {
            if clip_core::exclusive(p).is_err() {
                lines.push(format!("Processing: {}", p.display()));
                continue;
            }
            let Route { dir: d, name, .. } =
                route(&plan, p, &probe, None, None, &Default::default())?;
            lines.push(format!(
                "{} → {}.{}",
                p.display(),
                d.join(name.replace("{n:3}", "[next number]")).display(),
                p.extension().unwrap().to_string_lossy()
            ));
        }
        Ok(lines.join("\n"))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok((profile, text))
}
#[tauri::command]
pub fn configuration(state: State<Session>, legacy: bool) -> Result<Value, String> {
    if !legacy {
        return Ok(clip_core::settings::load(&state.data));
    }
    // The older sorter apps only ever ran on Windows.
    #[cfg(target_os = "macos")]
    return Err("There are no old settings on this Mac.".into());
    #[cfg(target_os = "linux")]
    return Err("There are no old settings on this computer.".into());
    #[cfg(windows)]
    {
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
                        tall: None,
                    })
                }
            }
        }
        let library = common_folder(opts.rules.iter().map(|r| r.destination.as_str()))
            .unwrap_or_else(|| value["recording_folder"].as_str().unwrap_or("").to_owned());
        Ok(json!({"source":value["source_folder"],"library":library,"options":opts}))
    }
}
// The old settings it reads exist only on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
fn common_folder<'a>(folders: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut shared: Option<PathBuf> = None;
    for folder in folders.filter(|f| !f.is_empty()) {
        let folder = PathBuf::from(native(&folder.replace('/', "\\")).into_owned());
        shared = Some(match shared {
            None => folder,
            Some(mut so_far) => {
                while !folder.starts_with(&so_far) && so_far.pop() {}
                so_far
            }
        });
    }
    shared
        .filter(|p| p.parent().is_some())
        .map(|p| p.display().to_string())
}
/// Reuses folder names people already have, and suggests plain ones otherwise.
fn existing_or(library: &Path, names: &[&str]) -> String {
    let found = names
        .iter()
        .find(|n| library.join(native(n).as_ref()).is_dir());
    library
        .join(native(found.unwrap_or(&names[names.len() - 1])).as_ref())
        .display()
        .to_string()
}
#[tauri::command]
pub fn suggest_folders(library: String) -> Result<Value, String> {
    let root = PathBuf::from(library.trim());
    if !root.is_absolute() || !root.is_dir() {
        return Err("Choose an existing folder for your videos.".into());
    }
    let vault = root.join("Vault");
    Ok(json!({
        "horizontal": existing_or(&root, &[".Clips\\Horizontal", "Clips\\Clips", "Clips\\Horizontal"]),
        "vertical": existing_or(&root, &[".Clips\\Vertical", "Clips\\Vertical Clips", "Clips\\Vertical"]),
        "recordings": existing_or(&root, &[".Recordings", "Videos", "Recordings"]),
        "vault": vault.is_dir().then(|| vault.display().to_string()),
    }))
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
        let probe = app
            .path()
            .resource_dir()?
            .join("media")
            .join(clip_media::program("ffprobe"));
        thread::spawn(move || loop {
            desktop::update_icon(&app, "ready");
            desktop::notify_state(&app);
            desktop::record(&data, "Starting capture watcher");
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                monitor(&profile, &probe, &data, &rx, &tx, &app)
            }))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Watcher panicked")));
            match result {
                Ok(()) => break,
                Err(e) => {
                    desktop::update_icon(&app, "error");
                    desktop::record(&data, &format!("Watcher stopped: {e:#}. Retrying."));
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
/// The gaming PC's report when there is one. With a companion paired, this PC's own
/// focused window says nothing about the game.
fn live_game(app: &tauri::AppHandle, data: &Path) -> Option<String> {
    let reported = app.state::<Session>().peer.game.lock().unwrap().clone();
    if !reported.is_empty() {
        Some(reported)
    } else if fs::read_dir(data.join("peer").join(clip_peer::TRUSTED))
        .is_ok_and(|mut computers| computers.next().is_some())
    {
        None
    } else {
        Some(clip_core::games::current()).filter(|game| !game.is_empty())
    }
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
    let _watcher =
        clip_watcher::subscribe(&profile.sources, profile.options.recursive, move || {
            let _ = sender.send(Event::Change);
        })?;
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let mut seen = HashMap::new();
    let mut processed = HashMap::new();
    loop {
        let mut pending: Option<Duration> = None;
        // Smallest first: a clip to show someone does not wait behind a long recording.
        let mut files = profile.files()?;
        files.sort_by_cached_key(|p| p.metadata().map_or(u64::MAX, |m| m.len()));
        for p in files {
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
            let unchanged = observation.1.elapsed();
            // OBS only names a file once it has finished writing it.
            let finished = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM captures WHERE path=? COLLATE NOCASE AND captured_at>unixepoch()-600)",
                [dunce::simplified(&p).to_string_lossy()],
                |r| r.get::<_, bool>(0),
            )?;
            if (!finished && unchanged < QUIET) || clip_core::exclusive(&p).is_err() {
                let wait = again(unchanged);
                pending = Some(pending.map_or(wait, |p| p.min(wait)));
                continue;
            }
            let result = (|| -> Result<()> {
                let restored: bool = db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM restored_sources WHERE source=?)",
                    [p.to_str()],
                    |r| r.get(0),
                )?;
                if restored {
                    let digest = clip_core::fingerprint(&mut clip_core::exclusive(&p)?, false)?;
                    if db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM restored_sources WHERE source=? AND digest=?)",
                        rusqlite::params![p.to_str(), digest],
                        |r| r.get::<_, bool>(0),
                    )? {
                        return Ok(());
                    }
                }
                let Route {
                    dir: d,
                    name: pattern,
                    date,
                    game,
                    seconds,
                } = route(
                    profile,
                    &p,
                    probe,
                    Some(&db),
                    live_game(app, data),
                    &names::load(data),
                )?;
                let mut ancestor = d.as_path();
                while !ancestor.exists() {
                    ancestor = ancestor.parent().context("Destination unavailable")?;
                }
                let actual = ancestor.canonicalize()?;
                for s in &profile.sources {
                    // An existing ancestor may be the capture folder itself; the
                    // finished destination is checked again when the file is copied.
                    if profile.options.recursive {
                        clip_core::separate(s, &actual)?;
                    }
                }
                fs::create_dir_all(&d)?;
                // Moving removes the original, so it always compares every byte first.
                let full = profile.options.full_hash || profile.options.move_files;
                let place = if profile.options.move_files {
                    clip_core::move_named
                } else {
                    clip_core::copy_named
                };
                let dest = place(&mut db, &p, &d, full, &pattern)?;
                if profile.options.move_files {
                    // A second name for this very file is safe to finish wherever it is.
                    anyhow::ensure!(
                        dest.parent() == Some(d.canonicalize()?.as_path())
                            || clip_core::journal::second_name(&p, &dest)?,
                        "Sorted earlier as {}. The original was left in place.",
                        dest.display()
                    );
                }
                db.execute("INSERT OR IGNORE INTO details(clip,day,game,duration) SELECT id,?,?,? FROM clips WHERE path=?",rusqlite::params![date,game,seconds,dest.to_str()])?;
                if profile.options.move_files {
                    let tx =
                        db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    clip_core::journal::finish_move(&p, &dest, full)?;
                    tx.execute("INSERT INTO history(clip,kind,original,result) SELECT id,'capture',path,source FROM clips WHERE path=? AND source=?",rusqlite::params![dest.to_str(),p.to_str()])?;
                    tx.commit()?;
                }
                if std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_none() {
                    super::art::remember(data, &game);
                }
                // The library shows it now, before any extra conversion.
                desktop::refresh_library(app);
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
                            &probe.with_file_name(clip_media::program("ffmpeg")),
                            &dest,
                            dest.parent().context("Missing folder")?,
                            0.0,
                            0.0,
                            "remux",
                            edit::ticket(),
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
                desktop::record(data, &format!("Verified {}", dest.display()));
                desktop::sorted(app, &dest);
                // Ready before anyone opens it.
                super::analyze::warm(app, vec![dest.clone()]);
                Ok(())
            })();
            match result {
                Ok(()) => {
                    processed.insert(p, sig);
                }
                Err(e) => {
                    desktop::record(data, &format!("{}: {e:#}", p.display()));
                    // Something still had hold of a fresh clip: try again shortly.
                    if unchanged < Duration::from_secs(60) {
                        let wait = Duration::from_secs(3);
                        pending = Some(pending.map_or(wait, |p| p.min(wait)));
                    }
                }
            }
        }
        match rx.recv_timeout(pending.unwrap_or(Duration::from_secs(300))) {
            Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            _ => {}
        }
    }
}

#[tauri::command]
pub fn test_filename(options: String, name: String) -> Result<String, String> {
    let rules: Options = serde_json::from_str(&options).map_err(|e| e.to_string())?;
    Ok(category(&rules, &name, 0, 0, 0.0).0)
}

#[cfg(test)]
mod tests {

    #[test]
    fn clips_can_go_in_a_folder_for_each_game() {
        let base = PathBuf::from("Library").join("Horizontal");
        let mut options = Options::default();
        let at = |o: &Options| place(o, base.clone(), "2026-12-01", "GTA 6");
        assert_eq!(at(&options), base.join("2026-12-01"));
        options.game_folders = true;
        assert_eq!(at(&options), base.join("2026-12-01").join("GTA 6"));
        options.classify = false;
        assert_eq!(at(&options), base.join("GTA 6"));
    }
    use super::*;

    #[test]
    fn a_waiting_video_is_looked_at_again_soon() {
        assert!(again(Duration::ZERO) >= QUIET);
        assert_eq!(again(QUIET), Duration::from_millis(250));
        assert_eq!(again(Duration::from_secs(60)), Duration::from_secs(3));
    }

    #[test]
    fn suggestions_reuse_existing_folders() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for dir in [
            ".Clips\\Horizontal",
            ".Clips\\Vertical",
            ".Recordings",
            "Videos",
            "Vault",
        ] {
            fs::create_dir_all(root.join(native(dir).as_ref())).unwrap();
        }
        let found = suggest_folders(root.display().to_string()).unwrap();
        for (key, dir) in [
            ("horizontal", ".Clips\\Horizontal"),
            ("vertical", ".Clips\\Vertical"),
            ("recordings", ".Recordings"),
            ("vault", "Vault"),
        ] {
            assert_eq!(
                found[key].as_str(),
                root.join(native(dir).as_ref()).to_str()
            );
        }
        #[cfg(windows)]
        assert_eq!(
            common_folder(["E:/OBS/Clips/Vertical Clips", "E:/OBS/Videos"].into_iter()).as_deref(),
            Some("E:\\OBS")
        );
        #[cfg(not(windows))]
        assert_eq!(
            common_folder(["/Volumes/OBS/Clips/Vertical Clips", "/Volumes/OBS/Videos"].into_iter())
                .as_deref(),
            Some("/Volumes/OBS")
        );
    }
}
