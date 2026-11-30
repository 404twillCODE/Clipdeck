//! What the Mac uses where Windows has its own tools: the clipboard, Finder, the Trash,
//! starting at login, the menu bar's colours, app icons and replacing the app on update.
use super::*;
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSArray, NSFileManager, NSString, NSUserDefaults, NSURL};

fn url(path: &Path) -> objc2::rc::Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Puts files on the clipboard, ready to paste into Finder, Messages or Discord.
pub fn copy_files(paths: &[&Path]) -> Result<()> {
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboard, NSPasteboardWriting};
    autoreleasepool(|_| {
        let urls: Vec<_> = paths.iter().map(|p| url(p)).collect();
        let items: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = urls
            .iter()
            .map(|u| ProtocolObject::from_ref(&**u))
            .collect();
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        ensure!(
            board.writeObjects(&NSArray::from_slice(&items)),
            "Could not use the clipboard"
        );
        Ok(())
    })
}

/// Opens a Finder window with the file selected.
pub fn reveal(path: &Path) -> Result<()> {
    std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .spawn()?;
    Ok(())
}

/// The closest thing to Windows' Private network setting is the Network page.
pub fn network_settings() -> Result<()> {
    std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.Network-Settings.extension")
        .spawn()?;
    Ok(())
}

/// Moves a file to the Trash and says where it went, so undo can put it back exactly.
pub fn trash(path: &Path) -> Result<PathBuf> {
    autoreleasepool(|_| {
        let mut landed = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url(path), Some(&mut landed))
            .map_err(|e| anyhow::anyhow!("{}", e.localizedDescription()))?;
        let landed = landed
            .and_then(|u| u.path())
            .context("Check the Trash to restore this clip")?;
        Ok(PathBuf::from(landed.to_string()))
    })
}

/// Puts a trashed file back where it was, never over another file.
pub fn restore(trashed: &Path, original: &Path) -> Result<()> {
    ensure!(trashed.is_file(), "Item no longer in the Trash");
    clip_core::macos::rename_without_replace(trashed, original)?;
    Ok(())
}

/// Whether the menu bar is dark.
pub fn dark_menu_bar() -> bool {
    autoreleasepool(|_| {
        NSUserDefaults::standardUserDefaults()
            .stringForKey(&NSString::from_str("AppleInterfaceStyle"))
            .is_some_and(|s| s.to_string().eq_ignore_ascii_case("dark"))
    })
}

/// The app bundle a program file belongs to.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")))
        .map(Path::to_owned)
}

/// A program's icon as a 64 pixel square, as Finder shows it.
pub fn icon(exe: &Path) -> Option<image::RgbaImage> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    let target = bundle_of(exe).unwrap_or_else(|| exe.to_owned());
    let png = autoreleasepool(|_| {
        let icon = NSWorkspace::sharedWorkspace()
            .iconForFile(&NSString::from_str(&target.to_string_lossy()));
        icon.setSize(objc2_foundation::NSSize::new(64.0, 64.0));
        let tiff = icon.TIFFRepresentation()?;
        let bitmap = NSBitmapImageRep::imageRepWithData(&tiff)?;
        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &objc2_foundation::NSDictionary::new(),
            )
        }?;
        Some(png.to_vec())
    })?;
    let picture = image::load_from_memory(&png).ok()?.into_rgba8();
    Some(image::imageops::resize(
        &picture,
        64,
        64,
        image::imageops::FilterType::Triangle,
    ))
}

fn launch_agent(name: &str) -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("Missing home folder")?;
    let label = format!("dev.404twill.{}", name.to_lowercase());
    Ok(PathBuf::from(home)
        .join("Library/LaunchAgents")
        .join(format!("{label}.plist")))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What runs at login: the app, opened in the background, told it started by itself.
pub fn login_item(name: &str, exe: &Path) -> String {
    let arguments: Vec<String> = match bundle_of(exe) {
        Some(bundle) => vec![
            "/usr/bin/open".into(),
            "-g".into(),
            "-a".into(),
            bundle.display().to_string(),
            "--args".into(),
            "--autostart".into(),
        ],
        None => vec![exe.display().to_string(), "--autostart".into()],
    };
    let items: String = arguments
        .iter()
        .map(|a| format!("\n        <string>{}</string>", escape(a)))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.404twill.{}</string>
    <key>ProgramArguments</key>
    <array>{items}
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
        escape(&name.to_lowercase())
    )
}

/// Starts at login for this Mac user, as Windows' Run key does.
pub fn set_login(name: &str, enable: bool) -> Result<()> {
    let file = launch_agent(name)?;
    if enable {
        fs::create_dir_all(file.parent().context("Missing folder")?)?;
        fs::write(&file, login_item(name, &std::env::current_exe()?))?;
    } else if let Err(e) = fs::remove_file(&file) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}

pub fn starts_at_login(name: &str) -> bool {
    launch_agent(name).is_ok_and(|f| f.is_file())
}

/// Where watching computers save clips: Movies, as Windows uses Videos.
pub fn movies() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("Missing home folder")?;
    Ok(PathBuf::from(home).join("Movies"))
}

