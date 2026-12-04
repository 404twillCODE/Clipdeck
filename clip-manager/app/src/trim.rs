//! Saving an edit replaces the clip: the result takes the original's name and place, with its
//! tags and favorite. A trim of the ends copies the streams, so nothing loses quality; cutting
//! out the middle or zooming re-encodes (see `cuts`).
//!
//! The order matters. The new file is written and flushed to disk and checked, the swap
//! is noted in the database before it happens, and the original is removed last. A crash
//! or power cut at any point leaves either the original or the finished trim.
use super::*;
use clip_media::Quiet;
use cuts::Edit;
use rusqlite::{params, Connection, OptionalExtension};
use std::process::Command;

/// Folders holding a trim in progress start with this, and are never indexed.
pub const WORK: &str = ".clip-manager-";

/// Containers that can take the original streams back; anything else becomes MP4.
fn extension_for(original: &Path) -> String {
    let ext = original
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "mov" | "mkv" => ext,
        _ => "mp4".into(),
    }
}

#[derive(Debug)]
struct Contents {
    seconds: f64,
    /// Every stream except data tracks: kind, codec and picture size.
    streams: Vec<String>,
}

fn describe(probe: &Path, video: &Path) -> Result<Contents> {
    let output = Command::new(probe)
        .quiet()
        .args(["-v", "error", "-protocol_whitelist", "file,pipe"])
        .args([
            "-show_entries",
            "stream=codec_type,codec_name,width,height:format=duration",
        ])
        .args(["-of", "json"])
        .arg(video)
        .output()?;
    ensure!(output.status.success(), "The video could not be read");
    let found: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let seconds = found["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .context("The video has no length")?;
    let mut streams: Vec<String> = found["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["codec_type"] != "data")
        .map(|s| {
            format!(
                "{} {} {}x{}",
                s["codec_type"].as_str().unwrap_or_default(),
                s["codec_name"].as_str().unwrap_or_default(),
                s["width"],
                s["height"]
            )
        })
        .collect();
    streams.sort();
    Ok(Contents { seconds, streams })
}

/// Cuts `start..end` into `output`, copying every stream as it is.
fn cut(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    (start, end): (f64, f64),
    ticket: u64,
) -> Result<()> {
    let mut cmd = Command::new(ffmpeg);
    cmd.quiet()
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(["-ss", &start.to_string()])
        .args(["-protocol_whitelist", "file,pipe", "-i"])
        .arg(input)
        .args(["-t", &(end - start).to_string()])
        .args(["-map", "0", "-dn", "-c", "copy", "-ignore_unknown"]);
    if output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("mov"))
    {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.args(["-progress", "pipe:1"]).arg(output);
    if let Some(said) = edit::watch_ffmpeg(cmd, ticket)? {
        anyhow::bail!("Trimming failed: {said}");
    }
    Ok(())
}

fn identity(path: &Path) -> Result<String> {
    clip_core::journal::identity(&fs::File::open(path)?)
}

/// What is needed to put things right if a swap is interrupted.
struct Swap {
    clip: i64,
    original: PathBuf,
    aside: PathBuf,
    destination: PathBuf,
    done: bool,
}

/// Finishes or undoes any swap that was interrupted. Safe to run at any time.
pub fn recover(data: &Path) -> Result<()> {
    let db = clip_core::open_db(&data.join("library.sqlite"))?;
    let pending: Vec<Swap> = {
        let mut q = db.prepare("SELECT clip,original,aside,destination,done FROM trims")?;
        let rows = q.query_map([], |r| {
            Ok(Swap {
                clip: r.get(0)?,
                original: PathBuf::from(r.get::<_, String>(1)?),
                aside: PathBuf::from(r.get::<_, String>(2)?),
                destination: PathBuf::from(r.get::<_, String>(3)?),
                done: r.get(4)?,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };
    for swap in pending {
        if let Err(e) = settle(&db, &swap) {
            desktop::record(
                data,
                &format!(
                    "A trim was interrupted. The original is at {}: {e:#}",
                    swap.aside.display()
                ),
            );
        }
    }
    Ok(())
}

fn settle(db: &Connection, swap: &Swap) -> Result<()> {
    if swap.aside.exists() {
        if swap.done {
            // The trim was recorded: only the original is left to remove.
            fs::remove_file(&swap.aside)?;
        } else {
            // Not recorded: the original goes back.
            if swap.destination.exists() {
                fs::remove_file(&swap.destination)?;
            }
            fs::rename(&swap.aside, &swap.original)?;
        }
    }
    db.execute("DELETE FROM trims WHERE clip=?", [swap.clip])?;
    Ok(())
}

struct Job {
    data: PathBuf,
    ffmpeg: PathBuf,
    probe: PathBuf,
    path: PathBuf,
    vault: Option<PathBuf>,
    id: i64,
    /// For Stop: see `edit::ticket`.
    ticket: u64,
}

/// `seen` is the length the person was looking at when they chose what to keep.
fn replace(job: &Job, edit: &Edit, seen: f64) -> Result<String> {
    let Job { data, path, id, .. } = job;
    let (id, path) = (*id, path.as_path());
    ensure!(
        !job.vault.as_ref().is_some_and(|v| path.starts_with(v)),
        "Clips in the Vault are kept whole. Trim a clip before moving it there."
    );
    recover(data)?;
    let before = describe(&job.probe, path)?;
    ensure!(
        (before.seconds - seen).abs() < 0.5,
        "This clip changed since you opened it. Open it again."
    );
    edit.check(before.seconds)?;
    let plain = edit.is_plain();
    let (start, end) = (edit.pieces[0].0, edit.pieces[0].1.min(before.seconds));
    ensure!(
        !plain || start > 0.05 || end < before.seconds - 0.05,
        "Move an end first: the whole clip is selected"
    );
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let started_as = identity(path)?;
    // Never replace a different file that has since taken this name.
    let known: Option<String> = db
        .query_row("SELECT file_key FROM identities WHERE clip=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    ensure!(
        known.is_none_or(|known| known == started_as),
        "This file changed outside Clipdeck. Index the library again first."
    );
    let folder = path.parent().context("Missing folder")?;
    // Beside the original, so the swap is a rename on the same drive.
    let work = tempfile::Builder::new()
        .prefix(&format!("{WORK}trim-"))
        .tempdir_in(folder)?;
    let extension = extension_for(path);
    let fresh = work.path().join(format!("trim.{extension}"));
    let after = if plain {
        cut(&job.ffmpeg, path, &fresh, (start, end), job.ticket)?;
        let after = describe(&job.probe, &fresh)?;
        // A copy may start earlier, on the keyframe before the cut, but never ends short.
        ensure!(
            after.seconds >= end - start - 0.15 && after.seconds <= end + 0.5,
            "The trimmed video did not come out the right length, so nothing was changed"
        );
        ensure!(
            after.streams == before.streams,
            "The trimmed video would have lost a track, so nothing was changed"
        );
        after
    } else {
        let source = cuts::source(&job.probe, path)?;
        ensure!(
            source.other == 0,
            "This video has extra tracks that cutting or zooming would lose. Trim the ends only."
        );
        ensure!(
            !source.deep,
            "Cutting or zooming would lower this video's colour depth. Trim the ends only."
        );
        cuts::join(&job.ffmpeg, &source, path, &fresh, edit, job.ticket)?;
        let after = describe(&job.probe, &fresh)?;
        let wanted: f64 = edit
            .pieces
            .iter()
            .map(|&(a, b)| b.min(before.seconds) - a)
            .sum();
        let slack = 0.3 + 0.05 * edit.pieces.len() as f64;
        ensure!(
            (after.seconds - wanted).abs() <= slack,
            "The new video did not come out the right length, so nothing was changed"
        );
        let made = cuts::source(&job.probe, &fresh)?;
        ensure!(
            made.audio == source.audio
                && made.width == source.width / 2 * 2
                && made.height == source.height / 2 * 2,
            "The new video would have lost a track, so nothing was changed"
        );
        after
    };
    let modified = fs::metadata(path)?.modified()?;
    {
        let file = fs::File::options().write(true).open(&fresh)?;
        // The clip keeps its place in the day it was made.
        file.set_modified(modified)?;
        // On disk before anything is taken away.
        file.sync_all()?;
    }
    // Preview pictures being made from this video must finish first.
    let _alone = analyze::changing();
    // Cutting can take a while: the clip must still be the one that was cut.
    let current: String = db.query_row("SELECT path FROM clips WHERE id=?", [id], |r| r.get(0))?;
    ensure!(
        Path::new(&current).canonicalize().ok().as_deref() == Some(path)
            && identity(path)? == started_as,
        "This clip was moved or changed while trimming, so nothing was changed"
    );
    let destination = path.with_extension(&extension);
    ensure!(
        destination == path || !destination.exists(),
        "A different video already uses {}",
        destination.display()
    );
    let aside = path.with_file_name(format!(
        ".{}.before-trim",
        path.file_name().context("Missing name")?.to_string_lossy()
    ));
    ensure!(!aside.exists(), "An earlier trim left {}", aside.display());
    // The last moment Stop can leave everything as it was.
    ensure!(!edit::stopped(job.ticket), "Cancelled");
    let mut swap = Swap {
        clip: id,
        original: path.to_owned(),
        aside,
        destination,
        done: false,
    };
    db.execute(
        "INSERT OR REPLACE INTO trims(clip,original,aside,destination,done) VALUES (?,?,?,?,0)",
        params![
            id,
            swap.original.to_str(),
            swap.aside.to_str(),
            swap.destination.to_str()
        ],
    )?;
    let recorded = (|| -> Result<()> {
        let mut moved = actions::rename_without_replace(path, &swap.aside);
        for _ in 0..20 {
            if moved.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(150));
            moved = actions::rename_without_replace(path, &swap.aside);
        }
        moved.context("The video is in use. Try again.")?;
        actions::rename_without_replace(&fresh, &swap.destination)?;
        let identity = identity(&swap.destination)?;
        let tx = db.transaction()?;
        // The digest stays the original's: it is how the sorter knows it already has it.
        tx.execute(
            "UPDATE clips SET path=? WHERE id=?",
            params![swap.destination.to_str(), id],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO identities(clip,file_key) VALUES (?,?)",
            params![id, identity],
        )?;
        tx.execute(
            "UPDATE details SET duration=? WHERE clip=?",
            params![after.seconds.round().max(1.0) as i64, id],
        )?;
        // Markers move with the picture; ones that were cut out go.
        let markers: Vec<(i64, i64)> = {
            let mut q = tx.prepare("SELECT rowid,time_ms FROM markers WHERE clip_id=?")?;
            let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        // Moving one marker onto another's old time must not trip over it.
        for &(row, time) in &markers {
            match edit.moved(time as f64 / 1000.0) {
                Some(_) => {
                    tx.execute("UPDATE markers SET time_ms=-1-time_ms WHERE rowid=?", [row])?
                }
                None => tx.execute("DELETE FROM markers WHERE rowid=?", [row])?,
            };
        }
        for &(row, time) in &markers {
            if let Some(now) = edit.moved(time as f64 / 1000.0) {
                tx.execute(
                    "UPDATE markers SET time_ms=? WHERE rowid=?",
                    params![(now * 1000.0).round() as i64, row],
                )?;
            }
        }
        // Undo must not reach back past a trim: its Vault copy is now the only full one.
        tx.execute("DELETE FROM history WHERE clip=?", [id])?;
        tx.execute("UPDATE trims SET done=1 WHERE clip=?", [id])?;
        tx.commit()?;
        Ok(())
    })();
    swap.done = recorded.is_ok();
    // Removes the original after a success, or puts it back after a failure.
    if let Err(e) = settle(&db, &swap) {
        desktop::record(
            data,
            &format!("The original is at {}: {e:#}", swap.aside.display()),
        );
    }
    recorded?;
    let done = if plain { "Trimmed" } else { "Saved" };
    desktop::record(data, &format!("{done} {}", swap.destination.display()));
    // Say how long it really is: a copy has to begin on a keyframe.
    Ok(format!("{done} to {:.0} seconds.", after.seconds))
}

#[tauri::command]
pub async fn trim_clip(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: i64,
    pieces: Vec<(f64, f64)>,
    zoom: Option<cuts::Zoom>,
    length: f64,
) -> Result<String, String> {
    // One at a time, and not beside an export: they share the progress and Stop.
    let ticket = edit::ticket();
    let _permit = edit::QUEUE.acquire().await.map_err(|e| e.to_string())?;
    edit::fresh_progress();
    let wanted = Edit { pieces, zoom };
    let media = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media");
    let vault = state
        .preview
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.options.vault.clone())
        .filter(|v| !v.is_empty())
        .and_then(|v| Path::new(&v).canonicalize().ok());
    let job = Job {
        data: state.data.clone(),
        ffmpeg: media.join(clip_media::program("ffmpeg")),
        probe: media.join(clip_media::program("ffprobe")),
        path: library::selected(&state, id).map_err(|e| e.to_string())?,
        vault,
        id,
        ticket,
    };
    tauri::async_runtime::spawn_blocking(move || replace(&job, &wanted, length))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(folder: &Path, name: &str) -> Result<Job> {
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("media");
        let folder = folder.canonicalize()?;
        let path = folder.join(name);
        let made = Command::new(media.join(clip_media::program("ffmpeg")))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=size=128x96:rate=10",
            ])
            .args(["-f", "lavfi", "-i", "sine=frequency=440"])
            .args(["-f", "lavfi", "-i", "sine=frequency=880"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-t", "6"])
            .args(["-c:v", "libopenh264", "-g", "10", "-c:a", "aac"])
            .arg(&path)
            .output()?;
        ensure!(made.status.success(), "fixture");
        let db = clip_core::open_db(&folder.join("library.sqlite"))?;
        db.execute(
            "INSERT INTO clips(id,source,digest,path,favorite) VALUES (1,'a','b',?,1)",
            [path.to_str()],
        )?;
        db.execute("INSERT INTO details VALUES (1,'2026-01-01','Game',6)", [])?;
        db.execute("INSERT INTO tags VALUES (1,'clutch')", [])?;
        db.execute(
            "INSERT INTO history(clip,kind,original,result) VALUES (1,'vault','x','y')",
            [],
        )?;
        db.execute(
            "INSERT INTO markers(clip_id,time_ms,label) VALUES (1,500,'cut off'),(1,4000,'kept')",
            [],
        )?;
        Ok(Job {
            data: folder.clone(),
            ffmpeg: media.join(clip_media::program("ffmpeg")),
            probe: media.join(clip_media::program("ffprobe")),
            path,
            vault: None,
            id: 1,
            ticket: edit::ticket(),
        })
    }

    fn ends(start: f64, end: f64) -> Edit {
        Edit {
            pieces: vec![(start, end)],
            zoom: None,
        }
    }

    #[test]
    fn cutting_out_the_middle_and_zooming_keep_every_track() -> Result<()> {
        for (name, pieces, zoom, expected, marker) in [
            ("clip.mp4", vec![(0.0, 1.0), (3.0, 6.0)], None, 4.0, 2000),
            ("clip.mkv", vec![(1.0, 2.0), (3.5, 5.0)], None, 2.5, 1500),
            (
                "clip.mp4",
                vec![(0.0, 6.0)],
                Some(cuts::Zoom {
                    x: 0.25,
                    y: 0.25,
                    w: 0.5,
                    h: 0.5,
                }),
                6.0,
                4000,
            ),
        ] {
            let temp = tempfile::tempdir()?;
            let job = job(temp.path(), name)?;
            let seen = describe(&job.probe, &job.path)?;
            replace(&job, &Edit { pieces, zoom }, seen.seconds)?;
            let now = describe(&job.probe, &job.path)?;
            assert!((now.seconds - expected).abs() < 0.4, "{}", now.seconds);
            let after = cuts::source(&job.probe, &job.path)?;
            assert_eq!((after.audio, after.width, after.height), (2, 128, 96));
            let db = clip_core::open_db(&job.data.join("library.sqlite"))?;
            let kept: i64 = db.query_row("SELECT max(time_ms) FROM markers", [], |r| r.get(0))?;
            assert_eq!(kept, marker);
            assert!(leftovers(&job.data)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn a_failed_re_encode_changes_nothing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut job = job(temp.path(), "clip.mp4")?;
        let before = fs::read(&job.path)?;
        job.ffmpeg = job.data.join("no-such-ffmpeg");
        let edit = Edit {
            pieces: vec![(0.0, 1.0), (3.0, 6.0)],
            zoom: None,
        };
        assert!(replace(&job, &edit, 6.0).is_err());
        assert_eq!(fs::read(&job.path)?, before);
        assert!(leftovers(&job.data)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_stopped_save_changes_nothing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut job = job(temp.path(), "clip.mp4")?;
        let before = fs::read(&job.path)?;
        // A ticket from before a press of Stop.
        job.ticket = u64::MAX;
        for pieces in [vec![(1.0, 3.0)], vec![(0.0, 1.0), (3.0, 6.0)]] {
            assert!(replace(&job, &Edit { pieces, zoom: None }, 6.0).is_err());
        }
        assert_eq!(fs::read(&job.path)?, before);
        assert!(leftovers(&job.data)?.is_empty());
        Ok(())
    }

    fn leftovers(folder: &Path) -> Result<Vec<String>> {
        Ok(fs::read_dir(folder)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with('.'))
            .collect())
    }

    #[test]
    fn the_kept_part_replaces_the_clip_and_keeps_what_is_known_about_it() -> Result<()> {
        for name in ["clip.mp4", "clip.mkv"] {
            let temp = tempfile::tempdir()?;
            let job = job(temp.path(), name)?;
            let seen = describe(&job.probe, &job.path)?;
            replace(&job, &ends(2.0, 5.0), seen.seconds)?;
            let now = describe(&job.probe, &job.path)?;
            assert!(now.seconds < 4.5, "{}", now.seconds);
            assert_eq!(now.streams, seen.streams, "every track stays as it was");
            let db = clip_core::open_db(&job.data.join("library.sqlite"))?;
            let (favorite, seconds, tags, digest): (i64, i64, i64, String) = db.query_row(
                "SELECT favorite, duration, (SELECT count(*) FROM tags), digest FROM clips \
                 JOIN details ON clip=id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            assert_eq!((favorite, tags, digest.as_str()), (1, 1, "b"));
            assert!((3..=4).contains(&seconds));
            let marker: i64 = db.query_row("SELECT time_ms FROM markers", [], |r| r.get(0))?;
            assert_eq!(marker, 2000);
            let undoable: i64 = db.query_row("SELECT count(*) FROM history", [], |r| r.get(0))?;
            assert_eq!(undoable, 0);
            assert!(
                leftovers(&job.data)?.is_empty(),
                "{:?}",
                leftovers(&job.data)?
            );
        }
        Ok(())
    }

    #[test]
    fn a_bad_or_outdated_selection_changes_nothing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let job = job(temp.path(), "clip.mp4")?;
        let before = fs::read(&job.path)?;
        for (start, end, seen) in [
            (0.0, 6.0, 6.0),
            (4.0, 2.0, 6.0),
            (20.0, 30.0, 6.0),
            (-1.0, 3.0, 6.0),
            // Chosen while looking at a longer version of this clip.
            (1.0, 3.0, 30.0),
        ] {
            assert!(
                replace(&job, &ends(start, end), seen).is_err(),
                "{start} {end} {seen}"
            );
        }
        assert_eq!(fs::read(&job.path)?, before);
        Ok(())
    }

    #[test]
    fn a_vault_copy_and_a_swapped_file_are_left_alone() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut job = job(temp.path(), "clip.mp4")?;
        let before = fs::read(&job.path)?;
        job.vault = Some(job.data.clone());
        assert!(replace(&job, &ends(1.0, 3.0), 6.0).is_err());
        job.vault = None;
        clip_core::open_db(&job.data.join("library.sqlite"))?
            .execute("INSERT INTO identities VALUES (1,'another file')", [])?;
        assert!(replace(&job, &ends(1.0, 3.0), 6.0).is_err());
        assert_eq!(fs::read(&job.path)?, before);
        Ok(())
    }

    #[test]
    fn an_interrupted_swap_is_undone_or_finished() -> Result<()> {
        for done in [false, true] {
            let temp = tempfile::tempdir()?;
            let folder = temp.path();
            let original = folder.join("clip.mp4");
            let aside = folder.join(".clip.mp4.before-trim");
            // The power went out just after both renames.
            fs::write(&aside, b"original")?;
            fs::write(&original, b"trimmed")?;
            let db = clip_core::open_db(&folder.join("library.sqlite"))?;
            db.execute(
                "INSERT INTO trims VALUES (1,?,?,?,?)",
                params![original.to_str(), aside.to_str(), original.to_str(), done],
            )?;
            recover(folder)?;
            let expected: &[u8] = if done { b"trimmed" } else { b"original" };
            assert_eq!(fs::read(&original)?, expected);
            assert!(!aside.exists());
            let left: i64 = db.query_row("SELECT count(*) FROM trims", [], |r| r.get(0))?;
            assert_eq!(left, 0);
        }
        Ok(())
    }
}
