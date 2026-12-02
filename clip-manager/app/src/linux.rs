//! What Linux uses where Windows has its own tools: the clipboard, the file manager,
//! starting at login, the network page, the Videos folder and replacing the AppImage on
//! update. Everything here is best effort and says plainly when a desktop cannot do it.
use super::*;
use std::{
    io::Write,
    process::{Command, Stdio},
};

/// A file's address as a file manager writes it: `file:///` and percent-encoded.
fn uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut text = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                text.push(*byte as char)
            }
            other => text.push_str(&format!("%{other:02X}")),
        }
    }
    text
}

/// What the clipboard is told: the type and the text, for the file managers of this desktop.
/// GNOME, Cinnamon, MATE, Xfce and LXQt paste files from `x-special/gnome-copied-files`; KDE
/// pastes a plain list of addresses.
fn clipboard_offer(paths: &[&Path], desktop: &str) -> (&'static str, String) {
    let uris: Vec<String> = paths.iter().map(|p| uri(p)).collect();
    if desktop.to_uppercase().contains("KDE") {
        ("text/uri-list", uris.join("\r\n"))
    } else {
        (
            "x-special/gnome-copied-files",
            format!("copy\n{}", uris.join("\n")),
        )
    }
}

/// Puts files on the clipboard, ready to paste into the file manager. Needs `wl-copy`
/// (Wayland) or `xclip` (X11), which many desktops do not install by default.
pub fn copy_files(paths: &[&Path]) -> Result<()> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let (kind, text) = clipboard_offer(paths, &desktop);
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let attempts: Vec<(&str, Vec<&str>)> = if wayland {
        vec![
            ("wl-copy", vec!["--type", kind]),
            ("xclip", vec!["-selection", "clipboard", "-t", kind]),
        ]
    } else {
        vec![
            ("xclip", vec!["-selection", "clipboard", "-t", kind]),
            ("wl-copy", vec!["--type", kind]),
        ]
    };
    for (program, args) in attempts {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        child
            .stdin
            .take()
            .context("No clipboard input")?
            .write_all(text.as_bytes())?;
        // Both programs stay running to serve the clipboard until something else is copied,
        // so one thread waits for each to finish and the program never keeps a dead one.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(());
    }
    anyhow::bail!(
        "Copying files needs xclip (or wl-clipboard on Wayland). Install one and try again"
    )
}

/// Opens the file manager with the file selected where the desktop supports it, and
/// otherwise with its folder.
pub fn reveal(path: &Path) -> Result<()> {
    let shown = Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
        ])
        .arg(format!("array:string:{}", uri(path)))
        .arg("string:")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !shown {
        Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn()
            .context("Could not open the file manager (xdg-open is missing)")?;
    }
    Ok(())
}

/// The closest thing to Windows' Private network setting is the desktop's network page.
pub fn network_settings() -> Result<()> {
    for (program, args) in [
        ("gnome-control-center", vec!["network"]),
        ("kcmshell6", vec!["kcm_networkmanagement"]),
        ("kcmshell5", vec!["kcm_networkmanagement"]),
        ("nm-connection-editor", vec![]),
        ("xfce4-settings-manager", vec![]),
    ] {
        if Command::new(program).args(args).spawn().is_ok() {
            return Ok(());
        }
    }
    anyhow::bail!("Open your desktop's network settings to check this computer's connection")
}

/// Where watching computers save clips: Videos, as Windows does.
pub fn videos() -> Result<PathBuf> {
    if let Some(found) = Command::new("xdg-user-dir")
        .arg("VIDEOS")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|text| PathBuf::from(text.trim()))
        .filter(|p| p.is_absolute())
    {
        return Ok(found);
    }
    let home = std::env::var_os("HOME").context("Missing home folder")?;
    Ok(PathBuf::from(home).join("Videos"))
}

