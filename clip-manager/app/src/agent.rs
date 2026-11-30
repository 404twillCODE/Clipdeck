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
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::*,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

enum Action {
    Game(String),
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
}

pub fn save_replay() {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(Action::Save);
    }
}

unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return;
    }
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
    CloseHandle(handle);
    if ok != 0 {
        let path = String::from_utf16_lossy(&path[..len as usize]);
        if let Some(name) = Path::new(&path).file_stem() {
            if let Some(tx) = EVENTS.get() {
                let _ = tx.send(Action::Game(name.to_string_lossy().into_owned()));
            }
        }
    }
}

/// The hook and the hotkey both need a message loop on their own thread.
fn observe() {
    unsafe {
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            std::ptr::null_mut(),
            Some(foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        RegisterHotKey(
            std::ptr::null_mut(),
            1,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            0x79,
        );
        foreground(hook, 0, GetForegroundWindow(), 0, 0, 0, 0);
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
            let mut payload = format!(
                "game:{}",
                clip_core::events::foreground_game().unwrap_or_default()
            );
            loop {
                chan.write(payload.as_bytes())?;
                chan.read()?;
                payload = match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(Action::Game(game)) => format!("game:{game}"),
                    Ok(Action::Save) => "save".into(),
                    Err(RecvTimeoutError::Timeout) => "ping".into(),
                    Err(RecvTimeoutError::Disconnected) => anyhow::bail!("Observer stopped"),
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
