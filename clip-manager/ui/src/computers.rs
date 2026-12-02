//! Every computer that shares this library, and how to add another.
use super::*;
use crate::state::State;
use crate::util::{call, request};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Computer {
    key: String,
    name: String,
    version: String,
    online: bool,
    removed: bool,
}
#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Version {
    version: String,
}
#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Found {
    this: Computer,
    // On the computer that keeps the clips.
    sharing: String,
    others: Vec<Computer>,
    // On a computer that watches them.
    connected: bool,
    library: Option<Version>,
    address: Option<String>,
}

fn label(version: &str, mine: &str) -> String {
    if version.is_empty() {
        "Version unknown".to_owned()
    } else if version == mine {
        format!("Version {version}")
    } else {
        format!("Version {version}. Still works with this one.")
    }
}

#[component]
pub fn Computers(state: State) -> impl IntoView {
    let found = RwSignal::new(Found::default());
    let removing = RwSignal::new(String::new());
    let leaving = RwSignal::new(false);
    let load = move || {
        spawn_local(async move {
            if let Ok(value) = call("computers").await {
                if let Ok(next) = serde_wasm_bindgen::from_value::<Found>(value) {
                    if found.try_get_untracked().is_some_and(|f| f != next) {
                        found.set(next);
                    }
                }
            }
        })
    };
    load();
    let allow = move |key: String| {
        spawn_local(async move {
            if let Err(e) = request("allow_computer", json!({ "key": key })).await {
                state.toast.set(e);
            }
            load();
        });
    };
    if let Ok(timer) = set_interval_with_handle(load, Duration::from_secs(4)) {
        on_cleanup(move || timer.clear());
    }
    let remove = move |key: String| {
        if removing.get_untracked() != key {
            removing.set(key);
            return;
        }
        spawn_local(async move {
            if let Err(e) = request("forget_computer", json!({ "key": key })).await {
                state.toast.set(e);
            }
            removing.try_set(String::new());
            load();
        });
    };
    let this_card = move || {
        let this = found.get().this;
        let role = if state.remote.get() {
            "Watches clips"
        } else {
            "Keeps the clips"
        };
        view! {
            <article class="computer mine">
                <span class="computer-art"></span>
                <h3>{this.name}</h3>
                <span class="muted">{format!("This computer. {role}.")}</span>
                <span class="computer-version">{format!("Version {}", this.version)}</span>
            </article>
        }
    };
    view! {
        <div class="page computers">
            <div class="page-title">
                <h2>"Your computers"</h2>
                <p class="muted">
                    "The same app on all of them. They find each other on your home network."
                </p>
            </div>
            <div class="computer-grid">
                {this_card}
                {move || {
                    let now = found.get();
                    if state.remote.get() {
                        let version = now.library.map(|l| l.version).unwrap_or_default();
                        view! {
                            <article class="computer" class:on=now.connected>
                                <span class="computer-art"></span>
                                <h3>"Your clips"</h3>
                                <span class="muted">
                                    {now.address.unwrap_or_else(|| "Looking...".into())}
                                </span>
                                <strong>
                                    {if now.connected { "Connected" } else { "Not connected" }}
                                </strong>
                                <span class="computer-version">
                                    {label(&version, &now.this.version)}
                                </span>
                                <button
                                    on:click=move |_| {
                                        if !leaving.get_untracked() {
                                            leaving.set(true);
                                            return;
                                        }
                                        spawn_local(async move {
                                            if let Err(e) = call("forget_library").await {
                                                state.toast.set(e);
                                            }
                                        })
                                    }
                                    on:blur=move |_| {
                                        leaving.try_set(false);
                                    }
                                >
                                    {move || {
                                        if leaving.get() {
                                            "Press again to disconnect"
                                        } else {
                                            "Connect to a different computer"
                                        }
                                    }}
                                </button>
                            </article>
                        }
                            .into_any()
                    } else {
                        let mine = now.this.version.clone();
                        now.others
                            .into_iter()
                            .map(|computer| {
                                let key = computer.key.clone();
                                let asked = computer.key.clone();
                                let name = if computer.name.is_empty() {
                                    "Another computer".to_owned()
                                } else {
                                    computer.name
                                };
                                if computer.removed {
                                    return view! {
                                        <article class="computer">
                                            <span class="computer-art"></span>
                                            <h3>{name}</h3>
                                            <span class="muted">"Removed. It cannot connect."</span>
                                            <button on:click=move |_| allow(
                                                key.clone(),
                                            )>"Allow it to ask again"</button>
                                        </article>
                                    }
                                        .into_any();
                                }
                                view! {
                                    <article class="computer" class:on=computer.online>
                                        <span class="computer-art"></span>
                                        <h3>{name}</h3>
                                        <span class="muted">"Watches your clips"</span>
                                        <strong>
                                            {if computer.online { "Connected" } else { "Away" }}
                                        </strong>
                                        <span class="computer-version">
                                            {label(&computer.version, &mine)}
                                        </span>
                                        <button
                                            class="danger"
                                            on:click=move |_| remove(key.clone())
                                        >
                                            {move || {
                                                if removing.get() == asked {
                                                    "Really remove?"
                                                } else {
                                                    "Remove"
                                                }
                                            }}
                                        </button>
                                    </article>
                                }
                                    .into_any()
                            })
                            .collect_view()
                            .into_any()
                    }
                }}
            </div>
            <div class="note">
                <strong>"Add a computer"</strong>
                <span>
                    {move || {
                        if state.remote.get() && crate::util::unix() {
                            "Keep Clipdeck open on the computer with your clips and choose Yes when it asks. Both computers must be on the same home network, and a Windows computer's network must be set to Private."
                        } else if state.remote.get() {
                            "Keep Clipdeck open on the computer with your clips and choose Yes when it asks. Both networks must be set to Private in Windows."
                        } else {
                            "Install Clipdeck on it and choose \"It watches the clips\". This computer asks you to allow it, once."
                        }
                    }}
                </span>
                <button on:click=move |_| state.run("network_settings")>"Network settings"</button>
            </div>
            <p class="muted" data-test="sharing-status">
                {move || found.get().sharing}
            </p>
        </div>
    }
}
