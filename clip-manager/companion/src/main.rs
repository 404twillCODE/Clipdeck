#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use anyhow::{ensure, Context, Result};
use std::{
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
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
        if let Some(name) = std::path::Path::new(&path).file_stem() {
            if let Some(tx) = EVENTS.get() {
                let _ = tx.send(Action::Game(name.to_string_lossy().into_owned()));
            }
        }
    }
}
fn observe() -> Result<()> {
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
        ensure!(!hook.is_null(), "Could not observe foreground changes");
        if RegisterHotKey(
            std::ptr::null_mut(),
            1,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            0x79,
        ) == 0
        {
            eprintln!("Alt+Shift+F10 is already in use.");
        }
        foreground(hook, 0, GetForegroundWindow(), 0, 0, 0, 0);
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                if let Some(tx) = EVENTS.get() {
                    let _ = tx.send(Action::Save);
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWinEvent(hook);
    }
    Ok(())
}

fn connect(data: &std::path::Path, state: &Mutex<String>) -> Result<splice_peer::Channel> {
    let interfaces = splice_peer::interfaces()?;
    let addresses: Vec<_> = interfaces.iter().map(|i| i.ip).collect();
    ensure!(
        !addresses.is_empty(),
        "Set your home network to Private in Windows Settings"
    );
    let mut peers = Vec::new();
    for ip in &addresses {
        peers.extend(splice_peer::discover(*ip)?);
    }
    if let Ok(addr) = std::fs::read_to_string(data.join("streaming-pc.txt")) {
        if let Ok(ip) = addr.trim().parse() {
            peers.insert(0, (ip, "Streaming PC".into()));
        }
    }
    let visible = peers
        .iter()
        .map(|(ip, name)| format!("{name} ({ip})"))
        .collect::<Vec<_>>()
        .join(", ");
    for (ip, name) in peers {
        if !interfaces.iter().any(|i| i.contains(ip)) {
            continue;
        }
        let addr = SocketAddr::from((ip, splice_peer::PORT));
        let Ok(socket) = TcpStream::connect_timeout(&addr, Duration::from_secs(3)) else {
            continue;
        };
        ensure!(
            addresses
                .iter()
                .any(|ip| std::net::IpAddr::V4(*ip) == socket.local_addr().unwrap().ip()),
            "Connection is outside your Private network"
        );
        *state.lock().unwrap() = format!("Pairing with {name} ({ip})");
        let chan = splice_peer::pair(socket, data, true, |code| {
            rfd::MessageDialog::new()
                .set_title("Pair streaming PC")
                .set_description(format!("Does {name} show this code?\n\n{code}"))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        })?;
        std::fs::write(data.join("streaming-pc.txt"), ip.to_string())?;
        *state.lock().unwrap() = format!("Connected to {name} ({ip}). Available: {visible}");
        return Ok(chan);
    }
    anyhow::bail!("Waiting for the streaming PC. Open Settings and choose Discover gaming PC.")
}
fn relay(rx: Receiver<Action>, state: Arc<Mutex<String>>, data: PathBuf) {
    loop {
        let result = (|| -> Result<()> {
            let mut chan = connect(&data, &state)?;
            let mut current = clip_core::events::foreground_game().unwrap_or_default();
            chan.write(format!("game:{current}").as_bytes())?;
            chan.read()?;
            loop {
                let payload = match rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(Action::Game(game)) => {
                        current = game;
                        format!("game:{current}")
                    }
                    Ok(Action::Save) => "save".into(),
                    Err(RecvTimeoutError::Timeout) => "ping".into(),
                    Err(RecvTimeoutError::Disconnected) => anyhow::bail!("Observer stopped"),
                };
                chan.write(payload.as_bytes())?;
                chan.read()?;
            }
        })();
        if let Err(e) = result {
            *state.lock().unwrap() = e.to_string();
        }
        std::thread::sleep(Duration::from_secs(8));
        while rx.try_recv().is_ok() {}
    }
}
fn main() -> Result<()> {
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem},
        TrayIconBuilder,
    };
    let data =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing local data folder")?)
            .join("dev.404twill.splicewren.companion");
    let state = Arc::new(Mutex::new(String::from("Looking for streaming PCs")));
    let (tx, rx) = channel();
    EVENTS.set(tx.clone()).ok().context("Already running")?;
    std::fs::create_dir_all(&data)?;
    use std::os::windows::fs::OpenOptionsExt;
    let _instance = match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(data.join("instance.lock"))
    {
        Ok(lock) => lock,
        Err(e) if e.raw_os_error() == Some(32) => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let address_file = data.join("streaming-pc.txt");
    let live = state.clone();
    std::thread::spawn(move || relay(rx, live, data));
    std::thread::spawn(observe);
    let menu = Menu::new();
    let status = MenuItem::with_id("status", "Connection status", true, None);
    let save = MenuItem::with_id("save", "Save replay", true, None);
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    let manual = MenuItem::with_id("manual", "Advanced: streaming PC address", true, None);
    menu.append_items(&[&status, &save, &manual, &quit])?;
    let img = image::load_from_memory(include_bytes!("../../app/icons/tray-dark-ready.png"))?
        .into_rgba8();
    let icon = tray_icon::Icon::from_rgba(img.into_raw(), 32, 32)?;
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("SpliceWren Companion")
        .with_icon(icon)
        .build()?;
    MenuEvent::set_event_handler(Some(move |ev: MenuEvent| match ev.id.as_ref() {
        "manual" => {
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&address_file);
            let _ = std::process::Command::new("notepad.exe")
                .arg(&address_file)
                .spawn();
        }
        "status" => {
            let msg = state.lock().unwrap().clone();
            rfd::MessageDialog::new()
                .set_title("SpliceWren Companion")
                .set_description(msg)
                .show();
        }
        "save" => {
            let _ = tx.send(Action::Save);
        }
        "quit" => unsafe { PostQuitMessage(0) },
        _ => {}
    }));
    unsafe {
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
