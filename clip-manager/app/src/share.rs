//! The library computer's side: runs a trusted computer's requests against this library.
//! Clips are only ever named by id, never by a path the other computer chooses.
//! PROTOCOL.md holds the rules that keep every version working with every other.
use super::*;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use tauri::async_runtime::block_on;

/// Starts a browsing connection. Never changes: every version must recognise it.
/// Details about the caller follow it as JSON, and unknown fields are ignored.
pub const HELLO: &str = "clipdeck/1 ";
/// Marks a request this version does not know, so the caller can hide the feature.
pub const UNSUPPORTED: &str = "unsupported";
/// Largest slice of a video sent for one request.
pub const SLICE: u64 = 4 * 1024 * 1024;

/// Everything this version answers, told to each computer as it connects.
pub const COMMANDS: [&str; 34] = [
    "browse",
    "thumbnail",
    "categories",
    "info",
    "favorite",
    "manage",
    "frame_interval",
    "track_mix",
    "export_clip",
    "export_status",
    "crop_detect",
    "filmstrip",
    "game_icon",
    "undo",
    "overview",
    "health",
    "version",
    "media",
    "index_library",
    "recent",
    "logs",
    "replay",
    "trim_clip",
    "rename_game",
    "settings",
    "set_setting",
    "suggest_folders",
    "capture_folders",
    "test_filename",
    "preview",
    "start",
    "stop",
    "connect_obs",
    "retention",
];

/// Actions another computer may run on a clip. Copying and revealing happen on its own side.
const ACTIONS: [&str; 7] = [
    "rename", "category", "tag", "marker", "vault", "delete", "game",
];

pub fn serve(
    app: &tauri::AppHandle,
    mut channel: clip_peer::Channel,
    still_allowed: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let welcome = json!({
        "clipdeck": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "commands": &COMMANDS[..],
    });
    channel.write(welcome.to_string().as_bytes())?;
    channel.set_read_timeout(Duration::from_secs(120))?;
    loop {
        let request: Value = serde_json::from_slice(&channel.receive_large(1 << 20)?)?;
        // Switching the network to Public ends open connections too.
        still_allowed()?;
        let command = request["cmd"]
            .as_str()
            .context("Missing command")?
            .to_owned();
        let args = request["args"].clone();
        if command == "media" {
            match media(app, &args) {
                Ok((total, bytes)) => {
                    let header = json!({"ok": {"total": total, "len": bytes.len()}});
                    channel.send_large(header.to_string().as_bytes())?;
                    channel.send_large(&bytes)?;
                }
                Err(e) => {
                    channel.send_large(json!({"err": format!("{e:#}")}).to_string().as_bytes())?
                }
            }
            continue;
        }
        let (done, result) = mpsc::channel();
        let worker = app.clone();
        let name = command.clone();
        thread::spawn(move || {
            let _ = done.send(dispatch(&worker, &name, &args));
        });
        // Exports and Vault copies take a while; keep the other side waiting.
        let reply = loop {
            match result.recv_timeout(Duration::from_secs(15)) {
                Ok(Ok(value)) => break json!({"ok": value}),
                Ok(Err(e)) if e == UNSUPPORTED => break unsupported(),
                Ok(Err(e)) => break json!({"err": e}),
                Err(mpsc::RecvTimeoutError::Timeout) => channel.send_large(br#"{"wait":true}"#)?,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break json!({"err": "The other computer could not finish that."})
                }
            }
        };
        channel.send_large(reply.to_string().as_bytes())?;
        if matches!(
            command.as_str(),
            "manage" | "favorite" | "undo" | "export_clip" | "trim_clip" | "rename_game"
        ) {
            desktop::library_changed(app);
        }
    }
}

pub fn unsupported() -> Value {
    json!({
        "err": "Update Clipdeck on the computer that keeps your clips to use this.",
        "code": UNSUPPORTED,
    })
}