/// The AppImage file, only when this program really is running from inside one. Programs
/// started from an AppImage (a terminal, an editor) inherit `APPIMAGE`, so it counts only
/// when this program's own file is inside `APPDIR`, which the AppImage runtime sets.
fn appimage_from(
    appimage: Option<std::ffi::OsString>,
    appdir: Option<std::ffi::OsString>,
    exe: &Path,
) -> Option<PathBuf> {
    let (appimage, appdir) = (appimage?, appdir?);
    exe.starts_with(appdir).then(|| PathBuf::from(appimage))
}

fn running_appimage() -> Option<PathBuf> {
    appimage_from(
        std::env::var_os("APPIMAGE"),
        std::env::var_os("APPDIR"),
        &std::env::current_exe().ok()?,
    )
}

/// The file that is running. Inside an AppImage, `current_exe` points into a temporary mount
/// that goes away on exit, so the AppImage file itself is named.
pub fn running_file() -> Result<PathBuf> {
    match running_appimage() {
        Some(path) => Ok(path),
        None => Ok(std::env::current_exe()?),
    }
}

fn autostart_file(name: &str) -> Result<PathBuf> {
    let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => {
            PathBuf::from(std::env::var_os("HOME").context("Missing home folder")?).join(".config")
        }
    };
    Ok(config
        .join("autostart")
        .join(format!("{}.desktop", name.to_lowercase())))
}

/// A quoted word in a desktop entry's Exec line.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    // A desktop entry is itself a string file: its backslashes are doubled once more.
    out.replace('\\', "\\\\")
}

/// What runs at login: the app, told it started by itself.
pub fn login_item(name: &str, exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec={} --autostart\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        quoted(&exe.display().to_string().replace('%', "%%"))
    )
}

/// Starts at login for this user, as Windows' Run key does.
pub fn set_login(name: &str, enable: bool) -> Result<()> {
    let file = autostart_file(name)?;
    if enable {
        fs::create_dir_all(file.parent().context("Missing folder")?)?;
        fs::write(&file, login_item(name, &running_file()?))?;
    } else if let Err(e) = fs::remove_file(&file) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}

pub fn starts_at_login(name: &str) -> bool {
    autostart_file(name).is_ok_and(|file| file.is_file())
}

/// The AppImage that can be replaced, or why this copy cannot update itself. A copy installed
/// from the `.deb` package belongs to the package manager. Asked before anything is downloaded.
pub fn can_update() -> Result<PathBuf> {
    running_appimage().context(
        "This copy of Clipdeck was installed from a package and cannot update itself. Download the new version from the Clipdeck releases page",
    )
}

/// Puts the downloaded file in `current`'s place once it has shown it runs. The old file stays
/// mounted for this run, so it can be replaced while open. A file that does not run changes
/// nothing.
fn swap_appimage(download: &Path, current: &Path, version: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let folder = current.parent().context("Missing folder")?;
    // Next to the old file, so the swap is one rename on the same drive.
    let staged = tempfile::Builder::new()
        .prefix(".clipdeck-update-")
        .tempfile_in(folder)
        .context(format!(
            "Clipdeck cannot write to {}. Move the AppImage somewhere you can write, then update",
            folder.display()
        ))?
        // No open handle is kept, or the new file could not be started while it is written.
        .into_temp_path();
    fs::copy(download, &staged)?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(0o755))?;
    // Right after being written, the file can briefly be held open by a program another thread
    // started, which makes starting it fail with "text file busy".
    let mut works = false;
    for _ in 0..10 {
        match Command::new(staged.as_os_str())
            .arg("--appimage-version")
            // Not meant for a check that must not open the app.
            .env_remove("APPIMAGE_EXTRACT_AND_RUN")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Err(e) if e.raw_os_error() == Some(26) => {
                std::thread::sleep(std::time::Duration::from_millis(200))
            }
            other => {
                works = other.is_ok_and(|s| s.success());
                break;
            }
        }
    }
    ensure!(
        works,
        "The download is not a working Clipdeck {version}, so it was not installed"
    );
    staged.persist(current).map_err(|e| e.error)?;
    Ok(())
}

