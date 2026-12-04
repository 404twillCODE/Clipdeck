//! Which game is being played, worked out without ever asking: the program in front, kept
//! for as long as it stays running, and given its proper name.
use crate::events::{foreground_executable_and_process, is_game};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Mutex, Once},
    time::Duration,
};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    },
};

/// Programs whose file does not say their name well.
const KNOWN: [(&str, &str); 24] = [
    ("gta5", "Grand Theft Auto V"),
    ("gta5_enhanced", "Grand Theft Auto V"),
    ("gtaiv", "Grand Theft Auto IV"),
    ("valorant-win64-shipping", "VALORANT"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("cs2", "Counter-Strike 2"),
    ("rocketleague", "Rocket League"),
    ("minecraft.windows", "Minecraft"),
    ("javaw", "Minecraft"),
    ("robloxplayerbeta", "Roblox"),
    ("cod", "Call of Duty"),
    ("overwatch", "Overwatch 2"),
    ("league of legends", "League of Legends"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("destiny2", "Destiny 2"),
    ("eldenring", "Elden Ring"),
    ("tslgame", "PUBG"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("rustclient", "Rust"),
    ("deadbydaylight-win64-shipping", "Dead by Daylight"),
    ("rdr2", "Red Dead Redemption 2"),
    ("marvel-win64-shipping", "Marvel Rivals"),
];

/// Descriptions that name an engine or a wrapper, not the game.
const VAGUE: [&str; 7] = [
    "launcher",
    "bootstrap",
    "unreal",
    "unity",
    "application",
    "setup",
    "crash",
];

/// Folders that game stores install into.
const GAME_FOLDERS: [&str; 7] = [
    "/steamapps/common/",
    "/epic games/",
    "/riot games/",
    "/xboxgames/",
    "/ea games/",
    "/gog galaxy/games/",
    "/ubisoft game launcher/games/",
];
/// Things in those folders that are not games.
const NOT_IN_GAME_FOLDERS: [&str; 8] = [
    "launcher",
    "riot client",
    "wallpaper_engine",
    "redistributable",
    // Tools that stores sell, which run beside a game.
    "lossless scaling",
    "borderless gaming",
    "crosshair",
    "soundpad",
];

/// Whether there is good reason to think a program is a game, beyond it not being a
/// program we know is something else.
fn surely_game(exe: &Path, choices: &Choices) -> bool {
    let key = key_of(exe);
    if choices.games.contains_key(&key)
        || KNOWN.iter().any(|(known, _)| *known == key)
        || key.starts_with("fivem")
        || key.ends_with("-shipping")
    {
        return true;
    }
    let path = exe.to_string_lossy().to_lowercase().replace('\\', "/");
    GAME_FOLDERS.iter().any(|folder| path.contains(folder))
        && !NOT_IN_GAME_FOLDERS.iter().any(|part| path.contains(part))
}

/// A name that can safely be part of a file name.
pub fn tidy_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !"<>:\"/\\|?*™®©".contains(*c))
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .take(60)
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_owned()
}

fn plain_stem(stem: &str) -> String {
    let lower = stem.to_lowercase();
    for ending in ["-win64-shipping", "-wingdk-shipping", "-win32-shipping"] {
        if lower.ends_with(ending) {
            return stem[..stem.len() - ending.len()].to_owned();
        }
    }
    stem.to_owned()
}

/// The best name for a program: a known one, what its file calls itself, or its file name.
pub fn choose_name(stem: &str, described: &[String]) -> String {
    let lower = stem.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(known, _)| *known == lower) {
        return (*name).to_owned();
    }
    // FiveM runs the game under a name that carries a build number.
    if lower.starts_with("fivem") {
        return "FiveM".to_owned();
    }
    described
        .iter()
        .map(|text| tidy_name(text))
        .find(|text| {
            let text = text.to_lowercase();
            // Whole words only: "Community" is not "unity".
            text.chars().count() >= 3
                && !text.ends_with(".exe")
                && !text
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| VAGUE.contains(&word))
        })
        .unwrap_or_else(|| tidy_name(&plain_stem(stem)))
}