fn dispatch(app: &tauri::AppHandle, command: &str, args: &Value) -> Result<Value, String> {
    let state = || app.state::<Session>();
    let id = || args["id"].as_i64().ok_or("Missing clip");
    let text = |key: &str| args[key].as_str().unwrap_or_default().to_owned();
    let number = |key: &str| args[key].as_f64().unwrap_or_default();
    let flag = |key: &str| args[key].as_bool().unwrap_or_default();
    fn out<T: serde::Serialize>(value: T) -> Result<Value, String> {
        serde_json::to_value(value).map_err(|e| e.to_string())
    }
    match command {
        "browse" => out(library::browse(state(), text("query"), text("view"))?),
        "thumbnail" => out(block_on(thumbnail::thumbnail(
            app.clone(),
            state(),
            id()?,
            Some(flag("large")),
        ))?),
        "categories" => out(library::categories(state())),
        "info" => {
            let path = library::selected(&state(), id()?).map_err(|e| e.to_string())?;
            let size = path.metadata().map_err(|e| e.to_string())?.len();
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            out(json!({"name": name, "size": size}))
        }
        "favorite" => out(library::favorite(state(), id()?)?),
        "manage" => {
            let action = text("action");
            if action == "delete" && !preferences::enabled(&state().data, "remote_delete") {
                return Err("Deleting from other computers is turned off there".into());
            }
            if !ACTIONS.contains(&action.as_str()) {
                return Err(UNSUPPORTED.into());
            }
            out(block_on(actions::manage(
                state(),
                id()?,
                action,
                text("value"),
            ))?)
        }
        "frame_interval" => out(block_on(library::frame_interval(
            state(),
            app.clone(),
            id()?,
        ))?),
        "track_mix" => {
            let paths = block_on(tracks::track_mix(app.clone(), state(), id()?))?;
            let shared = &state().tracks;
            let mut shared = shared.lock().unwrap();
            let tokens: Vec<u64> = paths
                .into_iter()
                .map(|path| {
                    let token = shared.back().map_or(0, |(last, _)| last + 1);
                    shared.push_back((token, PathBuf::from(path)));
                    token
                })
                .collect();
            // Only recent previews stay reachable.
            while shared.len() > 32 {
                shared.pop_front();
            }
            out(tokens)
        }
        "export_clip" => out(block_on(edit::export_clip(
            app.clone(),
            state(),
            id()?,
            pieces(args),
            zoom(args)?,
            text("mode"),
        ))?),
        "export_status" => out(edit::export_status(flag("cancel"))),
        // Trimming removes footage for good, so it follows the same switch as deleting.
        "trim_clip" if !preferences::enabled(&state().data, "remote_delete") => {
            Err("Deleting from other computers is turned off there, so trimming is too".into())
        }
        "trim_clip" => out(block_on(trim::trim_clip(
            app.clone(),
            state(),
            id()?,
            pieces(args),
            zoom(args)?,
            number("length"),
        ))?),
        "rename_game" => out(names::rename_game(state(), text("from"), text("to"))?),
        "crop_detect" => out(block_on(analyze::crop_detect(app.clone(), state(), id()?))?),
        "filmstrip" => out(block_on(analyze::filmstrip(app.clone(), state(), id()?))?),
        "game_icon" => out(art::game_icon(state(), text("game"))),
        "undo" => out(block_on(actions::undo(state()))?),
        "index_library" => out(block_on(library::index_library(app.clone(), state()))?),
        "overview" => out(block_on(library::overview(state()))?),
        "recent" => out(recent(state())?),
        "logs" => out(desktop::logs(state())),
        "health" => out(desktop::health(app.clone(), state())),
        "replay" => out(block_on(obs::replay(state(), flag("save")))?),
        "version" => out(version(&state().data).map_err(|e| e.to_string())?),
        "settings" => Ok(remote_settings::read(&state().data)),
        "set_setting" | "suggest_folders" | "capture_folders" | "test_filename" | "preview"
        | "start" | "stop" | "connect_obs" | "retention" => {
            remote_settings::run(app, command, args)
        }
        _ => Err(UNSUPPORTED.into()),
    }
}

