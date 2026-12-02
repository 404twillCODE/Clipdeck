//! The self-test: the real app walks through its own screens, with no outside driver.
//!
//! Windows' web view has a debugging port, the Mac's and Linux's do not, so the app carries
//! its own walkthrough (`app/selftest/walkthrough.js`) and runs it inside its main window once
//! the page has loaded. It is dormant: it only starts when `CLIPDECK_SELFTEST` is set **and**
//! `CLIP_MANAGER_SMOKE_DATA` is set (the made-up-data mode that already keeps the app away from
//! real clips). The commands below answer only in that mode. See SELFTEST.md.
use super::*;
use serde_json::{json, Value};
use std::{io::Write, process::Command};
use tauri::{AppHandle, Manager};

const WALKTHROUGH: &str = include_str!("../selftest/walkthrough.js");
const REPORT: &str = "selftest-report.txt";

/// What the two variables say, kept apart from the real environment so it can be tested.
fn enabled_with(smoke_data: bool, selftest: Option<&str>) -> Option<String> {
    let name = selftest?.trim();
    (smoke_data && !name.is_empty()).then(|| name.to_owned())
}

/// The self-test's name or script path, only in the made-up-data mode.
pub fn enabled() -> Option<String> {
    enabled_with(
        std::env::var_os("CLIP_MANAGER_SMOKE_DATA").is_some(),
        std::env::var("CLIPDECK_SELFTEST").ok().as_deref(),
    )
}

fn guard() -> Result<(), String> {
    enabled()
        .map(|_| ())
        .ok_or_else(|| "The self-test is not switched on".to_owned())
}

fn script() -> Option<String> {
    let name = enabled()?;
    if name == "walkthrough" {
        Some(WALKTHROUGH.to_owned())
    } else {
        fs::read_to_string(name).ok()
    }
}

/// Runs the script in the main window each time a page has finished loading (the script
/// itself ignores a second copy, and carries on after the welcome screen's reload).
pub fn on_page_load(webview: &tauri::Webview<tauri::Wry>, event: &tauri::webview::PageLoadPayload) {
    if !matches!(event.event(), tauri::webview::PageLoadEvent::Finished) {
        return;
    }
    let Some(script) = script() else { return };
    let _ = webview.eval(script);
}

fn data(app: &AppHandle) -> PathBuf {
    app.state::<Session>().data.clone()
}

/// One line of the report: kept in a file in the data folder (a Windows app has no console)
/// and echoed to standard output for the runners that can see it.
#[tauri::command]
pub fn selftest_log(app: AppHandle, line: String) -> Result<(), String> {
    guard()?;
    println!("{line}");
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data(&app).join(REPORT))
        .map_err(|e| e.to_string())?;
    writeln!(file, "{line}").map_err(|e| e.to_string())
}

/// Ends the app with 0 (all passed) or 1.
#[tauri::command]
pub fn selftest_done(app: AppHandle, ok: bool) -> Result<(), String> {
    guard()?;
    let code = i32::from(!ok);
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        app.exit(code);
    });
    Ok(())
}

fn database(app: &AppHandle) -> Result<rusqlite::Connection, String> {
    clip_core::open_db(&data(app).join("library.sqlite")).map_err(|e| e.to_string())
}

/// Rows the walkthrough reads from the library, as the Windows test does with node:sqlite.
#[tauri::command]
pub fn selftest_sql(app: AppHandle, sql: String, args: Vec<Value>) -> Result<Value, String> {
    guard()?;
    let db = database(&app)?;
    let params: Vec<rusqlite::types::Value> = args
        .iter()
        .map(|v| match v {
            Value::Number(n) if n.is_i64() => rusqlite::types::Value::Integer(n.as_i64().unwrap()),
            Value::Number(n) => rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => rusqlite::types::Value::Text(s.clone()),
            _ => rusqlite::types::Value::Null,
        })
        .collect();
    let mut statement = db.prepare(&sql).map_err(|e| e.to_string())?;
    let names: Vec<String> = statement
        .column_names()
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let mut out = vec![];
    let mut rows = statement
        .query(rusqlite::params_from_iter(params))
        .map_err(|e| e.to_string())?;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let mut object = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            let value = match row.get_ref(i).map_err(|e| e.to_string())? {
                rusqlite::types::ValueRef::Integer(n) => json!(n),
                rusqlite::types::ValueRef::Real(n) => json!(n),
                rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                _ => Value::Null,
            };
            object.insert(name.clone(), value);
        }
        out.push(Value::Object(object));
    }
    Ok(Value::Array(out))
}

