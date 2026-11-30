//! Go through newly sorted videos one at a time. Nothing is deleted until confirmed.
use super::*;
use crate::gallery::{file_url, Entry, Id};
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
    let muted = RwSignal::new(true);
    let url = RwSignal::new(String::new());
    let confirming = RwSignal::new(false);
    let load = move || {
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
                    queue.try_set(found);
                    position.try_set(0);
                }
                Err(e) => state.toast.set(e),
            }
            loaded.try_set(true);
        })
    };
    load();
    let current = Memo::new(move |_| queue.with(|q| q.get(position.get()).cloned()));
    Effect::new(move |_| {
        url.set(String::new());
        let Some(entry) = current.get() else { return };
        let id = entry.id;
        spawn_local(async move {
            if let Ok(v) = request("playback", Id { id }).await {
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
        // A large copy takes a while: no other choice until it is done.
        leaving.set("wait");
        state.toast.set("Copying to the Vault...".into());
        spawn_local(async move {
            // Only move on once the copy exists.
            match change(entry.id, "vault", "").await {
                Ok(()) => {
                    let _ = change(entry.id, "tag", "reviewed").await;
                    state.toast.set("Copied to the Vault.".into());
                    if leaving.try_get_untracked().is_some() {
                        advance("vault");
                    }
                }
                Err(e) => {
                    state.toast.set(tidy(&e));
                    leaving.try_set("");
                }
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

    // A clip opened from here may have been deleted or renamed.
    Effect::new(move |was_open: Option<bool>| {
        let open = state.open.with(Option::is_some);
        if was_open == Some(true) && !open {
            load();
        }
        open
    });

    let keys = window_event_listener(leptos::ev::keydown, move |e| {
        use wasm_bindgen::JsCast;
        // Search and the viewer take their keys first.
        if state.searching.get_untracked()
            || state.open.with_untracked(Option::is_some)
            || e.ctrl_key()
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
        match e.key().as_str() {
            "k" | "K" => keep(),
            "v" | "V" => vault(),
            "d" | "D" => mark(),
            "z" | "Z" => back(),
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
                <div class="review-count muted">
                    {move || format!("{} of {}", done() + 1, total())}
                    <button class="quiet" on:click=seen_all>"Mark the rest as seen"</button>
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
                                let opened = entry.clone();
                                view! {
                                    <div class="review-in">
                                        <video
                                            id="review-player"
                                            autoplay
                                            loop
                                            controls
                                            src=url
                                            prop:muted=move || muted.get()
                                        ></video>
                                        <div class="review-title">
                                            <div>
                                                <h2 title=name.clone()>{stem(&entry.path)}</h2>
                                                <span class="muted">{facts}</span>
                                            </div>
                                            <button
                                                class="quiet"
                                                on:click=move |_| muted.update(|m| *m = !*m)
                                            >
                                                {move || {
                                                    if muted.get() { "Turn sound on" } else { "Mute" }
                                                }}
                                            </button>
                                            <button
                                                class="quiet"
                                                on:click=move |_| {
                                                    state.queue.set(queue.get_untracked());
                                                    state.show(opened.clone(), "Player")
                                                }
                                            >
                                                "Open"
                                            </button>
                                        </div>
                                    </div>
                                }
                            })
                    }}
                </div>
                <div class="review-actions">
                    <button class="danger big" data-test="review-delete" on:click=move |_| mark()>
                        <Icon name="trash" />
                        "Delete"
                        <kbd>"D"</kbd>
                    </button>
                    <button class="big" data-test="review-vault" on:click=move |_| vault()>
                        <Icon name="vault" />
                        "Vault"
                        <kbd>"V"</kbd>
                    </button>
                    <button class="primary big" data-test="review-keep" on:click=move |_| keep()>
                        <Icon name="check" />
                        "Keep"
                        <kbd>"K"</kbd>
                    </button>
                </div>
                <button class="quiet" hidden=move || position.get() == 0 on:click=move |_| back()>
                    "Go back one (Z)"
                </button>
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
                        load();
                    }
                >
                    "Keep them"
                </button>
            </div>
        </div>
    }
}
