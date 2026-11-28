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
pub fn foreground_game() -> Option<String> {
    foreground_executable()?
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
}
pub fn foreground_executable() -> Option<PathBuf> {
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
        Some(PathBuf::from(String::from_utf16_lossy(
            &path[..len as usize],
        )))
    }
}
