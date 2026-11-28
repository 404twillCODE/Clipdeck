use super::*;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub id: i64,
    pub path: String,
    pub favorite: bool,
}
fn display_path(p: &Path) -> String {
    dunce::simplified(p).display().to_string()
}
pub(crate) fn root(state: &Session) -> Result<PathBuf> {
    state
        .preview
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.library.clone())
        .context("Preview your folders first")
}
pub(crate) fn selected(state: &Session, id: i64) -> Result<PathBuf> {
    let db = clip_core::open_db(&state.data.join("library.sqlite"))?;
    let raw: String = db.query_row("SELECT path FROM clips WHERE id=?", [id], |row| row.get(0))?;
    let p = PathBuf::from(raw).canonicalize()?;
    ensure!(
        p.starts_with(root(state)?) && clip_core::video(&p),
        "Clip is outside this library"
    );
    Ok(p)
}
#[tauri::command]
pub fn browse(state: State<Session>, query: String, page: u32) -> Result<Vec<Entry>, String> {
    (||->Result<_>{
let db=clip_core::open_db(&state.data.join("library.sqlite"))?;let mut q=db.prepare("SELECT id,path,favorite FROM clips WHERE instr(lower(path),lower(?))>0 AND instr(path,?)=1 ORDER BY id DESC LIMIT 60 OFFSET ?")?;
let prefix=format!("{}\\",root(&state)?.display());let rows=q.query_map(params![query,prefix,i64::from(page)*60],|r|Ok(Entry{id:r.get(0)?,path:r.get(1)?,favorite:r.get(2)?}))?.collect::<Result<Vec<_>,_>>()?;Ok(rows)})().map_err(|e|e.to_string())
}
#[tauri::command]
pub fn playback(state: State<Session>, app: AppHandle, id: i64) -> Result<String, String> {
    (|| -> Result<_> {
        let p = selected(&state, id)?;
        let p = display_path(&p);
        app.asset_protocol_scope().allow_file(&p)?;
        Ok(p)
    })()
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn favorite(state: State<Session>, id: i64) -> Result<(), String> {
    (|| -> Result<_> {
        selected(&state, id)?;
        clip_core::open_db(&state.data.join("library.sqlite"))?
            .execute("UPDATE clips SET favorite=1-favorite WHERE id=?", [id])?;
        Ok(())
    })()
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn index_library(state: State<'_, Session>) -> Result<String, String> {
    let library = root(&state).map_err(|e| e.to_string())?;
    let data = state.data.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        let db = clip_core::open_db(&data.join("library.sqlite"))?;
        let mut dirs = vec![library];
        let mut added = 0;
        while let Some(dir) = dirs.pop() {
            for e in fs::read_dir(dir)? {
                let e = e?;
                let ty = e.file_type()?;
                use std::os::windows::fs::MetadataExt;
                if e.metadata()?.file_attributes() & 0x400 != 0 {
                    continue;
                }
                if ty.is_dir() {
                    dirs.push(e.path());
                    continue;
                }
                if !ty.is_file() || !clip_core::video(&e.path()) {
                    continue;
                }
                let p = e.path();
                let path = p.to_str().context("Unsupported path")?;
                if db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM clips WHERE path=?)",
                    [path],
                    |r| r.get::<_, bool>(0),
                )? {
                    continue;
                }
                let Ok(mut f) = clip_core::exclusive(&p) else {
                    continue;
                };
                let hash = clip_core::fingerprint(&mut f, false)?;
                added += db.execute(
                    "INSERT OR IGNORE INTO clips(source,path,digest) VALUES (?1,?1,?2)",
                    params![path, hash],
                )?;
            }
        }
        Ok(format!("Indexed {added} existing videos."))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}
