use super::*;
use clip_media::Quiet;
use serde_json::Value;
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
        // Held for one tool at a time, so renaming or trimming waits for it to finish
        // reading, and not for every track in turn.
        let reading = analyze::reading();
        let out = Command::new(media.join(clip_media::program("ffprobe")))
            .quiet()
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
        drop(reading);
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
                let _open = analyze::reading();
                let result = Command::new(media.join(clip_media::program("ffmpeg")))
                    .quiet()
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
