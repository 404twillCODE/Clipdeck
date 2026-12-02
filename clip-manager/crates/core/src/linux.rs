//! The Linux versions of what Windows gives the app for free: a file opened for itself
//! alone, a file's lasting identity, deleting exactly the file that was checked, and a
//! rename that never replaces anything. The functions match the ones in `macos.rs`.
//!
//! Windows refuses to open a file that another program is still writing, and refuses to
//! rename or delete one that is open. Linux allows all of that, so here the app looks
//! through `/proc/<pid>/fd` for programs that have the file open, and takes an advisory
//! `flock` as well. Recorders running as another user are not visible (their `/proc` entries
//! cannot be read), which is the same limit the Mac version has.
use anyhow::{ensure, Result};
use std::{
    ffi::CString,
    fs::{self, File},
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt, io::AsRawFd},
    path::{Path, PathBuf},
};

/// Helpers that read new files for a moment to index or preview them. They never write, so
/// they neither mean a recording is unfinished nor that a file is in use. `comm` names are
/// cut to 15 letters, so a name that is the start of a helper's counts.
const SYSTEM_READERS: [&str; 12] = [
    "tracker-extract",
    "tracker-miner-fs",
    "tracker-miner-fs-3",
    "tumblerd",
    "ffmpegthumbnailer",
    "baloo_file",
    "baloo_file_extractor",
    "gvfsd-metadata",
    "gnome-software",
    "localsearch-3",
    "localsearch-extractor-3",
    "thumbnail-helper",
];
const RENAME_NOREPLACE: u32 = 1;

fn busy(by: &[String]) -> io::Error {
    let text = if by.is_empty() {
        "The video is open in another program".to_owned()
    } else {
        format!("The video is open in another program ({})", by.join(", "))
    };
    io::Error::new(io::ErrorKind::ResourceBusy, text)
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// A name `comm` may have cut short.
fn is_system_reader(name: &str) -> bool {
    SYSTEM_READERS
        .iter()
        .any(|helper| *helper == name || (name.len() >= 15 && helper.starts_with(name)))
}

fn same_file(entry: &Path, dev: u64, ino: u64) -> bool {
    // A descriptor's link leads to the very file, so asking about it follows the link.
    fs::metadata(entry).is_ok_and(|m| m.dev() == dev && m.ino() == ino)
}

/// The programs, by number and name, that have this file open: this one included, unless
/// `except` names a descriptor of this program to leave out.
fn holders(file: &File, except: Option<i32>) -> io::Result<Vec<(u32, String)>> {
    let wanted = file.metadata()?;
    let (dev, ino) = (wanted.dev(), wanted.ino());
    let me = std::process::id();
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let Ok(entry) = entry else { continue };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        // Not readable when it belongs to another user, or has just ended.
        let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if pid == me
                && fd
                    .file_name()
                    .to_str()
                    .and_then(|n| n.parse::<i32>().ok())
                    .is_some_and(|n| Some(n) == except)
            {
                continue;
            }
            if same_file(&fd.path(), dev, ino) {
                let name = fs::read_to_string(entry.path().join("comm"))
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                found.push((pid, name));
                break;
            }
        }
    }
    Ok(found)
}

/// The names of the other programs that have this file open.
fn other_programs(file: &File, except: Option<i32>) -> io::Result<Vec<String>> {
    let me = std::process::id();
    Ok(holders(file, except)?
        .into_iter()
        .filter(|(pid, name)| *pid != me && !is_system_reader(name))
        .map(|(_, name)| name)
        .collect())
}

/// How many times this program itself has the file open, apart from `except`.
fn own_handles(file: &File, except: Option<i32>) -> io::Result<usize> {
    let me = std::process::id();
    Ok(holders(file, except)?
        .into_iter()
        .filter(|(pid, _)| *pid == me)
        .count()
        .min(1))
}

/// Whether anything at all, this program included, has the file open.
pub fn in_use(path: &Path) -> io::Result<bool> {
    let probe = match File::open(path) {
        Ok(probe) => probe,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    // Whoever else has it open, or this program with a handle other than the probe.
    Ok(!holders(&probe, Some(probe.as_raw_fd()))?
        .into_iter()
        .filter(|(pid, name)| *pid == std::process::id() || !is_system_reader(name))
        .collect::<Vec<_>>()
        .is_empty())
}

/// Opens a file for reading only when nothing else has it open, and keeps others that
/// ask for a lock out until it is closed. A recording still being written is refused.
pub fn exclusive(path: &Path) -> io::Result<File> {
    let file = File::options().read(true).open(path)?;
    // SAFETY: plain lock on a descriptor this function owns.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        return Err(if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
            busy(&[])
        } else {
            error
        });
    }
    let others = other_programs(&file, Some(file.as_raw_fd()))?;
    if !others.is_empty() {
        return Err(busy(&others));
    }
    if own_handles(&file, Some(file.as_raw_fd()))? > 0 {
        return Err(busy(&["Clipdeck".to_owned()]));
    }
    Ok(file)
}

