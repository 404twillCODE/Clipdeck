//! The app's own title bar: pages, one search box, connection, updates and window buttons.
use super::*;
use crate::gallery::{Entry, Poster};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{request, stem};
use serde_json::json;

const PAGES: [&str; 2] = ["Home", "Library"];

#[derive(Clone, PartialEq)]
enum Target {
    Clip(Entry),
    Screen(&'static str),
    Setting(&'static str),
}

const ACTIONS: [(&str, Target); 7] = [
    ("Go through new clips", Target::Screen("Review")),
    ("Your computers", Target::Screen("Computers")),
    (
        "Change categories and folders",
        Target::Setting("Clips and folders"),
    ),
    ("Connect to OBS", Target::Setting("Recording and OBS")),
    ("Fix a game's name", Target::Setting("Games")),
    ("Check for updates", Target::Setting("Updates and about")),
    (
        "Undo, history and logs",
        Target::Setting("Storage and cleanup"),
    ),
];

fn window_button(action: &'static str) {
    spawn_local(async move {
        let _ = request("window_action", json!({ "action": action })).await;
    });
}

async fn sleep(milliseconds: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        set_timeout(
            move || {
                let _ = resolve.call0(&wasm_bindgen::JsValue::NULL);
            },
            std::time::Duration::from_millis(milliseconds as u64),
        );
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

/// Leaving for a page closes the open clip, which also stops its sound.
fn go_to(state: State, name: &'static str) {
    state.open.set(None);
    state.searching.set(false);
    if state.screen.get_untracked() != name {
        state.message.set(String::new());
    }
    state.screen.set(name);
}

#[component]
fn Search(state: State, section: RwSignal<&'static str>) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let clips = RwSignal::new(Vec::<Entry>::new());
    let chosen = RwSignal::new(0usize);
    let ticket = StoredValue::new(0u32);
    let input = NodeRef::<leptos::html::Input>::new();
    let open = state.searching;

    Effect::new(move |_| {
        let text = query.get();
        chosen.set(0);
        let mine = ticket.get_value() + 1;
        ticket.set_value(mine);
        if text.is_empty() {
            clips.set(Vec::new());
            return;
        }
        spawn_local(async move {
            sleep(150).await;
            if ticket.try_get_value() != Some(mine) {
                return;
            }
            let found = request("browse", json!({"view": "All", "query": text}))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<Entry>>(v).map_err(|e| e.to_string())
                });
            if ticket.try_get_value() == Some(mine) {
                let mut found = found.unwrap_or_default();
                found.truncate(5);
                clips.set(found);
            }
        });
    });
    let results = Memo::new(move |_| {
        let text = query.get().to_lowercase();
        let mut list: Vec<(String, String, Target)> = clips
            .get()
            .into_iter()
            .map(|e| (stem(&e.path), e.game.clone(), Target::Clip(e)))
            .collect();
        // A viewing computer has no sorting settings of its own.
        let remote = state.remote.get();
        list.extend(
            ACTIONS
                .iter()
                .filter(|(name, _)| name.to_lowercase().contains(&text))
                .filter(|(_, target)| {
                    !remote
                        || !matches!(target, Target::Setting(s) if matches!(*s, "Clips and folders" | "Recording and OBS"))
                })
                .map(|(name, target)| ((*name).to_owned(), "Action".to_owned(), target.clone())),
        );
        list
    });
    let close = move || {
        open.set(false);
        query.set(String::new());
        if let Some(el) = input.get_untracked() {
            el.set_value("");
            let _ = el.blur();
        }
    };
    let go = move |target: Target| {
        let found = clips.get_untracked();
        close();
        match target {
            Target::Clip(entry) => {
                state.queue.set(found);
                state.show(entry, "Player")
            }
            Target::Screen(name) => go_to(state, name),
            Target::Setting(name) => {
                section.set(name);
                go_to(state, "Settings")
            }
        }
    };
    let keys = move |e: web_sys::KeyboardEvent| {
        let last = results.with_untracked(Vec::len).saturating_sub(1);
        match e.key().as_str() {
            "Escape" => close(),
            "ArrowDown" => chosen.update(|n| *n = (*n + 1).min(last)),
            "ArrowUp" => chosen.update(|n| *n = n.saturating_sub(1)),
            "Enter" => {
                let target = results.with_untracked(|r| r.get(chosen.get_untracked()).cloned());
                if let Some((_, _, target)) = target {
                    go(target)
                }
            }
            _ => return,
        }
        e.prevent_default();
        e.stop_propagation();
    };
    let shortcut = window_event_listener(leptos::ev::keydown, move |e| {
        let command = e.ctrl_key() || (crate::util::mac() && e.meta_key());
        if command && e.key().eq_ignore_ascii_case("k") {
            e.prevent_default();
            if let Some(el) = input.get_untracked() {
                let _ = el.focus();
                open.set(true);
            }
        }
    });
    on_cleanup(move || shortcut.remove());

    view! {
        <div class="search-box" on:keydown=keys>
            <label>
                <Icon name="search" />
                <input
                    node_ref=input
                    data-test="search-input"
                    aria-label="Find a clip or an action"
                    placeholder="Find a clip or a game"
                    on:focus=move |_| open.set(true)
                    on:input=move |e| {
                        open.set(true);
                        query.set(event_target_value(&e))
                    }
                />
                <kbd>{if crate::util::mac() { "⌘K" } else { "Ctrl K" }}</kbd>
            </label>
            <Show when=move || open.get()>
                <div class="search-shade" on:click=move |_| close()></div>
                <div class="search-results">
                    {move || {
                        results
                            .get()
                            .into_iter()
                            .enumerate()
                            .map(|(n, (name, about, target))| {
                                let poster = match &target {
                                    Target::Clip(e) => Some((e.id, e.seconds, e.favorite)),
                                    _ => None,
                                };
                                view! {
                                    <button
                                        class="result"
                                        class:chosen=move || chosen.get() == n
                                        on:mouseenter=move |_| chosen.set(n)
                                        on:click=move |_| go(target.clone())
                                    >
                                        {poster
                                            .map(|(id, seconds, favorite)| {
                                                view! {
                                                    <Poster id=id seconds=seconds favorite=favorite />
                                                }
                                            })}
                                        <span class="result-name">{name}</span>
                                        <span class="muted">{about}</span>
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                    <Show when=move || results.with(Vec::is_empty)>
                        <p class="muted">"No clips match that."</p>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

#[component]
pub fn TitleBar(state: State, section: RwSignal<&'static str>) -> impl IntoView {
    let screen = state.screen;
    let ready = move || !matches!(screen.get(), "Setup" | "Welcome");
    // Going through new clips belongs to Home, and the list of games to the Library.
    let current = move |name: &str| {
        let shown = screen.get();
        (shown == name
            || (name == "Home" && shown == "Review")
            || (name == "Library" && shown == "Games"))
            .to_string()
    };
    // The number on Review: clips nobody has looked at yet.
    Effect::new(move |_| {
        state.revision.track();
        if !ready() {
            return;
        }
        spawn_local(async move {
            if let Ok(new) = crate::home::clips("New").await {
                state.waiting.try_set(new.len());
            }
        });
    });
    let link = move || {
        let health = state.health.get();
        let text = health.get(2).cloned().unwrap_or_default();
        if state.remote.get() {
            let on = text == "Connected";
            (
                if on { "Connected" } else { "Not connected" }.to_owned(),
                on,
                text,
            )
        } else {
            let sorting = health.first().is_some_and(|t| t == "Watching");
            (
                if sorting { "Sorting" } else { "Sorting paused" }.to_owned(),
                sorting,
                health.get(1).cloned().unwrap_or_default(),
            )
        }
    };
    view! {
        <header class="titlebar" data-tauri-drag-region="">
            <div class="bar-left" data-tauri-drag-region="">
            <span class="wordmark" data-tauri-drag-region="">
                <img class="brand" alt="" src="logo.svg" />
                "Clipdeck"
            </span>
            <nav hidden=move || !ready()>
                {PAGES
                    .map(|name| {
                        view! {
                            <button
                                data-test=format!("nav-{name}")
                                aria-pressed=move || current(name)
                                on:click=move |_| go_to(state, name)
                            >
                                {name}
                                {(name == "Home")
                                    .then(|| {
                                        view! {
                                            <span
                                                class="count"
                                                data-test="review-count"
                                                hidden=move || state.waiting.get() == 0
                                            >
                                                {move || state.waiting.get()}
                                            </span>
                                        }
                                    })}
                            </button>
                        }
                    })}
            </nav>
            </div>
            <div class="bar-middle" data-tauri-drag-region="">
            <Show when=ready>
                <Search state=state section=section />
            </Show>
            </div>
            <div class="bar-right" data-tauri-drag-region="">
            <Show when=move || state.update.with(Option::is_some)>
                <button
                    class="update-pill"
                    data-test="update-now"
                    on:click=move |_| updates::install(state)
                >
                    {move || format!("Update to {}", state.update.get().unwrap_or_default())}
                </button>
            </Show>
            <button
                class="link-pill"
                data-test="link-status"
                hidden=move || !ready()
                class:on=move || link().1
                title=move || link().2
                on:click=move |_| go_to(state, "Computers")
            >
                {move || link().0}
            </button>
            <button
                class="icon-button"
                data-test="nav-Settings"
                aria-label="Settings"
                title="Settings"
                hidden=move || !ready()
                aria-pressed=move || (screen.get() == "Settings").to_string()
                on:click=move |_| go_to(state, "Settings")
            >
                <Icon name="settings" />
            </button>
            <span class="window-buttons">
                <button aria-label="Minimize" on:click=move |_| window_button("minimize")>
                    <Icon name="minimize" />
                </button>
                <button aria-label="Maximize" on:click=move |_| window_button("maximize")>
                    <Icon name="maximize" />
                </button>
                <button class="shut" aria-label="Close" on:click=move |_| window_button("close")>
                    <Icon name="close" />
                </button>
            </span>
            </div>
        </header>
    }
}
