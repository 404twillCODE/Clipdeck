use super::*;
use crate::activity::Actions;
use crate::forms::{load_preferences, LibraryField, Output, Preferences, SourceList, Switch};
use crate::options::{Categories, Layout, MoveChoice, Naming, Software, Vault};
use crate::state::State;
use serde_json::json;

const SECTIONS: [&str; 9] = [
    "Sorting",
    "Naming",
    "Vault",
    "OBS",
    "Companion",
    "Cleanup",
    "Startup",
    "Activity",
    "Advanced",
];

#[component]
pub fn Settings(state: State, section: RwSignal<&'static str>) -> impl IntoView {
    let host = state.obs_host;
    let password = state.obs_password;
    let days = state.cleanup_days;
    let on = move |name: &'static str| move || section.get() != name;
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
    let sorting = move || matches!(section.get(), "Sorting" | "Naming" | "Vault" | "Advanced");
    view! {
        <div class="page">
            <div class="page-head">
                <h2>"Settings"</h2>
            </div>
            <div class="settings">
                <nav class="settings-tabs" aria-label="Settings sections">
                    {SECTIONS
                        .map(|name| {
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
                    <div class="panel" hidden=on("Sorting")>
                        <Software raw=state.options />
                        <h3>"Capture folders"</h3>
                        <SourceList state=state />
                        <LibraryField state=state />
                        <Categories state=state />
                        <MoveChoice raw=state.options />
                        <Layout raw=state.options />
                    </div>
                    <div class="panel" hidden=on("Naming")>
                        <Naming raw=state.options />
                        <p class="muted">
                            "A custom pattern can be set under Advanced with {original}, {game}, {category}, {date}, {time} and {n:3}."
                        </p>
                    </div>
                    <div class="panel" hidden=on("Vault")>
                        <p class="muted">"The Vault keeps a second copy of the clips you choose."</p>
                        <Vault state=state />
                    </div>
                    <div class="panel" hidden=on("OBS")>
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
                    <div class="panel" hidden=on("Companion")>
                        <p class="muted">
                            "Run Clipdeck Companion on your gaming PC. Both screens show a code the first time."
                        </p>
                        <p data-test="companion-status">
                            {move || state.health.get().get(2).cloned().unwrap_or_default()}
                        </p>
                        <div class="row">
                            <button class="primary" on:click=move |_| state.run("enable")>
                                "Find gaming PC"
                            </button>
                            <button on:click=move |_| state.run("devices")>"Connection status"</button>
                            <button on:click=move |_| state.run("network_settings")>
                                "Open network settings"
                            </button>
                        </div>
                        <Switch
                            label="Let the gaming PC delete videos"
                            detail="Deleting removes them for good."
                            test="switch-remote-delete"
                            on=Signal::derive(move || preferences.get().remote_delete)
                            flip=prefer("remote_delete")
                        />
                    </div>
                    <div class="panel" hidden=on("Cleanup")>
                        <p class="muted">
                            "Cleanup never runs by itself. Preview first, then recycle the listed files."
                        </p>
                        <label class="field">
                            "Keep unreviewed recordings for (days)"
                            <input type="number" min="1" bind:value=days />
                        </label>
                        <div class="row">
                            <button on:click=move |_| retention(false)>"Preview cleanup"</button>
                            <button class="danger" on:click=move |_| retention(true)>
                                "Recycle previewed files"
                            </button>
                        </div>
                    </div>
                    <div class="panel" hidden=on("Startup")>
                        <Switch
                            label="Start with Windows"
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
                    </div>
                    <div class="stack" hidden=on("Activity")>
                        <Actions state=state />
                    </div>
                    <div class="panel" hidden=on("Advanced")>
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

/// The gaming PC has little to set: everything about sorting lives on the streaming PC.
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
                    "Sorting, categories and OBS are set up in Clipdeck on the streaming PC."
                </p>
            </div>
            <div class="stack narrow">
                <div class="panel">
                    <h3>"Connection"</h3>
                    <p data-test="remote-status">
                        {move || state.health.get().get(2).cloned().unwrap_or_default()}
                    </p>
                    <p class="muted">
                        "Pairing: open Clipdeck on the streaming PC, choose Settings > Companion > \
                         Find gaming PC, then confirm the matching code on both screens. Both \
                         networks must be Private."
                    </p>
                    <div class="row">
                        <button on:click=move |_| state.update_health()>"Check again"</button>
                        <button on:click=move |_| state.run("network_settings")>
                            "Open network settings"
                        </button>
                    </div>
                </div>
                <div class="panel">
                    <Switch
                        label="Start with Windows"
                        detail="Keeps game names and Alt+Shift+F10 working."
                        test="switch-startup"
                        on=Signal::derive(move || preferences.get().startup)
                        flip=startup
                    />
                </div>
                <Actions state=state />
                <Output state=state />
            </div>
        </div>
    }
}
