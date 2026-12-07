use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::Builder;

#[cfg(windows)]
pub fn exclusive(path: &Path) -> std::io::Result<File> {
    File::options().read(true).share_mode(0).open(path)
}
/// Nothing else may have the file open, as with Windows' share mode 0.
#[cfg(unix)]
pub fn exclusive(path: &Path) -> std::io::Result<File> {
    posix::exclusive(path)
}
pub fn video(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "mp4" | "mkv" | "mov" | "m4v" | "avi" | "ts" | "webm"
        )
    })
}
pub fn separate(a: &Path, b: &Path) -> Result<()> {
    let a = a.canonicalize()?.to_string_lossy().to_lowercase();
    let b = b.canonicalize()?.to_string_lossy().to_lowercase();
    ensure!(
        !Path::new(&a).starts_with(&b) && !Path::new(&b).starts_with(&a),
        "Source and destination overlap"
    );
    Ok(())
}
/// A sorted folder may sit inside a capture folder when only that folder's own files are
/// watched. With subfolders watched, the two must not overlap or output would be re-sorted.
pub fn output_allowed(source: &Path, output: &Path, recursive: bool) -> Result<()> {
    if recursive {
        return separate(source, output);
    }
    let lower =
        |p: &Path| -> Result<String> { Ok(p.canonicalize()?.to_string_lossy().to_lowercase()) };
    ensure!(
        lower(source)? != lower(output)?,
        "Sorted videos need their own folder, not the capture folder itself"
    );
    Ok(())
}
pub fn fingerprint(f: &mut File, full: bool) -> Result<String> {
    let size = f.metadata()?.len();
    let mut hash = blake3::Hasher::new();
    hash.update(&size.to_le_bytes());
    f.rewind()?;
    if full {
        std::io::copy(f, &mut hash)?;
    } else {
        const SAMPLE: u64 = 65536;
        for pos in [
            0,
            size.saturating_sub(SAMPLE) / 2,
            size.saturating_sub(SAMPLE),
        ] {
            f.seek(SeekFrom::Start(pos))?;
            std::io::copy(&mut f.take(SAMPLE), &mut hash)?;
        }
    }
    f.rewind()?;
    Ok(hash.finalize().to_hex().to_string())
}
pub fn open_db(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(30))?;
    db.execute_batch("PRAGMA journal_mode=WAL;
    CREATE TABLE IF NOT EXISTS clips(id INTEGER PRIMARY KEY,source TEXT NOT NULL,digest TEXT NOT NULL,path TEXT NOT NULL, favorite INTEGER DEFAULT 0,vault_path TEXT, UNIQUE(source,digest));
    CREATE TABLE IF NOT EXISTS details(clip INTEGER PRIMARY KEY,day TEXT,game TEXT,duration INTEGER);
    CREATE TABLE IF NOT EXISTS intents(id INTEGER PRIMARY KEY,source TEXT,digest TEXT,path TEXT,stage TEXT,identity TEXT);
    CREATE TABLE IF NOT EXISTS moves(id INTEGER PRIMARY KEY,source TEXT,digest TEXT,path TEXT,stage TEXT,full INTEGER,state TEXT);
    CREATE TABLE IF NOT EXISTS restored_sources(source TEXT,digest TEXT,PRIMARY KEY(source,digest));
    CREATE TABLE IF NOT EXISTS captures(id INTEGER PRIMARY KEY,path TEXT,game TEXT, captured_at INTEGER DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS trims(clip INTEGER PRIMARY KEY,original TEXT,aside TEXT,destination TEXT,done INTEGER);
    CREATE TABLE IF NOT EXISTS identities(clip INTEGER PRIMARY KEY, file_key TEXT);
    CREATE TABLE IF NOT EXISTS renditions(original TEXT PRIMARY KEY,path TEXT);
    CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY,clip INTEGER,kind TEXT,original TEXT,result TEXT,undone INTEGER DEFAULT 0);
    CREATE INDEX IF NOT EXISTS history_clip_kind ON history(clip,kind,undone);
    CREATE TABLE IF NOT EXISTS areas(size INTEGER,modified INTEGER,x INTEGER,y INTEGER,w INTEGER,h INTEGER,PRIMARY KEY(size,modified));
    CREATE TABLE IF NOT EXISTS tags(clip_id INTEGER,tag TEXT,PRIMARY KEY(clip_id,tag));
    CREATE TABLE IF NOT EXISTS markers(id INTEGER PRIMARY KEY,clip_id INTEGER,time_ms INTEGER,label TEXT);")?;
    Ok(db)
}
fn next_number(dir: &Path, prefix: &str, suffix: &str) -> Result<u64> {
    let mut largest = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        if entry.file_type()?.is_file() && video(&p) {
            if let Some(n) = p
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(prefix)?.strip_suffix(suffix))
                .filter(|s| s.len() >= 3 && s.bytes().all(|c| c.is_ascii_digit()))
                .and_then(|s| s.parse::<u64>().ok())
            {
                largest = largest.max(n);
            }
        }
    }
    largest.checked_add(1).context("Number limit reached")
}
/// Stage with a non-video extension, verify, then publish without replacement.
pub fn copy_numbered(
    db: &mut Connection,
    source: &Path,
    dir: &Path,
    full: bool,
) -> Result<PathBuf> {
    copy_named(db, source, dir, full, "{n:3}")
}
pub fn copy_named(
    db: &mut Connection,
    source: &Path,
    dir: &Path,
    full: bool,
    pattern: &str,
) -> Result<PathBuf> {
    place_named(db, source, dir, full, pattern, false)
}
/// For a move: on the same drive the file is simply given its library name as well, which is
/// instant however long the video is, and `journal::finish_move` then drops the old name.
/// Across drives it is copied and verified like any other.
pub fn move_named(
    db: &mut Connection,
    source: &Path,
    dir: &Path,
    full: bool,
    pattern: &str,
) -> Result<PathBuf> {
    place_named(db, source, dir, full, pattern, true)
}
fn place_named(
    db: &mut Connection,
    source: &Path,
    dir: &Path,
    full: bool,
    pattern: &str,
    link: bool,
) -> Result<PathBuf> {
    ensure!(
        profile::valid_label(&pattern.replace("{n:3}", "001")),
        "Invalid output name"
    );
    ensure!(video(source), "Unsupported recording extension");
    let source = source.canonicalize()?;
    let dir = dir.canonicalize()?;
    output_allowed(source.parent().context("Missing parent")?, &dir, false)?;
    let mut input = exclusive(&source)?;
    let digest = fingerprint(&mut input, false)?;
    let key = source.to_str().context("Unsupported source path")?;
    let lookup = |db: &Connection| -> rusqlite::Result<Option<String>> {
        db.query_row(
            "SELECT path FROM clips WHERE source=? AND digest=?",
            params![key, digest],
            |r| r.get(0),
        )
        .optional()
    };
    if let Some(p) = lookup(db)? {
        return Ok(p.into());
    }
    if link {
        // The open handle would refuse the second name.
        drop(input);
        if let Some(p) = link_in(db, &source, &dir, pattern, key, &digest, full)? {
            return Ok(p);
        }
        input = exclusive(&source)?;
        ensure!(
            fingerprint(&mut input, false)? == digest,
            "Source changed while being sorted"
        );
    }
    let verify_digest = if full {
        fingerprint(&mut input, true)?
    } else {
        digest.clone()
    };
    let mut stage = Builder::new()
        .prefix(".clip-manager-")
        .suffix(".partial")
        .tempfile_in(&dir)?;
    std::io::copy(&mut input, stage.as_file_mut())?;
    stage.flush()?;
    stage.as_file().sync_all()?;
    ensure!(
        stage.as_file().metadata()?.len() == input.metadata()?.len()
            && fingerprint(stage.as_file_mut(), full)? == verify_digest,
        "Copy verification failed"
    );
    let gate = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".clip-manager.lock"))?;
    gate.lock()?;
    // Recover only this library's work while holding its publication lock.
    journal::recover(db, &dir)?;
    if let Some(p) = lookup(db)? {
        return Ok(p.into());
    }
    let numbered = pattern.split_once("{n:3}");
    let mut n = match numbered {
        Some((prefix, suffix)) => next_number(&dir, prefix, suffix)?,
        None => 1,
    };
    loop {
        let stem = match numbered {
            Some((prefix, suffix)) => format!("{prefix}{n:03}{suffix}"),
            None if n == 1 => pattern.to_owned(),
            None => format!("{pattern} ({n})"),
        };
        let ext = source.extension().unwrap().to_string_lossy();
        let p = dir.join(format!("{stem}.{ext}"));
        let dest = p.to_str().context("Unsupported destination path")?;
        db.execute(
            "INSERT INTO intents(source,digest,path,stage,identity) VALUES (?,?,?,?,?)",
            params![
                key,
                digest,
                dest,
                stage.path().to_str().context("Invalid temporary path")?,
                journal::identity(stage.as_file())?
            ],
        )?;
        let intent = db.last_insert_rowid();
        match stage.persist_noclobber(&p) {
            Ok(published) => {
                let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                tx.execute("DELETE FROM intents WHERE id=?", [intent])?;
                tx.execute(
                    "INSERT INTO clips(source,digest,path) VALUES (?,?,?)",
                    params![key, digest, dest],
                )?;
                tx.execute(
                    "INSERT INTO identities(clip,file_key) VALUES (?,?)",
                    params![tx.last_insert_rowid(), journal::identity(&published)?],
                )?;
                tx.execute(
                    "INSERT INTO moves(source,digest,path,full,state) VALUES (?,?,?,?,'copied')",
                    params![key, digest, dest, full],
                )?;
                tx.commit()?;
                return Ok(p);
            }
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                db.execute("DELETE FROM intents WHERE id=?", [intent])?;
                stage = e.file;
                n = n.checked_add(1).context("Number limit reached")?;
            }
            Err(e) => return Err(e.error.into()),
        }
    }
}
fn listed(db: &Connection, path: &Path) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM clips WHERE path=?)",
        [path.to_str()],
        |r| r.get(0),
    )?)
}
/// Gives the file a second name in the library. `None` where the drive cannot do that
/// (another drive, or one without hard links). Never replaces a file that is there.
fn link_in(
    db: &mut Connection,
    source: &Path,
    dir: &Path,
    pattern: &str,
    key: &str,
    digest: &str,
    full: bool,
) -> Result<Option<PathBuf>> {
    let gate = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".clip-manager.lock"))?;
    gate.lock()?;
    journal::recover(db, dir)?;
    let numbered = pattern.split_once("{n:3}");
    let mut n = match numbered {
        Some((prefix, suffix)) => {
            let next = next_number(dir, prefix, suffix)?;
            let ext = source.extension().unwrap_or_default().to_string_lossy();
            let last = dir.join(format!(
                "{prefix}{:03}{suffix}.{ext}",
                next.saturating_sub(1)
            ));
            let left = journal::second_name(source, &last).unwrap_or(false);
            if left && !listed(db, &last)? {
                next - 1
            } else {
                next
            }
        }
        None => 1,
    };
    let ext = source
        .extension()
        .context("Missing extension")?
        .to_string_lossy();
    let p = loop {
        let stem = match numbered {
            Some((prefix, suffix)) => format!("{prefix}{n:03}{suffix}"),
            None if n == 1 => pattern.to_owned(),
            None => format!("{pattern} ({n})"),
        };
        let p = dir.join(format!("{stem}.{ext}"));
        match fs::hard_link(source, &p) {
            Ok(()) => break p,
            // Stopped last time before it was written down: it is already this file.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if journal::second_name(source, &p).unwrap_or(false) && !listed(db, &p)? {
                    break p;
                }
                n = n.checked_add(1).context("Number limit reached")?;
            }
            Err(_) => return Ok(None),
        }
    };
    let record = |db: &mut Connection| -> Result<()> {
        let dest = p.to_str().context("Unsupported destination path")?;
        let identity = journal::identity(&File::open(&p)?)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO clips(source,digest,path) VALUES (?,?,?)",
            params![key, digest, dest],
        )?;
        tx.execute(
            "INSERT INTO identities(clip,file_key) VALUES (?,?)",
            params![tx.last_insert_rowid(), identity],
        )?;
        tx.execute(
            "INSERT INTO moves(source,digest,path,full,state) VALUES (?,?,?,?,'copied')",
            params![key, digest, dest, full],
        )?;
        tx.commit()?;
        Ok(())
    };
    if let Err(e) = record(db) {
        // The original still has its own name, so only the new one goes.
        let _ = fs::remove_file(&p);
        return Err(e);
    }
    Ok(Some(p))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_on_one_drive_renames_without_copying_or_replacing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("source");
        let b = temp.path().join("library");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        fs::write(b.join("clip.mp4"), b"someone else's")?;
        let mut db = open_db(&temp.path().join("test.sqlite"))?;
        let file = a.join("test.mp4");
        fs::write(&file, b"mine")?;
        let identity = journal::identity(&File::open(&file)?)?;
        let dest = move_named(&mut db, &file, &b, true, "clip")?;
        assert_eq!(dest.file_name().unwrap(), "clip (2).mp4");
        assert_eq!(journal::identity(&File::open(&dest)?)?, identity);
        // Stopped before the old name was dropped: the next pass finishes the move.
        assert_eq!(move_named(&mut db, &file, &b, true, "clip")?, dest);
        journal::finish_move(&file, &dest, true)?;
        assert!(!file.exists());
        assert_eq!(fs::read(&dest)?, b"mine");
        assert_eq!(fs::read(b.join("clip.mp4"))?, b"someone else's");
        // Stopped after the new name and before the record: it is taken up, not doubled.
        let second = a.join("second.mp4");
        fs::write(&second, b"later")?;
        let left = b.canonicalize()?.join("001.mp4");
        fs::hard_link(&second, &left)?;
        assert_eq!(move_named(&mut db, &second, &b, true, "{n:3}")?, left);
        // One name only is never removed, even if it is offered as both ends.
        assert!(journal::finish_move(&dest, &dest, true).is_err());
        assert!(dest.exists());
        Ok(())
    }
    #[test]
    fn copies_once_and_numbers_only_videos() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("source");
        let b = temp.path().join("library");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        fs::create_dir(b.join("The Vault"))?;
        fs::write(b.join("999.txt"), "ignore")?;
        let mut db = open_db(&temp.path().join("test.sqlite"))?;
        let file = a.join("test.mp4");
        fs::write(&file, b"first")?;
        let first = copy_numbered(&mut db, &file, &b, false)?;
        assert_eq!(first.file_name().unwrap(), "001.mp4");
        assert_eq!(first, copy_numbered(&mut db, &file, &b, false)?);
        fs::write(&file, b"second")?;
        assert_eq!(
            copy_numbered(&mut db, &file, &b, false)?
                .file_name()
                .unwrap(),
            "002.mp4"
        );
        assert_eq!(fs::read(first)?, b"first");
        Ok(())
    }
    #[test]
    fn writer_blocks_processing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let p = dir.path().join("live.mp4");
        let _writer = File::create(&p)?;
        assert!(exclusive(&p).is_err());
        Ok(())
    }

    #[test]
    fn sorts_into_folders_inside_the_capture_folder() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let obs = temp.path().join("OBS");
        std::fs::create_dir_all(obs.join(".Clips").join("Horizontal"))?;
        let clip = obs.join("Replay 1.mp4");
        std::fs::write(&clip, b"clip")?;
        let root = obs.to_str().context("path")?;
        let target = obs.join(".Clips").join("Horizontal");
        let options = serde_json::json!({
            "move_files": true,
            "rules": [
                {"name": "Horizontal clips", "keywords": "replay", "destination": target},
                {"name": "Recordings", "keywords": "", "destination": obs.join(".Recordings")},
            ],
        })
        .to_string();
        let profile = profile::Profile::parse(root, root, &options)?;
        assert_eq!(profile.files()?.len(), 1);
        let (category, folder) = profile::category(&profile.options, "Replay 1", 0, 0, 0.0);
        assert_eq!(category, "Horizontal clips");
        let dated = folder.context("destination")?.join("2026-11-27");
        std::fs::create_dir_all(&dated)?;
        let mut db = open_db(&temp.path().join("db"))?;
        let saved = copy_numbered(&mut db, &clip, &dated, false)?;
        journal::finish_move(&clip, &saved, false)?;
        assert!(!clip.exists());
        assert_eq!(saved.file_name().and_then(|n| n.to_str()), Some("001.mp4"));
        // Sorted files are in subfolders, so they are not picked up a second time.
        assert!(profile.files()?.is_empty());
        // Watching subfolders, or sorting into the capture folder itself, is still refused.
        assert!(output_allowed(&obs, &dated, true).is_err());
        assert!(output_allowed(&obs, &obs, false).is_err());
        Ok(())
    }

    #[test]
    fn tall_videos_are_vertical_clips() {
        let options: profile::Options = serde_json::from_value(serde_json::json!({
            "rules": [
                {"name": "Vertical clips", "keywords": "backtrack", "destination": "C:/v"},
                {"name": "Horizontal clips", "keywords": "replay", "destination": "C:/h"},
                {"name": "Recordings", "keywords": "", "destination": "C:/r"},
            ],
        }))
        .unwrap();
        let kind = |name, w, h| profile::category(&options, name, w, h, 20.0).0;
        assert_eq!(kind("Replay 1", 1080, 1920), "Vertical clips");
        assert_eq!(kind("Replay 1", 1920, 1080), "Horizontal clips");
        assert_eq!(kind("Backtrack 1", 1920, 1080), "Vertical clips");
        assert_eq!(kind("session", 1920, 1080), "Recordings");
        // Saved before the tall choice existed, and a custom list with no leftover category.
        let custom: profile::Options = serde_json::from_value(serde_json::json!({
            "rules": [
                {"name": "Funny", "keywords": "lol, oops"},
                {"name": "Vertical clips", "keywords": "", "destination": "C:/v"},
            ],
        }))
        .unwrap();
        let kind = |name, w, h| profile::category(&custom, name, w, h, 20.0).0;
        assert_eq!(kind("big OOPS", 1920, 1080), "Funny");
        assert_eq!(kind("big oops", 1080, 1920), "Vertical clips");
        assert_eq!(kind("session", 1920, 1080), "Clips");
        assert!(!events::is_game("obs64") && events::is_game("FortniteClient"));
    }
}
pub mod journal;
pub mod profile;
pub mod settings;

pub mod events;
pub mod games;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
/// The Unix side of what Windows gives for free: the same functions on a Mac and on Linux.
#[cfg(target_os = "linux")]
pub use linux as posix;
#[cfg(target_os = "macos")]
pub use macos as posix;
pub mod migration;