/// Runs statements that change the library (made-up clips and details), several at once.
#[tauri::command]
pub fn selftest_exec(app: AppHandle, sql: String) -> Result<(), String> {
    guard()?;
    database(&app)?
        .execute_batch(&sql)
        .map_err(|e| e.to_string())
}

/// What a folder or file looks like: `{exists, size, names}`.
#[tauri::command]
pub fn selftest_fs(path: String) -> Result<Value, String> {
    guard()?;
    let path = PathBuf::from(path);
    let meta = fs::metadata(&path).ok();
    let names: Vec<String> = fs::read_dir(&path)
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({"exists": meta.is_some(), "size": meta.map_or(0, |m| m.len()), "names": names}))
}

/// Where things are: the data folder, the capture folder the runner made, this system and the
/// window place the runner asked for.
#[tauri::command]
pub fn selftest_info(app: AppHandle) -> Result<Value, String> {
    guard()?;
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    Ok(json!({
        "data": data(&app).to_string_lossy(),
        "source": var("CLIPDECK_SELFTEST_SOURCE"),
        "window": var("CLIPDECK_SELFTEST_WINDOW"),
        "os": std::env::consts::OS,
        "sep": std::path::MAIN_SEPARATOR.to_string(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Makes a made-up clip with the bundled FFmpeg (its path comes from the runner).
#[tauri::command]
pub fn selftest_ffmpeg(args: Vec<String>) -> Result<(), String> {
    guard()?;
    let program = std::env::var("CLIPDECK_SELFTEST_FFMPEG").map_err(|_| "No FFmpeg given")?;
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

/// Resizes the window, so layouts can be checked at a known size.
#[tauri::command]
pub fn selftest_resize(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    guard()?;
    let window = app.get_webview_window("main").ok_or("No window")?;
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|e| e.to_string())
}

/// Where the window is, as the system sees it.
#[tauri::command]
pub fn selftest_window(app: AppHandle) -> Result<Value, String> {
    guard()?;
    let window = app.get_webview_window("main").ok_or("No window")?;
    let (at, size) = (
        window.outer_position().map_err(|e| e.to_string())?,
        window.inner_size().map_err(|e| e.to_string())?,
    );
    Ok(
        json!({"x": at.x, "y": at.y, "width": size.width, "height": size.height,
        "visible": window.is_visible().unwrap_or(false)}),
    )
}

/// A picture of the whole screen, taken by the system. Where the system has no tool for it,
/// the answer says so and the test goes on: pictures are evidence, not a pass condition.
#[tauri::command]
pub fn selftest_shot(app: AppHandle, name: String) -> Result<String, String> {
    guard()?;
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Bad picture name".into());
    }
    // Only where the runner asked: a picture of a desktop can show things that are not the app.
    if std::env::var_os("CLIPDECK_SELFTEST_SCREENSHOTS").is_none() {
        return Err("Screenshots are off (CLIPDECK_SELFTEST_SCREENSHOTS is not set)".into());
    }
    let dir = data(&app).join("screenshots");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{name}.png"));
    let file_text = dunce::simplified(&file).to_string_lossy().into_owned();
    let status = if cfg!(target_os = "macos") {
        Command::new("screencapture")
            .args(["-x", &file_text])
            .status()
    } else if cfg!(windows) {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing;$b=[System.Windows.Forms.SystemInformation]::VirtualScreen;$i=New-Object System.Drawing.Bitmap $b.Width,$b.Height;$g=[System.Drawing.Graphics]::FromImage($i);$g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size);$i.Save('{}')",
            file_text.replace('\'', "''")
        );
        Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
    } else {
        Command::new("import")
            .args(["-window", "root", &file_text])
            .status()
    };
    match status {
        Ok(s) if s.success() && file.exists() => Ok(file_text),
        Ok(s) => Err(format!("The screenshot tool failed: {s}")),
        Err(e) => Err(format!("No screenshot tool: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_self_test_never_runs_for_a_normal_user() {
        // A normal start has neither variable.
        assert_eq!(enabled_with(false, None), None);
        // The self-test variable alone does nothing: it needs the made-up-data mode too.
        assert_eq!(enabled_with(false, Some("walkthrough")), None);
        // Made-up data alone does nothing either.
        assert_eq!(enabled_with(true, None), None);
        assert_eq!(enabled_with(true, Some("  ")), None);
        assert_eq!(
            enabled_with(true, Some("walkthrough")).as_deref(),
            Some("walkthrough")
        );
    }

    #[test]
    fn the_embedded_walkthrough_is_there() {
        assert!(WALKTHROUGH.contains("selftest_done"));
    }
}
