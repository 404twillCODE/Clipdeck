use anyhow::{ensure, Context, Result};
use std::{
    io::{self, Write},
    sync::OnceLock,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::Threading::*,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
enum Action {
    Game(String),
    Save,
}
static EVENTS: OnceLock<UnboundedSender<Action>> = OnceLock::new();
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
#[tokio::main]
async fn main() -> Result<()> {
    print!("Streaming PC hostname or IP: ");
    io::stdout().flush()?;
    let mut host = String::new();
    io::stdin().read_line(&mut host)?;
    let pass = rpassword::prompt_password("OBS WebSocket password: ")?;
    let (tx, mut rx) = unbounded_channel();
    EVENTS.set(tx).ok().context("Already started")?;
    std::thread::spawn(|| {
        if let Err(e) = observe() {
            eprintln!("{e}");
        }
    });
    let mut last_game = String::new();
    loop {
        match obws::Client::connect(host.trim(), 4455, Some(&pass)).await {
            Ok(client) => {
                println!("Connected. Alt+Shift+F10 saves a replay.");
                loop {
                    let action = rx.recv().await.context("Foreground observer stopped")?;
                    let result = match action {
                        Action::Game(game) => {
                            last_game = game;
                            client
                                .general()
                                .broadcast_custom_event(
                                    &serde_json::json!({"clipManagerGame":last_game}),
                                )
                                .await
                        }
                        Action::Save => {
                            println!("Saving replay for {last_game}");
                            client.replay_buffer().save().await
                        }
                    };
                    if let Err(e) = result {
                        eprintln!("{e}");
                        break;
                    }
                }
            }
            Err(e) => eprintln!("Connection failed: {e}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}
