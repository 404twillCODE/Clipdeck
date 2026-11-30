//! One box to jump to a video or an action. Ctrl+K opens it.
use super::*;
use crate::gallery::Entry;
use crate::icons::Icon;
use crate::state::State;
use crate::util::{day_label, request, stem};
use serde_json::json;

#[derive(Clone, PartialEq)]
enum Target {
    Clip(Entry),
    Screen(&'static str),
    Setting(&'static str),
}

const ACTIONS: [(&str, Target); 7] = [
    ("Review new videos", Target::Screen("Review")),
    ("Open the library", Target::Screen("Library")),
    ("Change categories and folders", Target::Setting("Sorting")),
    ("Connect to OBS", Target::Setting("OBS")),
    ("Pair the gaming PC", Target::Setting("Companion")),
    ("Start with Windows", Target::Setting("Startup")),
    ("Undo, history and logs", Target::Setting("Activity")),
];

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

#[component]
pub fn Search(state: State, section: RwSignal<&'static str>) -> impl IntoView {
    let query = RwSignal::new(String::new());
    let clips = RwSignal::new(Vec::<Entry>::new());
    let chosen = RwSignal::new(0usize);
    let ticket = StoredValue::new(0u32);
    let input = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(el) = input.get() {
            let _ = el.focus();
        }
    });
    Effect::new(move |_| {
        let text = query.get();
        chosen.set(0);
        let mine = ticket.get_value() + 1;
        ticket.set_value(mine);
        spawn_local(async move {
            let (done, wait) = (ticket, mine);
            sleep(150).await;
            if done.try_get_value() != Some(wait) {
                return;
            }
            let found = request("browse", json!({"view": "All", "query": text}))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<Entry>>(v).map_err(|e| e.to_string())
                });
            if ticket.try_get_value() == Some(mine) {
                let mut found = found.unwrap_or_default();
                found.truncate(6);
                clips.set(found);
            }
        });
    });
    let results = Memo::new(move |_| {
        let text = query.get().to_lowercase();
        let mut list: Vec<(String, String, Target)> = clips
            .get()
            .into_iter()
            .map(|e| {
                let about = if e.game.is_empty() {
                    day_label(&e.day)
                } else {
                    e.game.clone()
                };
                (stem(&e.path), about, Target::Clip(e))
            })
            .collect();
        // The gaming PC has no sorting settings of its own.
        let remote = state.remote.get();
        list.extend(
            ACTIONS
                .iter()
                .filter(|(name, _)| name.to_lowercase().contains(&text))
                .filter(|(_, target)| {
                    !remote || !matches!(target, Target::Setting(s) if *s != "Activity")
                })
                .map(|(name, target)| ((*name).to_owned(), "Action".to_owned(), target.clone())),
        );
        list
    });
    let close = move || state.searching.set(false);
    let go = move |target: Target| {
        close();
        match target {
            Target::Clip(entry) => state.show(entry, "Player"),
            Target::Screen(name) => {
                state.open.set(None);
                state.screen.set(name);
            }
            Target::Setting(name) => {
                state.open.set(None);
                section.set(name);
                state.screen.set("Settings");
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
    view! {
        <div class="palette" on:click=move |_| close() on:keydown=keys>
            <div class="palette-box" on:click=|e| e.stop_propagation()>
                <div class="palette-input">
                    <Icon name="search" />
                    <input
                        node_ref=input
                        data-test="palette-input"
                        aria-label="Search clips and actions"
                        placeholder="Type a video, game or action"
                        on:input=move |e| query.set(event_target_value(&e))
                    />
                    <kbd>"Esc"</kbd>
                </div>
                <div class="palette-results">
                    {move || {
                        results
                            .get()
                            .into_iter()
                            .enumerate()
                            .map(|(n, (name, about, target))| {
                                view! {
                                    <button
                                        class="result"
                                        class:chosen=move || chosen.get() == n
                                        on:mouseenter=move |_| chosen.set(n)
                                        on:click=move |_| go(target.clone())
                                    >
                                        <span>{name}</span>
                                        <span class="muted">{about}</span>
                                    </button>
                                }
                            })
                            .collect_view()
                    }}
                    <Show when=move || results.with(Vec::is_empty)>
                        <p class="muted">"Nothing matches."</p>
                    </Show>
                </div>
            </div>
        </div>
    }
}
