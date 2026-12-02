//! The Mac versions of what Windows gives the app for free: a file opened for itself
//! alone, a file's lasting identity, deleting exactly the file that was checked, and a
//! rename that never replaces anything.
//!
//! Windows refuses to open a file that another program is still writing, and refuses to
//! rename or delete one that is open. macOS allows all of that, so here the app asks the
//! system which programs have the file open, and takes an advisory lock as well.
use anyhow::{ensure, Result};
use std::{
    ffi::{c_char, c_int, c_void, CString},
    fs::File,
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt, fs::OpenOptionsExt, io::AsRawFd},
    path::Path,
};

extern "C" {
    fn proc_listpidspath(
        kind: u32,
        typeinfo: u32,
        path: *const c_char,
        pathflags: u32,
        buffer: *mut c_void,
        buffersize: c_int,
    ) -> c_int;
    fn proc_pidinfo(
        pid: c_int,
        flavor: c_int,
        arg: u64,
        buffer: *mut c_void,
        buffersize: c_int,
    ) -> c_int;
    fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> c_int;
    fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
}
/// macOS's own helpers that read new files for a moment to index or preview them. They
/// never write, so they neither mean a recording is unfinished nor that a file is in use.
const SYSTEM_READERS: [&str; 9] = [
    "mdworker",
    "mdworker_shared",
    "mds",
    "mds_stores",
    "QuickLookUIService",
    "quicklookd",
    "com.apple.quicklook.ThumbnailsAgent",
    "ThumbnailExtension",
    "revisiond",
];
const PROC_ALL_PIDS: u32 = 1;
/// Leaves out programs that only watch for changes, such as Finder windows.
const PROC_LISTPIDSPATH_EXCLUDE_EVTONLY: u32 = 2;
const PROC_PIDLISTFDS: c_int = 1;
const PROX_FDTYPE_VNODE: u32 = 1;
const RENAME_EXCL: u32 = 0x4;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcFdInfo {
    fd: i32,
    kind: u32,
}

fn busy(by: &[String]) -> io::Error {
    let text = if by.is_empty() {
        "The video is open in another program".to_owned()
    } else {
        format!("The video is open in another program ({})", by.join(", "))
    };
    io::Error::new(io::ErrorKind::ResourceBusy, text)
}

