use super::*;
use base64::Engine;
use std::os::windows::process::CommandExt;
use std::time::UNIX_EPOCH;
use tauri::AppHandle;
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
#[tauri::command]
pub async fn thumbnail(
    app: AppHandle,
    state: State<'_, Session>,
    id: i64,
    large: Option<bool>,
) -> Result<String, String> {
    let _permit = SLOTS.acquire().await.map_err(|e| e.to_string())?;
    let p = library::selected(&state, id).map_err(|e| e.to_string())?;
    let cache = state.data.join("thumbnails");
    let ffmpeg = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media/ffmpeg.exe");
    tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        let m = p.metadata()?;
        let changed = m.modified()?.duration_since(UNIX_EPOCH)?.as_nanos();
        fs::create_dir_all(&cache)?;
        // Large posters fill the home screen; small ones fill the grid.
        let width = if large == Some(true) { 1280 } else { 320 };
        let path = cache.join(format!("{id}-{}-{changed}-{width}.jpg", m.len()));
        if !path.exists() {
            let _open = analyze::reading();
            let result = std::process::Command::new(ffmpeg)
                .creation_flags(0x08000000)
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-i",
                ])
                .arg(p)
                .args([
                    "-an",
                    "-vf",
                    &format!("thumbnail=12,scale={width}:-2"),
                    "-frames:v",
                    "1",
                    "-f",
                    "image2pipe",
                    "-c:v",
                    "mjpeg",
                    "pipe:1",
                ])
                .output()?;
            ensure!(
                result.status.success() && !result.stdout.is_empty(),
                "No thumbnail available"
            );
            use std::io::Write;
            let mut tmp = tempfile::NamedTempFile::new_in(&cache)?;
            tmp.write_all(&result.stdout)?;
            tmp.persist(path.clone())?;
        }
        let bytes = fs::read(path)?;
        Ok(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