/// The names an app gives itself: what it shows people, then its short name.
#[cfg(target_os = "macos")]
fn described(exe: &Path) -> Vec<String> {
    use objc2_foundation::{NSBundle, NSString};
    let Some(bundle) = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
    else {
        return Vec::new();
    };
    objc2::rc::autoreleasepool(|_| {
        let Some(bundle) = NSBundle::bundleWithPath(&NSString::from_str(&bundle.to_string_lossy()))
        else {
            return Vec::new();
        };
        ["CFBundleDisplayName", "CFBundleName"]
            .iter()
            .filter_map(|key| {
                let value = bundle.objectForInfoDictionaryKey(&NSString::from_str(key))?;
                let text = value.downcast::<NSString>().ok()?;
                Some(text.to_string().trim().to_owned())
            })
            .filter(|text| !text.is_empty())
            .collect()
    })
}
/// A Linux program file carries no name of its own, so its file name is used.
#[cfg(target_os = "linux")]
fn described(_exe: &Path) -> Vec<String> {
    Vec::new()
}
/// The product name and description written into a program file.
#[cfg(windows)]
fn described(exe: &Path) -> Vec<String> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: every string is null-terminated, and results are only read inside `data`.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 1 << 20 {
            return Vec::new();
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return Vec::new();
        }
        let end = data.as_ptr() as usize + data.len();
        let query = |key: &str| -> Option<(*const u16, u32)> {
            let key = wide(key);
            let mut value: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut length = 0;
            let ok = VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut value, &mut length);
            (ok != 0 && length > 0 && !value.is_null()).then_some((value as *const u16, length))
        };
        // The length of the translation table is counted in bytes.
        let Some((languages, 4..)) = query("\\VarFileInfo\\Translation") else {
            return Vec::new();
        };
        let (language, page) = (
            languages.read_unaligned(),
            languages.add(1).read_unaligned(),
        );
        ["ProductName", "FileDescription"]
            .iter()
            .filter_map(|field| {
                let key = format!("\\StringFileInfo\\{language:04x}{page:04x}\\{field}");
                let (text, length) = query(&key)?;
                // Never past the block that was read, whatever the file claims.
                let room = end.saturating_sub(text as usize) / 2;
                let letters: Vec<u16> = (0..(length as usize).min(room))
                    .map(|n| text.add(n).read_unaligned())
                    .collect();
                let text = String::from_utf16_lossy(&letters);
                Some(text.trim_end_matches('\0').trim().to_owned())
            })
            .collect()
    }
}

#[cfg(unix)]
fn born(process: u32) -> Option<u64> {
    crate::posix::process_started(process)
}
/// When a running process began, which tells it apart from a later one given the same
/// number. Nothing if it has ended.
#[cfg(windows)]
fn born(process: u32) -> Option<u64> {
    const STILL_ACTIVE: u32 = 259;
    // SAFETY: the handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut code = 0;
        let alive = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE;
        let mut times = [std::mem::zeroed::<FILETIME>(); 4];
        let [created, exited, kernel, user] = &mut times;
        let timed = GetProcessTimes(handle, created, exited, kernel, user) != 0;
        CloseHandle(handle);
        (alive && timed)
            .then(|| (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime))
    }
}

/// What the person has told this computer about programs, saved by the app. It beats the
/// guess: a program they named is a game, with that name, and one they refused is not.
#[derive(Clone, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Choices {
    /// Program file name without its extension, in lowercase, to the game's name.
    pub games: BTreeMap<String, String>,
    /// Programs that are never a game.
    pub not_games: BTreeSet<String>,
}
impl Choices {
    const fn new() -> Self {
        Choices {
            games: BTreeMap::new(),
            not_games: BTreeSet::new(),
        }
    }
}
/// How a program is remembered: its file name without the extension, in lowercase.
pub fn key_of(exe: &Path) -> String {
    exe.file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[derive(Clone)]
struct Held {
    process: u32,
    exe: PathBuf,
    key: String,
    name: String,
}

struct Tracker {
    held: Option<Held>,
    /// When the held game's process began.
    born: Option<u64>,
    choices: Choices,
}
impl Default for Tracker {
    fn default() -> Self {
        Tracker {
            held: None,
            born: None,
            choices: Choices::new(),
        }
    }
}
impl Tracker {
    /// `front` is the program in front now. Anything that is not a game leaves the last
    /// game in place for as long as it is still running.
    fn observe(&mut self, front: Option<(u32, PathBuf)>, alive: impl Fn(u32) -> bool) {
        let choices = &self.choices;
        let game = front.filter(|(_, exe)| {
            let key = key_of(exe);
            choices.games.contains_key(&key)
                || (!choices.not_games.contains(&key)
                    && exe
                        .file_stem()
                        .is_some_and(|stem| is_game(&stem.to_string_lossy())))
        });
        match game {
            Some((process, exe)) => {
                if self.held.as_ref().is_some_and(|h| h.process == process) {
                    return;
                }
                // Tabbing to a program we know nothing about must not take over from a
                // game that is still running.
                if self.held.as_ref().is_some_and(|h| {
                    alive(h.process)
                        && surely_game(&h.exe, &self.choices)
                        && !surely_game(&exe, &self.choices)
                }) {
                    return;
                }
                let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
                let key = key_of(&exe);
                let name = self
                    .choices
                    .games
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| choose_name(&stem, &described(&exe)));
                self.held = Some(Held {
                    process,
                    exe,
                    key,
                    name,
                });
            }
            None => {
                if self.held.as_ref().is_some_and(|h| !alive(h.process)) {
                    self.held = None;
                }
            }
        }
    }
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker {
    held: None,
    born: None,
    choices: Choices::new(),
});