/// Swaps the running AppImage for the new one that was downloaded and checked, then opens it
/// once this one has quit.
pub fn replace_app(download: &Path, version: &str) -> Result<()> {
    let current = can_update()?;
    swap_appimage(download, &current, version)?;
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#)
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(&current)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_encoded_for_file_managers() {
        assert_eq!(
            uri(Path::new("/home/a b/Clip #1.mp4")),
            "file:///home/a%20b/Clip%20%231.mp4"
        );
        let clip = Path::new("/v/a.mp4");
        assert_eq!(
            clipboard_offer(&[clip], "GNOME"),
            (
                "x-special/gnome-copied-files",
                "copy\nfile:///v/a.mp4".into()
            )
        );
        assert_eq!(clipboard_offer(&[clip], "KDE").0, "text/uri-list");
    }

    #[test]
    fn the_login_entry_opens_the_app_quietly() {
        let item = login_item("Clipdeck", Path::new("/opt/My Apps/Clipdeck.AppImage"));
        assert!(item.contains("Exec=\"/opt/My Apps/Clipdeck.AppImage\" --autostart"));
        assert_eq!(quoted("a$b"), r#""a\\$b""#);
        assert!(item.starts_with("[Desktop Entry]"));
    }

    #[test]
    fn a_login_entry_can_be_made_and_removed() -> Result<()> {
        let home = tempfile::tempdir()?;
        // Only this test changes the variable, and it sets it before anything reads it.
        std::env::set_var("XDG_CONFIG_HOME", home.path());
        set_login("ClipdeckTest", true)?;
        assert!(starts_at_login("ClipdeckTest"));
        set_login("ClipdeckTest", false)?;
        assert!(!starts_at_login("ClipdeckTest"));
        set_login("ClipdeckTest", false)?;
        Ok(())
    }

    #[test]
    fn a_package_install_cannot_replace_itself() {
        if std::env::var_os("APPIMAGE").is_none() {
            let error = can_update().unwrap_err();
            assert!(error.to_string().contains("installed from a package"));
            let error = replace_app(Path::new("/nonexistent"), "9.9.9").unwrap_err();
            assert!(error.to_string().contains("installed from a package"));
        }
    }

    #[test]
    fn only_this_programs_own_appimage_counts() {
        let some = |t: &str| Some(std::ffi::OsString::from(t));
        let exe = Path::new("/tmp/.mount_Clip/usr/bin/clipdeck");
        assert_eq!(
            appimage_from(some("/a/Clipdeck.AppImage"), some("/tmp/.mount_Clip"), exe),
            Some(PathBuf::from("/a/Clipdeck.AppImage"))
        );
        // Inherited from another AppImage's child process, or a .deb install.
        assert_eq!(
            appimage_from(
                some("/a/Cursor.AppImage"),
                some("/tmp/.mount_Cur"),
                Path::new("/usr/bin/clipdeck")
            ),
            None
        );
        assert_eq!(appimage_from(some("/a/x.AppImage"), None, exe), None);
    }

    #[test]
    fn an_update_replaces_only_a_file_that_runs() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let current = folder.path().join("Clipdeck.AppImage");
        fs::write(&current, "old")?;
        // A download that does not run changes nothing.
        let broken = folder.path().join("broken");
        fs::write(&broken, "#!/bin/sh\nexit 1\n")?;
        assert!(swap_appimage(&broken, &current, "9.9.9").is_err());
        assert_eq!(fs::read_to_string(&current)?, "old");
        // One that does run takes the old file's place, and leaves nothing behind.
        let good = folder.path().join("good");
        fs::write(&good, "#!/bin/sh\nexit 0\n")?;
        swap_appimage(&good, &current, "9.9.9")?;
        assert!(fs::read_to_string(&current)?.contains("exit 0"));
        let left: Vec<_> = fs::read_dir(folder.path())?
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".clipdeck-update-")
            })
            .collect();
        assert!(left.is_empty());
        Ok(())
    }
}
