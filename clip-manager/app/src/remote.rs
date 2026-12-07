//! A computer that watches another's library. The same screens, with each command
//! carried across. Files come over only when they are watched or needed here.
use super::*;
use serde_json::{json, Value};
use std::{
    io::Write,
    net::{SocketAddr, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use tauri::{
    http,
    ipc::{Invoke, InvokeBody},
    AppHandle,
};

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// When the library computer last answered anything at all.
static LAST_ANSWER: Mutex<Option<Instant>> = Mutex::new(None);

fn answered() {
    *LAST_ANSWER.lock().unwrap() = Some(Instant::now());
}

/// Whether it has answered lately, which means a missed look was only a busy moment.
fn answering() -> bool {
    LAST_ANSWER
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < Duration::from_secs(20))
}
/// What the library computer said about itself when it was last reached.
static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Library {
    pub version: String,
    pub commands: Vec<String>,
}

pub fn library() -> Option<Library> {
    LIBRARY.lock().unwrap().clone()
}
static POOL: Mutex<Vec<(clip_peer::Channel, Instant)>> = Mutex::new(Vec::new());
/// The web view reaches the app's own `clipdeck` scheme at this address. WebView2 uses
/// http://<scheme>.localhost; macOS's web view uses the scheme itself.
#[cfg(windows)]
const MEDIA: &str = "http://clipdeck.localhost/";
#[cfg(not(any(windows, target_os = "linux")))]
const MEDIA: &str = "clipdeck://localhost/";

/// Where the web view finds this app's clips. Linux's web view cannot stream from an
/// app-defined scheme, so it gets a loopback web server instead (see media_server.rs).
fn media_root(app: &AppHandle) -> String {
    #[cfg(target_os = "linux")]
    {
        crate::media_server::base(app)
            .map(|base| format!("{base}/"))
            .unwrap_or_default()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        MEDIA.to_owned()
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Set only by the UI test, which runs both apps on this PC.
fn test_address() -> Option<SocketAddr> {
    std::env::var_os("CLIP_MANAGER_SMOKE_DATA")?;
    std::env::var("CLIPDECK_TEST_REMOTE").ok()?.parse().ok()
}

/// Whether this computer watches another one. Decided at start, or at first launch.
pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::Relaxed);
}

pub fn testing() -> bool {
    test_address().is_some()
}

pub fn begin(app: &AppHandle) {
    if test_address().is_none() {
        agent::start(app);
    }
    let app = app.clone();
    thread::spawn(move || watch_for_changes(app));
}

static REACHED: AtomicBool = AtomicBool::new(false);
/// Whether the last look at the library computer got an answer.
pub fn reachable() -> bool {
    REACHED.load(Ordering::Relaxed)
}

/// One missed answer is a hiccup; this many in a row is a lost connection.
const MISSES: u32 = 3;

/// What one look at the library computer means for the screens: whether it counts as
/// reachable now, and whether they should reload.
#[derive(Default)]
struct Link {
    seen: String,
    misses: u32,
    up: bool,
}
impl Link {
    fn look(&mut self, answer: Option<String>) -> bool {
        match answer {
            Some(now) => {
                // Also reload on coming back, for screens that failed while it was away.
                let reload = !self.up || now != self.seen;
                (self.up, self.misses, self.seen) = (true, 0, now);
                reload
            }
            None => {
                self.misses += 1;
                let lost = self.up && self.misses >= MISSES;
                if lost {
                    self.up = false;
                }
                lost
            }
        }
    }
}

fn watch_for_changes(app: AppHandle) {
    let mut link = Link::default();
    loop {
        let answer = call(&app, "version", json!({}))
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned));
        // Video and thumbnails are coming back, so the connection is fine.
        let answer = match answer {
            None if answering() => link.seen.clone().into(),
            other => other,
        };
        let reload = link.look(answer);
        REACHED.store(link.up, Ordering::Relaxed);
        if reload {
            desktop::library_changed(&app);
        }
        // Look again sooner while something is wrong.
        let wait = if link.up && link.misses == 0 { 8 } else { 3 };
        thread::sleep(Duration::from_secs(wait));
    }
}

