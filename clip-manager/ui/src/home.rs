//! The first screen: the newest video, anything waiting for review and the recent days.
use super::*;
use crate::gallery::{Entry, Poster};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{day_label, duration, file_name, request, stem};
use serde_json::json;

const PER_DAY: usize = 8;

async fn clips(view: &str) -> Result<Vec<Entry>, String> {
    let found = request("browse", json!({ "view": view, "query": "" })).await?;
    serde_wasm_bindgen::from_value(found).map_err(|e| e.to_string())
}

/// One clip as a card: used here and nowhere that needs virtual scrolling.
#[component]
fn Card(state: State, entry: Entry, order: usize) -> impl IntoView {
    let name = file_name(&entry.path);
    let opened = entry.clone();
    view! {
        <button
            class="card"
            style=format!("animation-delay:{}ms", 80 + order * 45)
            title=name.clone()
            on:click=move |_| state.show(opened.clone(), "Player")
        >
            <Poster id=entry.id seconds=entry.seconds favorite=entry.favorite />
            <span class="tile-name">{name.clone()}</span>
            <span class="tile-game">{entry.game}</span>
        </button>
    }
}

#[component]
fn Hero(state: State, entry: Entry) -> impl IntoView {
    let poster = RwSignal::new(String::new());
    let id = entry.id;
    spawn_local(async move {
        if let Ok(image) = request("thumbnail", json!({ "id": id, "large": true })).await {
            poster.try_set(image.as_string().unwrap_or_default());
        }
    });
    let watch = entry.clone();
    let trim = entry.clone();
    let details = [
        entry.game.clone(),
        day_label(&entry.day),
        duration(entry.seconds),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let vault = move |_| {
        spawn_local(async move {
            let result = request("manage", json!({"id": id, "action": "vault", "value": ""})).await;
            state.toast.set(match result {
                Ok(_) => "Copied to the Vault.".into(),
                Err(e) => e,
            });
            state.changed();
        })
    };
    view! {
        <section class="hero">
            {move || {
                let image = poster.get();
                (!image.is_empty()).then(|| view! { <img alt="" src=image /> })
            }}
            <div class="hero-bar">
                <div class="hero-text">
                    <span class="eyebrow">"Latest video"</span>
                    <h2>{stem(&entry.path)}</h2>
                    <span class="muted">{details}</span>
                </div>
                <button
                    class="primary"
                    data-test="hero-watch"
                    on:click=move |_| state.show(watch.clone(), "Player")
                >
                    <Icon name="play" />
                    "Watch"
                </button>
                <button on:click=move |_| state.show(trim.clone(), "Editor")>
                    <Icon name="trim" />
                    "Trim"
                </button>
                <button on:click=vault>
                    <Icon name="vault" />
                    "Add to Vault"
                </button>
            </div>
        </section>
    }
}

#[component]
pub fn Home(state: State) -> impl IntoView {
    let recent = RwSignal::new(Vec::<Entry>::new());
    let waiting = RwSignal::new(0usize);
    let loaded = RwSignal::new(false);
    let ticket = StoredValue::new(0u32);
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
            let new = clips("New").await.map(|v| v.len()).unwrap_or(0);
            if ticket.get_value() != mine {
                return;
            }
            if let Ok(mut all) = all {
                all.truncate(200);
                if recent.get_untracked() != all {
                    recent.set(all);
                }
                loaded.set(true);
            }
            waiting.set(new);
        });
    });
    // The newest two days, each as a shelf.
    let shelves = move || {
        let mut shelves: Vec<(String, Vec<Entry>)> = Vec::new();
        for entry in recent.get() {
            let label = day_label(&entry.day);
            let same = shelves.last().is_some_and(|(day, _)| *day == label);
            if !same {
                if shelves.len() == 2 {
                    break;
                }
                shelves.push((label, Vec::new()));
            }
            if let Some((_, list)) = shelves.last_mut() {
                list.push(entry);
            }
        }
        shelves
    };
    let latest = Memo::new(move |_| recent.with(|r| r.first().cloned()));

    view! {
        <div class="page home">
            <Show when=move || loaded.get() && recent.with(Vec::is_empty)>
                <div class="empty">
                    <Icon name="clips" />
                    <h3>"No videos yet"</h3>
                    <p>
                        {move || {
                            if state.remote.get() {
                                "Check that Clipdeck is open on the streaming PC."
                            } else {
                                "Save a replay into a watched folder and it will appear here."
                            }
                        }}
                    </p>
                </div>
            </Show>
            {move || latest.get().map(|entry| view! { <Hero state=state entry=entry /> })}
            <button
                class="banner"
                data-test="home-review"
                hidden=move || waiting.get() == 0
                on:click=move |_| state.screen.set("Review")
            >
                <span class="banner-count">{waiting}</span>
                <span class="banner-text">
                    <strong>"New videos to look through"</strong>
                    <span class="muted">"Keep, delete or Vault each one"</span>
                </span>
                <span class="banner-go">"Start review"</span>
            </button>
            {move || {
                shelves()
                    .into_iter()
                    .map(|(day, list)| {
                        let total = list.len();
                        view! {
                            <section class="shelf">
                                <div class="shelf-head">
                                    <h3>{day}</h3>
                                    <span class="muted">
                                        {if total == 1 {
                                            "1 video".to_owned()
                                        } else {
                                            format!("{total} videos")
                                        }}
                                    </span>
                                    <button
                                        class="quiet"
                                        on:click=move |_| {
                                            state.tab.set("All".into());
                                            state.screen.set("Library")
                                        }
                                    >
                                        "See all"
                                    </button>
                                </div>
                                <div class="cards">
                                    {list
                                        .into_iter()
                                        .take(PER_DAY)
                                        .enumerate()
                                        .map(|(order, entry)| {
                                            view! { <Card state=state entry=entry order=order /> }
                                        })
                                        .collect_view()}
                                </div>
                            </section>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}