/// The volume and file number, which stay the same across renames.
pub fn identity(file: &File) -> io::Result<String> {
    let found = file.metadata()?;
    Ok(format!("{}:{}", found.dev(), found.ino()))
}

/// Deletes `path` only while it is still the very file `file` has open.
pub fn delete_opened(file: &File, path: &Path) -> Result<()> {
    let open = file.metadata()?;
    let named = fs::symlink_metadata(path)?;
    ensure!(
        named.is_file() && named.dev() == open.dev() && named.ino() == open.ino(),
        "Source changed since verification"
    );
    fs::remove_file(path)?;
    Ok(())
}

/// Renames without ever replacing a file already at `to`, and refuses a file another
/// program has open, as Windows does.
pub fn rename_without_replace(from: &Path, to: &Path) -> io::Result<()> {
    // A helper that peeks at a new file lets go within moments, so wait a little first.
    let mut tries = 0;
    loop {
        let file = File::open(from)?;
        let mut by = other_programs(&file, Some(file.as_raw_fd()))?;
        if by.is_empty() && own_handles(&file, Some(file.as_raw_fd()))? > 0 {
            by.push("Clipdeck".to_owned());
        }
        drop(file);
        if by.is_empty() {
            break;
        }
        tries += 1;
        if tries >= 20 {
            return Err(busy(&by));
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    let (cfrom, cto) = (c_path(from)?, c_path(to)?);
    // SAFETY: both paths are null-terminated.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            cfrom.as_ptr(),
            libc::AT_FDCWD,
            cto.as_ptr(),
            RENAME_NOREPLACE,
        )
    };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(libc::EINVAL) {
        return Err(error);
    }
    // A file system that cannot refuse a replacement itself: a hard link fails if the name
    // is taken, so the name is claimed first and the old one removed after. If links are
    // not possible there either, nothing is renamed rather than risk replacing a clip.
    fs::hard_link(from, to).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            e
        } else {
            io::Error::new(
                e.kind(),
                "This drive cannot rename without the risk of replacing a file",
            )
        }
    })?;
    fs::remove_file(from)
}

/// When the program began, in clock ticks since boot, which tells it apart from a later
/// program given the same number. Nothing once it has ended.
pub fn process_started(pid: u32) -> Option<u64> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name is in brackets and may hold spaces, so count from the last bracket.
    let rest = &text[text.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    // A zombie (Z) has ended even though its number is still taken.
    if fields.next()? == "Z" {
        return None;
    }
    // Field 22 overall; the state was field 3, so 19 more.
    fields.nth(18)?.parse().ok()
}

