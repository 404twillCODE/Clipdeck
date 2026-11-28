use super::*;
use futures_util::StreamExt;
use obws::events::Event as ObsEvent;
#[tauri::command]
pub async fn connect_obs(
    app: tauri::AppHandle,
    host: String,
    password: String,
) -> Result<String, String> {
    let client = obws::Client::connect(&host, 4455, Some(&password))
        .await
        .map_err(|e| e.to_string())?;
    let mut events = client.events().map_err(|e| e.to_string())?;
    let keeper = app.clone();
    let state = keeper.state::<Session>();
    let mut old = state.obs.lock().unwrap();
    if let Some(task) = old.take() {
        task.abort()
    }
    *old = Some(tauri::async_runtime::spawn(async move {
        let _client = client;
        let mut game = String::new();
        while let Some(event) = events.next().await {
            let path = match event {
                ObsEvent::ReplayBufferSaved { path } => path,
                ObsEvent::RecordStateChanged {
                    active: false,
                    path: Some(path),
                    ..
                } => path.into(),
                ObsEvent::CustomEvent(v) => {
                    if let Some(name) = v.get("clipManagerGame").and_then(|v| v.as_str()) {
                        game = name.chars().take(128).collect();
                    }
                    continue;
                }
                _ => continue,
            };
            let s = app.state::<Session>();
            if let Some(tx) = s.worker.lock().unwrap().as_ref() {
                let _ = tx.send(Event::Change);
            }
            if let Ok(db) = clip_core::open_db(&s.data.join("library.sqlite")) {
                let _ = db.execute(
                    "INSERT INTO captures(path,game) VALUES (?,?)",
                    rusqlite::params![
                        path.to_string_lossy(),
                        if game.is_empty() {
                            clip_core::events::foreground_game().unwrap_or_default()
                        } else {
                            game.clone()
                        }
                    ],
                );
            }
        }
    }));
    Ok("Connected to OBS.".into())
}
