use super::*;
use clip_core::games;
use tauri::{
    menu::{MenuBuilder, MenuItem, MenuItemBuilder, Submenu, SubmenuBuilder},
    AppHandle,
};
use tauri_plugin_notification::NotificationExt;
pub fn update_icon(app: &AppHandle, mode: &str) {
    if let Some(tray) = app.tray_by_id("main") {
        if let Some(icon) = tray_icon(mode) {
            let _ = tray.set_icon(Some(icon));
        }
    }
}
#[cfg(target_os = "macos")]
fn tray_icon(mode: &str) -> Option<tauri::image::Image<'static>> {
    tray_art(!mac::dark_menu_bar(), mode)
}
/// Panels on Linux are dark in nearly every desktop, so the light-on-dark art is used.
#[cfg(target_os = "linux")]
fn tray_icon(mode: &str) -> Option<tauri::image::Image<'static>> {
    tray_art(false, mode)
}
#[cfg(windows)]
fn tray_icon(mode: &str) -> Option<tauri::image::Image<'static>> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let light = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .unwrap_or(0)
        != 0;
    tray_art(light, mode)
}
fn tray_art(light: bool, mode: &str) -> Option<tauri::image::Image<'static>> {
    let bytes: &[u8] = match (light, mode) {
        (true, "paused") => include_bytes!("../icons/tray-light-paused.png"),
        (false, "paused") => include_bytes!("../icons/tray-dark-paused.png"),
        (true, "error") => include_bytes!("../icons/tray-light-error.png"),
        (false, "error") => include_bytes!("../icons/tray-dark-error.png"),
        (true, _) => include_bytes!("../icons/tray-light-ready.png"),
        (false, _) => include_bytes!("../icons/tray-dark-ready.png"),
    };
    let rgba = image::load_from_memory(bytes).ok()?.into_rgba8();
    Some(tauri::image::Image::new_owned(rgba.into_raw(), 32, 32))
}
/// The tray menu's game part: what was detected, and ways to say what the game is.
struct GameMenu {
    submenu: Submenu<tauri::Wry>,
    rename: MenuItem<tauri::Wry>,
    refuse: MenuItem<tauri::Wry>,
    /// The programs offered to pick from, and their menu lines.
    offered: Vec<(games::Program, MenuItem<tauri::Wry>)>,
}
static GAME_MENU: Mutex<Option<GameMenu>> = Mutex::new(None);

/// The game being played: one a connected computer reported, or this computer's own, under
/// the name the user chose for it.
fn detected_game(app: &AppHandle) -> String {
    let state = app.state::<Session>();
    let reported = if remote::active() {
        String::new()
    } else {
        state.peer.game.lock().unwrap().clone()
    };
    let game = if reported.is_empty() {
        games::current()
    } else {
        reported
    };
    names::resolve(&names::load(&state.data), &game)
}
fn game_text(game: &str) -> String {
    if game.is_empty() {
        "No game detected".into()
    } else {
        format!("Playing: {game}")
    }
}
fn program_text(program: &games::Program) -> String {
    let stem = program
        .exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title: String = program.title.chars().take(48).collect();
    format!("{title} ({stem})")
}

/// Brings the menu up to date: the game's name, the hover text, and the programs on offer.
/// Never on the thread that draws menus: changing a menu waits for that thread, and holding
/// anything it might want meanwhile would make both wait for each other.
fn refresh_game_menu(app: &AppHandle) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let game = detected_game(app);
    let programs = games::running_programs();
    // Taken out and let go of at once; the menu is changed without holding the lock.
    let (submenu, rename, refuse, offered) = {
        let held = GAME_MENU.lock().unwrap();
        let Some(menu) = held.as_ref() else {
            return;
        };
        (
            menu.submenu.clone(),
            menu.rename.clone(),
            menu.refuse.clone(),
            menu.offered.clone(),
        )
    };
    let _ = submenu.set_text(game_text(&game));
    let _ = rename.set_enabled(!game.is_empty());
    let _ = refuse.set_enabled(!game.is_empty());
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(if game.is_empty() {
            "Clipdeck".to_owned()
        } else {
            format!("Clipdeck: {game}")
        }));
    }
    // Only touched when something opened or closed, so an open menu is not disturbed.
    let same = offered.len() == programs.len()
        && offered
            .iter()
            .zip(&programs)
            .all(|((had, _), now)| had.process == now.process && had.title == now.title);
    if same {
        return;
    }
    for (_, line) in &offered {
        let _ = submenu.remove(line);
    }
    let mut now = Vec::new();
    for program in programs {
        let id = format!("pick:{}", program.process);
        let Ok(line) = MenuItemBuilder::with_id(id, program_text(&program)).build(app) else {
            continue;
        };
        if submenu.append(&line).is_ok() {
            now.push((program, line));
        }
    }
    if let Some(menu) = GAME_MENU.lock().unwrap().as_mut() {
        menu.offered = now;
    }
}

