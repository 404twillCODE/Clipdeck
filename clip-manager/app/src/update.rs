//! One-press updates. The newest installer comes from this project's GitHub releases, is
//! checked against the fingerprint GitHub publishes for it, and installs over this one.
use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

const LATEST: &str = "https://api.github.com/repos/404twillCODE/Clipdeck/releases/latest";
/// Installers may only come from this project's own releases.
const DOWNLOADS: &str = "https://github.com/404twillCODE/Clipdeck/releases/download/";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug)]
struct Release {
    version: String,
    url: String,
    sha256: String,
    notes: String,
}

/// The release file each kind of computer installs. Installed Windows apps look for exactly
/// this installer name, so it never changes. A Mac takes the app itself, packed.
#[cfg(windows)]
fn asset_name(version: &str) -> String {
    format!("Clipdeck_{version}_x64-setup.exe")
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn asset_name(version: &str) -> String {
    format!("Clipdeck_{version}_aarch64.app.tar.gz")
}
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn asset_name(version: &str) -> String {
    format!("Clipdeck_{version}_x64.app.tar.gz")
}

/// Linux updates the AppImage itself. A `.deb` is the same release's other file, for people who
/// install through the package manager; those copies are told where to download the new one.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn asset_name(version: &str) -> String {
    format!("Clipdeck_{version}_amd64.AppImage")
}

pub fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    Some((next()?, next()?, next()?))
}

fn newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// Picks the installer out of GitHub's description of a release.
fn read(release: &Value) -> Result<Release> {
    let tag = release["tag_name"]
        .as_str()
        .context("Release without a version")?;
    let asset = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| {
            // A mislabelled release would otherwise be offered again after installing.
            let expected = asset_name(tag.trim_start_matches('v'));
            a["name"].as_str() == Some(expected.as_str())
        })
        .context("That release has no installer")?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default();
    ensure!(url.starts_with(DOWNLOADS), "Unexpected download address");
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .context("That release cannot be checked")?;
    Ok(Release {
        version: tag.trim_start_matches('v').to_owned(),
        url: url.to_owned(),
        sha256: sha256.to_lowercase(),
        notes: release["body"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(2000)
            .collect(),
    })
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(true)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent("Clipdeck")
        .build()
}

/// `None` when there is no published release yet.
fn latest() -> Result<Option<Release>> {
    match agent().get(LATEST).call() {
        Ok(reply) => Ok(Some(read(&serde_json::from_reader(
            reply.into_reader().take(1 << 20),
        )?)?)),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(e) => Err(e).context("Could not reach GitHub"),
    }
}

/// While Clipdeck sits in the tray, a Windows notification says an update is waiting.
pub fn watch(app: tauri::AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    thread::spawn(move || {
        let mut told = String::new();
        loop {
            thread::sleep(Duration::from_secs(3 * 60));
            if app.get_webview_window("main").is_none() {
                if let Ok(Some(release)) = latest() {
                    if newer(&release.version, CURRENT) && told != release.version {
                        let _ = app
                            .notification()
                            .builder()
                            .title(format!("Clipdeck {} is ready", release.version))
                            .body("Open Clipdeck to update.")
                            .show();
                        told = release.version;
                    }
                }
            }
            thread::sleep(Duration::from_secs(3 * 60 * 60));
        }
    });
}