fn connect(app: &AppHandle) -> Result<clip_peer::Channel> {
    let data = app.state::<Session>().data.clone();
    let test = test_address();
    let address = match test {
        Some(address) => address,
        None => {
            let ip = agent::saved_address(&data).context(
                "Not connected yet. Keep Clipdeck open on the computer that has your clips.",
            )?;
            let interfaces = peer::private_interfaces()?;
            ensure!(!interfaces.is_empty(), agent::PUBLIC_NETWORK);
            ensure!(
                interfaces.iter().any(|i| i.contains(ip)),
                "The computer with your clips is not on this network"
            );
            SocketAddr::from((ip, clip_peer::PORT))
        }
    };
    let socket = TcpStream::connect_timeout(&address, Duration::from_secs(4))
        .context("The computer with your clips is not answering. Is Clipdeck open there?")?;
    // Pairing happens once, in the background; this connection never asks.
    let mut chan = clip_peer::pair(socket, &data.join("peer"), true, |_| test.is_some())?;
    chan.write(format!("{}{}", share::HELLO, about()).as_bytes())?;
    // Any version is accepted; its list of commands says what it can do.
    *LIBRARY.lock().unwrap() = Some(serde_json::from_slice(&chan.read()?).unwrap_or_default());
    // The other side speaks at least every 15 seconds, even in the middle of a long job.
    // Longer silence means it is asleep or gone, and waiting would freeze the screens.
    chan.set_read_timeout(Duration::from_secs(30))?;
    Ok(chan)
}

/// What this computer says about itself.
pub fn about() -> Value {
    json!({"name": clip_peer::local_name(), "version": env!("CARGO_PKG_VERSION")})
}

/// Limits how many requests are in flight, so a screen of thumbnails does not open
/// dozens of connections.
struct Lane {
    busy: Mutex<usize>,
    free: std::sync::Condvar,
    room: usize,
}
impl Lane {
    const fn new(room: usize) -> Self {
        Lane {
            busy: Mutex::new(0),
            free: std::sync::Condvar::new(),
            room,
        }
    }
    fn enter(&'static self) -> Slot {
        let mut busy = self.busy.lock().unwrap();
        while *busy >= self.room {
            busy = self.free.wait(busy).unwrap();
        }
        *busy += 1;
        Slot(self)
    }
}
struct Slot(&'static Lane);
impl Drop for Slot {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap() -= 1;
        self.0.free.notify_one();
    }
}
/// Screens and thumbnails.
static REQUESTS: Lane = Lane::new(5);
/// Video and audio have their own room, so a screen of thumbnails cannot stall playback.
static VIDEO: Lane = Lane::new(3);

/// An idle connection from the pool, or a new one. The other side drops idle ones.
fn channel(app: &AppHandle) -> Result<(clip_peer::Channel, bool)> {
    let mut pool = POOL.lock().unwrap();
    while let Some((chan, used)) = pool.pop() {
        if used.elapsed() < Duration::from_secs(45) {
            return Ok((chan, true));
        }
    }
    drop(pool);
    Ok((connect(app)?, false))
}

fn keep(chan: clip_peer::Channel) {
    let mut pool = POOL.lock().unwrap();
    if pool.len() < 8 {
        pool.push((chan, Instant::now()));
    }
}

fn exchange(chan: &mut clip_peer::Channel, request: &Value) -> Result<Value> {
    chan.send_large(request.to_string().as_bytes())?;
    loop {
        let reply: Value = serde_json::from_slice(&chan.receive_large(64 << 20)?)?;
        if reply.get("wait").is_none() {
            return Ok(reply);
        }
    }
}

/// Runs a command on the streaming PC. Only commands that change nothing are retried.
pub fn call(app: &AppHandle, command: &str, args: Value) -> Result<Value, String> {
    let repeatable = !matches!(
        command,
        "manage"
            | "favorite"
            | "undo"
            | "export_clip"
            | "trim_clip"
            | "rename_game"
            | "replay"
            | "index_library"
            | "set_setting"
            | "preview"
            | "start"
            | "stop"
            | "connect_obs"
            | "retention"
    );
    let request = json!({"cmd": command, "args": args});
    // An export can run for minutes; it must not hold up browsing.
    let _slot =
        (!matches!(command, "export_clip" | "trim_clip" | "version")).then(|| REQUESTS.enter());
    let attempt = |fresh: bool| -> Result<(Value, bool)> {
        let (mut chan, reused) = if fresh {
            (connect(app)?, false)
        } else {
            channel(app)?
        };
        match exchange(&mut chan, &request) {
            Ok(reply) => {
                answered();
                keep(chan);
                Ok((reply, reused))
            }
            Err(e) if reused && repeatable => {
                let mut chan = connect(app)?;
                let reply = exchange(&mut chan, &request).context(e)?;
                keep(chan);
                Ok((reply, false))
            }
            Err(e) => Err(e),
        }
    };
    // A change is only ever sent on a new connection, so a stale one cannot half-send it.
    let (reply, _) = attempt(!repeatable).map_err(|e| format!("{e:#}"))?;
    match reply.get("err").and_then(Value::as_str) {
        // A newer app here, an older one there: say what to do about it.
        _ if reply["code"] == share::UNSUPPORTED => Err(share::unsupported()["err"]
            .as_str()
            .unwrap_or_default()
            .to_owned()),
        Some(error) => Err(error.to_owned()),
        None => Ok(reply["ok"].clone()),
    }
}

