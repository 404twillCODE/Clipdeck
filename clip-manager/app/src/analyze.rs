//! Looks inside a video: where its picture sits between black bars, and a strip of frames
//! for the trim timeline.
use super::*;
use base64::Engine;
use clip_media::Quiet;
use serde::Serialize;

/// Held for reading while a helper has a video open, so that deleting, renaming or
/// trimming it can wait for the helper to finish instead of failing.
static OPEN_VIDEOS: std::sync::RwLock<()> = std::sync::RwLock::new(());
pub fn reading() -> std::sync::RwLockReadGuard<'static, ()> {
    OPEN_VIDEOS.read().unwrap_or_else(|e| e.into_inner())
}
/// No helper has a video open while this is held, and none can start.
pub fn changing() -> std::sync::RwLockWriteGuard<'static, ()> {
    OPEN_VIDEOS.write().unwrap_or_else(|e| e.into_inner())
}
static ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Looking for bars never waits behind the editor's pictures.
static LOOKS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static LATER: std::sync::OnceLock<std::sync::mpsc::Sender<PathBuf>> = std::sync::OnceLock::new();
/// Answers are remembered per file, size and modification time, so reopening a clip is free.
/// The size matters: trimming replaces a file and keeps its date.
type Cache<T> = Mutex<Vec<(PathBuf, Stamp, T)>>;
type Stamp = (std::time::SystemTime, u64);
static STRIPS: Cache<Vec<String>> = Mutex::new(Vec::new());

fn stamp(video: &Path) -> Option<Stamp> {
    let found = video.metadata().ok()?;
    Some((found.modified().ok()?, found.len()))
}

fn remembered<T: Clone>(cache: &Cache<T>, video: &Path) -> Option<T> {
    let changed = stamp(video)?;
    let cache = cache.lock().unwrap();
    cache
        .iter()
        .find(|(path, at, _)| path == video && *at == changed)
        .map(|(_, _, value)| value.clone())
}

fn remember<T>(cache: &Cache<T>, video: &Path, value: T) {
    if let Some(changed) = stamp(video) {
        let mut cache = cache.lock().unwrap();
        cache.retain(|(path, ..)| path != video);
        cache.push((video.to_owned(), changed, value));
        if cache.len() > 64 {
            cache.remove(0);
        }
    }
}

/// Width the frames are shrunk to before looking for bars.
const PROBE_WIDTH: usize = 320;
/// Luma at or below this counts as black.
const BLACK: u8 = 38;

#[derive(Debug, PartialEq, Serialize, Clone, Copy)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The rows and columns of a grey frame that hold something other than black.
fn picture(frame: &[u8], width: usize) -> Option<(usize, usize, usize, usize)> {
    let height = frame.len() / width;
    // A line counts when more than a few of its pixels are lit, so noise is ignored.
    let lit = |count: usize, length: usize| count * 25 > length;
    let rows: Vec<usize> = (0..height)
        .filter(|y| {
            let row = &frame[y * width..(y + 1) * width];
            lit(row.iter().filter(|p| **p > BLACK).count(), width)
        })
        .collect();
    let columns: Vec<usize> = (0..width)
        .filter(|x| {
            lit(
                (0..height).filter(|y| frame[y * width + x] > BLACK).count(),
                height,
            )
        })
        .collect();
    Some((
        *columns.first()?,
        *rows.first()?,
        *columns.last()? + 1,
        *rows.last()? + 1,
    ))
}

/// Combines several frames, so one dark scene cannot make the picture look smaller.
fn area(frames: &[Vec<u8>], width: u32, height: u32) -> Area {
    let full = Area {
        x: 0,
        y: 0,
        w: width,
        h: height,
    };
    let Some((left, top, right, bottom)) = frames
        .iter()
        .filter_map(|f| picture(f, PROBE_WIDTH))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    else {
        return full;
    };
    let rows = frames.first().map_or(1, |f| f.len() / PROBE_WIDTH).max(1);
    let sx = f64::from(width) / PROBE_WIDTH as f64;
    let sy = f64::from(height) / rows as f64;
    let found = Area {
        x: (left as f64 * sx).round() as u32,
        y: (top as f64 * sy).round() as u32,
        w: ((right - left) as f64 * sx).round() as u32,
        h: ((bottom - top) as f64 * sy).round() as u32,
    };
    // Slivers are encoding edges, and a tiny picture means the video was mostly dark.
    let bars = found.w * 50 < width * 49 || found.h * 50 < height * 49;
    let plausible = found.w * 3 > width && found.h * 3 > height;
    if bars && plausible {
        found
    } else {
        full
    }
}

