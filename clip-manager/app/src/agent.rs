//! On a viewing computer: connects to the library computer, reports the game in front and
//! asks for replays with Alt+Shift+F10.
use super::*;
use std::{
    net::{SocketAddr, TcpStream},
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        OnceLock,
    },
};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

enum Action {
    Save,
}
static EVENTS: OnceLock<Sender<Action>> = OnceLock::new();

pub const PUBLIC_NETWORK: &str = "This PC's network is set to Public, so it will not connect. \
    Open Windows Settings > Network & internet > Ethernet (or Wi-Fi) and choose Private network.";

pub fn start(app: &tauri::AppHandle) {
    let (tx, rx) = channel();
    if EVENTS.set(tx).is_err() {
        return;
    }
    let app = app.clone();
    thread::spawn(move || relay(app, rx));
    thread::spawn(observe);
    clip_core::games::watch();
}

pub fn save_replay() {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(Action::Save);
    }
}

/// The hotkey needs a message loop on its own thread.
fn observe() {
    unsafe {
        RegisterHotKey(
            std::ptr::null_mut(),
            1,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            0x79,
        );
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                save_replay();
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The address saved after connecting, or typed by hand. Notepad may add a byte order mark.
pub fn saved_address(data: &Path) -> Option<std::net::Ipv4Addr> {
    let text = fs::read_to_string(data.join("peer").join("library-address.txt")).ok()?;
    text.trim_start_matches('\u{feff}').trim().parse().ok()
}

fn connect(data: &Path) -> Result<clip_peer::Channel> {
    let interfaces = clip_peer::interfaces()?;
    ensure!(!interfaces.is_empty(), PUBLIC_NETWORK);
    let mut peers = Vec::new();
    for interface in &interfaces {
        peers.extend(clip_peer::discover(interface.ip)?);
    }
    if let Some(ip) = saved_address(data) {
        peers.insert(0, (ip, "the other computer".into()));
    }
    for (ip, name) in peers {
        if !interfaces.iter().any(|i| i.contains(ip)) {
            continue;
        }
        let address = SocketAddr::from((ip, clip_peer::PORT));
        let Ok(socket) = TcpStream::connect_timeout(&address, Duration::from_secs(3)) else {
            continue;
        };
        static DECLINED: std::sync::Mutex<Vec<std::net::Ipv4Addr>> =
            std::sync::Mutex::new(Vec::new());
        if DECLINED.lock().unwrap().contains(&ip) {
            continue;
        }
        let paired = clip_peer::pair(socket, &data.join("peer"), true, |code| {
            rfd::MessageDialog::new()
                .set_title("Connect to your clips")
                .set_description(format!("Found {name}.\n\nDoes it show this code: {code}?"))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        });
        let chan = match paired {
            Ok(chan) => chan,
            Err(e) => {
                if e.to_string() == "Pairing declined" {
                    DECLINED.lock().unwrap().push(ip);
                }
                desktop::record(data, &format!("{ip}: {e:#}"));
                continue;
            }
        };
        fs::write(
            data.join("peer").join("library-address.txt"),
            ip.to_string(),
        )?;
        return Ok(chan);
    }
    anyhow::bail!("Looking for the computer with your clips. Keep Clipdeck open there.")
}

fn relay(app: tauri::AppHandle, rx: Receiver<Action>) {
    let data = app.state::<Session>().data.clone();
    loop {
        let result = (|| -> Result<()> {
            let mut chan = connect(&data)?;
            desktop::record(&data, "Connected to the computer with your clips");
            chan.write(format!("hello:{}", remote::about()).as_bytes())?;
            chan.read()?;
            let mut game = clip_core::games::current();
            let mut payload = format!("game:{game}");
            loop {
                chan.write(payload.as_bytes())?;
                chan.read()?;
                let mut quiet = 0;
                payload = loop {
                    match rx.recv_timeout(Duration::from_secs(2)) {
                        Ok(Action::Save) => break "save".into(),
                        Err(RecvTimeoutError::Disconnected) => anyhow::bail!("Observer stopped"),
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    let now = clip_core::games::current();
                    quiet += 2;
                    if now != game {
                        game = now;
                        break format!("game:{game}");
                    }
                    if quiet >= 30 {
                        break "ping".into();
                    }
                };
            }
        })();
        if let Err(e) = result {
            desktop::record(&data, &format!("Game reporting: {e:#}"));
        }
        thread::sleep(Duration::from_secs(8));
        while rx.try_recv().is_ok() {}
    }
}