fn look() -> Option<Held> {
    let mut tracker = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    let began = tracker.born;
    let before = tracker.held.as_ref().map(|h| h.process);
    tracker.observe(foreground_executable_and_process(), |process| {
        born(process).is_some_and(|now| Some(now) == began)
    });
    let after = tracker.held.as_ref().map(|h| h.process);
    if before != after {
        tracker.born = after.and_then(born);
    }
    tracker.held.clone()
}

/// Keeps looking, so a game is remembered even if nothing asks while it is in front.
pub fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| loop {
            look();
            std::thread::sleep(Duration::from_secs(2));
        });
    });
}

/// The game being played, or nothing.
pub fn current() -> String {
    look().map(|h| h.name).unwrap_or_default()
}

fn tracker() -> std::sync::MutexGuard<'static, Tracker> {
    TRACKER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes in what the person has chosen, now and after every change to it.
pub fn set_choices(choices: Choices) {
    let mut tracker = tracker();
    if let Some(held) = tracker.held.as_mut() {
        if let Some(name) = choices.games.get(&held.key) {
            held.name = name.clone();
        }
    }
    if tracker
        .held
        .as_ref()
        .is_some_and(|h| choices.not_games.contains(&h.key))
    {
        tracker.held = None;
    }
    tracker.choices = choices;
}
pub fn choices() -> Choices {
    tracker().choices.clone()
}

/// The program counted as the game now: how it is remembered, its name and its file.
pub fn current_program() -> Option<(String, String, PathBuf)> {
    look().map(|h| (h.key, h.name, h.exe))
}

/// Counts a running program as the game from now on, without waiting for it to be in front.
pub fn hold(process: u32, exe: PathBuf, name: String) {
    let mut tracker = tracker();
    tracker.born = born(process);
    let key = key_of(&exe);
    tracker.held = Some(Held {
        process,
        exe,
        key,
        name,
    });
}

/// The name a program would be given if it were the game.
pub fn name_for(exe: &Path) -> String {
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
    choose_name(&stem, &described(exe))
}

/// A program with a window, which could be the game.
#[derive(Clone)]
pub struct Program {
    pub process: u32,
    pub exe: PathBuf,
    pub title: String,
}

/// Programs that have a window open and could be a game, most recent first as Windows lists
/// them. Nothing on other systems yet.
#[cfg(windows)]
pub fn running_programs() -> Vec<Program> {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId,
            IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
        },
    };
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> i32 {
        // SAFETY: `found` is the list below, which outlives the call to EnumWindows.
        let found = &mut *(found as *mut Vec<(u32, String)>);
        if IsWindowVisible(window) == 0 || !GetWindow(window, GW_OWNER).is_null() {
            return 1;
        }
        if GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        let mut title = [0u16; 256];
        let length = GetWindowTextW(window, title.as_mut_ptr(), 256);
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if length > 0
            && process != 0
            && process != std::process::id()
            && !found.iter().any(|(known, _)| *known == process)
        {
            found.push((process, String::from_utf16_lossy(&title[..length as usize])));
        }
        1
    }
    let mut found: Vec<(u32, String)> = Vec::new();
    // SAFETY: the list lives until EnumWindows returns.
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found
        .into_iter()
        .filter_map(|(process, title)| {
            let exe = crate::events::executable_of(process)?;
            let stem = exe.file_stem()?.to_string_lossy().into_owned();
            is_game(&stem).then_some(Program {
                process,
                exe,
                title,
            })
        })
        .take(20)
        .collect()
}
/// Windows with a title that the window manager lists. Needs an X server: nothing on a
/// desktop that only speaks Wayland.
#[cfg(target_os = "linux")]
pub fn running_programs() -> Vec<Program> {
    let mut seen = BTreeSet::new();
    crate::linux::listed_windows()
        .into_iter()
        .filter(|(process, _)| *process != std::process::id() && seen.insert(*process))
        .filter_map(|(process, title)| {
            let exe = crate::linux::program_of_process(process)?;
            let stem = exe.file_stem()?.to_string_lossy().into_owned();
            is_game(&stem).then_some(Program {
                process,
                exe,
                title,
            })
        })
        .take(20)
        .collect()
}
#[cfg(target_os = "macos")]
pub fn running_programs() -> Vec<Program> {
    Vec::new()
}

