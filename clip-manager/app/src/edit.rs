use super::*;
use clip_media::Quiet;
use std::process::{Command, Stdio};
pub(crate) static QUEUE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Counts presses of Stop. A job notes the count when it is asked for, so a press made
/// while it waits its turn still stops it.
static STOPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PROGRESS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Taken when a job is asked for, before it waits its turn.
pub(crate) fn ticket() -> u64 {
    STOPS.load(std::sync::atomic::Ordering::Acquire)
}

/// Whether Stop has been pressed since the ticket was taken.
pub(crate) fn stopped(ticket: u64) -> bool {
    ticket != STOPS.load(std::sync::atomic::Ordering::Acquire)
}

/// A new job starts with nothing done.
pub(crate) fn fresh_progress() {
    PROGRESS.store(0, std::sync::atomic::Ordering::Release);
}

/// Runs FFmpeg started with `-progress pipe:1`, noting how far it is and stopping it on
/// Cancel. `Some` holds what it said when it failed.
pub(crate) fn watch_ffmpeg(mut cmd: Command, ticket: u64) -> Result<Option<String>> {
    ensure!(!stopped(ticket), "Cancelled");
    use std::io::{BufRead, Read, Seek};
    let mut errors = tempfile::tempfile()?;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(errors.try_clone()?);
    let mut child = cmd.spawn().context("Could not launch bundled FFmpeg")?;
    let stream = child.stdout.take().context("No progress from FFmpeg")?;
    let reader = thread::spawn(move || {
        for line in std::io::BufReader::new(stream)
            .lines()
            .map_while(Result::ok)
        {
            if let Some(n) = line
                .strip_prefix("out_time_us=")
                .and_then(|t| t.parse().ok())
            {
                PROGRESS.store(n, std::sync::atomic::Ordering::Release);
            }
        }
    });
    let status = loop {
        if stopped(ticket) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            anyhow::bail!("Cancelled");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(150));
    };
    let _ = reader.join();
    if status.success() {
        return Ok(None);
    }
    errors.rewind()?;
    let mut said = String::new();
    // The end of the log says why; it need not be tidy text.
    let mut bytes = Vec::new();
    errors.take(1600).read_to_end(&mut bytes)?;
    said.push_str(&String::from_utf8_lossy(&bytes));
    Ok(Some(said))
}
#[tauri::command]
pub fn export_status(cancel: bool) -> String {
    if cancel {
        STOPS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    format!(
        "Processed {:.1} seconds",
        PROGRESS.load(std::sync::atomic::Ordering::Acquire) as f64 / 1000000.0
    )
}
#[tauri::command]
pub async fn export_clip(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
    pieces: Vec<(f64, f64)>,
    zoom: Option<cuts::Zoom>,
    mode: String,
) -> Result<String, String> {
    let ticket = ticket();
    let _permit = QUEUE.acquire().await.map_err(|e| e.to_string())?;
    fresh_progress();
    let wanted = cuts::Edit { pieces, zoom };
    let input = library::selected(&state, id).map_err(|e| e.to_string())?;
    let dir = library::root(&state)
        .map_err(|e| e.to_string())?
        .join("Exports");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let media = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media");
    let ffmpeg = media.join(clip_media::program("ffmpeg"));
    let probe = media.join(clip_media::program("ffprobe"));
    let data = state.data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let run = || export(&ffmpeg, &probe, &input, &dir, &wanted, &mode, ticket);
        desktop::record(
            &data,
            &format!("Starting {mode} export of {}", input.display()),
        );
        let outcome = match std::panic::catch_unwind(run) {
            Ok(result) => result,
            Err(_) if !stopped(ticket) => {
                desktop::record(&data, "Export worker panicked. Restarting once.");
                run()
            }
            Err(_) => Err(anyhow::anyhow!("Export cancelled")),
        };
        match &outcome {
            Ok(result) => desktop::record(&data, result),
            Err(e) => desktop::record(&data, &format!("Export failed: {e:#}")),
        }
        outcome
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}
fn export(
    ffmpeg: &Path,
    probe: &Path,
    input: &Path,
    dir: &Path,
    wanted: &cuts::Edit,
    mode: &str,
    ticket: u64,
) -> Result<String> {
    // The pieces are in the video's own time; its length is checked by FFmpeg itself.
    wanted.check(f64::MAX)?;
    if wanted.is_plain() {
        let (start, end) = wanted.pieces[0];
        return render(ffmpeg, input, dir, start, end, mode, ticket);
    }
    // Join first, under the clip's own name, then make the chosen format from that.
    let work = tempfile::Builder::new()
        // Never indexed, so a half-written video here is not taken for a clip.
        .prefix(&format!("{}export-", trim::WORK))
        .tempdir_in(dir)?;
    let name = input.file_stem().context("Missing name")?;
    // Added to the name, not swapped for its last dot: "match 2.1" stays whole.
    let mut file = name.to_os_string();
    file.push(".mp4");
    let joined = work.path().join(file);
    let source = cuts::source(probe, input)?;
    cuts::join(ffmpeg, &source, input, &joined, wanted, ticket)?;
    let mode = if mode == "trim" { "remux" } else { mode };
    render(ffmpeg, &joined, dir, 0.0, wanted.seconds(), mode, ticket)
}

pub(crate) fn render(
    ffmpeg: &Path,
    input: &Path,
    dir: &Path,
    start: f64,
    end: f64,
    mode: &str,
    ticket: u64,
) -> Result<String> {
    ensure!(
        matches!(
            mode,
            "trim" | "precise" | "remux" | "vertical" | "gif" | "webm"
        ),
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
    let container = match mode {
        "gif" => "gif",
        "webm" => "webm",
        _ => "mp4",
    };
    let encoders: &[&str] = if mode == "gif" {
        &["gif"]
    } else if mode == "webm" {
        &["libaom-av1"]
    } else if matches!(mode, "precise" | "vertical") {
        if cfg!(target_os = "macos") {
            // The Mac's own hardware encoder, as NVENC, AMF and QSV are on Windows.
            &["h264_videotoolbox", "libopenh264"]
        } else if cfg!(target_os = "linux") {
            // The bundled FFmpeg has no hardware encoders: they would need the maker's
            // drivers, so precise exports use OpenH264.
            &["libopenh264"]
        } else {
            &["h264_nvenc", "h264_amf", "h264_qsv", "libopenh264"]
        }
    } else {
        &["copy"]
    };
    let mut last = String::new();
    for encoder in encoders {
        let mut cmd = Command::new(ffmpeg);
        cmd.quiet().stdin(Stdio::null()).args([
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
        if !matches!(mode, "trim" | "remux") {
            cmd.args(["-ss", &start.to_string()]);
        }
        if mode != "remux" {
            cmd.args(["-t", &(end - start).to_string()]);
        }
        cmd.args(["-map", "0:v:0", "-c:v", encoder]);
        if mode == "gif" {
            cmd.args(["-an", "-vf", "fps=12,scale=480:-2"]);
        } else {
            cmd.args([
                "-map",
                "0:a?",
                "-c:a",
                match mode {
                    "precise" | "vertical" => "aac",
                    "webm" => "libopus",
                    _ => "copy",
                },
            ]);
        }
        if mode == "vertical" {
            cmd.args([
                "-vf",
                "crop=min(iw\\,ih*9/16):min(ih\\,iw*16/9),scale=720:1280",
            ]);
        }
        if mode == "webm" {
            cmd.args(["-cpu-used", "8"]);
        }
        if container == "mp4" {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-progress", "pipe:1", "-f", container])
            .arg(&stage);
        if let Some(said) = watch_ffmpeg(cmd, ticket)? {
            last = said;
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
            let path = dir.join(format!("{name}{suffix}.{container}"));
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
        let ffmpeg = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("media")
            .join(clip_media::program("ffmpeg"));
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
            render(&ffmpeg, &video, temp.path(), 0.0, 1.0, mode, ticket())?;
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