#[tauri::command]
pub async fn check_update() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let found = latest().map_err(|e| format!("{e:#}"))?;
        Ok(match found {
            Some(release) if newer(&release.version, CURRENT) => json!({
                "current": CURRENT,
                "available": release.version,
                "notes": release.notes,
            }),
            _ => json!({"current": CURRENT, "available": null}),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn download(release: &Release) -> Result<PathBuf> {
    let folder = std::env::temp_dir().join("Clipdeck-update");
    fs::create_dir_all(&folder)?;
    let mut stage = tempfile::Builder::new()
        .suffix(".partial")
        .tempfile_in(&folder)?;
    let mut source = agent()
        .get(&release.url)
        .call()
        .context("Could not download the update")?
        .into_reader()
        .take(1 << 30);
    let mut hash = Sha256::new();
    let mut block = vec![0; 1 << 16];
    loop {
        let read = source.read(&mut block)?;
        if read == 0 {
            break;
        }
        hash.update(&block[..read]);
        stage.write_all(&block[..read])?;
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    ensure!(
        found == release.sha256,
        "The download did not match the release, so it was not installed"
    );
    stage.as_file().sync_all()?;
    let path = folder.join(if cfg!(windows) {
        "Clipdeck-setup.exe"
    } else if cfg!(target_os = "linux") {
        "Clipdeck-update.AppImage"
    } else {
        "Clipdeck-update.app.tar.gz"
    });
    stage.persist(&path).map_err(|e| e.error)?;
    Ok(path)
}

/// The checked app takes this one's place and opens once this one has quit.
#[cfg(target_os = "macos")]
fn run(archive: &Path, version: &str) -> Result<()> {
    mac::replace_app(archive, version)
}

/// The checked AppImage takes the running one's place and opens once this one has quit.
#[cfg(target_os = "linux")]
fn run(download: &Path, version: &str) -> Result<()> {
    linux::replace_app(download, version)
}

/// Windows asks for permission, the installer shows its progress and reopens the app.
#[cfg(windows)]
fn run(installer: &Path, _version: &str) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |text: &std::ffi::OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let file = wide(installer.as_os_str());
    let arguments = wide(std::ffi::OsStr::new("/UPDATE /P /R"));
    let verb = wide(std::ffi::OsStr::new("open"));
    // SAFETY: every string is null-terminated and outlives the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            arguments.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(result as isize > 32, "The update was not allowed to start");
    Ok(())
}

#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Err("The update is already downloading".into());
    }
    let result = update(&app).await;
    BUSY.store(false, Ordering::Release);
    result
}

async fn update(app: &tauri::AppHandle) -> Result<(), String> {
    let (installer, version) =
        tauri::async_runtime::spawn_blocking(|| -> Result<(PathBuf, String)> {
            // A copy that cannot update itself says so before a 200 MB download.
            #[cfg(target_os = "linux")]
            linux::can_update()?;
            let release = latest()?.context("There is no release to install")?;
            ensure!(newer(&release.version, CURRENT), "Already up to date");
            Ok((download(&release)?, release.version))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))?;
    run(&installer, &version).map_err(|e| format!("{e:#}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(url: &str, digest: Value) -> Value {
        json!({"tag_name": "v1.2.0", "assets": [
            {"name": "notes.txt"},
            {"name": asset_name("1.2.0"), "browser_download_url": url, "digest": digest},
        ]})
    }

    #[test]
    fn only_a_newer_version_is_offered() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("0.9.0", "1.0.0"));
        assert!(!newer("nonsense", "1.0.0"));
    }

    #[test]
    fn installers_must_be_ours_and_checkable() -> Result<()> {
        let url = format!("{DOWNLOADS}v1.2.0/{}", asset_name("1.2.0"));
        let good = read(&release(&url, json!("sha256:ABC123")))?;
        assert_eq!(
            (good.version.as_str(), good.sha256.as_str()),
            ("1.2.0", "abc123")
        );
        assert!(read(&release("https://example.com/x.exe", json!("sha256:a"))).is_err());
        assert!(read(&release(&url, Value::Null)).is_err());
        // Windows keeps its installer's name for good; each Mac takes its own file.
        #[cfg(windows)]
        assert_eq!(asset_name("1.2.0"), "Clipdeck_1.2.0_x64-setup.exe");
        #[cfg(target_os = "linux")]
        {
            // Each file name is looked for by installed copies for good, so it never changes.
            assert_eq!(asset_name("1.2.0"), "Clipdeck_1.2.0_amd64.AppImage");
            let windows = json!({"tag_name": "v1.2.0", "assets": [
                {"name": "Clipdeck_1.2.0_x64-setup.exe", "browser_download_url": url, "digest": "sha256:a"},
            ]});
            assert!(
                read(&windows).is_err(),
                "Linux never installs the Windows installer"
            );
        }
        #[cfg(target_os = "macos")]
        {
            assert!(asset_name("1.2.0").ends_with(".app.tar.gz"));
            let windows = json!({"tag_name": "v1.2.0", "assets": [
                {"name": "Clipdeck_1.2.0_x64-setup.exe", "browser_download_url": url, "digest": "sha256:a"},
            ]});
            assert!(
                read(&windows).is_err(),
                "a Mac never installs the Windows installer"
            );
        }
        Ok(())
    }
}
