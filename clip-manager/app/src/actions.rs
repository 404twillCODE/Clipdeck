use super::*;
use rusqlite::params;
use std::io::Write;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::MoveFileW;
/// Never replaces a file already at `b`, and refuses a file that is open elsewhere.
#[cfg(unix)]
pub(crate) fn rename_without_replace(a: &Path, b: &Path) -> Result<()> {
    Ok(clip_core::posix::rename_without_replace(a, b)?)
}
#[cfg(windows)]
pub(crate) fn rename_without_replace(a: &Path, b: &Path) -> Result<()> {
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let a = wide(a);
    let b = wide(b);
    if unsafe { MoveFileW(a.as_ptr(), b.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
/// Whether the rename failed only because something has the video open.
fn in_use(error: &anyhow::Error) -> bool {
    let Some(error) = error.downcast_ref::<std::io::Error>() else {
        return false;
    };
    // Windows' "being used by another process". A Mac says the resource is busy.
    (cfg!(windows) && error.raw_os_error() == Some(32))
        || error.kind() == std::io::ErrorKind::ResourceBusy
}
/// Renames, giving the player or a preview helper a moment to let go of the video.
fn rename_when_free(a: &Path, b: &Path) -> Result<()> {
    for _ in 0..20 {
        match rename_without_replace(a, b) {
            Err(e) if in_use(&e) => thread::sleep(Duration::from_millis(150)),
            other => return other,
        }
    }
    rename_without_replace(a, b).context("The video is in use. Try again.")
}
/// Moves a video without ever replacing one already at `to`; an `AlreadyExists` error says the
/// name is taken. On one drive this is instant: the file gets its new name before it loses the
/// old one. Across drives it is copied, and the original goes only once the copy reads the same.
/// Answers with the identity of the file now at `to`, read before the original goes, so that
/// something peeking at the new file cannot leave the move unrecorded.
fn move_video(from: &Path, to: &Path) -> Result<String> {
    // Whatever is still writing or playing it gets a moment to finish.
    let mut opened = clip_core::exclusive(from);
    for _ in 0..20 {
        if opened.is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(150));
        opened = clip_core::exclusive(from);
    }
    let held = opened.context("The video is in use. Try again.")?;
    let identity = clip_core::journal::identity(&held)?;
    drop(held);
    match fs::hard_link(from, to) {
        Ok(()) => {
            let mut removed = fs::remove_file(from);
            for _ in 0..20 {
                if removed.is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
                removed = fs::remove_file(from);
            }
            if removed.is_err() {
                // The original stays, so the new name is taken away again.
                fs::remove_file(to)?;
            }
            removed.context("The video is in use. Try again.")?;
            Ok(identity)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e.into()),
        // Another drive, or one without such links.
        Err(_) => copy_then_remove(from, to),
    }
}
fn copy_then_remove(from: &Path, to: &Path) -> Result<String> {
    let mut input = clip_core::exclusive(from)?;
    let mut stage = tempfile::Builder::new()
        .prefix(".clip-manager-")
        .suffix(".partial")
        .tempfile_in(to.parent().context("Missing folder")?)?;
    std::io::copy(&mut input, &mut stage)?;
    stage.flush()?;
    stage.as_file().sync_all()?;
    drop(input);
    let identity = clip_core::journal::identity(stage.as_file())?;
    stage.persist_noclobber(to).map_err(|e| e.error)?;
    // Compares every byte of both before the original is removed.
    if let Err(e) = clip_core::journal::finish_move(from, to, true) {
        let _ = fs::remove_file(to);
        return Err(e);
    }
    Ok(identity)
}
fn file_identity(p: &Path) -> Result<String> {
    clip_core::journal::identity(&clip_core::exclusive(p)?)
}
/// Moves a clip into the Vault folder and says where it is now.
fn into_vault(p: &Path, dir: &Path, existing: Option<&Path>) -> Result<(PathBuf, String)> {
    // A copy made by an earlier version: if it is still the same video, the original goes.
    if let Some(copy) = existing.filter(|c| c.is_file()) {
        let identity = file_identity(copy)?;
        clip_core::journal::finish_move(p, copy, true)
            .context("The Vault already holds a different version of this clip")?;
        return Ok((copy.to_owned(), identity));
    }
    let stem = p.file_stem().context("Missing filename")?.to_string_lossy();
    let ext = p
        .extension()
        .context("Missing extension")?
        .to_string_lossy();
    for n in 1..1000 {
        let name = if n == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let dest = dir.join(name);
        if dest.exists() {
            continue;
        }
        // Checked before the move: everything that records it needs the name as text.
        dest.to_str().context("Invalid path")?;
        let identity = move_video(p, &dest)?;
        return Ok((dest, identity));
    }
    anyhow::bail!("Too many clips with this name in the Vault")
}
pub(crate) fn apply(
    data: &Path,
    p: &Path,
    id: i64,
    action: &str,
    value: &str,
    vault_dir: &str,
) -> Result<String> {
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let key = p.to_str().context("Invalid path")?;
    match action {
        "rename" | "category" => {
            ensure!(
                clip_core::profile::valid_label(value),
                "Choose a valid filename without an extension"
            );
            let dest = if action == "category" {
                let library = clip_core::settings::load(data)["library"]
                    .as_str()
                    .context("Apply your library settings first")?
                    .to_string();
                let root = Path::new(&library).canonicalize()?;
                ensure!(p.starts_with(&root), "Outside library");
                let vaulted: bool = tx.query_row(
                    "SELECT coalesce(vault_path=path,0) FROM clips WHERE id=?",
                    [id],
                    |r| r.get(0),
                )?;
                ensure!(!vaulted, "This clip is in the Vault. Undo that first.");
                let dir = root.join(value);
                fs::create_dir_all(&dir)?;
                ensure!(
                    dir.canonicalize()?.starts_with(&root),
                    "Category leaves library"
                );
                dir.join(p.file_name().unwrap())
            } else {
                p.with_file_name(format!(
                    "{value}.{}",
                    p.extension().unwrap().to_string_lossy()
                ))
            };
            rename_when_free(p, &dest)?;
            tx.execute(
                "UPDATE clips SET path=? WHERE id=?",
                params![dest.to_str(), id],
            )?;
            tx.execute(
                "UPDATE clips SET vault_path=?1 WHERE id=?2 AND vault_path=?3",
                params![dest.to_str(), id, key],
            )?;
            tx.execute(
                "INSERT INTO history(clip,kind,original,result) VALUES (?,'rename',?,?)",
                params![id, key, dest.to_str()],
            )?;
        }
        "vault" => {
            ensure!(
                !vault_dir.is_empty(),
                "Set a Vault folder in Sorting options and preview it first"
            );
            let dir = PathBuf::from(vault_dir).canonicalize()?;
            ensure!(!p.starts_with(&dir), "Already inside Vault");
            let existing: Option<String> =
                tx.query_row("SELECT vault_path FROM clips WHERE id=?", [id], |r| {
                    r.get(0)
                })?;
            let (dest, identity) = into_vault(p, &dir, existing.as_deref().map(Path::new))?;
            let now = dest.to_str().context("Invalid path")?;
            let recorded = tx
                .execute(
                    "UPDATE clips SET path=?1, vault_path=?1 WHERE id=?2",
                    params![now, id],
                )
                .and_then(|_| {
                    tx.execute(
                        "UPDATE identities SET file_key=? WHERE clip=?",
                        params![identity, id],
                    )
                })
                .and_then(|_| {
                    tx.execute(
                        "INSERT INTO history(clip,kind,original,result) VALUES (?,'vault_move',?,?)",
                        params![id, key, now],
                    )
                });
            if let Err(e) = recorded {
                // Not written down, so the clip goes back where the library expects it.
                move_video(&dest, p)?;
                return Err(e.into());
            }
        }
        "tag" => {
            ensure!(!value.trim().is_empty(), "Enter a tag");
            tx.execute(
                "INSERT OR IGNORE INTO tags VALUES (?,?)",
                params![id, value.trim()],
            )?;
        }
        // Corrects what one clip says it shows.
        "game" => {
            let name = clip_core::games::tidy_name(value);
            ensure!(!name.is_empty(), "Enter the game's name");
            tx.execute(
                "INSERT INTO details(clip,day,game,duration) VALUES (?1,'',?2,0) \
                 ON CONFLICT(clip) DO UPDATE SET game=?2",
                params![id, name],
            )?;
        }
        "marker" => {
            let seconds = value.parse::<f64>()?;
            ensure!(
                seconds.is_finite() && seconds >= 0.0,
                "Use seconds from the start of the clip"
            );
            tx.execute(
                "INSERT INTO markers(clip_id,time_ms,label) VALUES (?,?, 'Moment')",
                params![id, (seconds * 1000.0) as i64],
            )?;
        }
        #[cfg(target_os = "macos")]
        "clipboard" => mac::copy_files(&[p])?,
        #[cfg(target_os = "macos")]
        "reveal" => mac::reveal(p)?,
        #[cfg(target_os = "linux")]
        "clipboard" => linux::copy_files(&[p])?,
        #[cfg(target_os = "linux")]
        "reveal" => linux::reveal(p)?,
        #[cfg(windows)]
        "clipboard" => {
            use clipboard_win::{formats::FileList, Clipboard, Setter};
            let _clipboard = Clipboard::new_attempts(10).map_err(|e| anyhow::anyhow!("{e}"))?;
            FileList
                .write_clipboard(&[dunce::simplified(p).to_string_lossy()])
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        #[cfg(windows)]
        "reveal" => {
            std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", dunce::simplified(p).display()))
                .spawn()?;
        }
        // Removes the file for good. A Vault copy is a separate backup and stays.
        "delete" => {
            if value == "bulk" {
                let vaulted: bool = tx.query_row(
                    "SELECT coalesce(vault_path=path,0) FROM clips WHERE id=?",
                    [id],
                    |r| r.get(0),
                )?;
                ensure!(!vaulted, "Vault clips are deleted one at a time");
            }
            // One click on a group must not wipe backups along with originals.
            if value == "bulk" && !vault_dir.is_empty() {
                let vault = PathBuf::from(vault_dir).canonicalize()?;
                ensure!(
                    !p.starts_with(vault),
                    "Vault clips are deleted one at a time"
                );
            }
            // Never remove a different file that has since taken this name.
            let known: Option<String> = tx
                .query_row("SELECT file_key FROM identities WHERE clip=?", [id], |r| {
                    r.get(0)
                })
                .map(Some)
                .or_else(|e| match e {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    other => Err(other),
                })?;
            if let Some(known) = known {
                // A player may take a moment to let go.
                let mut opened = clip_core::exclusive(p);
                for _ in 0..20 {
                    if opened.is_ok() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(150));
                    opened = clip_core::exclusive(p);
                }
                let file = opened.context("The video is in use. Try again.")?;
                ensure!(
                    clip_core::journal::identity(&file)? == known,
                    "This file changed outside Clipdeck. Index the library again first."
                );
            }
            std::fs::remove_file(p)?;
            for table in [
                "details WHERE clip",
                "identities WHERE clip",
                "history WHERE clip",
                "tags WHERE clip_id",
                "markers WHERE clip_id",
            ] {
                tx.execute(&format!("DELETE FROM {table}=?"), [id])?;
            }
            // The row stays, emptied, so its number is never handed to a newer clip.
            tx.execute(
                "UPDATE clips SET source='deleted:'||id, digest='', path='', favorite=0, \
                 vault_path=NULL WHERE id=?",
                [id],
            )?;
        }
        "recycle" | "retention" => {
            if action == "retention" {
                let protected:bool=tx.query_row("SELECT favorite<>0 OR vault_path IS NOT NULL OR EXISTS(SELECT 1 FROM tags WHERE clip_id=clips.id AND tag='reviewed') FROM clips WHERE id=?",[id],|r|r.get(0))?;
                ensure!(!protected, "Clip is protected");
            }
            // The Trash says where each file went, which is how undo finds it again.
            #[cfg(target_os = "macos")]
            {
                let trashed = mac::trash(p)?;
                tx.execute(
                    "INSERT INTO history(clip,kind,original,result) VALUES (?,'recycle',?,?)",
                    params![id, key, trashed.to_str()],
                )?;
            }
            // Windows' Recycle Bin and the freedesktop Trash both list what they hold, which is
            // how undo finds each file again.
            #[cfg(any(windows, target_os = "linux"))]
            {
                let simple = dunce::simplified(p);
                ensure!(
                    !simple.to_string_lossy().starts_with("\\\\"),
                    "Recycle is supported on local volumes only"
                );
                let before = trash::os_limited::list()?
                    .into_iter()
                    .map(|t| t.id)
                    .collect::<std::collections::HashSet<_>>();
                trash::delete(simple)?;
                let items = trash::os_limited::list()?
                    .into_iter()
                    .filter(|t| !before.contains(&t.id) && t.original_path() == simple)
                    .collect::<Vec<_>>();
                ensure!(
                    items.len() == 1,
                    "Check the Recycle Bin to restore this clip"
                );
                tx.execute(
                    "INSERT INTO history(clip,kind,original,result) VALUES (?,'recycle',?,?)",
                    params![id, key, items[0].id.to_string_lossy()],
                )?;
            }
        }
        _ => anyhow::bail!("Unknown action"),
    }
    tx.commit()?;
    Ok(format!("Completed {action}."))
}
#[tauri::command]
pub async fn manage(
    state: State<'_, Session>,
    id: i64,
    action: String,
    value: String,
) -> Result<String, String> {
    if action == "retention" {
        return Err("Preview retention first".into());
    }
    let path = library::selected(&state, id).map_err(|e| e.to_string())?;
    let data = state.data.clone();
    let vault_dir = state
        .preview
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.options.vault.clone())
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        // These need the file to themselves.
        let _alone = matches!(
            action.as_str(),
            "delete" | "rename" | "category" | "recycle"
        )
        .then(analyze::changing);
        apply(&data, &path, id, &action, &value, &vault_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn undo(state: State<'_, Session>) -> Result<String, String> {
    let data = state.data.clone();
    let root = library::root(&state).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || undo_in(&data, &root))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
fn undo_in(data: &Path, root: &Path) -> Result<String> {
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (op,id,kind,original,result):(i64,i64,String,String,String)=tx.query_row(
        "SELECT id,clip,kind,original,result FROM history WHERE undone=0 AND instr(original,?)=1 ORDER BY id DESC LIMIT 1",
        [folder_prefix(root)],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).context("No operation to undo")?;
    let dest = PathBuf::from(&original);
    ensure!(
        dest.parent()
            .context("Missing parent")?
            .canonicalize()?
            .starts_with(root)
            && (matches!(kind.as_str(), "vault" | "vault_move" | "capture") || !dest.exists()),
        "Original path is occupied or unavailable"
    );
    match kind.as_str() {
        "rename" | "category" => {
            let raw: String =
                tx.query_row("SELECT path FROM clips WHERE id=?", [id], |r| r.get(0))?;
            let p = PathBuf::from(raw).canonicalize()?;
            ensure!(
                p.starts_with(root) && p == Path::new(&result),
                "Clip moved since rename"
            );
            rename_without_replace(&p, &dest)?;
            tx.execute("UPDATE clips SET path=? WHERE id=?", params![original, id])?;
            tx.execute(
                "UPDATE clips SET vault_path=?1 WHERE id=?2 AND vault_path=?3",
                params![original, id, result],
            )?;
        }
        "vault_move" => {
            let raw: String = tx.query_row(
                "SELECT path FROM clips WHERE id=? AND vault_path=path",
                [id],
                |r| r.get(0),
            )?;
            let mut target = dest.clone();
            let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
            let ext = dest.extension().unwrap_or_default().to_string_lossy();
            for n in 1..1000 {
                if !target.exists() {
                    break;
                }
                target = dest.with_file_name(format!("{stem} (restored {n}).{ext}"));
            }
            let back = target.to_str().context("Invalid path")?;
            let identity = move_video(Path::new(&raw), &target)?;
            tx.execute(
                "UPDATE clips SET path=?, vault_path=NULL WHERE id=?",
                params![back, id],
            )?;
            tx.execute(
                "UPDATE identities SET file_key=? WHERE clip=?",
                params![identity, id],
            )?;
        }
        "capture" => {
            let (digest,source,file_id):(String,String,String)=tx.query_row(
                "SELECT digest,source,file_key FROM clips JOIN identities ON clip=clips.id WHERE clips.id=? AND path=?",
                params![id,original],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            ensure!(source == result, "Capture history changed");
            let target = Path::new(&source);
            let parent = target.parent().context("Missing capture folder")?;
            ensure!(
                !target.exists() && parent.canonicalize()? == parent,
                "Capture path occupied or unavailable"
            );
            let mut input = clip_core::exclusive(&dest)?;
            ensure!(
                clip_core::journal::identity(&input)? == file_id
                    && clip_core::fingerprint(&mut input, false)? == digest,
                "Library clip changed since capture"
            );
            let mut stage = tempfile::Builder::new()
                .prefix(".clip-manager-")
                .suffix(".partial")
                .tempfile_in(parent)?;
            std::io::copy(&mut input, &mut stage)?;
            stage.as_file().sync_all()?;
            ensure!(
                clip_core::fingerprint(stage.as_file_mut(), false)? == digest,
                "Restored copy verification failed"
            );
            drop(input);
            stage.persist_noclobber(target)?;
            clip_core::journal::finish_move(&dest, target, false)?;
            tx.execute(
                "INSERT OR IGNORE INTO restored_sources VALUES(?,?)",
                params![source, digest],
            )?;
            tx.execute("DELETE FROM identities WHERE clip=?", [id])?;
            tx.execute("UPDATE clips SET path=source WHERE id=?", [id])?;
        }
        "vault" => {
            let (copy, identity, digest): (PathBuf, String, String) =
                serde_json::from_str(&result)?;
            let (recorded, now): (Option<String>, String) =
                tx.query_row("SELECT vault_path, path FROM clips WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            if recorded.is_none() || Path::new(&now) == copy {
                tx.execute("UPDATE history SET undone=1 WHERE id=?", [op])?;
                tx.commit()?;
                return Ok("That Vault copy is already part of the clip.".into());
            }
            ensure!(
                recorded.is_some_and(|r| Path::new(&r) == copy),
                "Vault location changed"
            );
            let mut file = clip_core::exclusive(&copy)?;
            ensure!(
                clip_core::journal::identity(&file)? == identity
                    && clip_core::fingerprint(&mut file, false)? == digest,
                "Vault copy changed. Review it before removing it."
            );
            drop(file);
            #[cfg(target_os = "macos")]
            mac::trash(&copy)?;
            #[cfg(any(windows, target_os = "linux"))]
            trash::delete(dunce::simplified(&copy))?;
            tx.execute("UPDATE clips SET vault_path=NULL WHERE id=?", [id])?;
        }
        #[cfg(target_os = "macos")]
        "recycle" => mac::restore(Path::new(&result), &dest)?,
        #[cfg(any(windows, target_os = "linux"))]
        "recycle" => {
            let item = trash::os_limited::list()?
                .into_iter()
                .find(|t| {
                    t.id == std::ffi::OsStr::new(&result)
                        && t.original_path() == dunce::simplified(&dest)
                })
                .context("Item no longer in Recycle Bin")?;
            trash::os_limited::restore_all([item])?;
        }
        _ => anyhow::bail!("Unsupported operation"),
    }
    tx.execute("UPDATE history SET undone=1 WHERE id=?", [op])?;
    tx.commit()?;
    Ok(format!("Undid {kind}."))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn a_rename_waits_for_whatever_is_reading_the_video() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir()?;
        let (from, to) = (temp.path().join("a.mp4"), temp.path().join("b.mp4"));
        fs::write(&from, "clip")?;
        // Shared for reading only, as the video tools open files.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&from)?;
        assert!(rename_without_replace(&from, &to).is_err());
        let reader = thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        rename_when_free(&from, &to)?;
        reader.join().expect("reader");
        assert!(to.is_file() && !from.exists());
        Ok(())
    }

    #[test]
    fn vault_move_keeps_an_earlier_copy_and_never_replaces() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("vault");
        fs::create_dir(&dir)?;
        let p = temp.path().join("a.mp4");
        // A different video already has the name, so the clip gets the next one.
        fs::write(dir.join("a.mp4"), b"other")?;
        fs::write(&p, b"mine")?;
        assert_eq!(into_vault(&p, &dir, None)?.0, dir.join("a (2).mp4"));
        assert_eq!(fs::read(dir.join("a.mp4"))?, b"other");
        // An old copy that no longer matches keeps both files.
        fs::write(&p, b"mine")?;
        assert!(into_vault(&p, &dir, Some(&dir.join("a.mp4"))).is_err() && p.exists());
        // One that does match lets the original go.
        assert_eq!(
            into_vault(&p, &dir, Some(&dir.join("a (2).mp4")))?.0,
            dir.join("a (2).mp4")
        );
        assert!(!p.exists());
        // The way used between drives.
        fs::write(&p, b"far")?;
        copy_then_remove(&p, &dir.join("far.mp4"))?;
        assert!(!p.exists() && fs::read(dir.join("far.mp4"))? == b"far");
        Ok(())
    }

    #[test]
    fn vault_undo_survives_a_rename_and_a_reused_name() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let (library, dir) = (root.join("library"), root.join("outside"));
        fs::create_dir(&library)?;
        fs::create_dir(&dir)?;
        let p = library.join("005.mp4");
        fs::write(&p, b"mine")?;
        let db = clip_core::open_db(&root.join("library.sqlite"))?;
        db.execute(
            "INSERT INTO clips(source,path,digest) VALUES (?1,?1,'x')",
            [p.to_str()],
        )?;
        let id = db.last_insert_rowid();
        apply(&root, &p, id, "vault", "", dir.to_str().unwrap())?;
        assert!(apply(&root, &dir.join("005.mp4"), id, "delete", "bulk", "").is_err());
        apply(&root, &dir.join("005.mp4"), id, "rename", "better", "")?;
        // The sorter has used the freed name since.
        fs::write(&p, b"newer")?;
        undo_in(&root, &library)?;
        assert_eq!(fs::read(&p)?, b"newer");
        assert_eq!(fs::read(library.join("005 (restored 1).mp4"))?, b"mine");
        assert!(!dir.join("better.mp4").exists());
        Ok(())
    }

    #[test]
    fn restore_capture_without_reimporting() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        let library = root.join("Library");
        fs::create_dir(&library)?;
        fs::create_dir(root.join("Capture"))?;
        let source = root.join("Capture/source.mp4");
        fs::write(&source, b"synthetic")?;
        let mut db = clip_core::open_db(&root.join("library.sqlite"))?;
        let out = clip_core::copy_named(&mut db, &source, &library, false, "{n:3}")?;
        clip_core::journal::finish_move(&source, &out, false)?;
        db.execute("INSERT INTO history(clip,kind,original,result) SELECT id,'capture',path,source FROM clips",[])?;
        undo_in(&root, &library)?;
        assert_eq!(fs::read(source)?, b"synthetic");
        assert!(!out.exists());
        assert_eq!(
            db.query_row("SELECT count(*) FROM restored_sources", [], |r| r
                .get::<_, i64>(0))?,
            1
        );
        Ok(())
    }
    #[test]
    fn delete_removes_the_file_and_its_record_but_not_the_vault_copy() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let p = root.join("gone.mp4");
        fs::write(&p, b"fixture")?;
        let db = clip_core::open_db(&root.join("library.sqlite"))?;
        db.execute(
            "INSERT INTO clips(source,path,digest) VALUES (?1,?1,'x')",
            [p.to_str()],
        )?;
        let id = db.last_insert_rowid();
        let vault_dir = root.join("vault");
        fs::create_dir(&vault_dir)?;
        apply(&root, &p, id, "vault", "", vault_dir.to_str().unwrap())?;
        apply(&root, &p, id, "tag", "funny", "")?;
        apply(
            &root,
            &vault_dir.join("gone.mp4").canonicalize()?,
            id,
            "delete",
            "",
            "",
        )?;
        // The clip is now the Vault file, so deleting it removes that one.
        assert!(!p.exists() && !vault_dir.join("gone.mp4").exists());
        for table in ["clips WHERE path<>''", "tags", "history"] {
            let sql = format!("SELECT count(*) FROM {table}");
            let left: i64 = db.query_row(&sql, [], |r| r.get(0))?;
            assert_eq!(left, 0, "{table}");
        }
        // The next clip gets a new number, so an old selection cannot reach it.
        db.execute(
            "INSERT INTO clips(source,path,digest) VALUES ('n','n','y')",
            [],
        )?;
        assert!(db.last_insert_rowid() > id);
        // A different file under a remembered name is left alone.
        let other = root.join("other.mp4");
        fs::write(&other, b"someone else")?;
        db.execute(
            "INSERT INTO clips(source,path,digest) VALUES (?1,?1,'z')",
            [other.to_str()],
        )?;
        let other_id = db.last_insert_rowid();
        db.execute("INSERT INTO identities VALUES (?,'0:0:0')", [other_id])?;
        assert!(apply(&root, &other, other_id, "delete", "", "").is_err() && other.exists());
        // A bulk delete leaves Vault clips alone.
        let kept = vault_dir.join("kept.mp4");
        fs::write(&kept, b"vaulted")?;
        let kept = kept.canonicalize()?;
        let dir = vault_dir.to_str().unwrap();
        assert!(apply(&root, &kept, other_id, "delete", "bulk", dir).is_err() && kept.exists());
        Ok(())
    }
    #[test]
    fn undo_rename_and_recycle_exact_fixture() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let p = root.join("fixture.mp4");
        fs::write(&p, b"fixture")?;
        let db = clip_core::open_db(&root.join("library.sqlite"))?;
        db.execute(
            "INSERT INTO clips(source,path,digest) VALUES (?1,?1,'fixture')",
            [p.to_str()],
        )?;
        let id = db.last_insert_rowid();
        let vault_dir = root.join("vault");
        fs::create_dir(&vault_dir)?;
        apply(&root, &p, id, "vault", "", vault_dir.to_str().unwrap())?;
        assert_eq!(fs::read(vault_dir.join("fixture.mp4"))?, b"fixture");
        assert!(!p.exists(), "Vault must move, not copy");
        undo_in(&root, &root)?;
        assert!(!vault_dir.join("fixture.mp4").exists());
        assert!(p.exists());
        apply(&root, &p, id, "rename", "renamed", "")?;
        undo_in(&root, &root)?;
        ensure!(p.exists(), "Rename undo failed");
        apply(&root, &p, id, "recycle", "", "")?;
        ensure!(!p.exists(), "Still in library");
        undo_in(&root, &root)?;
        assert_eq!(fs::read(p)?, b"fixture");
        Ok(())
    }
}
#[tauri::command]
pub fn drag_clip(window: tauri::Window, state: State<Session>, id: i64) -> Result<(), String> {
    let p = library::selected(&state, id).map_err(|e| e.to_string())?;
    let files = vec![dunce::simplified(&p).to_owned()];
    // On Linux the drag is started from the window's GTK widget.
    #[cfg(target_os = "linux")]
    let window = window.gtk_window().map_err(|e| e.to_string())?;
    drag::start_drag(
        &window,
        drag::DragItem::Files(files),
        drag::Image::Raw(include_bytes!("../icons/drag.png").to_vec()),
        |_, _| {},
        Default::default(),
    )
    .map_err(|e| e.to_string())
}
