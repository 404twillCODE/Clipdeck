use super::*;
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::process::Command;
#[tauri::command]
pub async fn track_mix(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
) -> Result<Vec<String>, String> {
    let p = library::selected(&state, id).map_err(|e| e.to_string())?;
    let media = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media");
    let root = library::root(&state).map_err(|e| e.to_string())?;
    let paths = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>> {
        let cache = root.join(".clip-manager-preview");
        fs::create_dir_all(&cache)?;
        ensure!(
            cache.canonicalize()?.starts_with(&root),
            "Preview cache is outside the library"
        );
        let out = Command::new(media.join("ffprobe.exe"))
            .creation_flags(0x08000000)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-select_streams",
                "a",
                "-show_entries",
                "stream=index",
                "-of",
                "json",
            ])
            .arg(&p)
            .output()?;
        let metadata: Value = serde_json::from_slice(&out.stdout)?;
        let streams = metadata["streams"].as_array().context("No audio streams")?;
        ensure!(!streams.is_empty(), "No audio tracks in clip");
        let version = p
            .metadata()?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let mut paths = Vec::new();
        for (n, _) in streams.iter().enumerate() {
            // The size as well: trimming replaces a file and keeps its date.
            let size = p.metadata()?.len();
            let dest = cache.join(format!("{id}-{version}-{size}-{n}.m4a"));
            if !dest.exists() {
                let stage = tempfile::Builder::new()
                    .suffix(".partial")
                    .tempfile_in(&cache)?
                    .into_temp_path();
                let result = Command::new(media.join("ffmpeg.exe"))
                    .creation_flags(0x08000000)
                    .args([
                        "-nostdin",
                        "-y",
                        "-v",
                        "error",
                        "-protocol_whitelist",
                        "file,pipe",
                        "-i",
                    ])
                    .arg(&p)
                    .args([
                        "-map",
                        &format!("0:a:{n}"),
                        "-vn",
                        "-c:a",
                        "aac",
                        "-b:a",
                        "160k",
                        "-f",
                        "ipod",
                    ])
                    .arg(&stage)
                    .output()?;
                ensure!(
                    result.status.success(),
                    "Failed to prepare audio track {}",
                    n + 1
                );
                if let Err(e) = stage.persist_noclobber(&dest) {
                    if e.error.kind() != std::io::ErrorKind::AlreadyExists {
                        return Err(e.error.into());
                    }
                }
            }
            paths.push(dunce::simplified(&dest).display().to_string());
        }
        Ok(paths)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    for p in &paths {
        app.asset_protocol_scope()
            .allow_file(p)
            .map_err(|e| e.to_string())?;
    }
    Ok(paths)
}