fn slice(app: &AppHandle, args: Value) -> Result<(u64, Vec<u8>)> {
    let request = json!({"cmd": "media", "args": args});
    let once = |chan: &mut clip_peer::Channel| -> Result<(u64, Vec<u8>)> {
        let header = exchange(chan, &request)?;
        if let Some(error) = header["err"].as_str() {
            anyhow::bail!("{error}");
        }
        let total = header["ok"]["total"].as_u64().context("Missing size")?;
        Ok((total, chan.receive_large(share::SLICE as usize + 1024)?))
    };
    let _slot = VIDEO.enter();
    let (mut chan, reused) = channel(app)?;
    let result = match once(&mut chan) {
        Err(_) if reused => {
            chan = connect(app)?;
            once(&mut chan)
        }
        other => other,
    }?;
    keep(chan);
    Ok(result)
}

fn kind(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "m4a" => "audio/mp4",
        "avi" => "video/x-msvideo",
        "ts" => "video/mp2t",
        _ => "video/mp4",
    }
}

/// Reads `bytes=start-end`. Replies are capped so a video is fetched a piece at a time.
fn range(header: Option<&str>) -> (u64, u64) {
    let parsed = header
        .and_then(|h| h.strip_prefix("bytes="))
        .and_then(|h| h.split_once('-'));
    let Some((start, end)) = parsed else {
        return (0, share::SLICE);
    };
    let start = start.parse().unwrap_or(0);
    let len = end
        .parse::<u64>()
        .ok()
        .map_or(share::SLICE, |end| end.saturating_sub(start) + 1);
    (start, len.min(share::SLICE))
}

/// Serves `/clip/<id>.<ext>` and `/track/<number>.m4a` to the video and audio elements.
pub fn media_response(app: &AppHandle, request: http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let fail = |code: u16| {
        http::Response::builder()
            .status(code)
            .body(Vec::new())
            .unwrap_or_default()
    };
    if !active() {
        return fail(404);
    }
    let path = request.uri().path().trim_start_matches('/');
    let Some((group, file)) = path.split_once('/') else {
        return fail(404);
    };
    let Some(Ok(number)) = file.split('.').next().map(str::parse::<i64>) else {
        return fail(404);
    };
    let header = request.headers().get("range").and_then(|v| v.to_str().ok());
    let (start, len) = range(header);
    let mut args = json!({"offset": start, "len": len});
    args[if group == "track" { "track" } else { "id" }] = json!(number);
    match slice(app, args) {
        Ok((total, bytes)) if !bytes.is_empty() => {
            let last = start + bytes.len() as u64 - 1;
            http::Response::builder()
                .status(206)
                .header("Content-Type", kind(file))
                .header("Accept-Ranges", "bytes")
                .header("Content-Range", format!("bytes {start}-{last}/{total}"))
                .header("Content-Length", bytes.len())
                .body(bytes)
                .unwrap_or_default()
        }
        Ok(_) => fail(416),
        Err(e) => {
            desktop::record(&app.state::<Session>().data, &format!("Playback: {e:#}"));
            fail(502)
        }
    }
}

fn downloads() -> Result<PathBuf> {
    if test_address().is_some() {
        let data = std::env::var_os("CLIP_MANAGER_SMOKE_DATA").context("test data")?;
        return Ok(PathBuf::from(data).join("downloads"));
    }
    #[cfg(target_os = "macos")]
    return Ok(mac::movies()?.join("Clipdeck"));
    #[cfg(target_os = "linux")]
    return Ok(linux::videos()?.join("Clipdeck"));
    #[cfg(windows)]
    {
        let home = std::env::var_os("USERPROFILE").context("Missing user folder")?;
        Ok(PathBuf::from(home).join("Videos").join("Clipdeck"))
    }
}