/// The program file of the current game, if it is the one named.
pub fn program_of(name: &str) -> Option<PathBuf> {
    look()
        .filter(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    fn front(process: u32, name: &str) -> Option<(u32, PathBuf)> {
        Some((process, PathBuf::from(format!("C:\\x\\{name}.exe"))))
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn front(process: u32, name: &str) -> Option<(u32, PathBuf)> {
        Some((process, PathBuf::from(format!("/x/{name}"))))
    }
    fn held(t: &Tracker) -> &str {
        t.held.as_ref().map_or("", |h| h.name.as_str())
    }

    #[test]
    fn tabbing_out_keeps_the_game_while_it_runs() {
        let mut t = Tracker::default();
        t.observe(front(1, "GTA5"), |_| true);
        assert_eq!(held(&t), "Grand Theft Auto V");
        for away in [
            "chrome", "Discord", "explorer", "obs64", "clipdeck", "Spotify",
        ] {
            t.observe(front(2, away), |_| true);
            assert_eq!(held(&t), "Grand Theft Auto V", "{away}");
        }
        t.observe(None, |_| true);
        assert_eq!(held(&t), "Grand Theft Auto V");
        // Another game takes over, and closing it leaves nothing.
        t.observe(front(3, "cs2"), |_| true);
        assert_eq!(held(&t), "Counter-Strike 2");
        t.observe(front(2, "chrome"), |process| process != 3);
        assert_eq!(held(&t), "");
    }

    #[test]
    fn an_unknown_program_does_not_take_over_from_a_running_game() {
        let mut t = Tracker::default();
        t.observe(front(1, "cs2"), |_| true);
        t.observe(front(2, "SomeNewApp"), |_| true);
        assert_eq!(held(&t), "Counter-Strike 2");
        // A game from a store's folder is believed.
        let stored = PathBuf::from("/x/SteamLibrary/steamapps/common/Hades/Hades");
        t.observe(Some((3, stored)), |_| true);
        assert_eq!(held(&t), "Hades");
        // Once the game has closed, whatever is in front may be one.
        t.observe(front(2, "SomeNewApp"), |process| process != 3);
        assert_eq!(held(&t), "SomeNewApp");
    }

    #[test]
    fn what_the_person_chose_beats_the_guess() {
        let mut t = Tracker::default();
        t.choices
            .games
            .insert("vera".into(), "Grand Theft Auto V".into());
        t.choices
            .games
            .insert("explorer".into(), "My Emulator".into());
        t.choices.not_games.insert("discord".into());
        t.observe(front(1, "Vera"), |_| true);
        assert_eq!(held(&t), "Grand Theft Auto V");
        // A program the guess would ignore is a game once the person says so.
        t.observe(front(2, "explorer"), |_| true);
        assert_eq!(held(&t), "My Emulator");
        // And one the guess would accept is not, once they refuse it.
        t.observe(front(3, "Discord"), |_| true);
        assert_eq!(held(&t), "My Emulator");
        t.held = None;
        t.observe(front(3, "Discord"), |_| true);
        assert_eq!(held(&t), "");
    }

    #[test]
    fn names_are_proper_and_safe_for_files() {
        let none: [String; 0] = [];
        assert_eq!(choose_name("FiveM_b3095_GTAProcess", &none), "FiveM");
        assert_eq!(choose_name("MyGame-Win64-Shipping", &none), "MyGame");
        assert_eq!(
            choose_name("abc", &["Tom Clancy's The Division® 2: Gold".into()]),
            "Tom Clancy's The Division 2 Gold"
        );
        // A wrapper's description is ignored in favour of the file name.
        assert_eq!(choose_name("Vera", &["Unreal Launcher".into()]), "Vera");
        assert_eq!(tidy_name("a/b\\c: d."), "abc d");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_machines_programs_describe_themselves() {
        let finder = Path::new("/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder");
        assert!(described(finder).contains(&"Finder".to_owned()));
        assert!(!is_game("Finder") && !is_game("Google Chrome") && is_game("Minecraft"));
    }

    #[cfg(windows)]
    #[test]
    fn this_machines_programs_describe_themselves() {
        let explorer = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("explorer.exe");
        assert!(!described(&explorer).is_empty());
    }
}

#[cfg(all(test, windows))]
mod window_tests {
    #[test]
    fn open_programs_can_be_listed() {
        let found = super::running_programs();
        for p in &found {
            println!("{} {} | {}", p.process, p.exe.display(), p.title);
            assert!(p.exe.is_file() && !p.title.is_empty());
        }
        assert!(found.iter().all(|p| p.process != std::process::id()));
    }
}