/// Swaps the running app for the new one that was downloaded and checked, then opens it
/// once this one has quit.
pub fn replace_app(archive: &Path, version: &str) -> Result<()> {
    let bundle =
        bundle_of(&std::env::current_exe()?).context("Updates are installed into Clipdeck.app")?;
    let work = swap_bundle(&bundle, archive, version)?;
    // Opens the new app once this one has quit, then clears away the old one.
    std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; /usr/bin/open "$2"; rm -rf "$3""#)
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(&bundle)
        .arg(&work)
        .spawn()?;
    Ok(())
}

/// Unpacks the update beside `bundle`, checks it is Clipdeck at `version`, and puts it in
/// the old one's place. The old app is kept in the returned folder until the new one is in
/// place, so a failure part way puts the old one back.
fn swap_bundle(bundle: &Path, archive: &Path, version: &str) -> Result<PathBuf> {
    let folder = bundle.parent().context("Missing Applications folder")?;
    let work = tempfile::Builder::new()
        .prefix(".clipdeck-update-")
        .tempdir_in(folder)
        .context("Clipdeck cannot write to its folder. Drag it into Applications, then update")?;
    let unpacked = std::process::Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(work.path())
        .status()?;
    ensure!(unpacked.success(), "The update could not be unpacked");
    let fresh = work.path().join("Clipdeck.app");
    let read = |key: &str| -> String {
        std::process::Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", &format!("Print :{key}")])
            .arg(fresh.join("Contents/Info.plist"))
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    ensure!(
        read("CFBundleIdentifier") == "dev.404twill.clipdeck"
            && read("CFBundleShortVersionString") == version
            && fresh.join("Contents/MacOS/clipdeck").is_file(),
        "The update is not the expected Clipdeck, so it was not installed"
    );
    let old = work.path().join("previous.app");
    fs::rename(bundle, &old)?;
    if let Err(e) = fs::rename(&fresh, bundle) {
        fs::rename(&old, bundle)?;
        return Err(e.into());
    }
    Ok(work.keep())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_and_restore_exactly_and_never_over_another_file() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let p = root.join("clipdeck test fixture.mp4");
        fs::write(&p, b"fixture")?;
        let trashed = trash(&p)?;
        assert!(!p.exists() && trashed.is_file());
        fs::write(&p, b"newer")?;
        assert!(restore(&trashed, &p).is_err());
        fs::remove_file(&p)?;
        restore(&trashed, &p)?;
        assert_eq!(fs::read(&p)?, b"fixture");
        assert!(restore(&trashed, &p).is_err());
        Ok(())
    }

    #[test]
    fn login_item_opens_the_app_quietly() {
        let item = login_item(
            "Clipdeck",
            Path::new("/Applications/Clip & deck.app/Contents/MacOS/clipdeck"),
        );
        assert!(item.contains("<string>/Applications/Clip &amp; deck.app</string>"));
        assert!(item.contains("<string>--autostart</string>"));
        assert!(item.contains("dev.404twill.clipdeck"));
        let bare = login_item("Clipdeck", Path::new("/tmp/clipdeck"));
        assert!(bare.contains("<string>/tmp/clipdeck</string>"));
    }

    fn fake_app(folder: &Path, id: &str, version: &str) -> Result<PathBuf> {
        let app = folder.join("Clipdeck.app");
        fs::create_dir_all(app.join("Contents/MacOS"))?;
        fs::write(app.join("Contents/MacOS/clipdeck"), version)?;
        fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
            ),
        )?;
        Ok(app)
    }

    #[test]
    fn an_update_replaces_only_a_checked_clipdeck() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let applications = temp.path().join("Applications");
        let installed = fake_app(&applications, "dev.404twill.clipdeck", "1.0.0")?;
        let pack = |id: &str, version: &str| -> Result<PathBuf> {
            let source = tempfile::tempdir_in(temp.path())?.keep();
            fake_app(&source, id, version)?;
            let archive = source.join("update.tar.gz");
            let made = std::process::Command::new("/usr/bin/tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(&source)
                .arg("Clipdeck.app")
                .status()?;
            ensure!(made.success(), "tar");
            Ok(archive)
        };
        // Another app, or the wrong version, is refused and the installed one stays.
        assert!(swap_bundle(&installed, &pack("com.example.other", "1.2.0")?, "1.2.0").is_err());
        assert!(swap_bundle(
            &installed,
            &pack("dev.404twill.clipdeck", "1.1.0")?,
            "1.2.0"
        )
        .is_err());
        assert_eq!(
            fs::read(installed.join("Contents/MacOS/clipdeck"))?,
            b"1.0.0"
        );
        let work = swap_bundle(
            &installed,
            &pack("dev.404twill.clipdeck", "1.2.0")?,
            "1.2.0",
        )?;
        assert_eq!(
            fs::read(installed.join("Contents/MacOS/clipdeck"))?,
            b"1.2.0"
        );
        assert!(work.join("previous.app/Contents/MacOS/clipdeck").is_file());
        Ok(())
    }

    #[test]
    fn finder_has_an_icon() {
        let finder = Path::new("/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder");
        let picture = icon(finder).expect("icon");
        assert_eq!(picture.dimensions(), (64, 64));
    }
}
