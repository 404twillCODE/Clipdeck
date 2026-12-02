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
#[cfg(windows)]
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

enum Action {
    Save,
}
static EVENTS: OnceLock<Sender<Action>> = OnceLock::new();

#[cfg(windows)]
pub const PUBLIC_NETWORK: &str = "This PC's network is set to Public, so it will not connect. \
    Open Windows Settings > Network & internet > Ethernet (or Wi-Fi) and choose Private network.";
/// A Mac has no Private setting; it connects only on home and office networks.
#[cfg(target_os = "macos")]
pub const PUBLIC_NETWORK: &str = "This Mac is not on a home network, so it will not connect. \
    Join the same Wi-Fi or wired network as the computer with your clips.";

/// Linux has no Private setting either, so only home and office addresses are used.
#[cfg(target_os = "linux")]
pub const PUBLIC_NETWORK: &str = "This computer is not on a home network, so it will not connect. \
    Join the same Wi-Fi or wired network as the computer with your clips.";

pub fn start(app: &tauri::AppHandle) {
    let (tx, rx) = channel();
    if EVENTS.set(tx).is_err() {
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    hotkey(app);
    let app = app.clone();
    thread::spawn(move || relay(app, rx));
    #[cfg(windows)]
    thread::spawn(observe);
    clip_core::games::watch();
}

pub fn save_replay() {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(Action::Save);
    }
}

/// Option+Shift+F10, the Mac's Alt+Shift+F10. Needs no extra permission. On Linux it is
/// Alt+Shift+F10 and works only under X11 (or XWayland windows): Wayland lets no program
/// listen for keys while another has focus.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn hotkey(app: &tauri::AppHandle) {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none() {
        return;
    }
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let data = app.state::<Session>().data.clone();
    if let Err(e) = app
        .global_shortcut()
        .on_shortcut("Alt+Shift+F10", |_, _, event| {
            if event.state == ShortcutState::Pressed {
                save_replay();
            }
        })
    {
        desktop::record(&data, &format!("Replay shortcut: {e}"));
    }
}

/// The hotkey needs a message loop on its own thread.
#[cfg(windows)]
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
    let interfaces = peer::private_interfaces()?;
    ensure!(!interfaces.is_empty(), PUBLIC_NETWORK);
    // Straight to where it was last time. Searching takes seconds, so it comes second.
    let known = saved_address(data);
    if let Some(ip) = known {
        if let Some(chan) = reach(data, &interfaces, ip, "the other computer")? {
            return Ok(chan);
        }
    }
    let mut found = Vec::new();
    for interface in &interfaces {
        // One adapter that cannot be searched must not stop the others.
        found.extend(clip_peer::discover(interface.ip).unwrap_or_default());
    }
    for (ip, name) in found {
        if Some(ip) == known {
            continue;
        }
        if let Some(chan) = reach(data, &interfaces, ip, &name)? {
            return Ok(chan);
        }
    }
    anyhow::bail!("Looking for the computer with your clips. Keep Clipdeck open there.")
}

/// A connection to one address, or none if that is not the computer with the clips.
fn reach(
    data: &Path,
    interfaces: &[clip_peer::Interface],
    ip: std::net::Ipv4Addr,
    name: &str,
) -> Result<Option<clip_peer::Channel>> {
    static DECLINED: std::sync::Mutex<Vec<std::net::Ipv4Addr>> = std::sync::Mutex::new(Vec::new());
    if !interfaces.iter().any(|i| i.contains(ip)) || DECLINED.lock().unwrap().contains(&ip) {
        return Ok(None);
    }
    let address = SocketAddr::from((ip, clip_peer::PORT));
    let Ok(socket) = TcpStream::connect_timeout(&address, Duration::from_secs(3)) else {
        return Ok(None);
    };
    let paired = clip_peer::pair(socket, &data.join("peer"), true, |code| {
        rfd::MessageDialog::new()
            .set_title("Connect to your clips")
            .set_description(format!("Found {name}.\n\nDoes it show this code: {code}?"))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    });
    match paired {
        Ok(chan) => {
            fs::write(
                data.join("peer").join("library-address.txt"),
                ip.to_string(),
            )?;
            Ok(Some(chan))
        }
        Err(e) => {
            if e.to_string() == "Pairing declined" {
                DECLINED.lock().unwrap().push(ip);
            }
            desktop::record(data, &format!("{ip}: {e:#}"));
            Ok(None)
        }
    }
}

fn relay(app: tauri::AppHandle, rx: Receiver<Action>) {
    let data = app.state::<Session>().data.clone();
    // The same trouble over and over is written down once.
    let mut last = String::new();
    loop {
        let result = (|| -> Result<()> {
            let mut chan = connect(&data)?;
            desktop::record(&data, "Connected to the computer with your clips");
            last.clear();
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
            let trouble = format!("Game reporting: {e:#}");
            if trouble != last {
                desktop::record(&data, &trouble);
                last = trouble;
            }
        }
        thread::sleep(Duration::from_secs(4));
        while rx.try_recv().is_ok() {}
    }
}