pub fn process_path(pid: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The words a program was started with.
pub fn command_line(pid: u32) -> Vec<String> {
    fs::read(format!("/proc/{pid}/cmdline"))
        .map(|bytes| {
            bytes
                .split(|b| *b == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A Windows game run through Wine or Proton shows up as the Wine loader. The game's own
/// `.exe` is among its words, so its file name stands in for the program file.
pub fn program_of_process(pid: u32) -> Option<PathBuf> {
    let exe = process_path(pid)?;
    if !is_wine_loader(&exe) {
        return Some(exe);
    }
    wine_game(&command_line(pid))
}

fn is_wine_loader(exe: &Path) -> bool {
    let loader = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    loader.starts_with("wine") || loader.contains("proton")
}

/// The game's own file name from a Wine command line, which may use a Windows or a Linux path.
fn wine_game(words: &[String]) -> Option<PathBuf> {
    let game = words
        .iter()
        .find(|word| word.to_lowercase().ends_with(".exe"))?;
    let name = game.rsplit(['\\', '/']).next().unwrap_or(game);
    Some(PathBuf::from(name))
}

/// Finder-style `._name` companions are a Mac thing; nothing on Linux is skipped.
pub fn apple_double(_path: &Path) -> bool {
    false
}

/// The program in front and its number, from the X server. A desktop on Wayland has no way
/// for one program to ask which window is in front, so nothing is found there unless the
/// window is an X11 one running through XWayland.
pub fn foreground_pid() -> Option<u32> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt},
    };
    let (conn, screen) = x11rb::rust_connection::RustConnection::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = |name: &str| conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok();
    let active = atom("_NET_ACTIVE_WINDOW")?.atom;
    let pid_atom = atom("_NET_WM_PID")?.atom;
    let reply = conn
        .get_property(false, root, active, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let window = reply.value32()?.next().filter(|w| *w != 0)?;
    let reply = conn
        .get_property(false, window, pid_atom, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let pid = reply.value32()?.next().filter(|pid| *pid != 0);
    pid
}

/// Every window the window manager lists, as the owning program's number and the window's
/// title, most recently used last. Nothing without an X server.
pub fn listed_windows() -> Vec<(u32, String)> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt},
    };
    let Ok((conn, screen)) = x11rb::rust_connection::RustConnection::connect(None) else {
        return Vec::new();
    };
    let Some(root) = conn.setup().roots.get(screen).map(|s| s.root) else {
        return Vec::new();
    };
    let atom = |name: &str| {
        conn.intern_atom(false, name.as_bytes())
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
    };
    let (Some(list), Some(pid_atom), Some(name_atom), Some(utf8)) = (
        atom("_NET_CLIENT_LIST"),
        atom("_NET_WM_PID"),
        atom("_NET_WM_NAME"),
        atom("UTF8_STRING"),
    ) else {
        return Vec::new();
    };
    let Some(windows) = conn
        .get_property(false, root, list, AtomEnum::WINDOW, 0, 1024)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>()))
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for window in windows {
        let pid = conn
            .get_property(false, window, pid_atom, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut v| v.next()));
        let title = conn
            .get_property(false, window, name_atom, utf8, 0, 256)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.value).into_owned())
            .unwrap_or_default();
        if let (Some(pid), false) = (pid, title.is_empty()) {
            found.push((pid, title));
        }
    }
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn another_open_handle_or_program_blocks_and_rename_never_replaces() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("a.mp4");
        let b = dir.path().join("b.mp4");
        fs::write(&a, b"a")?;
        fs::write(&b, b"b")?;
        {
            let _reader = File::open(&a)?;
            assert!(exclusive(&a).is_err());
            assert!(in_use(&a)?);
            assert!(rename_without_replace(&a, &dir.path().join("c.mp4")).is_err());
        }
        // Another program writing, as a recorder does.
        let mut child = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("exec 3>>'{}'; exec sleep 5", a.display()))
            .spawn()?;
        std::thread::sleep(std::time::Duration::from_millis(400));
        let held = exclusive(&a);
        child.kill()?;
        child.wait()?;
        assert!(held.is_err());
        let locked = exclusive(&a)?;
        assert!(exclusive(&a).is_err(), "one at a time");
        drop(locked);
        assert!(rename_without_replace(&a, &b).is_err());
        assert_eq!(fs::read(&b)?, b"b");
        rename_without_replace(&a, &dir.path().join("c.mp4"))?;
        assert!(!a.exists());
        Ok(())
    }

    #[test]
    fn only_the_checked_file_is_deleted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("a.mp4");
        fs::write(&a, b"first")?;
        let first = File::open(&a)?;
        let before = identity(&first)?;
        // Replaced under the same name.
        fs::remove_file(&a)?;
        let mut other = File::create(&a)?;
        other.write_all(b"second")?;
        assert!(delete_opened(&first, &a).is_err());
        assert!(a.exists());
        let second = File::open(&a)?;
        assert_ne!(identity(&second)?, before);
        delete_opened(&second, &a)?;
        assert!(!a.exists());
        assert!(process_started(std::process::id()).is_some());
        assert!(process_path(std::process::id()).is_some());
        Ok(())
    }

    #[test]
    fn wine_games_are_named_by_their_exe_and_ordinary_programs_by_their_file() {
        let me = program_of_process(std::process::id()).unwrap();
        assert!(me.is_absolute());
        assert!(!is_system_reader("firefox") && is_system_reader("tracker-extract"));
        assert!(is_wine_loader(Path::new("/usr/lib/wine/wine64-preloader")));
        assert!(!is_wine_loader(Path::new("/usr/bin/firefox")));
        let words = |text: &[&str]| text.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(
            wine_game(&words(&["Z:\\games\\GTA5.exe", "-fullscreen"])),
            Some(PathBuf::from("GTA5.exe"))
        );
        assert_eq!(
            wine_game(&words(&["/home/a/Games/Cs2/cs2.EXE"])),
            Some(PathBuf::from("cs2.EXE"))
        );
        assert_eq!(wine_game(&words(&["wine64-preloader", "--help"])), None);
    }
}