/// A click in the game part of the tray menu. False if it was something else.
fn game_menu_event(app: &AppHandle, id: &str) -> bool {
    let process = id.strip_prefix("pick:").and_then(|n| n.parse::<u32>().ok());
    if !matches!(id, "game-rename" | "game-refuse") && process.is_none() {
        return false;
    }
    // Off the thread that draws menus, which must not wait for files or other menus.
    let (app, id) = (app.clone(), id.to_owned());
    thread::spawn(move || {
        let state = app.state::<Session>();
        match (id.as_str(), process) {
            ("game-rename", _) => open_games(&app),
            ("game-refuse", _) => {
                let result = picks::not_a_game(state);
                notify(&app, "Not a game", result.unwrap_or_else(|e| e));
            }
            (_, Some(process)) => {
                let found = GAME_MENU.lock().unwrap().as_ref().and_then(|menu| {
                    menu.offered
                        .iter()
                        .find(|(p, _)| p.process == process)
                        .map(|(p, _)| p.clone())
                });
                if let Some(program) = found {
                    match picks::pick(&state.data, &program) {
                        Ok(name) => notify(
                            &app,
                            &name,
                            "Clipdeck will call this game that from now on.".into(),
                        ),
                        Err(e) => notify(&app, "Could not pick that", e.to_string()),
                    }
                }
            }
            _ => {}
        }
        refresh_game_menu(&app);
    });
    true
}
fn notify(app: &AppHandle, title: &str, body: String) {
    let _ = app.notification().builder().title(title).body(body).show();
}
/// Opens the window on the screen where a game can be renamed.
fn open_games(app: &AppHandle) {
    let was_open = app.get_webview_window("main").is_some();
    show_window(app);
    let app = app.clone();
    thread::spawn(move || {
        // A window that is still starting is not listening yet.
        let waits: &[u64] = if was_open { &[0] } else { &[1500, 3000] };
        for wait in waits {
            thread::sleep(Duration::from_millis(*wait));
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.eval("window.dispatchEvent(new Event('opengames'))");
            }
        }
    });
}

