use super::*;
use std::{
    net::{IpAddr, TcpListener, TcpStream, UdpSocket},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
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
                    message(&handle, format!("Companion: {e:#}"));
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
    std::env::var("SPLICE_TEST_PORT").ok()?.parse().ok()
}
fn listen_loopback(app: &tauri::AppHandle, port: u16) -> Result<()> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))?;
    message(app, "Waiting for companion on this PC".into());
    loop {
        let (socket, _) = listener.accept()?;
        handle_connection(app, socket, "Waiting for companion on this PC");
    }
}
/// Each connection runs on its own thread: one for game reports, more for browsing.
fn handle_connection(app: &tauri::AppHandle, socket: TcpStream, waiting: &str) {
    // One game link and a few browsing connections is all a paired PC needs.
    static OPEN: AtomicUsize = AtomicUsize::new(0);
    if OPEN.fetch_add(1, Ordering::AcqRel) >= 12 {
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
    let waiting = waiting.to_owned();
    thread::spawn(move || {
        let _slot = slot;
        let addr = socket.peer_addr().ok();
        if let Err(e) = session(&app, socket, &waiting) {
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
/// Listens on every Private network, so VPN or virtual adapters cannot hide the real one.
fn listen(app: &tauri::AppHandle) -> Result<()> {
    let mut bound = Vec::new();
    let mut failure = None;
    for ip in splice_peer::private_addresses()? {
        match TcpListener::bind((ip, splice_peer::PORT))
            .and_then(|tcp| Ok((ip, tcp, UdpSocket::bind((ip, splice_peer::PORT))?)))
        {
            Ok(sockets) => bound.push(sockets),
            Err(e) => failure = Some(e),
        }
    }
    if bound.is_empty() {
        return match failure {
            Some(e) => Err(e.into()),
            None => Err(anyhow::anyhow!(
                "this network is set to Public. Change it to Private in Windows settings."
            )),
        };
    }
    let addresses: Vec<_> = bound.iter().map(|(ip, ..)| ip.to_string()).collect();
    let waiting = format!("Waiting for companion on {}", addresses.join(", "));
    message(app, waiting.clone());
    let workers: Vec<_> = bound
        .into_iter()
        .map(|(ip, listener, udp)| {
            let app = app.clone();
            let waiting = waiting.clone();
            thread::spawn(move || serve(&app, ip, listener, udp, &waiting))
        })
        .collect();
    for worker in workers {
        match worker.join() {
            Ok(result) => result?,
            Err(_) => anyhow::bail!("The companion listener stopped"),
        }
    }
    Ok(())
}
fn serve(
    app: &tauri::AppHandle,
    ip: std::net::Ipv4Addr,
    listener: TcpListener,
    udp: UdpSocket,
    waiting: &str,
) -> Result<()> {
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
        let (socket, _) = listener.accept()?;
        handle_connection(app, socket, waiting);
    }
}
/// Reading Windows network profiles starts PowerShell, so remember them briefly.
pub fn private_interfaces() -> Result<Vec<splice_peer::Interface>> {
    static CACHE: Mutex<Option<(std::time::Instant, Vec<splice_peer::Interface>)>> =
        Mutex::new(None);
    if let Some((read, found)) = CACHE.lock().unwrap().as_ref() {
        if read.elapsed() < Duration::from_secs(20) {
            return Ok(found.clone());
        }
    }
    // Not held while PowerShell runs, so one slow answer does not stall every connection.
    let found = splice_peer::interfaces()?;
    *CACHE.lock().unwrap() = Some((std::time::Instant::now(), found.clone()));
    Ok(found)
}
fn session(app: &tauri::AppHandle, socket: TcpStream, waiting: &str) -> Result<()> {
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
    let mut chan = splice_peer::pair(socket, &data, false, |code| {
        if test {
            return true;
        }
        // Never stack pairing questions: anything arriving meanwhile is refused.
        static ASKING: Mutex<()> = Mutex::new(());
        let Ok(_one_at_a_time) = ASKING.try_lock() else {
            return false;
        };
        rfd::MessageDialog::new()
            .set_title("Pair gaming PC")
            .set_description(format!("Does {remote} show the same code?\n\n{code}"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    })?;
    let mut bytes = chan.read()?;
    if bytes == share::HELLO.as_bytes() {
        return share::serve(app, chan, &private);
    }
    message(app, format!("Companion connected: {}", remote.ip()));
    // The game report connection: tidy up when it ends, however it ends.
    let result = (|| -> Result<()> {
        loop {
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
            bytes = chan.read()?;
        }
    })();
    app.state::<Session>().peer.game.lock().unwrap().clear();
    message(app, waiting.to_owned());
    result
}
