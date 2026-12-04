//! Joining the kept pieces of a clip, zoomed in if asked. This re-encodes: copied streams
//! can only be cut on keyframes, which would leave parts of a removed piece behind.
use super::*;
use clip_media::Quiet;
use serde::Deserialize;
use std::process::Command;

/// The part of the picture a zoom keeps, as fractions of its width and height.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Zoom {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// What the person chose: the pieces to keep, in order, and the zoom.
#[derive(Debug)]
pub struct Edit {
    pub pieces: Vec<(f64, f64)>,
    pub zoom: Option<Zoom>,
}

impl Edit {
    /// One piece and no zoom can be copied as it is, losing nothing.
    pub fn is_plain(&self) -> bool {
        self.pieces.len() == 1 && self.zoom.is_none()
    }

    pub fn seconds(&self) -> f64 {
        self.pieces.iter().map(|(a, b)| b - a).sum()
    }

    /// Refuses anything that is not a tidy list of pieces inside the video.
    pub fn check(&self, length: f64) -> Result<()> {
        ensure!(!self.pieces.is_empty(), "Nothing is left to keep");
        ensure!(self.pieces.len() <= 100, "Too many pieces");
        let mut last = 0.0;
        for &(a, b) in &self.pieces {
            ensure!(
                a.is_finite() && b.is_finite() && a >= last && b - a >= 0.1 && a < length,
                "End must follow start"
            );
            ensure!(b <= length + 0.5, "That is past the end of the clip");
            last = b;
        }
        Ok(())
    }

    /// Where a moment of the old video is in the new one, if it was kept.
    pub fn moved(&self, at: f64) -> Option<f64> {
        let mut before = 0.0;
        for &(a, b) in &self.pieces {
            if at >= a && at <= b {
                return Some(before + at - a);
            }
            before += b - a;
        }
        None
    }
}

/// What the encoder needs to know about the video it is remaking.
#[derive(Debug)]
pub struct Source {
    pub width: i64,
    pub height: i64,
    pub audio: usize,
    /// More than 8 bits a colour (HDR and the like), which the encoders here would flatten.
    pub deep: bool,
    /// Streams that a re-encode would have to leave behind.
    pub other: usize,
    bitrate: i64,
}

pub fn source(probe: &Path, video: &Path) -> Result<Source> {
    let output = Command::new(probe)
        .quiet()
        .args(["-v", "error", "-protocol_whitelist", "file,pipe"])
        .args([
            "-show_entries",
            "stream=codec_type,codec_name,width,height,bit_rate,pix_fmt:format=duration,bit_rate",
        ])
        .args(["-of", "json"])
        .arg(video)
        .output()?;
    ensure!(output.status.success(), "The video could not be read");
    let found: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let streams: Vec<&serde_json::Value> = found["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["codec_type"] != "data")
        .collect();
    let videos: Vec<_> = streams
        .iter()
        .filter(|s| s["codec_type"] == "video")
        .collect();
    let first = videos.first().context("There is no picture in this file")?;
    let audio = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .count();
    let number = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<i64>().ok());
    // Matroska often gives no rate per stream: the whole file's is close enough.
    let rate = number(&first["bit_rate"])
        .or_else(|| number(&found["format"]["bit_rate"]))
        .unwrap_or(0);
    // The newer codecs need fewer bits than H.264 for the same picture.
    let rate = match first["codec_name"].as_str() {
        Some("hevc" | "av1" | "vp9") => rate.saturating_mul(3) / 2,
        _ => rate,
    };
    Ok(Source {
        width: first["width"].as_i64().context("Unknown picture size")?,
        height: first["height"].as_i64().context("Unknown picture size")?,
        audio,
        deep: first["pix_fmt"]
            .as_str()
            .is_some_and(|f| ["p10", "p12", "p010", "p016"].iter().any(|d| f.contains(d))),
        other: streams.len() - 1 - audio,
        bitrate: rate.clamp(4_000_000, 150_000_000),
    })
}