/// Makes the menu's game part, and keeps it current.
fn game_submenu<M: Manager<tauri::Wry>>(
    app: &M,
    handle: &AppHandle,
) -> tauri::Result<Submenu<tauri::Wry>> {
    let rename = MenuItemBuilder::with_id("game-rename", "Name the game...").build(app)?;
    let refuse = MenuItemBuilder::with_id("game-refuse", "This is not a game").build(app)?;
    let header = MenuItemBuilder::with_id("game-header", "Not right? Pick the game:")
        .enabled(false)
        .build(app)?;
    let submenu = SubmenuBuilder::with_id(app, "game", game_text(&detected_game(handle)))
        .item(&rename)
        .item(&refuse)
        .separator()
        .item(&header)
        .build()?;
    *GAME_MENU.lock().unwrap() = Some(GameMenu {
        submenu: submenu.clone(),
        rename,
        refuse,
        offered: Vec::new(),
    });
    static ONCE: std::sync::Once = std::sync::Once::new();
    let handle = handle.clone();
    ONCE.call_once(|| {
        thread::spawn(move || loop {
            refresh_game_menu(&handle);
            thread::sleep(Duration::from_secs(3));
        });
    });
    Ok(submenu)
}
pub fn tray(app: &tauri::App) -> tauri::Result<()> {
    let game = game_submenu(app, app.handle())?;
    let menu = MenuBuilder::new(app)
        .item(&game)
        .separator()
        .text("open", "Open Clipdeck")
        .text("pause", "Pause sorting")
        .separator()
        .text("quit", "Quit")
        .build()?;
    tauri::tray::TrayIconBuilder::with_id("main")
        .icon(tray_icon("paused").unwrap_or_else(|| app.default_window_icon().unwrap().clone()))
        .tooltip("Clipdeck")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "pause" => {
                super::stop(app.clone(), app.state::<Session>());
            }
            "quit" => app.exit(0),
            id => {
                game_menu_event(app, id);
            }
        })
        .build(app)?;
    Ok(())
}
/// Opens on top of whatever is in front. Windows often refuses a plain focus request, such
/// as when a second launch or the updater asks, which left the window hidden behind others.
pub fn bring_forward(window: &tauri::WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    // Raised above everything for an instant, then back to an ordinary window.
    let _ = window.set_always_on_top(true);
    let _ = window.set_always_on_top(false);
    let _ = window.set_focus();
}
pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        bring_forward(&w);
        return;
    }
    // Two quick clicks must not both try to build the window.
    static OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if OPENING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    // Building a window inside an event handler can deadlock on Windows.
    let app = app.clone();
    thread::spawn(move || {
        if let Some(config) = app.config().app.windows.first().cloned() {
            if let Ok(window) =
                tauri::WebviewWindowBuilder::from_config(&app, &config).and_then(|b| b.build())
            {
                window::restore(&window);
                bring_forward(&window);
            }
        }
        OPENING.store(false, std::sync::atomic::Ordering::Release);
    });
}
#[tauri::command]
pub fn window_fullscreen(app: AppHandle, on: bool) -> Result<(), String> {
    match app.get_webview_window("main") {
        Some(window) => window.set_fullscreen(on).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}
/// A viewing computer's tray: open the library, save a replay or quit.
pub fn remote_tray(app: &AppHandle) -> tauri::Result<()> {
    let game = game_submenu(app, app)?;
    let menu = MenuBuilder::new(app)
        .item(&game)
        .separator()
        .text("open", "Open library")
        .text(
            "replay",
            if cfg!(target_os = "macos") {
                "Save replay (Option+Shift+F10)"
            } else {
                "Save replay (Alt+Shift+F10)"
            },
        )
        .separator()
        .text("quit", "Quit")
        .build()?;
    tauri::tray::TrayIconBuilder::with_id("main")
        .icon(tray_icon("ready").unwrap_or_else(|| app.default_window_icon().unwrap().clone()))
        .tooltip("Clipdeck")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "replay" => agent::save_replay(),
            "quit" => app.exit(0),
            id => {
                game_menu_event(app, id);
            }
        })
        .build(app)?;
    Ok(())
}
#[cfg(windows)]
fn startup_value(enable: bool, exe: &Path) -> Option<String> {
    enable.then(|| format!("\"{}\" --autostart", exe.display()))
}
#[tauri::command]
pub fn startup(enable: bool) -> Result<String, String> {
    startup_as("Clipdeck", enable)
}
/// Starts at login for this Mac user.
#[cfg(target_os = "macos")]
pub fn startup_as(name: &str, enable: bool) -> Result<String, String> {
    mac::set_login(name, enable).map_err(|e| e.to_string())?;
    Ok(if enable {
        "Starts when you log in."
    } else {
        "Startup disabled."
    }
    .into())
}
/// Starts at login for this user (a desktop entry in `~/.config/autostart`).
#[cfg(target_os = "linux")]
pub fn startup_as(name: &str, enable: bool) -> Result<String, String> {
    linux::set_login(name, enable).map_err(|e| e.to_string())?;
    Ok(if enable {
        "Starts when you log in."
    } else {
        "Startup disabled."
    }
    .into())
}
#[cfg(windows)]
pub fn startup_as(name: &str, enable: bool) -> Result<String, String> {
    (|| -> Result<String> {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")?;
        if let Some(command) = startup_value(enable, &std::env::current_exe()?) {
            key.set_value(name, &command)?;
        } else if let Err(e) = key.delete_value(name) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
        Ok(if enable {
            "Starts with Windows."
        } else {
            "Startup disabled."
        }
        .into())
    })()
    .map_err(|e| e.to_string())
}
/// Sends the screens a plain event, one of the app's own names.
pub fn tell_screens(app: &AppHandle, event: &'static str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!("window.dispatchEvent(new Event('{event}'))"));
    }
}

/// Refreshes the open window after another PC changed the library.
pub fn library_changed(app: &AppHandle) {
    notify_state(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval("window.dispatchEvent(new Event('librarychange'))");
    }
}
/// Tells the window that the library has changed.
pub fn refresh_library(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval("window.dispatchEvent(new Event('librarychange'))");
    }
}

pub fn sorted(app: &AppHandle, p: &Path) {
    notify_state(app);
    refresh_library(app);
    if !preferences::enabled(&app.state::<Session>().data, "notify") {
        return;
    }
    let _ = app
        .notification()
        .builder()
        .title("Clip sorted")
        .body(p.file_name().unwrap_or_default().to_string_lossy())
        .show();
}
#[tauri::command]
pub fn logs(state: State<Session>) -> String {
    fs::read_to_string(state.data.join("activity.log"))
        .unwrap_or_else(|_| "No activity recorded yet.".into())
}

