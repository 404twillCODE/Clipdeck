//! The Mac's web view cannot play Matroska, which is what OBS records by default. There the
//! player gets an MP4 copy with the same picture, kept in the app's cache. The clip itself
//! is only read.
use super::*;
use clip_media::Quiet;
use std::process::Command;

/// Copies kept at once: they are as large as their clips.
const KEPT: usize = 6;

/// Whether this system's player needs a copy of this file.
pub fn needed(path: &Path) -> bool {
    cfg!(target_os = "macos")
        && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["mkv", "ts", "avi"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        })
}

/// The copy for `clip`, made first when `make` is set. Nothing when there is none yet.
pub fn copy_of(media: &Path, cache: &Path, clip: &Path, make: bool) -> Result<Option<PathBuf>> {
    let about = clip.metadata()?;
    let changed = about
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let mut name = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&(clip, changed, about.len()), &mut name);
    let dest = cache.join(format!("{:016x}.mp4", std::hash::Hasher::finish(&name)));
    if dest.is_file() {
        return Ok(Some(dest));
    }
    if !make {
        return Ok(None);
    }
    fs::create_dir_all(cache)?;
    let stage = tempfile::Builder::new()
        .suffix(".partial")
        .tempfile_in(cache)?
        .into_temp_path();
    // Held so a rename or trim waits until the clip has been read.
    let _open = analyze::reading();
    let codec = Command::new(media.join(clip_media::program("ffprobe")))
        .quiet()
        .args(["-v", "error", "-protocol_whitelist", "file,pipe"])
        .args([
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name",
        ])
        .args(["-of", "csv=p=0"])
        .arg(clip)
        .output()?;
    let mut ffmpeg = Command::new(media.join(clip_media::program("ffmpeg")));
    ffmpeg
        .quiet()
        .args(["-nostdin", "-y", "-v", "error"])
        .args(["-protocol_whitelist", "file,pipe", "-i"])
        .arg(clip)
        .args([
            "-map", "0:v:0", "-map", "0:a:0?", "-c:v", "copy", "-c:a", "aac",
        ]);
    // Apple's player only takes H.265 under this tag.
    if String::from_utf8_lossy(&codec.stdout).trim() == "hevc" {
        ffmpeg.args(["-tag:v", "hvc1"]);
    }
    let made = ffmpeg
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&stage)
        .output()?;
    ensure!(made.status.success(), "Could not prepare this video");
    stage.persist(&dest)?;
    prune(cache, &dest);
    Ok(Some(dest))
}

fn prune(cache: &Path, newest: &Path) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    let mut old: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p != newest && p.extension().is_some_and(|e| e == "mp4"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    old.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in old.into_iter().skip(KEPT - 1) {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_mkv_gets_a_copy_and_stays_as_it_was() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("media");
        let clip = temp.path().join("clip.mkv");
        let made = Command::new(media.join(clip_media::program("ffmpeg")))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30",
            ])
            .args(["-f", "lavfi", "-i", "sine", "-t", "1"])
            .args(["-c:v", "libopenh264", "-c:a", "aac"])
            .arg(&clip)
            .status()?;
        assert!(made.success());
        let before = fs::read(&clip)?;
        let cache = temp.path().join("cache");
        assert_eq!(copy_of(&media, &cache, &clip, false)?, None);
        let copy = copy_of(&media, &cache, &clip, true)?.context("No copy")?;
        assert!(copy.metadata()?.len() > 0);
        assert_eq!(copy_of(&media, &cache, &clip, false)?, Some(copy));
        assert_eq!(fs::read(&clip)?, before);
        for n in 0..KEPT + 3 {
            fs::write(cache.join(format!("{n}.mp4")), b"x")?;
        }
        prune(&cache, &cache.join("0.mp4"));
        assert_eq!(fs::read_dir(&cache)?.count(), KEPT);
        Ok(())
    }
}