/// Copies a clip to this PC, or reuses the copy already here.
fn download(app: &AppHandle, id: i64) -> Result<PathBuf> {
    let info = call(app, "info", json!({ "id": id })).map_err(anyhow::Error::msg)?;
    let name = info["name"].as_str().context("Missing name")?;
    let size = info["size"].as_u64().context("Missing size")?;
    // The name comes from the other PC: it must stay a plain file name.
    ensure!(
        clip_core::profile::valid_label(name) && clip_core::video(Path::new(name)),
        "That file name cannot be saved here"
    );
    let dir = downloads()?;
    fs::create_dir_all(&dir)?;
    let (stem, ext) = name.rsplit_once('.').context("Missing extension")?;
    // A same-named, same-sized file with another clip's number gets its own copy.
    let dest = dir.join(format!("{stem} [{id}].{ext}"));
    if dest.metadata().is_ok_and(|m| m.len() == size) {
        return Ok(dest);
    }
    let mut stage = tempfile::Builder::new()
        .suffix(".partial")
        .tempfile_in(&dir)?;
    let mut offset = 0;
    while offset < size {
        let (total, bytes) = slice(
            app,
            json!({"id": id, "offset": offset, "len": share::SLICE}),
        )?;
        ensure!(
            total == size && !bytes.is_empty(),
            "The clip changed while downloading. Try again."
        );
        stage.write_all(&bytes)?;
        offset += bytes.len() as u64;
    }
    stage.as_file().sync_all()?;
    stage.persist(&dest).map_err(|e| e.error)?;
    Ok(dest)
}

fn on_this_pc(app: &AppHandle, id: i64, action: &str) -> Result<Value, String> {
    let path = download(app, id).map_err(|e| format!("{e:#}"))?;
    match action {
        #[cfg(target_os = "macos")]
        "clipboard" => {
            mac::copy_files(&[&path]).map_err(|e| e.to_string())?;
            Ok(json!("Copied. Paste it wherever you like."))
        }
        #[cfg(target_os = "macos")]
        "reveal" => {
            mac::reveal(&path).map_err(|e| e.to_string())?;
            Ok(json!(""))
        }
        #[cfg(target_os = "linux")]
        "clipboard" => {
            linux::copy_files(&[&path]).map_err(|e| e.to_string())?;
            Ok(json!("Copied. Paste it wherever you like."))
        }
        #[cfg(target_os = "linux")]
        "reveal" => {
            linux::reveal(&path).map_err(|e| e.to_string())?;
            Ok(json!(""))
        }
        #[cfg(windows)]
        "clipboard" => {
            use clipboard_win::{formats::FileList, Clipboard, Setter};
            let _open = Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
            FileList
                .write_clipboard(&[path.to_string_lossy()])
                .map_err(|e| e.to_string())?;
            Ok(json!("Copied. Paste it wherever you like."))
        }
        #[cfg(windows)]
        "reveal" => {
            std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", path.display()))
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(json!(""))
        }
        #[cfg(windows)]
        _ => Ok(json!(format!("Saved on this PC: {}", path.display()))),
        #[cfg(target_os = "macos")]
        _ => Ok(json!(format!("Saved on this Mac: {}", path.display()))),
        #[cfg(target_os = "linux")]
        _ => Ok(json!(format!("Saved on this computer: {}", path.display()))),
    }
}

/// A drag must start while the mouse is held, so only a clip already here can be dragged.
fn drag(app: &AppHandle, id: i64) -> Result<Value, String> {
    let info = call(app, "info", json!({ "id": id }))?;
    let name = info["name"].as_str().unwrap_or_default();
    let (stem, ext) = name.rsplit_once('.').ok_or("Missing extension")?;
    let path = downloads()
        .map_err(|e| e.to_string())?
        .join(format!("{stem} [{id}].{ext}"));
    // The very same video, by name and size, or it is fetched first.
    if !path
        .metadata()
        .is_ok_and(|m| Some(m.len()) == info["size"].as_u64())
    {
        download(app, id).map_err(|e| format!("{e:#}"))?;
        return Err(if cfg!(windows) {
            "Downloaded to this PC. Drag it again to share it."
        } else if cfg!(target_os = "linux") {
            "Downloaded to this computer. Drag it again to share it."
        } else {
            "Downloaded to this Mac. Drag it again to share it."
        }
        .into());
    }
    let handle = app.clone();
    app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window("main") {
            #[cfg(target_os = "linux")]
            let Ok(window) = window.gtk_window() else {
                return;
            };
            let _ = ::drag::start_drag(
                &window,
                ::drag::DragItem::Files(vec![path]),
                ::drag::Image::Raw(include_bytes!("../icons/drag.png").to_vec()),
                |_, _| {},
                Default::default(),
            );
        }
    })
    .map_err(|e| e.to_string())?;
    Ok(Value::Null)
}

