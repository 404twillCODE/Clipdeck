//! The first screen: the latest clip, the ones not looked at yet, and your games.
use super::*;
use crate::gallery::{Entry, Poster};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{file_name, request, stem};
use serde_json::json;

const FRESH: usize = 3;
const LIBRARY: usize = 4;
const VAULT: usize = 6;
/// With no more clips than this, they are all shown large.
const FEW: usize = 3;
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

/// Opens the library, showing `view`.
fn see_all(state: State, view: &'static str) {
    state.tab.set(view.to_owned());
    state.screen.set("Library");
}

#[component]
fn Card(state: State, entry: Entry, list: Vec<Entry>, new: bool) -> impl IntoView {
    let name = file_name(&entry.path);
    let (opened, entered) = (entry.clone(), entry.clone());
    let (pointed, clicked) = (entry.clone(), entry.clone());
    let (around, again) = (list.clone(), list);
    let id = entry.id;
    view! {
        <button
            class="card"
            class:picked=move || state.picked.with(|p| p.as_ref().is_some_and(|p| p.id == id))
            on:contextmenu=move |e| crate::menu::open(state.menu, &e, &pointed)
            title=name.clone()
            on:click=move |_| state.picked.set(Some(clicked.clone()))
            on:dblclick=move |_| {
                state.queue.set(around.clone());
                state.show(opened.clone(), "Player")
            }
            on:keydown=move |e| {
                if e.key() == "Enter" {
                    e.prevent_default();
                    state.queue.set(again.clone());
                    state.show(entered.clone(), "Player")
                }
            }
        >
            <Poster id=entry.id seconds=entry.seconds favorite=entry.favorite />
            {new.then(|| view! { <span class="new-tag">"New"</span> })}
            <span class="tile-name">{stem(&entry.path)}</span>
            <span class="tile-game">{entry.game}</span>
        </button>
    }
}

fn cards(state: State, list: Vec<Entry>, most: usize, new: bool) -> impl IntoView {
    list.iter()
        .take(most)
        .cloned()
        .map(|entry| view! { <Card state=state entry=entry list=list.clone() new=new /> })
        .collect_view()
}

#[component]
pub fn Home(state: State) -> impl IntoView {
    let recent = RwSignal::new(remembered());
    let waiting = RwSignal::new(Vec::<Entry>::new());
    let vault = RwSignal::new(Vec::<Entry>::new());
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
            let kept = clips("Vault").await.unwrap_or_default();
            if ticket.get_value() != mine {
                return;
            }
            // An unreachable library keeps showing what was there before.
            if let Ok(all) = all {
                if recent.get_untracked() != all {
                    remember(&all[..all.len().min(200)]);
                    // The action bar never stays on a clip that has gone.
                    if state.screen.get_untracked() == "Home"
                        && state.picked.with_untracked(|p| {
                            p.as_ref().is_some_and(|p| {
                                !all.iter()
                                    .chain(kept.iter())
                                    .any(|e| e.id == p.id && e.path == p.path)
                            })
                        })
                    {
                        state.picked.set(None);
                    }
                    recent.set(all);
                }
                loaded.set(true);
            }
            waiting.set(new);
            vault.set(kept);
            state.opening.set(false);
        });
    });
    let few = Memo::new(move |_| recent.with(|r| r.len() <= FEW));
    // The row at the top: new clips, or the latest ones when nothing is new.
    let top = Memo::new(move |_| {
        let new = waiting.get();
        if few.get() || new.is_empty() {
            recent.with(|r| r.iter().take(FRESH).cloned().collect::<Vec<_>>())
        } else {
            new
        }
    });
    let rest = Memo::new(move |_| {
        let shown = top.with(|t| t.iter().take(FRESH).map(|e| e.id).collect::<Vec<_>>());
        recent.with(|r| {
            r.iter()
                .filter(|e| !shown.contains(&e.id))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let any_new = move || !waiting.with(Vec::is_empty);

    view! {
        <div class="page home" class:few=move || few.get()>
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
            <section class="shelf latest" hidden=move || top.with(Vec::is_empty)>
                <div class="shelf-head">
                    <h3>
                        {move || {
                            if few.get() {
                                "Your clips"
                            } else if any_new() {
                                "New"
                            } else {
                                "Latest"
                            }
                        }}
                    </h3>
                    <span class="muted">
                        {move || {
                            let n = waiting.with(Vec::len);
                            if n == 0 { String::new() } else { n.to_string() }
                        }}
                    </span>
                    <span class="rule"></span>
                    <button
                        class="primary"
                        data-test="home-review"
                        hidden=move || !any_new()
                        on:click=move |_| state.screen.set("Review")
                    >
                        "Sort them"
                    </button>
                </div>
                <div class="cards">
                    {move || cards(state, top.get(), FRESH, any_new() && !few.get())}
                </div>
            </section>
            <section class="shelf" hidden=move || rest.with(Vec::is_empty) && !few.get()>
                <div class="shelf-head">
                    <h3>"Library"</h3>
                    <span class="muted">{move || recent.with(Vec::len)}</span>
                    <span class="rule"></span>
                    <button data-test="nav-Library" on:click=move |_| see_all(state, "All")>
                        "See all"
                    </button>
                </div>
                <div class="cards small">{move || cards(state, rest.get(), LIBRARY, false)}</div>
            </section>
            <section class="shelf" hidden=move || recent.with(Vec::is_empty)>
                <div class="shelf-head">
                    <h3>"Vault"</h3>
                    <span class="muted">
                        {move || {
                            let n = vault.with(Vec::len);
                            if n == 0 { "Empty".to_owned() } else { n.to_string() }
                        }}
                    </span>
                    <span class="rule"></span>
                    <button data-test="nav-Vault" on:click=move |_| see_all(state, "Vault")>
                        "See all"
                    </button>
                </div>
                <p class="vault-empty" hidden=move || !vault.with(Vec::is_empty)>
                    "Move a clip to the Vault to keep it safe."
                </p>
                <div class="cards tiny">{move || cards(state, vault.get(), VAULT, false)}</div>
            </section>
        </div>
    }
}