/// Even sizes inside the picture, as H.264 needs.
fn crop(zoom: Zoom, width: i64, height: i64) -> Result<String> {
    ensure!(
        [zoom.x, zoom.y, zoom.w, zoom.h]
            .iter()
            .all(|n| n.is_finite()),
        "That zoom is not usable"
    );
    let even = |n: f64| (n.round() as i64) / 2 * 2;
    let w = even(zoom.w * width as f64).clamp(16, width / 2 * 2);
    let h = even(zoom.h * height as f64).clamp(16, height / 2 * 2);
    let x = even(zoom.x * width as f64).clamp(0, width - w);
    let y = even(zoom.y * height as f64).clamp(0, height - h);
    Ok(format!(
        "crop={w}:{h}:{x}:{y},scale={}:{}:flags=lanczos,setsar=1",
        width / 2 * 2,
        height / 2 * 2
    ))
}

fn encoders() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["h264_videotoolbox", "libopenh264"]
    } else if cfg!(target_os = "linux") {
        &["libopenh264"]
    } else {
        &["h264_nvenc", "h264_amf", "h264_qsv", "libopenh264"]
    }
}

/// Writes the edited video to `output`, keeping every audio track.
pub fn join(
    ffmpeg: &Path,
    source: &Source,
    input: &Path,
    output: &Path,
    edit: &Edit,
    ticket: u64,
) -> Result<()> {
    let mut graph = String::new();
    for n in 0..edit.pieces.len() {
        graph += &format!("[{n}:v:0]");
        for track in 0..source.audio {
            graph += &format!("[{n}:a:{track}]");
        }
    }
    graph += &format!(
        "concat=n={}:v=1:a={}[joined]",
        edit.pieces.len(),
        source.audio
    );
    for track in 0..source.audio {
        graph += &format!("[a{track}]");
    }
    let finish = match edit.zoom {
        Some(zoom) => crop(zoom, source.width, source.height)?,
        None => "null".into(),
    };
    graph += &format!(";[joined]{finish},format=yuv420p[v]");
    let mp4 = output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("mov"));
    let mut last = anyhow::anyhow!("No encoder");
    for encoder in encoders() {
        let mut cmd = Command::new(ffmpeg);
        cmd.quiet()
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        // Each piece is its own input, so removed parts are never even decoded.
        for &(a, b) in &edit.pieces {
            cmd.args(["-ss", &a.to_string(), "-t", &(b - a).to_string()])
                .args(["-protocol_whitelist", "file,pipe", "-i"])
                .arg(input);
        }
        cmd.args(["-filter_complex", &graph, "-map", "[v]"]);
        for track in 0..source.audio {
            cmd.args(["-map", &format!("[a{track}]")]);
            // Track names survive the join.
            cmd.args([
                format!("-map_metadata:s:a:{track}"),
                format!("0:s:a:{track}"),
            ]);
        }
        let rate = source.bitrate.to_string();
        cmd.args(["-c:v", encoder, "-b:v", &rate])
            .args(["-c:a", "aac", "-b:a", "192k"])
            .args(["-map_metadata", "0"]);
        if mp4 {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args(["-progress", "pipe:1"]).arg(output);
        match edit::watch_ffmpeg(cmd, ticket) {
            Ok(None) => return Ok(()),
            Ok(Some(errors)) => last = anyhow::anyhow!("Saving failed: {errors}"),
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_checked_and_moments_follow_them() -> Result<()> {
        let edit = Edit {
            pieces: vec![(1.0, 2.0), (4.0, 6.0)],
            zoom: None,
        };
        edit.check(6.0)?;
        assert_eq!(edit.seconds(), 3.0);
        assert_eq!(edit.moved(5.0), Some(2.0));
        assert_eq!(edit.moved(3.0), None);
        for pieces in [
            vec![],
            vec![(2.0, 1.0)],
            vec![(0.0, 3.0), (2.0, 4.0)],
            vec![(7.0, 8.0)],
            vec![(0.0, f64::NAN)],
        ] {
            assert!(Edit { pieces, zoom: None }.check(6.0).is_err());
        }
        Ok(())
    }
}
