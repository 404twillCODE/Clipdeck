use super::*;
use crate::icons::Icon;
use crate::state::State;
use crate::util::{day_label, duration, file_name, request};
use leptos::leptos_dom::helpers::TimeoutHandle;
use serde::{Deserialize, Serialize};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=["window","__TAURI__","core"],js_name=convertFileSrc)]
    fn convert_file_src(path: &str) -> String;
}

thread_local! {
    /// Where Linux's web view finds files on this PC; empty elsewhere.
    static MEDIA_BASE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}
/// Asks once, at start, for the address Linux plays videos from.
pub fn find_media_base() {
    if !crate::util::linux() {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        if let Some(base) = crate::util::call("media_base")
            .await
            .ok()
            .and_then(|v| v.as_string())
            .filter(|b| !b.is_empty())
        {
            MEDIA_BASE.with(|slot| *slot.borrow_mut() = Some(base));
        }
    });
}

/// Goes up whenever the library changes.
static CHANGES: AtomicU32 = AtomicU32::new(0);
pub fn files_changed() {
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

/// A file on this PC, or a video already addressed on another computer. Trimming puts a
/// different video under the same name, so after any change the cached one is skipped.
pub fn file_url(path: &str) -> String {
    let local = MEDIA_BASE.with(|base| base.borrow().clone());
    let address = if path.starts_with("http://clipdeck.localhost/")
        || path.starts_with("http://127.0.0.1:")
    {
        path.to_owned()
    } else if let Some(base) = local {
        // Linux: the web view only streams video from an http address (media_server.rs).
        let escaped = js_sys::encode_uri_component(path)
            .as_string()
            .unwrap_or_default();
        format!("{base}/file{}", escaped.replace("%2F", "/"))
    } else {
        convert_file_src(path)
    };
    match CHANGES.load(Ordering::Relaxed) {
        0 => address,
        changes => format!("{address}?v={changes}"),
    }
}

/// Heights in pixels. screen.css uses the same numbers for `.grid` and `.group-heading`.
const ROW: usize = 204;
const HEADER: usize = 36;
const TILE_WIDTH: i32 = 232;
const GAP: i32 = 16;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub struct Entry {
    pub id: i64,
    pub path: String,
    pub favorite: bool,
    pub day: String,
    pub game: String,
    pub seconds: i64,
}
#[derive(Serialize)]
pub struct Id {
    pub id: i64,
}
/// Asks for something the player can play, converting first where it has to.
#[derive(Serialize)]
pub struct Play {
    pub id: i64,
    pub prepare: bool,
}
#[derive(Serialize)]
pub struct Change {
    pub id: i64,
    pub action: String,
    pub value: String,
}
#[derive(Serialize)]
struct Browse {
    view: String,
    query: String,
}
#[derive(Clone, PartialEq)]
struct TileRow {
    first: usize,
    count: usize,
    top: usize,
    header: Option<String>,
}
impl TileRow {
    fn height(&self) -> usize {
        ROW + if self.header.is_some() { HEADER } else { 0 }
    }
}

fn group_name(e: &Entry, by_game: bool) -> &str {
    if by_game {
        &e.game
    } else {
        &e.day
    }
}

fn group_label(e: &Entry, by_game: bool) -> String {
    if by_game {
        if e.game.is_empty() {
            "Unknown game".to_owned()
        } else {
            e.game.clone()
        }
    } else {
        day_label(&e.day)
    }
}

fn rows(entries: &[Entry], columns: usize, by_game: bool) -> Vec<TileRow> {
    let mut rows = Vec::new();
    let mut pos = 0;
    let mut top = 0;
    while pos < entries.len() {
        let group = group_name(&entries[pos], by_game);
        let mut end = pos + 1;
        while end < entries.len() && group_name(&entries[end], by_game) == group {
            end += 1;
        }
        let mut header = Some(group_label(&entries[pos], by_game));
        while pos < end {
            let row = TileRow {
                first: pos,
                count: columns.max(1).min(end - pos),
                top,
                header: header.take(),
            };
            pos += row.count;
            top += row.height();
            rows.push(row);
        }
    }
    rows
}

#[component]
fn GameLabel(game: String) -> impl IntoView {
    let (icon, set_icon) = signal(None::<String>);
    let name = game.clone();
    if !name.is_empty() {
        spawn_local(async move {
            if let Ok(v) = request("game_icon", serde_json::json!({ "game": name })).await {
                set_icon.try_set(v.as_string());
            }
        });
    }
    view! {
        <span class="tile-game">
            {move || icon.get().map(|src| view! { <img width="14" height="14" alt="" src=src /> })}
            {game}
        </span>
    }
}

#[component]
pub fn Poster(id: i64, seconds: i64, favorite: bool) -> impl IntoView {
    let (src, set_src) = signal(String::new());
    let (failed, set_failed) = signal(false);
    // A tall clip is shown whole instead of cropped to the tile.
    let (tall, set_tall) = signal(false);
    spawn_local(async move {
        match request("thumbnail", Id { id }).await {
            Ok(value) => {
                set_src.try_set(value.as_string().unwrap_or_default());
            }
            Err(_) => {
                set_failed.try_set(true);
            }
        }
    });
    let (over, set_over) = signal(false);
    let (preview, set_preview) = signal(String::new());
    let enter = move |_| {
        set_over.set(true);
        if preview.get_untracked().is_empty() {
            spawn_local(async move {
                if let Ok(v) = request("playback", Id { id }).await {
                    set_preview.try_set(file_url(&v.as_string().unwrap_or_default()));
                }
            });
        }
    };
    view! {
        <div
            class="poster"
            class:loading=move || src.get().is_empty() && !failed.get()
            class:tall=move || tall.get()
            on:mouseenter=enter
            on:mouseleave=move |_| set_over.set(false)
        >
            <Show when=move || failed.get()>
                <span class="thumbnail-error">"Preview unavailable"</span>
            </Show>
            {move || {
                let img = src.get();
                (!img.is_empty())
                    .then(|| {
                        view! {
                            <img
                                alt=""
                                src=img
                                on:load=move |e| {
                                    use wasm_bindgen::JsCast;
                                    if let Some(i) = e
                                        .target()
                                        .and_then(|t| t.dyn_into::<web_sys::HtmlImageElement>().ok())
                                    {
                                        set_tall.try_set(i.natural_height() > i.natural_width());
                                    }
                                }
                            />
                        }
                    })
            }}
            <Show when=move || over.get() && !preview.get().is_empty()>
                <video
                    muted
                    preload="metadata"
                    src=preview
                    on:mousemove=move |e| {
                        use wasm_bindgen::JsCast;
                        if let Some(v) = e
                            .target()
                            .and_then(|t| t.dyn_into::<web_sys::HtmlVideoElement>().ok())
                        {
                            if v.duration().is_finite() && !v.seeking() {
                                let fraction = e.offset_x() as f64
                                    / v.client_width().max(1) as f64;
                                v.set_current_time(v.duration() * fraction.clamp(0.0, 0.99));
                            }
                        }
                    }
                ></video>
            </Show>
            {favorite
                .then(|| view! { <span class="favorite-mark"><Icon name="star" /></span> })}
            {(seconds > 0).then(|| view! { <span class="badge">{duration(seconds)}</span> })}
        </div>
    }
}

#[component]
fn Tile(
    entry: Entry,
    batch: RwSignal<Vec<i64>>,
    current: RwSignal<Option<Entry>>,
    status: RwSignal<String>,
    mode: RwSignal<&'static str>,
    queue: RwSignal<Vec<Entry>>,
    around: Memo<Vec<Entry>>,
    menu: RwSignal<crate::menu::Open>,
) -> impl IntoView {
    let id = entry.id;
    let name = file_name(&entry.path);
    let (opened, entered) = (entry.clone(), entry.clone());
    let pointed = entry.clone();
    let watch = move |entry: Entry| {
        queue.set(around.get_untracked());
        mode.set("Player");
        current.set(Some(entry))
    };
    let again = watch;
    view! {
        <article
            on:contextmenu=move |e| crate::menu::open(menu, &e, &pointed)
            class="tile"
            class:picked=move || batch.with(|v| v.contains(&id))
            class:active=move || current.with(|c| c.as_ref().is_some_and(|c| c.id == id))
            draggable="true"
            on:dragstart=move |e| {
                e.prevent_default();
                spawn_local(async move {
                    if let Err(error) = request("drag_clip", Id { id }).await {
                        status.set(error);
                    }
                })
            }
        >
            <input
                class="select"
                type="checkbox"
                aria-label=format!("Select {name}")
                prop:checked=move || batch.with(|v| v.contains(&id))
                on:change=move |_| {
                    batch
                        .update(|v| {
                            if v.contains(&id) {
                                v.retain(|n| *n != id)
                            } else {
                                v.push(id)
                            }
                        })
                }
            />
            <button
                class="open"
                title=name.clone()
                // While clips are ticked, a click ticks; otherwise it plays.
                on:click=move |_| {
                    if batch.with_untracked(Vec::is_empty) {
                        watch(opened.clone())
                    } else {
                        batch
                            .update(|v| {
                                if v.contains(&id) {
                                    v.retain(|n| *n != id)
                                } else {
                                    v.push(id)
                                }
                            })
                    }
                }
                on:keydown=move |e| {
                    if e.key() == "Enter" {
                        e.prevent_default();
                        again(entered.clone())
                    }
                }
            >
                <Poster id=id seconds=entry.seconds favorite=entry.favorite />
                <span class="tile-text">
                    <span class="tile-name">{name.clone()}</span>
                    <GameLabel game=entry.game />
                </span>
            </button>
        </article>
    }
}

#[component]
pub fn Gallery(state: State) -> impl IntoView {
    let filter = state.tab;
    let query = RwSignal::new(String::new());
    let game = RwSignal::new(String::new());
    // A game picked on Home applies once the library is shown.
    Effect::new(move |_| {
        let wanted = state.wanted_game.get();
        if !wanted.is_empty() && state.screen.get() == "Library" {
            game.set(wanted);
            state.wanted_game.set(String::new());
        }
    });
    let by_game = RwSignal::new(false);
    let status = state.toast;
    let batch = RwSignal::new(Vec::<i64>::new());
    let current = state.open;
    let mode = state.mode;
    let remote = state.remote.read_only();
    let items = RwSignal::new(Vec::<Entry>::new());
    let categories = RwSignal::new(Vec::<String>::new());
    let latest_request = StoredValue::new(0u32);

    let refresh = Callback::new(move |()| {
        let ticket = latest_request.get_value() + 1;
        latest_request.set_value(ticket);
        let args = Browse {
            view: filter.get_untracked(),
            query: query.get_untracked(),
        };
        spawn_local(async move {
            let result = request("browse", args).await.and_then(|v| {
                serde_wasm_bindgen::from_value::<Vec<Entry>>(v).map_err(|e| e.to_string())
            });
            // A slower, older search must not replace a newer one.
            if latest_request.get_value() != ticket {
                return;
            }
            match result {
                Ok(found) => {
                    let chosen = game.get_untracked();
                    if !chosen.is_empty()
                        && !found.is_empty()
                        && !found.iter().any(|e| e.game == chosen)
                    {
                        game.set(String::new());
                    }
                    batch.update(|ids| ids.retain(|id| found.iter().any(|e| e.id == *id)));
                    items.set(found);
                }
                Err(e) => status.set(e),
            }
        });
    });

    let shown = Memo::new(move |_| {
        let chosen = game.get();
        items.with(|all| {
            all.iter()
                .filter(|e| chosen.is_empty() || e.game == chosen)
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let shown = Memo::new(move |_| {
        let mut list = shown.get();
        if by_game.get() {
            // Stable, so each game stays newest first.
            list.sort_by(|a, b| a.game.cmp(&b.game));
        }
        list
    });
    let games = Memo::new(move |_| {
        items.with(|all| {
            let mut names: Vec<String> = all
                .iter()
                .filter(|e| !e.game.is_empty())
                .map(|e| e.game.clone())
                .collect();
            names.sort();
            names.dedup();
            names.truncate(8);
            names
        })
    });

    let viewport = NodeRef::<leptos::html::Div>::new();
    let scroll = RwSignal::new(0usize);
    let columns = RwSignal::new(4usize);
    let visible = RwSignal::new(8usize);
    let measure = move || {
        if let Some(el) = viewport.get_untracked() {
            let width = el.client_width() - GAP;
            if width > 0 {
                let fit = ((width + GAP) / (TILE_WIDTH + GAP)).max(1) as usize;
                if columns.get_untracked() != fit {
                    columns.set(fit);
                }
                scroll.set(el.scroll_top().max(0) as usize);
                let rows = el.client_height().max(0) as usize / ROW + 3;
                if visible.get_untracked() != rows {
                    visible.set(rows);
                }
            }
        }
    };
    let remeasure = move || leptos::prelude::request_animation_frame(measure);
    let resize = window_event_listener(leptos::ev::resize, move |_| measure());
    on_cleanup(move || resize.remove());

    let layout = Memo::new(move |_| shown.with(|v| rows(v, columns.get(), by_game.get())));
    let first = Memo::new(move |_| {
        layout.with(|all| {
            all.partition_point(|r| r.top <= scroll.get())
                .saturating_sub(1)
        })
    });
    let to_top = move || {
        if let Some(el) = viewport.get_untracked() {
            el.set_scroll_top(0);
        }
        scroll.set(0);
    };

    // Tiles animate in when the view changes, never while scrolling.
    let entering = RwSignal::new(true);
    let entrance = StoredValue::new(0u32);
    let enter = move || {
        // Off for a frame first, or an animation already on would not start again.
        entering.set(false);
        entrance.update_value(|n| *n += 1);
        let mine = entrance.get_value();
        leptos::prelude::request_animation_frame(move || {
            entering.try_set(true);
        });
        set_timeout(
            move || {
                if entrance.try_get_value() == Some(mine) {
                    entering.try_set(false);
                }
            },
            Duration::from_millis(800),
        );
    };
    // Closing a clip brings the grid back in.
    Effect::new(move |was_open: Option<bool>| {
        let open = current.with(Option::is_some);
        if was_open == Some(true) && !open && state.screen.get_untracked() == "Library" {
            enter();
        }
        open
    });
    Effect::new(move |_| {
        filter.track();
        game.set(String::new());
        batch.set(Vec::new());
        to_top();
        enter();
        refresh.run(());
    });
    // New videos, deletes and renames anywhere in the app show up here.
    Effect::new(move |_| {
        state.revision.track();
        if state.screen.get() != "Library" {
            return;
        }
        refresh.run(());
        spawn_local(async move {
            if let Ok(found) = crate::util::call("categories").await {
                if let Ok(names) = serde_wasm_bindgen::from_value::<Vec<String>>(found) {
                    if categories.get_untracked() != names {
                        categories.set(names);
                    }
                }
            }
        });
    });
    Effect::new(move |_| {
        if state.screen.get() == "Library" {
            enter();
            remeasure();
        }
    });
    Effect::new(move |_| {
        current.track();
        remeasure();
    });
    // Bulk actions only ever apply to clips from the game that is on screen.
    Effect::new(move |_| {
        game.track();
        batch.set(Vec::new());
    });
    let pending = StoredValue::new(None::<TimeoutHandle>);
    let search = move |text: String| {
        query.set(text);
        if let Some(handle) = pending.get_value() {
            handle.clear();
        }
        pending.set_value(
            set_timeout_with_handle(
                move || {
                    to_top();
                    refresh.run(());
                },
                Duration::from_millis(200),
            )
            .ok(),
        );
    };

    let bulk_value = RwSignal::new(String::new());
    let confirm_delete = RwSignal::new(false);
    Effect::new(move |_| {
        batch.with(Vec::is_empty);
        confirm_delete.set(false);
    });
    let working = RwSignal::new(false);
    let bulk = move |action: &'static str| {
        // A second click while this runs must not start it again.
        if working.get_untracked() {
            return;
        }
        working.set(true);
        confirm_delete.set(false);
        let ids = batch.get_untracked();
        let text = if action == "delete" {
            "bulk".to_owned()
        } else {
            bulk_value.get_untracked()
        };
        spawn_local(async move {
            let mut done = 0;
            for id in ids {
                let result = if action == "favorite" {
                    request("favorite", Id { id }).await
                } else {
                    let change = Change {
                        id,
                        action: action.into(),
                        value: text.replace("{n:3}", &format!("{:03}", done + 1)),
                    };
                    request("manage", change).await
                };
                if let Err(e) = result {
                    status.set(format!("{done} completed. {e}"));
                    refresh.run(());
                    working.set(false);
                    return;
                }
                done += 1;
                batch.update(|v| v.retain(|n| *n != id));
            }
            state.changed();
            status.set(format!("{done} completed."));
            working.set(false);
        });
    };

    let count = move || {
        let n = shown.with(Vec::len);
        match n {
            0 => String::new(),
            1 => "1 video".to_owned(),
            n => format!("{n} videos"),
        }
    };
    let visible_rows = move || {
        let grouped = by_game.get();
        let width = columns.get();
        layout.with(|all| {
            shown.with(|entries| {
                all.iter()
                    .skip(first.get())
                    .take(visible.get())
                    .map(|row| {
                        let tiles = entries[row.first..row.first + row.count].to_vec();
                        // Rows keep their DOM nodes until something they show changes.
                        let key = tiles.iter().fold(
                            format!("{grouped}|{width}|{:?}", row.header),
                            |key, e| {
                                format!("{key}|{}:{}:{}:{}", e.id, e.favorite, e.seconds, e.path)
                            },
                        );
                        (key, row.header.clone(), tiles)
                    })
                    .collect::<Vec<_>>()
            })
        })
    };
    let space_above = move || layout.with(|all| all.get(first.get()).map_or(0, |r| r.top));
    let space_below = move || {
        layout.with(|all| {
            let end = all.last().map_or(0, |r| r.top + r.height());
            all.get(first.get() + visible.get())
                .map_or(0, |r| end - r.top)
        })
    };
    let current_group = move || {
        if scroll.get() == 0 {
            return String::new();
        }
        let index = layout.with(|all| all.get(first.get()).map(|r| r.first));
        index
            .and_then(|i| shown.with(|v| v.get(i).map(|e| group_label(e, by_game.get()))))
            .unwrap_or_default()
    };
    let empty_text = move || {
        if !query.get().is_empty() {
            ("No matches", "Try a different name, game or tag.")
        } else {
            match filter.get().as_str() {
                "Favorites" => ("No favorites yet", "Star a clip and it will show up here."),
                "Vault" => (
                    "The Vault is empty",
                    "Move a clip to the Vault to keep it safe.",
                ),
                _ if filter.get() != "All" => (
                    "Nothing here yet",
                    "Videos sorted into this category will show up here.",
                ),
                _ if remote.get() => (
                    "Nothing to show",
                    "Keep Clipdeck open on the computer that has your clips.",
                ),
                _ => (
                    "No clips yet",
                    "Save a replay into a watched folder and it will appear here.",
                ),
            }
        }
    };

    let tabs = move || {
        let mut list = vec![("All".to_owned(), "All".to_owned())];
        list.extend(
            categories
                .get()
                .into_iter()
                .map(|name| (format!("cat:{name}"), name)),
        );
        list.push(("Vault".to_owned(), "Vault".to_owned()));
        list.push(("Favorites".to_owned(), "Favorites".to_owned()));
        list
    };

    view! {
        <div class="library">
            <aside class="folders" aria-label="Folders">
                {move || {
                    tabs()
                        .into_iter()
                        .map(|(value, label)| {
                            let pressed = value.clone();
                            let test = format!("view-{label}");
                            view! {
                                <button
                                    data-test=test
                                    aria-pressed=move || (filter.get() == pressed).to_string()
                                    on:click=move |_| filter.set(value.clone())
                                >
                                    <span class="folder-mark"></span>
                                    {label}
                                </button>
                            }
                        })
                        .collect_view()
                }}
            </aside>
            <section class="browser" class:selecting=move || !batch.with(Vec::is_empty)>
                <header class="toolbar">
                    <button class="chip" data-test="back-home" on:click=move |_| state.screen.set("Home")>
                        "Home"
                    </button>
                    <h2>
                        {move || {
                            let tab = filter.get();
                            match tab.strip_prefix("cat:") {
                                Some(name) => name.to_owned(),
                                None if tab == "All" => "All clips".to_owned(),
                                None => tab,
                            }
                        }}
                    </h2>
                    <span class="count">{count}</span>
                    <button
                        class="chip"
                        data-test="group-games"
                        aria-pressed=move || by_game.get().to_string()
                        on:click=move |_| {
                            to_top();
                            by_game.update(|b| *b = !*b);
                            enter();
                        }
                    >
                        "Group by game"
                    </button>
                    <button
                        class="chip"
                        data-test="all-games"
                        on:click=move |_| state.screen.set("Games")
                    >
                        "Games"
                    </button>
                    <div class="search">
                        <Icon name="search" />
                        <input
                            data-test="search"
                            aria-label="Search clips"
                            placeholder="Filter this view"
                            prop:value=query
                            on:input=move |e| search(event_target_value(&e))
                        />
                    </div>
                    <button
                        class="icon-button"
                        data-test="refresh"
                        aria-label="Refresh"
                        title="Refresh"
                        on:click=move |_| {
                            to_top();
                            refresh.run(())
                        }
                    >
                        <Icon name="refresh" />
                    </button>
                </header>
                <div
                    class="chips"
                    hidden=move || games.with(|g| g.len() < 2)
                >
                    <button
                        class="chip"
                        aria-pressed=move || game.with(String::is_empty).to_string()
                        on:click=move |_| {
                            to_top();
                            game.set(String::new())
                        }
                    >
                        "All games"
                    </button>
                    {move || {
                        games
                            .get()
                            .into_iter()
                            .map(|name| {
                                let label = name.clone();
                                let pressed = name.clone();
                                view! {
                                    <button
                                        class="chip"
                                        aria-pressed=move || (game.get() == pressed).to_string()
                                        on:click=move |_| {
                                            to_top();
                                            game.set(name.clone())
                                        }
                                    >
                                        {label}
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                </div>
                <div class="current-group">{current_group}</div>
                <div
                    class="scroll-grid"
                    class:entering=entering
                    node_ref=viewport
                    on:scroll=move |_| measure()
                >
                    <Show when=move || shown.with(Vec::is_empty)>
                        <div class="empty">
                            <Icon name="clips" />
                            <h3>{move || empty_text().0}</h3>
                            <p>{move || empty_text().1}</p>
                        </div>
                    </Show>
                    <div style:height=move || format!("{}px", space_above())></div>
                    <For
                        each=visible_rows
                        key=|row| row.0.clone()
                        children=move |(_, header, tiles)| {
                            let width = tiles.len();
                            view! {
                                {header.map(|label| view! { <div class="group-heading">{label}</div> })}
                                <div
                                    class="grid"
                                    data-count=width
                                    style:grid-template-columns=move || {
                                        format!("repeat({},minmax(0,1fr))", columns.get())
                                    }
                                >
                                    {tiles
                                        .into_iter()
                                        .map(|entry| {
                                            view! {
                                                <Tile
                                                    entry=entry
                                                    batch=batch
                                                    current=current
                                                    status=status
                                                    mode=mode
                                                    queue=state.queue
                                                    around=shown
                                                    menu=state.menu
                                                />
                                            }
                                        })
                                        .collect_view()}
                                </div>
                            }
                        }
                    />
                    <div style:height=move || format!("{}px", space_below())></div>
                </div>
            </section>
            <Show when=move || !batch.with(Vec::is_empty)>
                <div class="bulk">
                    <strong>{move || format!("{} selected", batch.with(Vec::len))}</strong>
                    <input
                        aria-label="Name, category or tag for the selected clips"
                        placeholder="Name, category or tag"
                        bind:value=bulk_value
                    />
                    {[
                        ("rename", "Rename"),
                        ("category", "Move"),
                        ("tag", "Tag"),
                        ("vault", "Vault"),
                        ("favorite", "Favorite"),
                    ]
                        .map(|(action, label)| {
                            view! { <button on:click=move |_| bulk(action)>{label}</button> }
                        })}
                    <button
                        class="danger"
                        on:click=move |_| {
                            if confirm_delete.get_untracked() {
                                bulk("delete")
                            } else {
                                confirm_delete.set(true)
                            }
                        }
                    >
                        {move || if confirm_delete.get() { "Delete forever?" } else { "Delete" }}
                    </button>
                    <button
                        class="icon-button"
                        aria-label="Clear selection"
                        on:click=move |_| batch.set(Vec::new())
                    >
                        <Icon name="close" />
                    </button>
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_keep_days_separate_and_account_for_headers() {
        let clips: Vec<_> = ["today", "today", "today", "yesterday"]
            .into_iter()
            .enumerate()
            .map(|(i, day)| Entry {
                id: i as i64,
                path: format!("{i}.mp4"),
                favorite: false,
                day: day.into(),
                game: "Game".into(),
                seconds: 4,
            })
            .collect();
        let by_date = rows(&clips, 2, false);
        assert_eq!(
            by_date
                .iter()
                .map(|r| (r.first, r.count, r.top))
                .collect::<Vec<_>>(),
            [(0, 2, 0), (2, 1, 240), (3, 1, 444)]
        );
        assert_eq!(by_date[2].header.as_deref(), Some("yesterday"));
        assert_eq!(rows(&clips, 2, true).len(), 2);
        assert!(rows(&[], 4, false).is_empty());
    }
}
