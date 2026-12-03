//! The first screen: the latest clip, the ones not looked at yet, and your games.
use super::*;
use crate::gallery::{Entry, Poster};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{day_label, duration, file_name, request, stem};
use serde_json::json;

const FRESH: usize = 6;
const GAMES: usize = 8;
/// The latest clips are kept here, so the app opens with them already on screen.
const SAVED: &str = "clipdeck.latest";

pub async fn clips(view: &str) -> Result<Vec<Entry>, String> {
    let found = request("browse", json!({ "view": view, "query": "" })).await?;
    serde_wasm_bindgen::from_value(found).map_err(|e| e.to_string())
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

fn remembered() -> Vec<Entry> {
    storage()
        .and_then(|s| s.get_item(SAVED).ok().flatten())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn remember(list: &[Entry]) {
    if let (Some(storage), Ok(text)) = (storage(), serde_json::to_string(list)) {
        let _ = storage.set_item(SAVED, &text);
    }
}

#[component]
fn Card(state: State, entry: Entry, list: Vec<Entry>) -> impl IntoView {
    let name = file_name(&entry.path);
    let opened = entry.clone();
    let pointed = entry.clone();
    view! {
        <button
            class="card"
            on:contextmenu=move |e| crate::menu::open(state.menu, &e, &pointed)
            title=name.clone()
            on:click=move |_| {
                state.queue.set(list.clone());
                state.show(opened.clone(), "Player")
            }
        >
            <Poster id=entry.id seconds=entry.seconds favorite=entry.favorite />
            <span class="tile-name">{stem(&entry.path)}</span>
            <span class="tile-game">{entry.game}</span>
        </button>
    }
}

#[component]
fn Hero(state: State, entry: Entry, list: Vec<Entry>) -> impl IntoView {
    let poster = RwSignal::new(String::new());
    let id = entry.id;
    spawn_local(async move {
        if let Ok(image) = request("thumbnail", json!({ "id": id, "large": true })).await {
            poster.try_set(image.as_string().unwrap_or_default());
        }
    });
    let watch = entry.clone();
    let details = [
        entry.game.clone(),
        day_label(&entry.day),
        duration(entry.seconds),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    view! {
        <button
            class="hero"
            data-test="hero-watch"
            on:click=move |_| {
                state.queue.set(list.clone());
                state.show(watch.clone(), "Player")
            }
        >
            {move || {
                let image = poster.get();
                (!image.is_empty()).then(|| view! { <img alt="" src=image /> })
            }}
            <span class="hero-tag">"Latest clip"</span>
            <span class="hero-text">
                <strong>{stem(&entry.path)}</strong>
                <span>{details}</span>
            </span>
            <span class="hero-play">
                <Icon name="play" />
            </span>
        </button>
    }
}

#[component]
pub fn Home(state: State) -> impl IntoView {
    let recent = RwSignal::new(remembered());
    let waiting = RwSignal::new(Vec::<Entry>::new());
    let loaded = RwSignal::new(false);
    let ticket = StoredValue::new(0u32);
    // Anything remembered is shown at once; the library then catches up behind it.
    if !recent.with_untracked(Vec::is_empty) {
        state.opening.set(false);
    }
    Effect::new(move |_| {
        state.revision.track();
        // Leaving and coming back picks up whatever happened meanwhile.
        if state.screen.get() != "Home" {
            return;
        }
        let mine = ticket.get_value() + 1;
        ticket.set_value(mine);
        spawn_local(async move {
            let all = clips("All").await;
            let new = clips("New").await.unwrap_or_default();
            if ticket.get_value() != mine {
                return;
            }
            // An unreachable library keeps showing what was there before.
            if let Ok(all) = all {
                if recent.get_untracked() != all {
                    remember(&all[..all.len().min(200)]);
                    recent.set(all);
                }
                loaded.set(true);
            }
            waiting.set(new);
            state.opening.set(false);
        });
    });
    let latest = Memo::new(move |_| recent.with(|r| r.first().cloned()));
    // Until some clips are marked new, the row shows the most recent ones.
    let fresh = move || {
        let new = waiting.get();
        let list = if new.is_empty() {
            recent.with(|r| r.iter().skip(1).take(FRESH).cloned().collect::<Vec<_>>())
        } else {
            new.into_iter().take(FRESH).collect()
        };
        list
    };
    let games = Memo::new(move |_| {
        recent.with(|all| {
            let mut found: Vec<(String, usize)> = Vec::new();
            for entry in all.iter().filter(|e| !e.game.is_empty()) {
                match found.iter_mut().find(|(name, _)| *name == entry.game) {
                    Some((_, count)) => *count += 1,
                    None => found.push((entry.game.clone(), 1)),
                }
            }
            found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            found.truncate(GAMES);
            found
        })
    });

    view! {
        <div class="page home">
            <Show when=move || loaded.get() && recent.with(Vec::is_empty)>
                <div class="empty">
                    <Icon name="clips" />
                    <h3>"No clips yet"</h3>
                    <p>
                        {move || {
                            if state.remote.get() {
                                "Keep Clipdeck open on the computer that has your clips."
                            } else {
                                "Save a replay into a watched folder and it will appear here."
                            }
                        }}
                    </p>
                </div>
            </Show>
            {move || {
                latest
                    .get()
                    .map(|entry| {
                        view! { <Hero state=state entry=entry list=recent.get_untracked() /> }
                    })
            }}
            <section hidden=move || fresh().is_empty()>
                <div class="shelf-head">
                    <h3>
                        {move || {
                            if waiting.with(Vec::is_empty) { "Recent clips" } else { "New clips" }
                        }}
                    </h3>
                    <span class="muted">
                        {move || {
                            let n = waiting.with(Vec::len);
                            if n == 0 { String::new() } else { format!("{n} you haven't looked at") }
                        }}
                    </span>
                    <button
                        class="primary"
                        data-test="home-review"
                        hidden=move || waiting.with(Vec::is_empty)
                        on:click=move |_| state.screen.set("Review")
                    >
                        "Go through them"
                    </button>
                </div>
                <div class="cards">
                    {move || {
                        let list = fresh();
                        list.clone()
                            .into_iter()
                            .map(|entry| {
                                view! { <Card state=state entry=entry list=list.clone() /> }
                            })
                            .collect_view()
                    }}
                </div>
            </section>
            <div class="games" hidden=move || games.with(Vec::is_empty)>
                <h3>"Games"</h3>
                <button
                    class="quiet"
                    data-test="all-games"
                    on:click=move |_| state.screen.set("Games")
                >
                    "All games"
                </button>
                {move || {
                    games
                        .get()
                        .into_iter()
                        .map(|(name, count)| {
                            let wanted = name.clone();
                            view! {
                                <button
                                    class="game-button"
                                    on:click=move |_| {
                                        state.wanted_game.set(wanted.clone());
                                        state.screen.set("Library")
                                    }
                                >
                                    <span class="dot"></span>
                                    {name}
                                    <span class="muted">{count}</span>
                                </button>
                            }
                        })
                        .collect_view()
                }}
            </div>
        </div>
    }
}
