use super::*;
use std::{
    collections::HashSet,
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
#[derive(Default)]
pub struct Service {
    active: AtomicBool,
    message: Mutex<String>,
    /// Computers connected for game reports, by connection number.
    live: Mutex<HashMap<u64, Live>>,
    pub game: Mutex<String>,
}
struct Live {
    key: String,
    game: String,
    at: std::time::Instant,
}
/// The most recent game any connected computer is in. A computer that is only watching
/// reports its browser or this app, which are not games and never take over.
fn current_game(live: &HashMap<u64, Live>) -> String {
    live.values()
        .filter(|l| !l.game.is_empty())
        .max_by_key(|l| l.at)
        .map(|l| l.game.clone())
        .unwrap_or_default()
}
/// What is remembered about each trusted computer.
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Computer {
    pub key: String,
    pub name: String,
    pub version: String,
    pub seen: i64,
    pub online: bool,
    pub removed: bool,
}
/// Trust files are named by a 64 digit key; anything else in the folder is not one.
fn is_key(name: &str) -> bool {
    name.len() == 64 && name.chars().all(|c| c.is_ascii_hexdigit())
}
fn removed(data: &Path) -> PathBuf {
    data.join("peer").join(clip_peer::REMOVED)
}
fn trusted(data: &Path) -> PathBuf {
    data.join("peer").join(clip_peer::TRUSTED)
}
/// Records what a connected computer said about itself.
fn remember(data: &Path, key: &str, about: &str) {
    let path = trusted(data).join(key);
    let mut known: Computer = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let said: Computer = serde_json::from_str(about).unwrap_or_default();
    let clean = |text: &str| text.chars().filter(|c| !c.is_control()).take(64).collect();
    if !said.name.is_empty() {
        known.name = clean(&said.name);
    }
    if !said.version.is_empty() {
        known.version = clean(&said.version);
    }
    known.key = key.to_owned();
    known.seen = chrono::Utc::now().timestamp();
    // Never creates the file: a computer removed meanwhile must stay removed.
    if let Ok(bytes) = serde_json::to_vec(&known) {
        if let Ok(mut file) = fs::OpenOptions::new().write(true).truncate(true).open(path) {
            let _ = std::io::Write::write_all(&mut file, &bytes);
        }
    }
}
pub fn trusted_computers(app: &tauri::AppHandle) -> Vec<Computer> {
    let state = app.state::<Session>();
    let _ = clip_peer::adopt_single_pairing(&state.data.join("peer"));
    let live: Vec<String> = state
        .peer
        .live
        .lock()
        .unwrap()
        .values()
        .map(|l| l.key.clone())
        .collect();
    let now = chrono::Utc::now().timestamp();
    let entries = |folder: PathBuf| fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<Computer> = entries(trusted(&state.data))
        .chain(entries(removed(&state.data)))
        .filter_map(|entry| {
            let key = entry.file_name().into_string().ok().filter(|k| is_key(k))?;
            let gone = entry.path().starts_with(removed(&state.data));
            let mut computer: Computer = fs::read(entry.path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            computer.removed = gone;
            // Every connected computer holds a link open. The few seconds after cover
            // that link being made again.
            computer.online = !gone && (live.contains(&key) || now - computer.seen < 25);
            computer.key = key;
            Some(computer)
        })
        .collect();
    found.sort_by(|a, b| b.online.cmp(&a.online).then(a.name.cmp(&b.name)));
    found
}
/// Stops trusting a computer, and refuses it until it is allowed again.
pub fn forget(data: &Path, key: &str) -> Result<()> {
    ensure!(is_key(key), "Unknown computer");
    fs::create_dir_all(removed(data))?;
    fs::rename(trusted(data).join(key), removed(data).join(key))?;
    Ok(())
}
/// Lets a removed computer ask again.
pub fn allow(data: &Path, key: &str) -> Result<()> {
    ensure!(is_key(key), "Unknown computer");
    fs::remove_file(removed(data).join(key))?;
    Ok(())
}
#[tauri::command]
pub fn status(app: tauri::AppHandle) -> String {
    let state = app.state::<Session>();
    let text = state.peer.message.lock().unwrap().clone();
    if text.is_empty() {
        "Not sharing".into()
    } else {
        text
    }
}
fn message(app: &tauri::AppHandle, text: String) {
    let state = app.state::<Session>();
    let mut current = state.peer.message.lock().unwrap();
    if *current == text {
        return;
    }
    desktop::record(&state.data, &text);
    *current = text;
    drop(current);
    desktop::notify_state(app);
}
#[tauri::command]
pub fn enable(app: tauri::AppHandle) -> String {
    if !app
        .state::<Session>()
        .peer
        .active
        .swap(true, Ordering::AcqRel)
    {
        let handle = app.clone();
        thread::spawn(move || {
            // Keep trying, so changing the network to Private is enough to recover.
            loop {
                let result = match loopback_test_port() {
                    Some(port) => listen_loopback(&handle, port),
                    None => listen(&handle),
                };
                if let Err(e) = result {
                    message(&handle, format!("Sharing: {e:#}"));
                }
                thread::sleep(Duration::from_secs(10));
            }
        });
    }
    status(app)
}
/// Set only by the UI test, which runs both apps on this PC. Never listens off-machine.
fn loopback_test_port() -> Option<u16> {
    std::env::var_os("CLIP_MANAGER_SMOKE_DATA")?;
    std::env::var("CLIPDECK_TEST_PORT").ok()?.parse().ok()
}
fn listen_loopback(app: &tauri::AppHandle, port: u16) -> Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    message(app, "Ready for other computers".into());
    loop {
        let (socket, _) = listener.accept()?;
        handle_connection(app, socket);
    }
}
/// Each connection runs on its own thread: one for game reports, more for browsing.
fn handle_connection(app: &tauri::AppHandle, socket: TcpStream) {
    // Each computer uses one game link and a few browsing connections.
    static OPEN: AtomicUsize = AtomicUsize::new(0);
    if OPEN.fetch_add(1, Ordering::AcqRel) >= 96 {
        OPEN.fetch_sub(1, Ordering::AcqRel);
        return;
    }
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            OPEN.fetch_sub(1, Ordering::AcqRel);
        }
    }
    let slot = Slot;
    let app = app.clone();
    thread::spawn(move || {
        let _slot = slot;
        let addr = socket.peer_addr().ok();
        if let Err(e) = session(&app, socket) {
            let ended = e.to_string();
            // Idle browsing connections close by timing out, which is not a fault.
            if !ended.contains("os error 10060") && !ended.contains("failed to fill") {
                desktop::record(
                    &app.state::<Session>().data,
                    &format!("Peer {addr:?}: {ended}"),
                );
            }
        }
    });
}
#[cfg(windows)]
const PUBLIC: &str = "Sharing: this network is set to Public. Change it to Private in Windows \
    settings.";
