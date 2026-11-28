use super::*;
use rusqlite::params;
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Storage::FileSystem::MoveFileW;
fn rename_without_replace(a: &Path, b: &Path) -> Result<()> {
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
            rename_without_replace(p, &dest)?;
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
        }
        "tag" => {
            ensure!(!value.trim().is_empty(), "Enter a tag");
            tx.execute(
                "INSERT OR IGNORE INTO tags VALUES (?,?)",
                params![id, value.trim()],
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
        "clipboard" => {
            use clipboard_win::{formats::FileList, Clipboard, Setter};
            let _clipboard = Clipboard::new_attempts(10).map_err(|e| anyhow::anyhow!("{e}"))?;
            FileList
                .write_clipboard(&[dunce::simplified(p).to_string_lossy()])
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        "reveal" => {
            std::process::Command::new("explorer.exe")
                .arg(format!("/select,{}", dunce::simplified(p).display()))
                .spawn()?;
        }
        "recycle" | "retention" => {
            if action == "retention" {
                let protected:bool=tx.query_row("SELECT favorite<>0 OR vault_path IS NOT NULL OR EXISTS(SELECT 1 FROM tags WHERE clip_id=clips.id AND tag='reviewed') FROM clips WHERE id=?",[id],|r|r.get(0))?;
                ensure!(!protected, "Clip is protected");
            }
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
        apply(&data, &path, id, &action, &value, &vault_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn undo(state: State<Session>) -> Result<String, String> {
    undo_in(
        &state.data,
        &library::root(&state).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
fn undo_in(data: &Path, root: &Path) -> Result<String> {
    let mut db = clip_core::open_db(&data.join("library.sqlite"))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (op,id,kind,original,result):(i64,i64,String,String,String)=tx.query_row(
        "SELECT id,clip,kind,original,result FROM history WHERE undone=0 AND instr(original,?)=1 ORDER BY id DESC LIMIT 1",
        [format!("{}\\",root.display())],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).context("No operation to undo")?;
    let dest = PathBuf::from(&original);
    ensure!(
        dest.parent()
            .context("Missing parent")?
            .canonicalize()?
            .starts_with(root)
            && !dest.exists(),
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
    drag::start_drag(
        &window,
        drag::DragItem::Files(files),
        drag::Image::Raw(include_bytes!("../icons/drag.png").to_vec()),
        |_, _| {},
        Default::default(),
    )
    .map_err(|e| e.to_string())
}