/// Where a video's picture was found to be, kept for good. Size and date identify the
/// file, so renaming it or moving it to the Vault keeps the answer.
fn key(video: &Path) -> Option<(i64, i64)> {
    let (modified, size) = stamp(video)?;
    let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((size as i64, since.as_nanos() as i64))
}

fn stored(data: &Path, video: &Path) -> Option<Area> {
    let (size, modified) = key(video)?;
    let db = clip_core::open_db(&data.join("library.sqlite")).ok()?;
    db.query_row(
        "SELECT x,y,w,h FROM areas WHERE size=? AND modified=?",
        [size, modified],
        |r| {
            Ok(Area {
                x: r.get(0)?,
                y: r.get(1)?,
                w: r.get(2)?,
                h: r.get(3)?,
            })
        },
    )
    .ok()
}

fn store(data: &Path, (size, modified): (i64, i64), area: Area) -> Result<()> {
    clip_core::open_db(&data.join("library.sqlite"))?.execute(
        "INSERT OR REPLACE INTO areas VALUES (?,?,?,?,?,?)",
        rusqlite::params![size, modified, area.x, area.y, area.w, area.h],
    )?;
    Ok(())
}

/// Finds the picture and writes it down. `waiting` is set when someone is watching for it.
fn detect(app: &tauri::AppHandle, video: &Path, waiting: bool) -> Result<Area> {
    // Taken first: a file swapped while being looked at must not get the old answer.
    let before = key(video).context("Missing video")?;
    let (ffmpeg, width, height, duration) = details(app, video)?;
    let filter = format!("scale={PROBE_WIDTH}:-2,format=gray");
    // All at once: the picture should fill the screen as soon as it opens.
    let look = |keyframe: bool| -> Vec<Vec<u8>> {
        std::thread::scope(|scope| {
            let looks: Vec<_> = [0.0, 0.2, 0.35, 0.5, 0.65, 0.8, 0.9]
                .iter()
                .map(|part| {
                    let (ffmpeg, video, filter) = (&ffmpeg, &video, &filter);
                    scope.spawn(move || {
                        let raw = ["-f", "rawvideo"];
                        let at = duration * part;
                        frame(ffmpeg, video, at, filter, &raw, keyframe, waiting).ok()
                    })
                })
                .collect();
            looks
                .into_iter()
                .filter_map(|look| look.join().ok().flatten())
                .collect()
        })
    };
    let mut frames = look(true);
    // A clip with hardly any keyframes has to be looked at the slow way.
    // Only worth it while someone is waiting.
    if frames.len() < 3 && waiting {
        frames = look(false);
    }
    ensure!(!frames.is_empty(), "No frames could be read");
    let found = area(&frames, width, height);
    if key(video) == Some(before) {
        store(&app.state::<Session>().data, before, found)?;
    }
    Ok(found)
}

/// Looks at these videos in the background, one at a time, so opening one later is instant.
pub fn warm(app: &tauri::AppHandle, videos: Vec<PathBuf>) {
    let queue = LATER.get_or_init(|| {
        let (send, videos) = std::sync::mpsc::channel::<PathBuf>();
        let app = app.clone();
        std::thread::spawn(move || {
            for video in videos {
                let data = app.state::<Session>().data.clone();
                if video.is_file() && stored(&data, &video).is_none() {
                    let _ = detect(&app, &video, false);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            }
        });
        send
    });
    for video in videos {
        let _ = queue.send(video);
    }
}

/// The clips already in the library, newest first.
pub fn catch_up(app: &tauri::AppHandle) {
    let data = app.state::<Session>().data.clone();
    let found = clip_core::open_db(&data.join("library.sqlite")).and_then(|db| {
        let mut query = db.prepare("SELECT path FROM clips ORDER BY id DESC LIMIT 200")?;
        let rows = query.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).map(PathBuf::from).collect())
    });
    if let Ok(videos) = found {
        warm(app, videos);
    }
}

/// One frame. With `keyframe`, only the next keyframe after `at` is decoded, which is far
/// quicker than decoding up to the exact moment.
fn frame(
    ffmpeg: &Path,
    video: &Path,
    at: f64,
    filter: &str,
    format: &[&str],
    keyframe: bool,
    waiting: bool,
) -> Result<Vec<u8>> {
    let _open = reading();
    let mut cmd = std::process::Command::new(ffmpeg);
    if keyframe {
        cmd.args(["-skip_frame", "nokey", "-noaccurate_seek"]);
    }
    // What is being waited for runs at full speed; the rest stands back for the game.
    if waiting {
        cmd.quiet();
    } else {
        cmd.gently();
    }
    let out = cmd
        .args(["-threads", "1"])
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
        ])
        .args(["-ss", &format!("{at:.3}"), "-i"])
        .arg(video)
        .args(["-an", "-frames:v", "1", "-vf", filter])
        .args(format)
        .arg("pipe:1")
        .output()?;
    ensure!(out.status.success() && !out.stdout.is_empty(), "No frame");
    Ok(out.stdout)
}

