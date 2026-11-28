use super::*;
use std::{
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    sync::atomic::{AtomicBool, Ordering},
};
#[derive(Default)]
pub struct Service {
    active: AtomicBool,
    message: Mutex<String>,
    peers: Mutex<HashMap<IpAddr, (String, std::time::Instant)>>,
    pub game: Mutex<String>,
}
#[tauri::command]
pub fn status(app: tauri::AppHandle) -> String {
    let state = app.state::<Session>();
    let text = state.peer.message.lock().unwrap().clone();
    if text.is_empty() {
        "Companion offline".into()
    } else {
        text
    }
}
#[tauri::command]
pub fn devices(app: tauri::AppHandle) -> String {
    let state = app.state::<Session>();
    let peers = state.peer.peers.lock().unwrap();
    let mut rows = vec![status(app.clone())];
    for (ip, (name, seen)) in peers
        .iter()
        .filter(|(_, (_, t))| t.elapsed() < Duration::from_secs(180))
    {
        rows.push(format!(
            "{name} ({ip}), seen {}s ago",
            seen.elapsed().as_secs()
        ));
    }
    rows.join("\n")
}
fn message(app: &tauri::AppHandle, text: String) {
    let state = app.state::<Session>();
    desktop::record(&state.data, &text);
    *state.peer.message.lock().unwrap() = text;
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
            if let Err(e) = listen(&handle) {
                message(&handle, format!("Companion: {e:#}"));
            }
            handle
                .state::<Session>()
                .peer
                .active
                .store(false, Ordering::Release);
        });
    }
    status(app)
}
fn listen(app: &tauri::AppHandle) -> Result<()> {
    let ip = splice_peer::private_addresses()?
        .into_iter()
        .next()
        .context("Set your home network to Private in Windows Settings and try again")?;
    let listener = TcpListener::bind((ip, splice_peer::PORT))?;
    let udp = UdpSocket::bind((ip, splice_peer::PORT))?;
    let handle = app.clone();
    thread::spawn(move || {
        let _ = splice_peer::reply(udp, |remote, name| {
            let IpAddr::V4(remote4) = remote else {
                return false;
            };
            if !splice_peer::interfaces()
                .is_ok_and(|v| v.iter().any(|i| i.ip == ip && i.contains(remote4)))
            {
                return false;
            }
            let state = handle.state::<Session>();
            let mut peers = state.peer.peers.lock().unwrap();
            peers.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(180));
            if peers.len() < 64 {
                peers.insert(remote, (name.to_owned(), std::time::Instant::now()));
            }
            true
        });
    });
    loop {
        message(app, format!("Waiting for companion on {ip}"));
        let (socket, addr) = listener.accept()?;
        if let Err(e) = session(app, socket) {
            desktop::record(&app.state::<Session>().data, &format!("Peer {addr}: {e}"));
        }
        app.state::<Session>().peer.game.lock().unwrap().clear();
    }
}
fn session(app: &tauri::AppHandle, socket: TcpStream) -> Result<()> {
    let addr = socket.local_addr()?.ip();
    let remote = socket.peer_addr()?;
    let private = || -> Result<()> {
        ensure!(
            matches!((addr,remote.ip()),(IpAddr::V4(ip),IpAddr::V4(peer)) if splice_peer::interfaces()?.iter().any(|i|i.ip==ip&&i.contains(peer))),
            "Interface is no longer Private"
        );
        Ok(())
    };
    private()?;
    let data = app.state::<Session>().data.join("peer");
    let mut chan = splice_peer::pair(socket, &data, false, |code| {
        rfd::MessageDialog::new()
            .set_title("Pair gaming PC")
            .set_description(format!("Does {remote} show the same code?\n\n{code}"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    })?;
    message(app, format!("Companion connected: {remote}"));
    loop {
        let bytes = chan.read()?;
        private()?;
        let command = std::str::from_utf8(&bytes)?;
        if command == "save" {
            let client = app.state::<Session>().client.lock().unwrap().clone();
            if let Some(c) = client {
                tauri::async_runtime::block_on(c.replay_buffer().save())?;
            }
        } else if let Some(game) = command.strip_prefix("game:") {
            *app.state::<Session>().peer.game.lock().unwrap() =
                game.chars().filter(|c| !c.is_control()).take(128).collect();
        }
        chan.write(b"ok")?;
    }
}