#[cfg(target_os = "macos")]
const PUBLIC: &str = "Sharing: this Mac is not on a home network. Join the same network as your \n    other computers.";
#[cfg(target_os = "linux")]
const PUBLIC: &str = "Sharing: this computer is not on a home network. Join the same network as your other computers.";
/// Listens on every Private network, so VPN or virtual adapters cannot hide the real one.
/// Keeps looking, because addresses change: after sleep, a new router lease, or a cable
/// plugged in once the app is already running. What is open stays open, and each connection
/// is still checked against the networks that are Private at that moment.
fn listen(app: &tauri::AppHandle) -> Result<()> {
    let mut listening = HashSet::new();
    loop {
        // A question Windows cannot answer just now must not disturb what is already open.
        let addresses = match clip_peer::private_addresses() {
            Ok(addresses) => addresses,
            Err(e) => {
                if listening.is_empty() {
                    message(app, format!("Sharing: {e:#}"));
                }
                thread::sleep(Duration::from_secs(10));
                continue;
            }
        };
        let mut failure = None;
        for ip in &addresses {
            if listening.contains(ip) {
                continue;
            }
            let opened = TcpListener::bind((*ip, clip_peer::PORT))
                .and_then(|tcp| Ok((tcp, UdpSocket::bind((*ip, clip_peer::PORT))?)));
            match opened {
                Ok((listener, udp)) => {
                    listening.insert(*ip);
                    let (app, ip) = (app.clone(), *ip);
                    thread::spawn(move || serve(&app, ip, listener, udp));
                }
                Err(e) => failure = Some(e),
            }
        }
        match failure {
            _ if addresses.iter().any(|ip| listening.contains(ip)) => {
                message(app, "Ready for other computers".into())
            }
            Some(e) => message(app, format!("Sharing: {e}")),
            None => message(app, PUBLIC.into()),
        }
        thread::sleep(Duration::from_secs(10));
    }
}
fn serve(app: &tauri::AppHandle, ip: std::net::Ipv4Addr, listener: TcpListener, udp: UdpSocket) {
    thread::spawn(move || {
        // Answer anyone on this Private network who is looking; trust comes later.
        let _ = clip_peer::reply(udp, |remote, _| {
            let IpAddr::V4(remote) = remote else {
                return false;
            };
            private_interfaces().is_ok_and(|v| v.iter().any(|i| i.ip == ip && i.contains(remote)))
        });
    });
    let mut failing = false;
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                failing = false;
                handle_connection(app, socket);
            }
            Err(e) => {
                if !failing {
                    desktop::record(
                        &app.state::<Session>().data,
                        &format!("Sharing on {ip}: {e}"),
                    );
                    failing = true;
                }
                thread::sleep(Duration::from_secs(1));
            }
        }
    }
}
/// Remembered for a moment, so a burst of requests asks Windows once. A failed question is
/// not remembered, and never counts as Private.
pub fn private_interfaces() -> Result<Vec<clip_peer::Interface>> {
    static CACHE: Mutex<Option<(std::time::Instant, Vec<clip_peer::Interface>)>> = Mutex::new(None);
    if let Some((read, found)) = CACHE.lock().unwrap().as_ref() {
        if read.elapsed() < Duration::from_secs(5) {
            return Ok(found.clone());
        }
    }
    let found = clip_peer::interfaces()?;
    *CACHE.lock().unwrap() = Some((std::time::Instant::now(), found.clone()));
    Ok(found)
}
fn session(app: &tauri::AppHandle, socket: TcpStream) -> Result<()> {
    let addr = socket.local_addr()?.ip();
    let remote = socket.peer_addr()?;
    let test = loopback_test_port().is_some() && remote.ip().is_loopback();
    let private = || -> Result<()> {
        ensure!(
            test || matches!((addr,remote.ip()),(IpAddr::V4(ip),IpAddr::V4(peer)) if private_interfaces()?.iter().any(|i|i.ip==ip&&i.contains(peer))),
            "Interface is no longer Private"
        );
        Ok(())
    };
    private()?;
    let data = app.state::<Session>().data.join("peer");
    let mut chan = clip_peer::pair(socket, &data, false, |code| {
        if test {
            return true;
        }
        // Never stack pairing questions: anything arriving meanwhile is refused.
        static ASKING: Mutex<()> = Mutex::new(());
        let Ok(_one_at_a_time) = ASKING.try_lock() else {
            return false;
        };
        rfd::MessageDialog::new()
            .set_title("Connect a computer")
            .set_description(format!(
                "A computer at {} wants to see your clips.\n\nIt should show this code: {code}\n\nAllow it?",
                remote.ip()
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    })?;
    let key = chan.remote.clone();
    let state = app.state::<Session>();
    let mut bytes = chan.read()?;
    if let Some(about) = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|t| t.strip_prefix(share::HELLO))
    {
        remember(&state.data, &key, about);
        // Removing a computer must also end what it already has open.
        let file = trusted(&state.data).join(&key);
        return share::serve(app, chan, &|| {
            ensure!(file.is_file(), "This computer was removed");
            private()
        });
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    state.peer.live.lock().unwrap().insert(
        id,
        Live {
            key: key.clone(),
            game: String::new(),
            at: std::time::Instant::now(),
        },
    );
    desktop::notify_state(app);
    // The game report connection: tidy up when it ends, however it ends.
    let result = (|| -> Result<()> {
        loop {
            private()?;
            ensure!(
                trusted(&state.data).join(&key).is_file(),
                "This computer was removed"
            );
            let command = std::str::from_utf8(&bytes)?;
            // Anything unknown is simply acknowledged, so newer computers still work.
            if command == "save" {
                let client = state.client.lock().unwrap().clone();
                if let Some(c) = client {
                    tauri::async_runtime::block_on(c.replay_buffer().save())?;
                }
            } else if let Some(game) = command.strip_prefix("game:") {
                let game: String = game.chars().filter(|c| !c.is_control()).take(128).collect();
                let mut live = state.peer.live.lock().unwrap();
                if let Some(one) = live.get_mut(&id) {
                    one.game = if clip_core::events::is_game(&game) {
                        // Earlier versions send the program's name; give it the proper one.
                        clip_core::games::choose_name(&game, &[])
                    } else {
                        String::new()
                    };
                    one.at = std::time::Instant::now();
                }
                *state.peer.game.lock().unwrap() = current_game(&live);
            } else if let Some(about) = command.strip_prefix("hello:") {
                remember(&state.data, &key, about);
            }
            chan.write(b"ok")?;
            bytes = chan.read()?;
        }
    })();
    {
        let mut live = state.peer.live.lock().unwrap();
        live.remove(&id);
        *state.peer.game.lock().unwrap() = current_game(&live);
    }
    remember(&state.data, &key, "{}");
    desktop::notify_state(app);
    result
}