fn name_of(pid: i32) -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: the buffer is as large as stated.
    let len = unsafe { proc_name(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    String::from_utf8_lossy(&buffer[..len.max(0) as usize]).into_owned()
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// The names of the other programs that have this file open.
fn other_programs(path: &Path) -> io::Result<Vec<String>> {
    let path = c_path(path)?;
    let mut pids = vec![0i32; 4096];
    // SAFETY: the buffer is as large as stated, and the path is null-terminated.
    let bytes = unsafe {
        proc_listpidspath(
            PROC_ALL_PIDS,
            0,
            path.as_ptr(),
            PROC_LISTPIDSPATH_EXCLUDE_EVTONLY,
            pids.as_mut_ptr().cast(),
            (pids.len() * 4) as c_int,
        )
    };
    if bytes < 0 {
        return Err(io::Error::last_os_error());
    }
    pids.truncate(bytes as usize / 4);
    let me = std::process::id() as i32;
    Ok(pids
        .into_iter()
        .filter(|p| *p > 0 && *p != me)
        .map(name_of)
        .filter(|name| !is_system_reader(name))
        .collect())
}

/// macOS may shorten a long program name, so a name that is the start of a helper's counts.
fn is_system_reader(name: &str) -> bool {
    SYSTEM_READERS
        .iter()
        .any(|helper| *helper == name || (name.len() >= 15 && helper.starts_with(name)))
}

/// How many times this program itself has the file open, apart from `except`.
fn own_handles(file: &File, except: Option<c_int>) -> io::Result<usize> {
    let wanted = file.metadata()?;
    let mut fds = vec![ProcFdInfo::default(); 4096];
    // SAFETY: the buffer is as large as stated.
    let bytes = unsafe {
        proc_pidinfo(
            std::process::id() as c_int,
            PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            (fds.len() * std::mem::size_of::<ProcFdInfo>()) as c_int,
        )
    };
    if bytes <= 0 {
        return Err(io::Error::last_os_error());
    }
    fds.truncate(bytes as usize / std::mem::size_of::<ProcFdInfo>());
    let mut count = 0;
    for info in fds {
        if info.kind != PROX_FDTYPE_VNODE || Some(info.fd) == except {
            continue;
        }
        // SAFETY: fstat only reads the descriptor's metadata into `stat`.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(info.fd, &mut stat) } == 0
            && stat.st_dev as u64 == wanted.dev()
            && stat.st_ino == wanted.ino()
        {
            count += 1;
        }
    }
    Ok(count)
}

/// Whether anything at all, this program included, has the file open.
pub fn in_use(path: &Path) -> io::Result<bool> {
    if !other_programs(path)?.is_empty() {
        return Ok(true);
    }
    match File::open(path) {
        Ok(probe) => Ok(own_handles(&probe, Some(probe.as_raw_fd()))? > 0),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Opens a file for reading only when nothing else has it open, and keeps others that
/// ask for a lock out until it is closed. A recording still being written is refused.
pub fn exclusive(path: &Path) -> io::Result<File> {
    // Something else may hold the lock for a split second (macOS looks at every new file), so
    // ask a few times before saying the file is in use.
    let mut tries = 0;
    let file = loop {
        match File::options()
            .read(true)
            .custom_flags(libc::O_EXLOCK | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => break file,
            Err(e) if e.raw_os_error() == Some(libc::EWOULDBLOCK) => {
                tries += 1;
                if tries >= 8 {
                    return Err(busy(&[]));
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            Err(e) => return Err(e),
        }
    };
    // SAFETY: plain flag change on a descriptor this function owns.
    unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
    }
    let others = other_programs(path)?;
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
    let named = std::fs::symlink_metadata(path)?;
    ensure!(
        named.is_file() && named.dev() == open.dev() && named.ino() == open.ino(),
        "Source changed since verification"
    );
    std::fs::remove_file(path)?;
    Ok(())
}

/// Renames without ever replacing a file already at `to`, and refuses a file another
/// program has open, as Windows does.
pub fn rename_without_replace(from: &Path, to: &Path) -> io::Result<()> {
    // A helper that peeks at a new file lets go within moments, so wait a little first.
    let mut tries = 0;
    loop {
        let mut by = other_programs(from)?;
        if by.is_empty() && File::open(from).and_then(|f| own_handles(&f, Some(f.as_raw_fd())))? > 0
        {
            by.push("Clipdeck".to_owned());
        }
        if by.is_empty() {
            break;
        }
        tries += 1;
        if tries >= 20 {
            return Err(busy(&by));
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    let (from, to) = (c_path(from)?, c_path(to)?);
    // SAFETY: both paths are null-terminated.
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The program's file and when it started, which tells it apart from a later program
/// given the same number. Nothing once it has ended.
pub fn process_started(pid: u32) -> Option<u64> {
    // SAFETY: the buffer is the size of the structure asked for.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as c_int;
    let got = unsafe {
        proc_pidinfo(
            pid as c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&mut info as *mut libc::proc_bsdinfo).cast(),
            size,
        )
    };
    // A zombie (status 5) has ended even though its number is still taken.
    (got == size && info.pbi_status != 5)
        .then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

pub fn process_path(pid: u32) -> Option<std::path::PathBuf> {
    let mut buffer = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as large as stated.
    let len = unsafe {
        libc::proc_pidpath(
            pid as c_int,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
        )
    };
    (len > 0).then(|| {
        buffer.truncate(len as usize);
        std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&buffer))
    })
}

/// Finder leaves `._name` files beside videos on USB drives. They are not videos.
pub fn apple_double(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.as_bytes().starts_with(b"._"))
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
        std::fs::write(&a, b"a")?;
        std::fs::write(&b, b"b")?;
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
        assert_eq!(std::fs::read(&b)?, b"b");
        rename_without_replace(&a, &dir.path().join("c.mp4"))?;
        assert!(!a.exists());
        Ok(())
    }

    #[test]
    fn only_the_checked_file_is_deleted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = dir.path().join("a.mp4");
        std::fs::write(&a, b"first")?;
        let first = File::open(&a)?;
        let before = identity(&first)?;
        // Replaced under the same name.
        std::fs::remove_file(&a)?;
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
}