fn health(app: &AppHandle) -> Value {
    match call(app, "health", json!({})) {
        Ok(Value::Array(mut parts)) if parts.len() == 4 => {
            parts[2] = json!("Connected");
            Value::Array(parts)
        }
        _ => json!([
            "Watcher unknown",
            "OBS unknown",
            // One failed question does not mean the connection is gone.
            if reachable() {
                "Connected"
            } else {
                "Not connected"
            },
            "No recent clip"
        ]),
    }
}

fn run(app: &AppHandle, command: &str, args: Value) -> Result<Value, String> {
    let id = args["id"].as_i64().unwrap_or_default();
    let root = media_root(app);
    let url = |group: &str, number: i64, ext: &str| format!("{root}{group}/{number}.{ext}");
    match command {
        "preferences" => Ok(preferences::current(
            &app.state::<Session>().data,
            "Clipdeck",
        )),
        // A configured library, so the first-run assistant stays closed here.
        "configuration" => Ok(json!({"source": "", "library": "remote", "options": null})),
        "health" => Ok(health(app)),
        "playback" => {
            let info = call(app, "info", json!({ "id": id }))?;
            let name = info["name"].as_str().unwrap_or_default();
            let ext = name.rsplit('.').next().unwrap_or("mp4").to_lowercase();
            Ok(json!(url("clip", id, &ext)))
        }
        "track_mix" => {
            let tokens = call(app, command, args)?;
            let urls: Vec<String> = tokens
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_i64())
                .map(|t| url("track", t, "m4a"))
                .collect();
            Ok(json!(urls))
        }
        "manage" => match args["action"].as_str() {
            Some(action @ ("clipboard" | "reveal" | "download")) => on_this_pc(app, id, action),
            _ => call(app, command, args),
        },
        "drag_clip" => drag(app, id),
        "startup" => desktop::startup_as("Clipdeck", args["enable"].as_bool().unwrap_or(false))
            .map(Value::from),
        "network_settings" => desktop::network_settings().map(|_| Value::Null),
        "window_fullscreen" => {
            desktop::window_fullscreen(app.clone(), args["on"].as_bool().unwrap_or(false))
                .map(|_| Value::Null)
        }
        "browse" | "categories" | "thumbnail" | "favorite" | "frame_interval" | "export_clip"
        | "export_status" | "trim_clip" | "rename_game" | "game_icon" | "undo"
        | "index_library" | "overview" | "recent" | "logs" | "replay" | "crop_detect"
        | "filmstrip" => call(app, command, args),
        // The library computer's own setup. Its commands keep their names on the way.
        "suggest_folders" | "capture_folders" | "test_filename" | "preview" | "start" | "stop"
        | "connect_obs" | "retention" => call(app, command, args),
        // `configuration` and `set_preference` already mean this computer, so these differ.
        "library_settings" => call(app, "settings", args),
        "set_library_preference" => call(app, "set_setting", args),
        _ => Err("Do this on the computer that keeps your clips".into()),
    }
}

/// Takes the place of the local command handlers on the gaming PC.
pub fn forward(app: AppHandle, invoke: Invoke) {
    let command = invoke.message.command().to_owned();
    let args = match invoke.message.payload() {
        InvokeBody::Json(value) => value.clone(),
        _ => Value::Null,
    };
    let resolver = invoke.resolver;
    thread::spawn(move || match run(&app, &command, args) {
        Ok(value) => resolver.resolve(value),
        Err(error) => resolver.reject(error),
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_missed_answer_does_not_drop_the_connection() {
        let mut link = super::Link::default();
        let at = |v: &str| Some(v.to_owned());
        assert!(!link.look(None), "never reached, nothing to redraw");
        assert!(link.look(at("1")));
        assert!(!link.look(at("1")));
        assert!(!link.look(None));
        assert!(link.up);
        assert!(!link.look(at("1")), "a hiccup redraws nothing");
        assert!(!link.look(None));
        assert!(!link.look(None), "two in a row is still a hiccup");
        assert!(link.look(None), "now it is lost");
        assert!(!link.up);
        assert!(!link.look(None));
        assert!(link.look(at("1")), "back, so reload");
        assert!(link.look(at("2")));
    }

    #[test]
    fn video_requests_are_cut_into_bounded_pieces() {
        let slice = super::share::SLICE;
        assert_eq!(super::range(None), (0, slice));
        assert_eq!(super::range(Some("bytes=100-199")), (100, 100));
        assert_eq!(super::range(Some("bytes=500-")), (500, slice));
        assert_eq!(super::range(Some("bytes=0-999999999")), (0, slice));
        assert_eq!(super::range(Some("nonsense")), (0, slice));
    }
}
