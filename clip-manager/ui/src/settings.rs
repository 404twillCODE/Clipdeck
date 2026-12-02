use super::*;
use crate::activity::Actions;
use crate::forms::{load_preferences, LibraryField, Output, Preferences, SourceList, Switch};
use crate::options::{Categories, Layout, MoveChoice, Naming, Software, Vault};
use crate::state::State;
use crate::updates::Panel as Updates;
use serde_json::json;

/// The groups down the left, and what each one is for.
const SECTIONS: [(&str, &str); 6] = [
    (
        "Clips and folders",
        "Where new clips go and what they are called.",
    ),
    ("Games", "How games are named on your clips."),
    ("Recording and OBS", "Connect to OBS and save a replay."),
    (
        "Storage and cleanup",
        "Free up space, and undo or review what Clipdeck did.",
    ),
    (
        "This computer",
        "What this computer does, and how Clipdeck behaves on it.",
    ),
    (
        "Updates and about",
        "Get the newest version and read what changed.",
    ),
];

/// The games found on clips. Renaming one is remembered for everything sorted later.
#[component]
fn Games(state: State) -> impl IntoView {
    let found = RwSignal::new(Vec::<(String, usize)>::new());
    let load = move || {
        spawn_local(async move {
            let clips = crate::util::request("browse", json!({"view": "All", "query": ""}))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<crate::gallery::Entry>>(v)
                        .map_err(|e| e.to_string())
                });
            let Ok(clips) = clips else { return };
            let mut games: Vec<(String, usize)> = Vec::new();
            for clip in clips.into_iter().filter(|c| !c.game.is_empty()) {
                match games.iter_mut().find(|(name, _)| *name == clip.game) {
                    Some((_, count)) => *count += 1,
                    None => games.push((clip.game, 1)),
                }
            }
            games.sort();
            found.try_set(games);
        })
    };
    load();
    // The game being played now, for naming it before it has any clips.
    let now = RwSignal::new((String::new(), false));
    let look = move || {
        spawn_local(async move {
            if let Ok(v) = crate::util::call("game_now").await {
                if let Ok(found) = serde_wasm_bindgen::from_value::<serde_json::Value>(v) {
                    let next = (
                        found["name"].as_str().unwrap_or_default().to_owned(),
                        found["picked"].as_bool().unwrap_or_default(),
                    );
                    if now.try_get_untracked().is_some_and(|n| n != next) {
                        now.set(next);
                    }
                }
            }
        })
    };
    look();
    if let Ok(timer) = set_interval_with_handle(look, std::time::Duration::from_secs(4)) {
        on_cleanup(move || timer.clear());
    }
    let name_now = move |to: String| {
        let from = now.get_untracked().0;
        if to.trim().is_empty() || to.trim() == from {
            return;
        }
        spawn_local(async move {
            match crate::util::request("name_game", json!({ "newName": to })).await {
                Ok(v) => {
                    state
                        .toast
                        .set(format!("Named {}.", v.as_string().unwrap_or_default()));
                    // Clips already made under the old name follow it.
                    if !from.is_empty() {
                        let _ =
                            crate::util::request("rename_game", json!({"from": from, "to": to}))
                                .await;
                    }
                }
                Err(e) => state.toast.set(e),
            }
            look();
            load();
            state.changed();
        });
    };
    let refuse = move |_| {
        spawn_local(async move {
            match crate::util::call("not_a_game").await {
                Ok(v) => state.toast.set(v.as_string().unwrap_or_default()),
                Err(e) => state.toast.set(e),
            }
            look();
        });
    };
    let rename = move |from: String, to: String| {
        if to.trim().is_empty() || to.trim() == from {
            return;
        }
        spawn_local(async move {
            match crate::util::request("rename_game", json!({"from": from, "to": to})).await {
                Ok(v) => state.toast.set(v.as_string().unwrap_or_default()),
                Err(e) => state.toast.set(e),
            }
            load();
            state.changed();
        });
    };
    view! {
        <div class="panel">
            <h3>"Games"</h3>
            <p class="muted">
                "Clipdeck names games by itself. If one is wrong, type the right name and press Enter. It is remembered."
            </p>
            <div class="game-now">
                <h4>"Playing now"</h4>
                <p class="muted" hidden=move || !now.with(|n| n.0.is_empty())>
                    "No game detected. Click the Clipdeck icon by the clock, open \"No game detected\" and pick the game from the list."
                </p>
                <label class="game-row" hidden=move || now.with(|n| n.0.is_empty())>
                    <input
                        data-test="game-now"
                        aria-label="Name for the game being played"
                        prop:value=move || now.get().0
                        on:keydown=move |e| {
                            if e.key() == "Enter" {
                                name_now(event_target_value(&e))
                            }
                        }
                    />
                    <button on:click=refuse>"This is not a game"</button>
                </label>
                <p class="muted" hidden=move || now.with(|n| n.0.is_empty())>
                    "Type the right name and press Enter. Clipdeck remembers it for this program."
                </p>
            </div>
            <p class="muted" hidden=move || !found.with(Vec::is_empty)>"No games yet."</p>
            <For
                each=move || found.get()
                key=|game| game.clone()
                children=move |(name, count)| {
                    let old = name.clone();
                    view! {
                        <label class="game-row">
                            <input
                                data-test=format!("game-{name}")
                                aria-label=format!("Name for {name}")
                                value=name.clone()
                                // Enter only: clicking away must not merge two games.
                                on:keydown=move |e| {
                                    if e.key() == "Enter" {
                                        rename(old.clone(), event_target_value(&e))
                                    }
                                }
                            />
                            <span class="muted">
                                {if count == 1 { "1 clip".to_owned() } else { format!("{count} clips") }}
                            </span>
                        </label>
                    }
                }
            />
        </div>
    }
}

