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
fn vault(source: &Path, dir: &Path) -> Result<PathBuf> {
    let mut input = clip_core::exclusive(source)?;
    let digest = clip_core::fingerprint(&mut input, false)?;
    let mut stage = tempfile::Builder::new()
        .prefix(".clip-manager-")
        .suffix(".partial")
        .tempfile_in(dir)?;
    std::io::copy(&mut input, &mut stage)?;
    stage.flush()?;
    stage.as_file().sync_all()?;
    ensure!(
        clip_core::fingerprint(stage.as_file_mut(), false)? == digest,
        "Vault copy failed verification"
    );
    let original = source
        .file_stem()
        .context("Missing filename")?
        .to_string_lossy();
    let ext = source.extension().unwrap().to_string_lossy();
    for n in 1.. {
        let name = if n == 1 {
            format!("{original}.{ext}")
        } else {
            format!("{original} ({n}).{ext}")
        };
        let dest = dir.join(name);
        match stage.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => stage = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    unreachable!()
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
            ensure!(p.parent() != Some(dir.as_path()), "Already inside Vault");
            let existing: Option<String> =
                tx.query_row("SELECT vault_path FROM clips WHERE id=?", [id], |r| {
                    r.get(0)
                })?;
            ensure!(
                !existing.as_ref().is_some_and(|v| Path::new(v).exists()),
                "This clip already has a Vault copy"
            );
            let dest = vault(p, &dir)?;
            tx.execute(
                "UPDATE clips SET vault_path=? WHERE id=?",
                params![dest.to_str(), id],
            )?;
            let mut copy = clip_core::exclusive(&dest)?;
            let identity = clip_core::journal::identity(&copy)?;
            let digest = clip_core::fingerprint(&mut copy, false)?;
            tx.execute(
                "INSERT INTO history(clip,kind,original,result) VALUES (?,'vault',?,?)",
                params![id, key, serde_json::to_string(&(dest, identity, digest))?],
            )?;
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
            // One click on a group must not wipe backups along with originals.
            if value == "bulk" && !vault_dir.is_empty() {
                let vault = PathBuf::from(vault_dir).canonicalize()?;
                ensure!(
                    !p.starts_with(vault),
                    "Vault copies are deleted one at a time"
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
            && (matches!(kind.as_str(), "vault" | "capture") || !dest.exists()),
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
            let recorded: String =
                tx.query_row("SELECT vault_path FROM clips WHERE id=?", [id], |r| {
                    r.get(0)
                })?;
            ensure!(Path::new(&recorded) == copy, "Vault location changed");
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
        apply(&root, &p, id, "delete", "", "")?;
        assert!(!p.exists() && vault_dir.join("gone.mp4").exists());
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
        // A bulk delete leaves Vault copies alone.
        let kept = vault_dir.join("gone.mp4").canonicalize()?;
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
