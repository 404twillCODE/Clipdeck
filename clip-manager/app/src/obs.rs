use super::*;
use futures_util::StreamExt;
use obws::events::Event as ObsEvent;
#[tauri::command]
pub async fn connect_obs(
    app: tauri::AppHandle,
    host: String,
    password: String,
) -> Result<String, String> {
    let client = clip_obs::connect(&host, 4455, &password)
        .await
        .map_err(|e| e.to_string())?;
    let client = std::sync::Arc::new(client);
    *app.state::<Session>().client.lock().unwrap() = Some(client.clone());
    desktop::notify_state(&app);
    let initial_events = client.events().map_err(|e| e.to_string())?;
    let keeper = app.clone();
    let state = keeper.state::<Session>();
    let mut old = state.obs.lock().unwrap();
    if let Some(task) = old.take() {
        task.abort()
    }
    *old = Some(tauri::async_runtime::spawn(async move {
        let mut events = initial_events;
        let mut game = String::new();
        loop {
            while let Some(event) = events.next().await {
                let path = match event {
                    ObsEvent::ReplayBufferSaved { path } => path,
                    ObsEvent::RecordStateChanged {
                        active: false,
                        path: Some(path),
                        ..
                    } => path.into(),
                    ObsEvent::CustomEvent(v) => {
                        if let Some(name) = v
                            .get("eventData")
                            .unwrap_or(&v)
                            .get("clipManagerGame")
                            .and_then(|v| v.as_str())
                        {
                            game = name.chars().take(128).collect();
                        }
                        continue;
                    }
                    _ => continue,
                };
                let s = app.state::<Session>();
                if let Ok(db) = clip_core::open_db(&s.data.join("library.sqlite")) {
                    let _ = db.execute(
                        "INSERT INTO captures(path,game) VALUES (?,?)",
                        rusqlite::params![
                            // OBS writes Windows paths with forward slashes.
                            if cfg!(windows) {
                                path.to_string_lossy().replace('/', "\\")
                            } else {
                                path.to_string_lossy().into_owned()
                            },
                            if game.is_empty() {
                                {
                                    let companion = s.peer.game.lock().unwrap().clone();
                                    if companion.is_empty() {
                                        clip_core::games::current()
                                    } else {
                                        companion
                                    }
                                }
                            } else {
                                game.clone()
                            }
                        ],
                    );
                };
                // Told after it is written down, so the sorter knows the file is finished.
                if let Some(tx) = s.worker.lock().unwrap().as_ref() {
                    let _ = tx.send(Event::Change);
                };
            }
            app.state::<Session>().client.lock().unwrap().take();
            desktop::record(
                &app.state::<Session>().data,
                "OBS disconnected. Reconnecting.",
            );
            desktop::notify_state(&app);
            game.clear();
            loop {
                let next =
                    clip_obs::reconnect(&host, 4455, &password, Duration::from_secs(5)).await;
                {
                    if let Ok(stream) = next.events() {
                        events = stream;
                        *app.state::<Session>().client.lock().unwrap() =
                            Some(std::sync::Arc::new(next));
                        desktop::record(&app.state::<Session>().data, "Reconnected to OBS");
                        desktop::notify_state(&app);
                        break;
                    }
                }
            }
        }
    }));
    Ok("Connected to OBS.".into())
}

#[tauri::command]
pub async fn replay(state: State<'_, Session>, save: bool) -> Result<String, String> {
    let client = state
        .client
        .lock()
        .unwrap()
        .clone()
        .ok_or("Connect to OBS first")?;
    let enabled = client
        .replay_buffer()
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if save {
        if !enabled {
            return Err("Start the replay buffer in OBS first.".into());
        }
        client
            .replay_buffer()
            .save()
            .await
            .map_err(|e| e.to_string())?;
        return Ok("Replay requested.".into());
    }
    Ok(format!(
        "OBS connected. Replay buffer {}.",
        if enabled { "on" } else { "off" }
    ))
}
