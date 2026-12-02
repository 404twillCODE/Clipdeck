//! The window opens the way it was left: its size, its place and whether it was maximized.
//! Full screen video is not remembered, so the app never reopens without its title bar.
use super::*;
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};

const FILE: &str = "window.json";

#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Placement {
    /// Where and how big the window is when it is not maximized.
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
    /// The corner of the maximized window, which says which screen it filled.
    max_x: i32,
    max_y: i32,
}

/// The latest placement, written out when the window loses focus or closes.
static LATEST: Mutex<Option<Placement>> = Mutex::new(None);

/// A screen: left, top, width and height.
type Screen = (i32, i32, u32, u32);

/// Whether enough of the title bar would be on this screen to take hold of.
fn reaches(screen: Screen, x: i32, y: i32, width: u32) -> bool {
    // Wider numbers, so a damaged file cannot overflow the sums.
    let wide_number = i64::from;
    let (left, top) = (wide_number(screen.0), wide_number(screen.1));
    let (x, y) = (wide_number(x), wide_number(y));
    let shown = (x + i64::from(width)).min(left + i64::from(screen.2)) - x.max(left);
    shown >= 120 && y >= top - 16 && y < top + i64::from(screen.3) - 40
}

fn load(data: &Path) -> Option<Placement> {
    let saved: Placement = serde_json::from_slice(&fs::read(data.join(FILE)).ok()?).ok()?;
    (saved.width >= 200 && saved.height >= 200).then_some(saved)
}

fn save(data: &Path) {
    let Some(latest) = *LATEST.lock().unwrap() else {
        return;
    };
    if load(data) == Some(latest) {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(&latest) {
        let _ = fs::write(data.join(FILE), bytes);
    }
}

#[cfg(not(windows))]
fn state_of(window: &WebviewWindow) -> Option<(bool, bool)> {
    Some((window.is_maximized().ok()?, window.is_minimized().ok()?))
}

/// Whether Windows has it maximized, and whether minimized. Asked of Windows itself: while a
/// window is being maximized it reports its new size before Tauri knows it is maximized,
/// which saved the full screen as the ordinary size.
#[cfg(windows)]
fn state_of(window: &WebviewWindow) -> Option<(bool, bool)> {
    let handle = window.hwnd().ok()?.0;
    Some(unsafe { (IsZoomed(handle) != 0, IsIconic(handle) != 0) })
}

/// Notes where the window is now. Minimized and full screen say nothing worth keeping.
fn note(window: &WebviewWindow) {
    let Some((maximized, minimized)) = state_of(window) else {
        return;
    };
    if minimized || window.is_fullscreen().unwrap_or(true) {
        return;
    }
    let (Ok(place), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    let mut latest = LATEST.lock().unwrap();
    let mut next = latest.unwrap_or_default();
    next.maximized = maximized;
    if maximized {
        (next.max_x, next.max_y) = (place.x, place.y);
    } else {
        (next.x, next.y) = (place.x, place.y);
        (next.width, next.height) = (size.width, size.height);
    }
    // Maximized before it was ever seen at an ordinary size: nothing to return to yet.
    if next.width > 0 {
        *latest = Some(next);
    }
}

/// Puts the window back, while it is still hidden, and keeps watch from then on.
pub fn restore(window: &WebviewWindow) {
    let data = window.state::<Session>().data.clone();
    let saved = load(&data);
    // Where the window was put, to put it there again once it is showing.
    #[cfg_attr(windows, allow(unused_mut, unused_assignments))]
    let mut placed = None;
    if let Some(saved) = saved {
        let screens: Vec<Screen> = window
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|m| {
                let (at, size) = (m.position(), m.size());
                (at.x, at.y, size.width, size.height)
            })
            .collect();
        let visible = |x, y, width| screens.iter().any(|s| reaches(*s, x, y, width));
        let size = PhysicalSize::new(saved.width, saved.height);
        // A screen that has since been unplugged leaves the window in the middle instead.
        if visible(saved.x, saved.y, saved.width) {
            // Moved first: arriving on a screen with other scaling would resize it.
            let _ = window.set_position(PhysicalPosition::new(saved.x, saved.y));
            let _ = window.set_size(size);
            placed = (!saved.maximized).then_some((saved.x, saved.y));
        } else {
            let _ = window.set_size(size);
            let _ = window.center();
        }
        if saved.maximized {
            // Maximize on the screen it filled before, even if its ordinary place was
            // on another one.
            let filled = screens.iter().find(|s| {
                // A maximized window starts a few pixels outside its screen.
                s.0.abs_diff(saved.max_x) <= 32 && s.1.abs_diff(saved.max_y) <= 32
            });
            if let Some(screen) = filled {
                if !reaches(*screen, saved.x, saved.y, saved.width) {
                    let _ =
                        window.set_position(PhysicalPosition::new(screen.0 + 40, screen.1 + 40));
                }
            }
            let _ = window.maximize();
        }
    }
    *LATEST.lock().unwrap() = saved;
    // macOS and Linux may ignore a position given to a window that is not showing yet, so give it
    // once more just after it shows.
    #[cfg(not(windows))]
    if let Some((x, y)) = placed {
        let moved = window.clone();
        std::thread::spawn(move || {
            for wait in [250, 600] {
                std::thread::sleep(std::time::Duration::from_millis(wait));
                let _ = moved.set_position(PhysicalPosition::new(x, y));
            }
        });
    }
    #[cfg(windows)]
    let _ = placed;
    note(window);
    let watched = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => note(&watched),
        // Also covers shutting the PC down, which says nothing to the window first.
        WindowEvent::Focused(false) | WindowEvent::CloseRequested { .. } => save(&data),
        _ => {}
    });
}

/// For quitting and updating, which may not close the window first.
pub fn remember(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<Session>() {
        save(&state.data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_left_on_a_missing_screen_is_not_put_there() {
        let main = (0, 0, 1920, 1080);
        assert!(reaches(main, 100, 100, 1280));
        // Snapped to the left edge, with Windows' invisible border outside it.
        assert!(reaches(main, -8, 0, 960));
        assert!(!reaches(main, 2400, 100, 1280));
        assert!(!reaches(main, -1270, 100, 1280));
        assert!(!reaches(main, 100, -400, 1280));
        assert!(!reaches(main, 100, 1070, 1280));
        assert!(reaches((-2560, 0, 2560, 1440), -2000, 200, 1280));
        assert!(!reaches(main, i32::MAX, i32::MIN, u32::MAX));
    }

    #[test]
    fn nonsense_in_the_file_is_ignored() -> Result<()> {
        let temp = tempfile::tempdir()?;
        assert_eq!(load(temp.path()), None);
        fs::write(temp.path().join(FILE), r#"{"width":0,"height":0}"#)?;
        assert_eq!(load(temp.path()), None);
        let good = Placement {
            width: 1280,
            height: 800,
            maximized: true,
            ..Default::default()
        };
        *LATEST.lock().unwrap() = Some(good);
        save(temp.path());
        assert_eq!(load(temp.path()), Some(good));
        Ok(())
    }
}
