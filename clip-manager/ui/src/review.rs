//! Go through newly sorted videos one at a time. Nothing is deleted until confirmed.
use super::*;
use crate::gallery::{file_url, Entry, Id, Play};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{day_label, duration, file_name, request, stem, tidy};
use serde_json::json;
use std::time::Duration;

/// Matches the length of the card's leaving animation in screen.css.
const LEAVE: u64 = 300;

async fn change(id: i64, action: &str, value: &str) -> Result<(), String> {
    request(
        "manage",
        json!({"id": id, "action": action, "value": value}),
    )
    .await
    .map(|_| ())
}

#[component]
pub fn Review(state: State) -> impl IntoView {
    let queue = RwSignal::new(Vec::<Entry>::new());
    let position = RwSignal::new(0usize);
    let loaded = RwSignal::new(false);
    let leaving = RwSignal::new("");
    // Sound is on each time; muting lasts while this screen is open.
    let muted = RwSignal::new(false);
    let sharing = RwSignal::new(false);
    let renaming = RwSignal::new(false);
    let favorite = RwSignal::new(false);
    let rename_box = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(el) = rename_box.get() {
            let _ = el.focus();
            el.select();
        }
    });
    let url = RwSignal::new(String::new());
    let full = RwSignal::new(false);
    let window_full = |on: bool| {
        spawn_local(async move {
            let _ = request("window_fullscreen", json!({ "on": on })).await;
        })
    };
    Effect::new(move |was: Option<bool>| {
        let on = full.get();
        if was.is_some_and(|was| was != on) {
            window_full(on);
        }
        on
    });
    on_cleanup(move || {
        if full.try_get_untracked() == Some(true) {
            window_full(false);
        }
    });
    let confirming = RwSignal::new(false);
    // `stay` keeps the same clip on screen after it was renamed or trimmed.
    let load = move |stay: Option<i64>| {
        spawn_local(async move {
            let found = request("browse", json!({"view": "New", "query": ""}))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<Entry>>(v).map_err(|e| e.to_string())
                });
            match found {
                Ok(mut found) => {
                    let marked = state.marked.get_untracked();
                    found.retain(|e| !marked.contains(&e.id));
                    // Gone through in the order they happened.
                    found.reverse();
                    let at = stay
                        .and_then(|id| found.iter().position(|e| e.id == id))
                        .unwrap_or(0);
                    queue.try_set(found);
                    position.try_set(at);
                }
                Err(e) => state.toast.set(e),
            }
            loaded.try_set(true);
        })
    };
    load(None);
    let current = Memo::new(move |_| queue.with(|q| q.get(position.get()).cloned()));
    Effect::new(move |_| {
        url.set(String::new());
        renaming.set(false);
        sharing.set(false);
        let Some(entry) = current.get() else { return };
        favorite.set(entry.favorite);
        let id = entry.id;
        spawn_local(async move {
            if let Ok(v) = request("playback", Play { id, prepare: true }).await {
                let same = current.try_get_untracked().flatten().map(|c| c.id) == Some(id);
                if same {
                    url.try_set(file_url(&v.as_string().unwrap_or_default()));
                }
            }
        });
    });

    let advance = move |how: &'static str| {
        leaving.set(how);
        if how != "bin" {
            confirming.set(false);
        }
        set_timeout(
            move || {
                if leaving.try_set("").is_none() {
                    position.try_update(|p| *p += 1);
                }
            },
            Duration::from_millis(LEAVE),
        );
    };
    let ready = move || leaving.get_untracked().is_empty() && current.get_untracked().is_some();
    let keep = move || {
        if !ready() {
            return;
        }
        let Some(entry) = current.get_untracked() else {
            return;
        };
        advance("keep");
        spawn_local(async move {
            if let Err(e) = change(entry.id, "tag", "reviewed").await {
                state.toast.set(tidy(&e));
            }
        });
    };
    let vault = move || {
        if !ready() {
            return;
        }
        let Some(entry) = current.get_untracked() else {
            return;
        };
        // On to the next clip at once; the move finishes on its own.
        advance("vault");
        spawn_local(async move {
            let name = stem(&entry.path);
            match change(entry.id, "vault", "").await {
                Ok(()) => {
                    let _ = change(entry.id, "tag", "reviewed").await;
                    state.toast.set(format!("{name} moved to Vault"));
                }
                Err(e) => state.toast.set(format!("{name} not moved. {}", tidy(&e))),
            }
        });
    };
    let mark = move || {
        if !ready() {
            return;
        }
        let Some(entry) = current.get_untracked() else {
            return;
        };
        state.marked.update(|m| m.push(entry.id));
        confirming.set(false);
        advance("bin");
    };
    let back = move || {
        if position.get_untracked() == 0 || !leaving.get_untracked().is_empty() {
            return;
        }
        position.update(|p| *p -= 1);
        if let Some(entry) = current.get_untracked() {
            state.marked.update(|m| m.retain(|id| *id != entry.id));
        }
    };
    let delete_marked = move |_| {
        if !confirming.get_untracked() {
            confirming.set(true);
            return;
        }
        confirming.set(false);
        let ids = state.marked.get_untracked();
        spawn_local(async move {
            let mut done = 0;
            let mut problem = None;
            for id in ids {
                match change(id, "delete", "bulk").await {
                    Ok(()) => {
                        done += 1;
                        state.marked.update(|m| m.retain(|n| *n != id));
                    }
                    // Still marked, so it can be tried again.
                    Err(e) => problem = Some(tidy(&e)),
                }
            }
            state.toast.set(match problem {
                Some(e) => format!("Deleted {done}. {e}"),
                None => format!("Deleted {done}."),
            });
            state.changed();
        });
    };
    let seen_all = move |_| {
        let ids: Vec<i64> = queue.with_untracked(|q| {
            q.iter()
                .skip(position.get_untracked())
                .map(|e| e.id)
                .collect()
        });
        queue.set(Vec::new());
        spawn_local(async move {
            for id in ids {
                let _ = change(id, "tag", "seen").await;
            }
            state.changed();
        });
    };

    // Opening a clip, or running out of them, ends full screen.
    Effect::new(move |_| {
        let ran_out = loaded.get() && current.with(Option::is_none);
        if full.get_untracked() && (ran_out || state.open.with(Option::is_some)) {
            full.set(false);
        }
    });

    // A clip opened from here may have been deleted or renamed.
    Effect::new(move |was_open: Option<bool>| {
        let open = state.open.with(Option::is_some);
        if was_open == Some(true) && !open {
            load(current.get_untracked().map(|e| e.id));
        }
        open
    });

    let toggle_favorite = move || {
        let Some(entry) = current.get_untracked() else {
            return;
        };
        spawn_local(async move {
            match request("favorite", Id { id: entry.id }).await {
                Ok(_) => {
                    favorite.try_update(|f| *f = !*f);
                }
                Err(e) => state.toast.set(tidy(&e)),
            }
        });
    };
    let rename = move |wanted: String| {
        renaming.set(false);
        let Some(entry) = current.get_untracked() else {
            return;
        };
        let wanted = wanted.trim().to_owned();
        if wanted.is_empty() || wanted == stem(&entry.path) {
            return;
        }
        spawn_local(async move {
            match change(entry.id, "rename", &wanted).await {
                Ok(()) => load(Some(entry.id)),
                Err(e) => state.toast.set(tidy(&e)),
            }
        });
    };
    let open_in = move |mode: &'static str| {
        let Some(entry) = current.get_untracked() else {
            return;
        };
        state.queue.set(queue.get_untracked());
        state.show(entry, mode)
    };
    let give = move |action: &'static str| {
        sharing.set(false);
        let Some(entry) = current.get_untracked() else {
            return;
        };
        if state.remote.get_untracked() {
            state
                .toast
                .set("Getting the video from the other computer...".into());
        }
        spawn_local(async move {
            match request(
                "manage",
                json!({"id": entry.id, "action": action, "value": ""}),
            )
            .await
            {
                Ok(v) => state.toast.set(match action {
                    "clipboard" => "File copied.".into(),
                    "download" => tidy(&v.as_string().unwrap_or_default()),
                    _ => String::new(),
                }),
                Err(e) => state.toast.set(tidy(&e)),
            }
        });
    };
    let copy_file = Callback::new(move |()| give("clipboard"));
    let save_file = Callback::new(move |()| {
        give(if state.remote.get_untracked() {
            "download"
        } else {
            "reveal"
        })
    });
    let close_share = Callback::new(move |()| sharing.set(false));
    let shared_name =
        Signal::derive(move || current.get().map(|e| stem(&e.path)).unwrap_or_default());

    let keys = window_event_listener(leptos::ev::keydown, move |e| {
        use wasm_bindgen::JsCast;
        // Search and the viewer take their keys first.
        if state.searching.get_untracked()
            || state.open.with_untracked(Option::is_some)
            || e.ctrl_key()
            || (crate::util::mac() && e.meta_key())
            || e.alt_key()
            || e.repeat()
        {
            return;
        }
        let typing = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| matches!(el.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA"));
        if typing {
            return;
        }
        if sharing.get_untracked() {
            if e.key() == "Escape" {
                sharing.set(false);
            }
            return;
        }
        match e.key().as_str() {
            "k" | "K" => keep(),
            "v" | "V" => vault(),
            "d" | "D" => mark(),
            "z" | "Z" => back(),
            "t" | "T" => open_in("Editor"),
            "f" | "F" => full.update(|f| *f = !*f),
            "Escape" if full.get_untracked() => full.set(false),
            "m" | "M" => muted.update(|m| *m = !*m),
            " " => {
                use wasm_bindgen::JsCast;
                if let Some(v) = document()
                    .get_element_by_id("review-player")
                    .and_then(|el| el.dyn_into::<web_sys::HtmlVideoElement>().ok())
                {
                    if v.paused() {
                        let _ = v.play();
                    } else {
                        let _ = v.pause();
                    }
                }
            }
            _ => return,
        }
        e.prevent_default()
    });
    on_cleanup(move || keys.remove());

    let total = move || queue.with(Vec::len);
    let done = move || position.get().min(total());

    view! {
        <div class="page review">
            <Show when=move || current.with(Option::is_some)>
                <div class="progress">
                    <span style:width=move || {
                        format!("{}%", done() * 100 / total().max(1))
                    }></span>
                </div>
                <div class="review-tools">
                    <button
                        class="round"
                        data-test="review-sound"
                        aria-label=move || if muted.get() { "Sound off" } else { "Sound on" }
                        title="Sound (M)"
                        on:click=move |_| muted.update(|m| *m = !*m)
                    >
                        {move || {
                            if muted.get() {
                                view! { <Icon name="muted" /> }.into_any()
                            } else {
                                view! { <Icon name="volume" /> }.into_any()
                            }
                        }}
                    </button>
                    <button
                        class="round star"
                        aria-label="Favorite"
                        title="Favorite"
                        aria-pressed=move || favorite.get().to_string()
                        on:click=move |_| toggle_favorite()
                    >
                        <Icon name="star" />
                    </button>
                    <button
                        class="round"
                        data-test="review-trim"
                        aria-label="Edit"
                        title="Edit (T)"
                        on:click=move |_| open_in("Editor")
                    >
                        <Icon name="trim" />
                    </button>
                    <button
                        class="round"
                        data-test="review-share"
                        aria-label="Share"
                        title="Share"
                        on:click=move |_| sharing.set(true)
                    >
                        <Icon name="share" />
                    </button>
                    <button
                        class="round"
                        aria-label="More"
                        title="Open with all controls"
                        on:click=move |_| open_in("Player")
                    >
                        <Icon name="more" />
                    </button>
                </div>
                <div
                    class="review-card"
                    class:keep=move || leaving.get() == "keep"
                    class:bin=move || leaving.get() == "bin"
                    class:vault=move || leaving.get() == "vault"
                >
                    {move || {
                        current
                            .get()
                            // Nothing plays behind an opened clip.
                            .filter(|_| state.open.with(Option::is_none))
                            .map(|entry| {
                                let name = file_name(&entry.path);
                                let facts = [
                                    entry.game.clone(),
                                    day_label(&entry.day),
                                    duration(entry.seconds),
                                ]
                                    .into_iter()
                                    .filter(|part| !part.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                let old = stem(&entry.path);
                                view! {
                                    <div class="review-in">
                                        <div class="review-title">
                                            <div>
                                                <Show
                                                    when=move || renaming.get()
                                                    fallback={
                                                        let old = old.clone();
                                                        let name = name.clone();
                                                        move || {
                                                            view! {
                                                                <button
                                                                    class="clip-name"
                                                                    data-test="review-rename"
                                                                    title=format!("{name}. Click to rename.")
                                                                    on:click=move |_| renaming.set(true)
                                                                >
                                                                    {old.clone()}
                                                                </button>
                                                            }
                                                        }
                                                    }
                                                >
                                                    <input
                                                        node_ref=rename_box
                                                        aria-label="Clip name"
                                                        value=old.clone()
                                                        on:keydown=move |e| {
                                                            e.stop_propagation();
                                                            match e.key().as_str() {
                                                                "Enter" => rename(event_target_value(&e)),
                                                                "Escape" => renaming.set(false),
                                                                _ => {}
                                                            }
                                                        }
                                                        on:blur=move |_| {
                                                            renaming.try_set(false);
                                                        }
                                                    />
                                                </Show>
                                                <span class="muted review-count">
                                                    {move || {
                                                        format!("{facts} · {} of {}", done() + 1, total())
                                                    }}
                                                </span>
                                            </div>
                                        </div>
                                        <crate::inspector::ReviewPlayer
                                            id=entry.id
                                            url=url
                                            muted=muted
                                            full=full
                                        />
                                    </div>
                                }
                            })
                    }}
                </div>
                <aside class="up-next" aria-label="Up next">
                    <h3>"Up next"</h3>
                    {move || {
                        let after = position.get() + 1;
                        queue
                            .with(|q| q.iter().skip(after).take(4).cloned().collect::<Vec<_>>())
                            .into_iter()
                            .map(|e| {
                                view! {
                                    <crate::gallery::Poster
                                        id=e.id
                                        seconds=e.seconds
                                        favorite=e.favorite
                                    />
                                }
                            })
                            .collect_view()
                    }}
                </aside>
                <div class="review-actions">
                    <button
                        class="big bin"
                        class:chosen=move || leaving.get() == "bin"
                        data-test="review-delete"
                        on:click=move |_| mark()
                    >
                        <Icon name="trash" />
                        "Delete"
                        <kbd>"D"</kbd>
                    </button>
                    <button
                        class="big safe"
                        class:chosen=move || leaving.get() == "vault"
                        data-test="review-vault"
                        on:click=move |_| vault()
                    >
                        <Icon name="vault" />
                        "Vault"
                        <kbd>"V"</kbd>
                    </button>
                    <button
                        class="big keeper"
                        class:chosen=move || leaving.get() == "keep"
                        data-test="review-keep"
                        on:click=move |_| keep()
                    >
                        <Icon name="check" />
                        "Keep"
                        <kbd>"K"</kbd>
                    </button>
                </div>
                <div class="review-foot">
                    <button class="quiet" hidden=move || position.get() == 0 on:click=move |_| back()>
                        "Go back one (Z)"
                    </button>
                    <button class="quiet" on:click=seen_all>"Mark the rest as seen"</button>
                </div>
            </Show>
            <Show when=move || loaded.get() && current.with(Option::is_none)>
                <div class="empty done">
                    <Icon name="check" />
                    <h3>"All caught up"</h3>
                    <p>"Newly sorted videos will wait here."</p>
                </div>
            </Show>
            <div class="marked" hidden=move || state.marked.with(Vec::is_empty)>
                <strong>
                    {move || {
                        let n = state.marked.with(Vec::len);
                        format!("{n} marked to delete. Nothing is removed yet.")
                    }}
                </strong>
                <button
                    class="danger"
                    data-test="review-confirm"
                    on:click=delete_marked
                    on:blur=move |_| confirming.set(false)
                >
                    {move || {
                        if confirming.get() { "Delete forever?" } else { "Delete them" }
                    }}
                </button>
                <button
                    class="quiet"
                    on:click=move |_| {
                        state.marked.set(Vec::new());
                        confirming.set(false);
                        load(None);
                    }
                >
                    "Keep them"
                </button>
            </div>
            <Show when=move || sharing.get()>
                <crate::share::Share
                    name=shared_name
                    remote=state.remote.read_only()
                    copy=copy_file
                    save=save_file
                    close=close_share
                />
            </Show>
        </div>
    }
}