/// The pieces to keep. Computers on an older version send one `start` and `end`.
fn pieces(args: &Value) -> Vec<(f64, f64)> {
    match args.get("pieces") {
        // Sent but unreadable: nothing is kept, which is refused.
        Some(pieces) => serde_json::from_value(pieces.clone()).unwrap_or_default(),
        None => vec![(
            args["start"].as_f64().unwrap_or_default(),
            args["end"].as_f64().unwrap_or_default(),
        )],
    }
}

/// An unreadable zoom is refused rather than ignored: ignoring it would save something else.
fn zoom(args: &Value) -> Result<Option<cuts::Zoom>, String> {
    serde_json::from_value(args["zoom"].clone()).map_err(|e| e.to_string())
}

/// Changes whenever the library does, so the other PC knows when to refresh.
fn version(data: &Path) -> Result<String> {
    let db = clip_core::open_db(&data.join("library.sqlite"))?;
    Ok(db.query_row(
        "SELECT (SELECT count(*)||'.'||coalesce(max(id),0)||'.'||coalesce(sum(favorite),0)||'.'||\
         coalesce(sum(length(path)),0) FROM clips)||'.'||(SELECT count(*) FROM tags)||'.'||\
         (SELECT coalesce(max(id),0)||'.'||coalesce(sum(undone),0) FROM history)||'.'||\
         (SELECT coalesce(sum(duration),0)||'.'||coalesce(sum(length(game)),0) FROM details)",
        [],
        |row| row.get(0),
    )?)
}

fn media(app: &tauri::AppHandle, args: &Value) -> Result<(u64, Vec<u8>)> {
    let state = app.state::<Session>();
    let path = match args["track"].as_u64() {
        Some(token) => state
            .tracks
            .lock()
            .unwrap()
            .iter()
            .find(|(known, _)| *known == token)
            .map(|(_, path)| path.clone())
            .context("Audio track expired")?,
        None => library::selected(&state, args["id"].as_i64().context("Missing clip")?)?,
    };
    read_slice(
        &path,
        args["offset"].as_u64().unwrap_or(0),
        args["len"].as_u64().unwrap_or(SLICE),
    )
}

/// Part of a file, with the file's full size.
pub fn read_slice(path: &Path, offset: u64, len: u64) -> Result<(u64, Vec<u8>)> {
    let mut file = fs::File::open(path)?;
    let total = file.metadata()?.len();
    file.seek(SeekFrom::Start(offset.min(total)))?;
    let mut bytes = Vec::new();
    file.take(len.min(SLICE)).read_to_end(&mut bytes)?;
    Ok((total, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Old and new versions meet on this. Changing it strands installed copies.
    #[test]
    fn the_first_words_never_change() {
        assert_eq!(HELLO, "clipdeck/1 ");
        assert_eq!(unsupported()["code"], "unsupported");
        // Commands may be added, never removed or renamed.
        for command in [
            "browse",
            "thumbnail",
            "categories",
            "info",
            "favorite",
            "manage",
            "frame_interval",
            "track_mix",
            "export_clip",
            "export_status",
            "crop_detect",
            "filmstrip",
            "game_icon",
            "undo",
            "overview",
            "health",
            "version",
            "media",
            "settings",
            "set_setting",
            "suggest_folders",
            "capture_folders",
            "test_filename",
            "preview",
            "start",
            "stop",
            "connect_obs",
            "retention",
        ] {
            assert!(COMMANDS.contains(&command), "{command}");
        }
    }

    /// A newer viewer hides whatever is not listed, so nothing may be left out.
    #[test]
    fn everything_answered_is_listed() {
        let source = include_str!("share.rs");
        let start = source.find("fn dispatch(").unwrap();
        let end = source[start..].find("fn version(").unwrap();
        let answered: Vec<&str> = source[start..start + end]
            .lines()
            .filter_map(|line| line.strip_prefix("        \""))
            .filter_map(|line| line.split_once("\" =>"))
            .map(|(name, _)| name)
            .collect();
        assert!(answered.len() >= 18, "{answered:?}");
        for command in answered {
            assert!(COMMANDS.contains(&command), "{command}");
        }
    }
}