#[tauri::command]
pub async fn pick_folder() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .pick_folder()
        .await
        .map(|d| d.path().display().to_string())
}

pub fn record(data: &Path, message: &str) {
    use std::io::Write;
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let log = data.join("activity.log");
    if log.metadata().is_ok_and(|m| m.len() >= 1024 * 1024) {
        let previous = data.join("activity.1.log");
        if previous.exists() {
            let _ = fs::remove_file(&previous);
        }
        let _ = fs::rename(&log, previous);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "{} {}", chrono::Local::now().to_rfc3339(), message);
    }
}

pub fn notify_state(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval("window.dispatchEvent(new Event('clipstate'))");
    }
}
#[tauri::command]
pub fn health(app: AppHandle, state: State<Session>) -> Vec<String> {
    let watching = state.worker.lock().unwrap().is_some();
    let connected = state.client.lock().unwrap().is_some();
    let latest = clip_core::open_db(&state.data.join("library.sqlite"))
        .ok()
        .and_then(|db| {
            db.query_row(
                "SELECT path FROM clips WHERE path<>'' ORDER BY id DESC LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
        })
        .and_then(|p| {
            Path::new(&p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        });
    vec![
        if watching {
            "Watching"
        } else {
            "Watcher paused"
        }
        .into(),
        if connected {
            "OBS connected"
        } else {
            "OBS offline"
        }
        .into(),
        super::peer::status(app),
        latest.unwrap_or_else(|| "No recent clip".into()),
    ]
}

#[cfg(target_os = "macos")]
#[tauri::command]
pub fn network_settings() -> Result<(), String> {
    mac::network_settings().map_err(|e| e.to_string())
}
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn network_settings() -> Result<(), String> {
    linux::network_settings().map_err(|e| e.to_string())
}
#[cfg(windows)]
#[tauri::command]
pub fn network_settings() -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:network")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
/// Where Mac recorders save: OBS uses Movies itself.
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn capture_folders() -> Vec<String> {
    let Ok(movies) = mac::movies() else {
        return Vec::new();
    };
    ["", "OBS", "Captures", "Medal/Clips", "Streamlabs"]
        .iter()
        .map(|relative| movies.join(relative))
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
        .collect()
}
/// Where Linux recorders save: OBS and most others use Videos.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn capture_folders() -> Vec<String> {
    let Ok(videos) = linux::videos() else {
        return Vec::new();
    };
    ["", "OBS", "Captures", "Medal/Clips", "Streamlabs"]
        .iter()
        .map(|relative| videos.join(relative))
        .filter(|p| p.is_dir())
        .map(|p| p.display().to_string())
        .collect()
}
#[cfg(windows)]
#[tauri::command]
pub fn capture_folders() -> Vec<String> {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        "Videos/Captures",
        "Videos/Radeon ReLive",
        "Videos/Medal/Clips",
        "Videos/Overwolf/Outplayed",
        "Videos/NVIDIA",
        "Videos/ShadowPlay",
        "Videos/OBS",
    ]
    .iter()
    .map(|relative| home.join(relative))
    .filter(|p| p.is_dir())
    .map(|p| p.display().to_string())
    .collect()
}

#[cfg(test)]
mod packaging_tests {
    #[test]
    fn the_tray_says_which_game_was_detected() {
        assert_eq!(super::game_text(""), "No game detected");
        assert_eq!(
            super::game_text("Grand Theft Auto V"),
            "Playing: Grand Theft Auto V"
        );
    }
    #[test]
    fn taskbar_art_and_startup_defaults() {
        for light in [false, true] {
            let ready = super::tray_art(light, "ready").unwrap();
            for mode in ["paused", "error"] {
                let icon = super::tray_art(light, mode).unwrap();
                assert_eq!((icon.width(), icon.height()), (32, 32));
                assert_ne!(ready.rgba(), icon.rgba());
            }
        }
        #[cfg(windows)]
        {
            let fixture = tempfile::tempdir().unwrap();
            let exe = fixture.path().join("Folder With Spaces/Clipdeck.exe");
            assert_eq!(super::startup_value(false, &exe), None);
            assert_eq!(
                super::startup_value(true, &exe),
                Some(format!("\"{}\" --autostart", exe.display()))
            );
        }
    }
    #[test]
    fn installer_choices_match_the_desktop_defaults() {
        let hooks = include_str!("../windows/installer-hooks.nsh");
        for option in [
            "MB_DEFBUTTON2",
            "profile=private",
            "remoteip=LocalSubnet",
            "SpliceWren Companion",
        ] {
            assert!(hooks.contains(option), "{option}");
        }
    }
}