/// Switching jobs restarts the app, so it takes a second press.
#[component]
fn Job(state: State) -> impl IntoView {
    let sure = RwSignal::new(false);
    let change = move |_| {
        if !sure.get_untracked() {
            sure.set(true);
            return;
        }
        let role = if state.remote.get_untracked() {
            "library"
        } else {
            "viewer"
        };
        state.send("choose_role", json!({ "role": role }))
    };
    view! {
        <div class="panel">
            <h3>"What this computer does"</h3>
            <p class="muted">
                {move || {
                    if state.remote.get() {
                        "It watches the clips that live on another computer."
                    } else {
                        "It keeps the clips, sorts them and shares them."
                    }
                }}
            </p>
            <div class="row">
                <button data-test="switch-role" on:click=change on:blur=move |_| sure.set(false)>
                    {move || {
                        match (sure.get(), state.remote.get()) {
                            (true, _) => "Press again to restart and switch",
                            (false, true) => "Keep the clips on this computer instead",
                            (false, false) => "Watch another computer's clips instead",
                        }
                    }}
                </button>
            </div>
        </div>
    }
}

#[component]
pub fn Settings(state: State, section: RwSignal<&'static str>) -> impl IntoView {
    let host = state.obs_host;
    let password = state.obs_password;
    let days = state.cleanup_days;
    // A group shows several of the blocks below; each block names the groups it belongs to.
    let on = move |name: &'static str| move || section.get() != name;
    let about = move || {
        SECTIONS
            .iter()
            .find(|(name, _)| *name == section.get())
            .map(|(_, text)| *text)
            .unwrap_or_default()
    };
    let connect = move |_| {
        let args = json!({"host": host.get_untracked(), "password": password.get_untracked()});
        state.send("connect_obs", args)
    };
    let replay = move |save: bool| state.send("replay", json!({ "save": save }));
    let preferences = RwSignal::new(Preferences::default());
    load_preferences(preferences);
    let startup = Callback::new(move |enable: bool| {
        spawn_local(async move {
            let result = crate::util::request("startup", json!({ "enable": enable })).await;
            state.say(result);
            load_preferences(preferences);
        })
    });
    let prefer = move |key: &'static str| {
        Callback::new(move |value: bool| {
            spawn_local(async move {
                let args = json!({ "key": key, "value": value });
                if let Err(e) = crate::util::request("set_preference", args).await {
                    state.message.set(e);
                }
                load_preferences(preferences);
            })
        })
    };
    let retention = move |apply: bool| {
        let days = days.get_untracked().parse::<u32>().unwrap_or(0);
        state.send("retention", json!({ "apply": apply, "days": days }))
    };
    // These sections change how files are sorted, so they need preview and apply.
    let sorting = move || section.get() == "Clips and folders";
    view! {
        <div class="page">
            <div class="page-head">
                <h2>"Settings"</h2>
            </div>
            <div class="settings">
                <nav class="settings-tabs" aria-label="Settings sections">
                    {SECTIONS
                        .map(|(name, _)| {
                            view! {
                                <button
                                    data-test=format!("tab-{name}")
                                    aria-pressed=move || (section.get() == name).to_string()
                                    on:click=move |_| {
                                        state.message.set(String::new());
                                        section.set(name)
                                    }
                                >
                                    {name}
                                </button>
                            }
                        })}
                </nav>
                <div class="stack">
                    <div class="group-head">
                        <h3>{move || section.get()}</h3>
                        <p class="muted">{about}</p>
                    </div>
                    <div class="panel" hidden=on("Clips and folders")>
                        <Software raw=state.options />
                        <h3>"Capture folders"</h3>
                        <SourceList state=state />
                        <LibraryField state=state />
                        <Categories state=state />
                        <MoveChoice raw=state.options />
                        <Layout raw=state.options />
                    </div>
                    <div class="stack" hidden=on("Games")>
                        <Show when=move || section.get() == "Games">
                            <Games state=state />
                        </Show>
                    </div>
                    <div class="panel" hidden=on("Clips and folders")>
                        <h3>"File names"</h3>
                        <Naming raw=state.options />
                        <p class="muted">
                            "A custom pattern can be set under Advanced with {original}, {game}, {category}, {date}, {time} and {n:3}."
                        </p>
                    </div>
                    <div class="panel" hidden=on("Clips and folders")>
                        <h3>"Vault"</h3>
                        <p class="muted">"The Vault keeps a second copy of the clips you choose."</p>
                        <Vault state=state />
                    </div>
                    <div class="panel" hidden=on("Recording and OBS")>
                        <h3>"Connect to OBS"</h3>
                        <p class="muted">
                            "In OBS, open Tools, then WebSocket Server Settings, and turn the server on."
                        </p>
                        <label class="field">"Computer"<input bind:value=host /></label>
                        <label class="field">
                            "Password"<input type="password" bind:value=password />
                        </label>
                        <div class="row">
                            <button class="primary" on:click=connect>"Connect to OBS"</button>
                            <button on:click=move |_| replay(false)>"Check status"</button>
                            <button on:click=move |_| replay(true)>"Save replay"</button>
                        </div>
                    </div>
                    <div class="panel" hidden=on("Storage and cleanup")>
                        <h3>"Clean up old recordings"</h3>
                        <p class="muted">
                            {if crate::util::unix() {
                                "Cleanup never runs by itself. Preview first, then move the listed files to the Trash."
                            } else {
                                "Cleanup never runs by itself. Preview first, then recycle the listed files."
                            }}
                        </p>
                        <label class="field">
                            "Keep unreviewed recordings for (days)"
                            <input type="number" min="1" bind:value=days />
                        </label>
                        <div class="row">
                            <button on:click=move |_| retention(false)>"Preview cleanup"</button>
                            <button class="danger" on:click=move |_| retention(true)>
                                {if crate::util::unix() {
                                    "Move previewed files to Trash"
                                } else {
                                    "Recycle previewed files"
                                }}
                            </button>
                        </div>
                    </div>
                    <div class="panel" hidden=on("This computer")>
                        <h3>"Behavior"</h3>
                        <Switch
                            label=if crate::util::unix() { "Start at login" } else { "Start with Windows" }
                            detail="Opens quietly so new videos get sorted."
                            test="switch-startup"
                            on=Signal::derive(move || preferences.get().startup)
                            flip=startup
                        />
                        <Switch
                            label="Tell me when a video is sorted"
                            detail="A small pop-up in the corner of the screen."
                            test="switch-notify"
                            on=Signal::derive(move || preferences.get().notify)
                            flip=prefer("notify")
                        />
                        <Switch
                            label="Let other computers delete clips"
                            detail="Deleting removes them for good."
                            test="switch-remote-delete"
                            on=Signal::derive(move || preferences.get().remote_delete)
                            flip=prefer("remote_delete")
                        />
                    </div>
                    <div class="stack" hidden=on("Updates and about")>
                        <Updates state=state />
                    </div>
                    <div class="stack" hidden=on("This computer")>
                        <Job state=state />
                    </div>
                    <div class="stack" hidden=on("Storage and cleanup")>
                        <Actions state=state />
                    </div>
                    <div class="panel" hidden=on("Clips and folders")>
                        <h3>"Advanced"</h3>
                        <p class="muted">
                            "Every sorting option as text, for settings that have no switch yet."
                        </p>
                        <label class="field">
                            "Sorting options (JSON)"
                            <textarea rows="12" bind:value=state.options></textarea>
                        </label>
                        <div class="row">
                            <button on:click=move |_| state.run("logs")>"View activity log"</button>
                        </div>
                    </div>
                    <div class="apply-bar" hidden=move || !sorting()>
                        <button data-test="preview" on:click=move |_| state.run("preview")>
                            "Review changes"
                        </button>
                        <button
                            class="primary"
                            data-test="apply"
                            disabled=move || !state.reviewed_current()
                            on:click=move |_| state.run("start")
                        >
                            "Confirm and start"
                        </button>
                        <button class="quiet" data-test="pause" on:click=move |_| state.run("stop")>
                            "Pause sorting"
                        </button>
                    </div>
                    <Output state=state />
                </div>
            </div>
        </div>
    }
}

