use super::*;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub id: i64,
    pub path: String,
    pub favorite: bool,
    pub day: String,
    pub game: String,
    pub seconds: i64,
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
    let (raw, vaulted): (String, bool) = db.query_row(
        "SELECT path, coalesce(vault_path=path,0) FROM clips WHERE id=?",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let p = PathBuf::from(raw).canonicalize()?;
    ensure!(
        (vaulted || p.starts_with(root(state)?)) && clip_core::video(&p),
        "Clip is outside this library"
    );
    Ok(p)
}
/// The category names set up for sorting, for the library tabs.
#[tauri::command]
pub fn categories(state: State<Session>) -> Vec<String> {
    state
        .preview
        .lock()
        .unwrap()
        .as_ref()
        .map_or_else(Vec::new, |p| {
            p.options
                .rules
                .iter()
                .filter(|r| r.enabled)
                .map(|r| r.name.clone())
                .collect()
        })
}
/// For a "cat:Name" view, the lowercase folder that category sorts into.
fn folder_of(state: &Session, view: &str) -> String {
    let Some(name) = view.strip_prefix("cat:") else {
        return String::new();
    };
    let preview = state.preview.lock().unwrap();
    let Some(profile) = preview.as_ref() else {
        return String::new();
    };
    let chosen = profile
        .options
        .rules
        .iter()
        .find(|r| r.name == name && !r.destination.is_empty())
        .map(|r| PathBuf::from(&r.destination))
        .unwrap_or_else(|| profile.library.join(name));
    let folder = chosen.canonicalize().unwrap_or(chosen);
    folder_prefix(&folder).to_lowercase()
}
#[tauri::command]
pub fn browse(state: State<Session>, query: String, view: String) -> Result<Vec<Entry>, String> {
    if state.preview.lock().unwrap().is_none() {
        return Ok(Vec::new());
    }
    (|| -> Result<_>{
        let db=clip_core::open_db(&state.data.join("library.sqlite"))?;
        let mut q=db.prepare(&native("SELECT id,path,favorite,coalesce(details.day,''),coalesce(details.game,''),coalesce(details.duration,0)
            FROM clips LEFT JOIN details ON details.clip=clips.id WHERE (instr(path,?1)=1 OR vault_path=path) AND NOT EXISTS (SELECT 1 FROM history WHERE clip=clips.id AND kind='recycle' AND undone=0) AND (instr(lower(path),lower(?2))>0 OR instr(lower(coalesce(details.game,'')),lower(?2))>0 OR EXISTS(SELECT 1 FROM tags WHERE clip_id=clips.id AND instr(lower(tag),lower(?2))>0)) AND CASE ?3 WHEN 'Favorites' THEN favorite=1 WHEN 'Vault' THEN vault_path IS NOT NULL OR instr(lower(path),'\\vault\\')>0 WHEN 'New' THEN source<>path AND NOT EXISTS(SELECT 1 FROM tags WHERE clip_id=clips.id AND tag IN('reviewed','seen')) WHEN 'Clips' THEN instr(lower(path),'clips\\')>0 WHEN 'Recordings' THEN instr(lower(path),'recordings\\')>0 WHEN 'Duplicates' THEN digest IN(SELECT digest FROM clips GROUP BY digest HAVING count(*)>1) ELSE (?4='' OR instr(lower(path),?4)=1) END ORDER BY CASE WHEN ?3='By game' THEN details.game END, details.day DESC, id DESC"))?;
        let prefix=folder_prefix(&root(&state)?);
        let rows=q.query_map(params![prefix,query,view,folder_of(&state,&view)],|r|Ok(Entry{id:r.get(0)?,path:r.get(1)?,favorite:r.get(2)?,day:r.get(3)?,game:r.get(4)?,seconds:r.get(5)?}))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows)
    })().map_err(|e|e.to_string())
}
/// `prepare` is set by the player itself. Pointing at a tile never starts a conversion.
#[tauri::command]
pub async fn playback(
    state: State<'_, Session>,
    app: AppHandle,
    id: i64,
    prepare: Option<bool>,
) -> Result<String, String> {
    let mut p = selected(&state, id).map_err(|e| e.to_string())?;
    if playable::needed(&p) {
        let media = app
            .path()
            .resource_dir()
            .map_err(|e| e.to_string())?
            .join("media");
        let cache = app
            .path()
            .app_cache_dir()
            .map_err(|e| e.to_string())?
            .join("playable");
        let clip = p.clone();
        let make = prepare == Some(true);
        // When a copy cannot be made the player gets the clip itself, as before.
        if let Ok(Ok(Some(copy))) = tauri::async_runtime::spawn_blocking(move || {
            playable::copy_of(&media, &cache, &clip, make)
        })
        .await
        {
            p = copy;
        }
    }
    let p = display_path(&p);
    app.asset_protocol_scope()
        .allow_file(&p)
        .map_err(|e| e.to_string())?;
    Ok(p)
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
pub async fn index_library(app: AppHandle, state: State<'_, Session>) -> Result<String, String> {
    let library = root(&state).map_err(|e| e.to_string())?;
    let probe = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media")
        .join(clip_media::program("ffprobe"));
    let data = state.data.clone();
    // Videos still waiting in a capture folder belong to the sorter, not the index.
    let waiting = state
        .preview
        .lock()
        .unwrap()
        .as_ref()
        .map(|p| p.sources.clone())
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || -> Result<String> {
        let db = clip_core::open_db(&data.join("library.sqlite"))?;
        let mut dirs = vec![library];
        let mut added = 0;
        while let Some(dir) = dirs.pop() {
            for e in fs::read_dir(dir)? {
                let e = e?;
                let ty = e.file_type()?;
                #[cfg(windows)]
                {
                use std::os::windows::fs::MetadataExt;
                if e.metadata()?.file_attributes() & 0x400 != 0 {
                    continue;
                }
                }
                #[cfg(unix)]
                if ty.is_symlink() || clip_core::posix::apple_double(&e.path()) {
                    continue;
                }
                if ty.is_dir() && e.file_name().to_string_lossy().starts_with(crate::trim::WORK){continue}
                if ty.is_dir() {
                    dirs.push(e.path());
                    continue;
                }
                if !ty.is_file() || !clip_core::video(&e.path()) {
                    continue;
                }
                let p = e.path();
                if p.parent().is_some_and(|d| waiting.iter().any(|s| s == d)) {
                    continue;
                }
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
                let identity=clip_core::journal::identity(&f)?;
                let mut matches=db.prepare("SELECT c.id,c.path FROM clips c JOIN identities i ON i.clip=c.id WHERE c.digest=? AND i.file_key=?")?;
                let missing=matches.query_map(params![hash,identity],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?.into_iter().filter(|(_,p)|!Path::new(p).exists()).collect::<Vec<_>>();
                if let [(id,_)]=missing.as_slice(){db.execute("UPDATE clips SET path=? WHERE id=?",params![path,id])?;continue}
                let inserted = db.execute(
                    "INSERT OR IGNORE INTO clips(source,path,digest) VALUES (?1,?1,?2)",
                    params![path, hash],
                )?;
                if inserted>0{let clip=db.last_insert_rowid();db.execute("INSERT INTO identities(clip,file_key) VALUES (?,?)",params![clip,identity])?;let day:chrono::DateTime<chrono::Local>=f.metadata()?.modified()?.into();db.execute("INSERT OR IGNORE INTO details VALUES (?,?,'',0)",params![clip,day.format("%Y-%m-%d").to_string()])?;db.execute("INSERT OR IGNORE INTO tags VALUES (?,'seen')",[clip])?;added+=1;}
            }
        }
        measure(&db, &probe)?;
        Ok(format!("Indexed {added} existing videos."))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Fills in the length of any video that does not have one yet.
fn measure(db: &rusqlite::Connection, probe: &Path) -> Result<()> {
    let missing = {
        let mut q = db.prepare(
            "SELECT c.id,c.path FROM clips c JOIN details d ON d.clip=c.id \
             WHERE c.path<>'' AND coalesce(d.duration,0)=0",
        )?;
        let rows = q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    for (id, path) in missing {
        let seconds = clip_media::metadata(probe, Path::new(&path))["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or_default();
        if seconds > 0.0 {
            db.execute(
                "UPDATE details SET duration=? WHERE clip=?",
                params![seconds.max(1.0) as i64, id],
            )?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn overview(state: State<'_, Session>) -> Result<String, String> {
    let root = root(&state).map_err(|e| e.to_string())?;
    let dbpath = state.data.join("library.sqlite");
    tauri::async_runtime::spawn_blocking(move||->Result<String>{let db=clip_core::open_db(&dbpath)?;
let mut rows=db.prepare("SELECT path FROM clips WHERE instr(path,?)=1")?;let mut bytes=0;let mut count=0;let mut missing=0;
for p in rows.query_map([folder_prefix(&root)],|r|r.get::<_,String>(0))?{match fs::metadata(p?){Ok(m)=>{count+=1;bytes+=m.len()},Err(_)=>missing+=1}}
let mut history=db.prepare("SELECT kind,original,undone FROM history WHERE instr(original,?)=1 ORDER BY id DESC LIMIT 12")?;
let events=history.query_map([folder_prefix(&root)],|r|Ok(format!("{} {}{}",r.get::<_,String>(0)?,r.get::<_,String>(1)?,if r.get::<_,bool>(2)?{" (undone)"}else{""})))?.collect::<Result<Vec<_>,_>>()?;
Ok(format!("{count} videos · {:.2} GiB · {missing} unavailable\n{}",bytes as f64/1073741824.0,events.join("\n"))) }).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())
}

#[tauri::command]
pub async fn frame_interval(
    state: State<'_, Session>,
    app: AppHandle,
    id: i64,
) -> Result<f64, String> {
    let path = selected(&state, id).map_err(|e| e.to_string())?;
    let probe = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("media")
        .join(clip_media::program("ffprobe"));
    tauri::async_runtime::spawn_blocking(move || {
        // So renaming or deleting this video waits until it has been read.
        let _open = analyze::reading();
        clip_media::frame_duration(&clip_media::metadata(&probe, &path))
            .ok_or_else(|| "Frame rate unavailable".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