fn details(app: &tauri::AppHandle, video: &Path) -> Result<(PathBuf, u32, u32, f64)> {
    let media = app.path().resource_dir()?.join("media");
    let meta = {
        let _open = reading();
        clip_media::metadata(&media.join(clip_media::program("ffprobe")), video)
    };
    let stream = &meta["streams"][0];
    let width = stream["width"].as_u64().context("Unknown size")? as u32;
    let height = stream["height"].as_u64().context("Unknown size")? as u32;
    let duration = meta["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    Ok((
        media.join(clip_media::program("ffmpeg")),
        width,
        height,
        duration,
    ))
}

#[tauri::command]
pub async fn crop_detect(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
) -> Result<Area, String> {
    let video = library::selected(&state, id).map_err(|e| e.to_string())?;
    let data = state.data.clone();
    if let Some(found) = stored(&data, &video) {
        return Ok(found);
    }
    let _turn = LOOKS.acquire().await.map_err(|e| e.to_string())?;
    if let Some(found) = stored(&data, &video) {
        return Ok(found);
    }
    tauri::async_runtime::spawn_blocking(move || detect(&app, &video, true))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn filmstrip(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
) -> Result<Vec<String>, String> {
    let video = library::selected(&state, id).map_err(|e| e.to_string())?;
    let _turn = ONE_AT_A_TIME.acquire().await.map_err(|e| e.to_string())?;
    if let Some(strip) = remembered(&STRIPS, &video) {
        return Ok(strip);
    }
    tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>> {
        let (ffmpeg, _, _, duration) = details(&app, &video)?;
        // Seeking to each frame stays quick however long the recording is.
        let jpeg = ["-f", "image2pipe", "-c:v", "mjpeg"];
        let strip: Vec<String> = (0..12)
            .filter_map(|n| {
                let at = duration * (f64::from(n) + 0.5) / 12.0;
                frame(&ffmpeg, &video, at, "scale=160:-2", &jpeg, false, false).ok()
            })
            .map(|bytes| {
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                format!("data:image/jpeg;base64,{data}")
            })
            .collect();
        ensure!(!strip.is_empty(), "No frames could be read");
        remember(&STRIPS, &video, strip.clone());
        Ok(strip)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_with(top: usize, bottom: usize, left: usize, right: usize) -> Vec<u8> {
        let mut pixels = vec![8u8; PROBE_WIDTH * 180];
        for y in top..180 - bottom {
            for x in left..PROBE_WIDTH - right {
                pixels[y * PROBE_WIDTH + x] = 120;
            }
        }
        pixels
    }

    #[test]
    fn finds_letterbox_and_pillarbox_and_leaves_full_pictures_alone() {
        // A 21:9 game recorded into a 1920x1080 file.
        let wide = area(&[frame_with(21, 21, 0, 0)], 1920, 1080);
        assert_eq!((wide.x, wide.y, wide.w, wide.h), (0, 126, 1920, 828));
        let tall = area(&[frame_with(0, 0, 40, 40)], 1920, 1080);
        assert_eq!((tall.x, tall.w), (240, 1440));
        let full = Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(area(&[frame_with(0, 0, 0, 0)], 1920, 1080), full);
        // A black frame says nothing, and a bright one outweighs a dim one.
        assert_eq!(area(&[vec![0; PROBE_WIDTH * 180]], 1920, 1080), full);
        let both = [frame_with(60, 60, 100, 100), frame_with(0, 0, 0, 0)];
        assert_eq!(area(&both, 1920, 1080), full);
        // Dark grey bars still count as bars, and a small logo sitting in one does not
        // make it part of the picture.
        let mut grey = frame_with(21, 21, 0, 0);
        for pixel in grey.iter_mut().filter(|p| **p == 8) {
            *pixel = 30;
        }
        for x in 10..18 {
            grey[5 * PROBE_WIDTH + x] = 200;
        }
        let found = area(&[grey], 1920, 1080);
        assert_eq!((found.y, found.h), (126, 828));
    }
}