/// A viewing computer has little to set: sorting lives on the computer with the clips.
#[component]
pub fn RemoteSettings(state: State) -> impl IntoView {
    let preferences = RwSignal::new(Preferences::default());
    load_preferences(preferences);
    let startup = Callback::new(move |enable: bool| {
        spawn_local(async move {
            let result = crate::util::request("startup", json!({ "enable": enable })).await;
            state.say(result);
            load_preferences(preferences);
        })
    });
    view! {
        <div class="page">
            <div class="page-head">
                <h2>"Settings"</h2>
                <p class="muted">
                    "Sorting, categories and OBS are set up on the computer that has your clips."
                </p>
            </div>
            <div class="stack narrow">
                <div class="panel">
                    <Switch
                        label=if crate::util::unix() { "Start at login" } else { "Start with Windows" }
                        detail=if crate::util::mac() {
                            "Keeps game names and Option+Shift+F10 working."
                        } else {
                            "Keeps game names and Alt+Shift+F10 working."
                        }
                        test="switch-startup"
                        on=Signal::derive(move || preferences.get().startup)
                        flip=startup
                    />
                </div>
                <Games state=state />
                <Updates state=state />
                <Job state=state />
                <Actions state=state />
                <Output state=state />
            </div>
        </div>
    }
}
