use std::{path::PathBuf, time::SystemTime};
pub enum CaptureEvent {
    Saved {
        path: PathBuf,
        at: SystemTime,
        game: Option<String>,
    },
    GameChanged {
        at: SystemTime,
        game: String,
    },
}
pub struct Moment {
    pub offset_ms: u64,
    pub label: String,
}
pub trait Detector: Send + Sync {
    fn observe(&self, event: &CaptureEvent) -> Vec<Moment>;
}
/// Programs that are often in front while playing but are never the game.
const NOT_GAMES: &[&str] = &[
    // This app and recording tools.
    "clipdeck",
    "clipdeck-companion",
    "splicewren",
    "splicewren-companion",
    "obs64",
    "obs32",
    "streamlabs obs",
    "streamdeck",
    "medal",
    "voicemeeter",
    "voicemeeter8",
    // Windows itself.
    "explorer",
    "applicationframehost",
    "searchhost",
    "searchapp",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "shellhost",
    "textinputhost",
    "lockapp",
    "taskmgr",
    "systemsettings",
    "snippingtool",
    "screenclippinghost",
    "windowsterminal",
    "powershell",
    "pwsh",
    "cmd",
    "notepad",
    "mstsc",
    "dwm",
    "rundll32",
    // Chat, browsers and media.
    "discord",
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "spotify",
    "slack",
    "teams",
    "ms-teams",
    "zoom",
    "whatsapp",
    "telegram",
    "signal",
    "vlc",
    "mpc-hc64",
    "claude",
    "outlook",
    "winword",
    "excel",
    "code",
    "devenv",
    "notepad++",
    "7zfm",
    "winrar",
    // Game stores, launchers and overlays.
    "steam",
    "steamwebhelper",
    "epicgameslauncher",
    "eadesktop",
    "battle.net",
    "riotclientux",
    "riotclientservices",
    "riot client",
    "upc",
    "ubisoftconnect",
    "galaxyclient",
    "playnite.desktopapp",
    "launcher",
    "rockstarlauncher",
    "socialclubhelper",
    "nvidia app",
    "nvidia overlay",
    "nvidia share",
    "radeonsoftware",
    "gamebar",
];
/// The same on a Mac, by the names of the programs inside each app.
#[cfg(target_os = "macos")]
const NOT_GAMES_MAC: &[&str] = &[
    // This app and recording tools.
    "obs",
    "streamlabs",
    "streamlabs desktop",
    // macOS itself.
    "finder",
    "dock",
    "loginwindow",
    "systemuiserver",
    "controlcenter",
    "notificationcenter",
    "spotlight",
    "windowserver",
    "screencaptureui",
    "screenshot",
    "coreservicesuihelper",
    "securityagent",
    "usernotificationcenter",
    "system settings",
    "system preferences",
    "activity monitor",
    "app store",
    "terminal",
    "iterm2",
    "warp",
    "ghostty",
    "textedit",
    "preview",
    "quicktime player",
    "messages",
    "mail",
    "facetime",
    "music",
    "tv",
    "podcasts",
    "photos",
    "notes",
    "reminders",
    "calendar",
    // Chat, browsers and media.
    "safari",
    "google chrome",
    "brave browser",
    "microsoft edge",
    "arc",
    "zoom.us",
    "microsoft teams",
    "iina",
    "chatgpt",
    "xcode",
    "electron",
    "cursor",
    "1password",
    "raycast",
    "alfred",
    // Game stores and launchers.
    "steam_osx",
    "steam helper",
    "battle.net",
    "ea",
    "ubisoft connect",
    "gog galaxy",
    "crossover",
];
pub fn is_game(name: &str) -> bool {
    let lower = name.to_lowercase();
    #[cfg(target_os = "macos")]
    if NOT_GAMES_MAC.contains(&lower.as_str()) {
        return false;
    }
    !name.is_empty() && !NOT_GAMES.contains(&lower.as_str())
}
/// The app in front and its program file.
#[cfg(target_os = "macos")]
pub fn foreground_executable_and_process() -> Option<(u32, PathBuf)> {
    use objc2_app_kit::NSWorkspace;
    objc2::rc::autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = app.processIdentifier();
        if pid <= 0 || pid as u32 == std::process::id() {
            return None;
        }
        Some((pid as u32, crate::macos::process_path(pid as u32)?))
    })
}
#[cfg(windows)]
pub fn foreground_executable_and_process() -> Option<(u32, PathBuf)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    let mut pid = 0;
    // SAFETY: only reads which program owns the window in front.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    Some((pid, executable_of(pid)?))
}
/// The program file of a running program.
#[cfg(windows)]
pub fn executable_of(pid: u32) -> Option<PathBuf> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    // SAFETY: the handle is closed before returning, and the buffer is as long as stated.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut path = [0u16; 2048];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(
            &path[..len as usize],
        )))
    }
}
