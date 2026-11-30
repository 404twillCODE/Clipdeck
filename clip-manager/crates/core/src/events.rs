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
pub fn is_game(name: &str) -> bool {
    !name.is_empty() && !NOT_GAMES.contains(&name.to_lowercase().as_str())
}
pub fn foreground_executable_and_process() -> Option<(u32, PathBuf)> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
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
        Some((
            pid,
            PathBuf::from(String::from_utf16_lossy(&path[..len as usize])),
        ))
    }
}
