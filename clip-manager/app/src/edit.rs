use super::*;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
#[tauri::command]
pub async fn export_clip(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
    start: f64,
    end: f64,
    mode: String,
) -> Result<String, String> {
    let input = library::selected(&state, id).map_err(|e| e.to_string())?;
    let dir = library::root(&state).map_err(|e| e.to_string())?;
    let ffmpeg = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media/ffmpeg.exe");
    tauri::async_runtime::spawn_blocking(move || render(&ffmpeg, &input, &dir, start, end, &mode))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}
fn render(
    ffmpeg: &Path,
    input: &Path,
    dir: &Path,
    start: f64,
    end: f64,
    mode: &str,
) -> Result<String> {
    ensure!(
        matches!(mode, "trim" | "precise" | "remux"),
        "Unsupported export mode"
    );
    ensure!(
        mode == "remux" || (start.is_finite() && end.is_finite() && start >= 0.0 && end > start),
        "End must follow start"
    );
    let stage = tempfile::Builder::new()
        .prefix(".clip-export-")
        .suffix(".partial")
        .tempfile_in(dir)?
        .into_temp_path();
    let encoders: &[&str] = if mode == "precise" {
        &["h264_nvenc", "h264_amf", "h264_qsv", "libopenh264"]
    } else {
        &["copy"]
    };
    let mut last = String::new();
    for encoder in encoders {
        let mut cmd = Command::new(ffmpeg);
        cmd.creation_flags(0x08000000).stdin(Stdio::null()).args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-y",
        ]);
        if mode == "trim" {
            cmd.args(["-ss", &start.to_string()]);
        }
        cmd.args(["-protocol_whitelist", "file,pipe", "-i"])
            .arg(input);
        if mode == "precise" {
            cmd.args(["-ss", &start.to_string()]);
        }
        if mode != "remux" {
            cmd.args(["-t", &(end - start).to_string()]);
        }
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "0:a?",
            "-c:v",
            encoder,
            "-c:a",
            if mode == "precise" { "aac" } else { "copy" },
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(&stage);
        let out = cmd.output().context("Could not launch bundled FFmpeg")?;
        if !out.status.success() {
            last = String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(1200)
                .collect();
            continue;
        }
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        let name = format!("{stem} {mode}");
        let mut index = 1;
        let mut temp = stage;
        loop {
            let suffix = if index == 1 {
                String::new()
            } else {
                format!(" ({index})")
            };
            let path = dir.join(format!("{name}{suffix}.mp4"));
            match temp.persist_noclobber(&path) {
                Ok(()) => return Ok(format!("Saved {}", path.display())),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    index += 1;
                    temp = e.path;
                }
                Err(e) => return Err(e.error.into()),
            }
        }
    }
    anyhow::bail!("Export failed: {last}")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remux_and_trim_keep_original() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR")).join("media/ffmpeg.exe");
        let video = temp.path().join("input.mkv");
        let result = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=size=128x96:rate=10",
                "-t",
                "2",
                "-c:v",
                "libopenh264",
            ])
            .arg(&video)
            .output()?;
        ensure!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        for mode in ["remux", "trim", "precise"] {
            render(&ffmpeg, &video, temp.path(), 0.0, 1.0, mode)?;
            ensure!(
                temp.path()
                    .join(format!("input {mode}.mp4"))
                    .metadata()?
                    .len()
                    > 0,
                "Empty export"
            );
        }
        ensure!(video.exists(), "Original missing");
        Ok(())
    }
}
