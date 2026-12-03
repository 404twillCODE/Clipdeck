//! Looking for a newer version, and installing it with one press.
use super::*;
use crate::state::State;
use crate::util::{call, tidy};

#[derive(serde::Deserialize)]
struct Answer {
    current: String,
    available: Option<String>,
}

async fn ask() -> Result<Answer, String> {
    let value = call("check_update").await?;
    serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())
}

/// Quietly at start and every few hours: only a newer version is worth mentioning.
pub fn look(state: State) {
    let once = move || {
        spawn_local(async move {
            if let Ok(answer) = ask().await {
                state.update.set(answer.available);
            }
        });
    };
    once();
    if let Ok(timer) = set_interval_with_handle(once, std::time::Duration::from_secs(3 * 60 * 60)) {
        on_cleanup(move || timer.clear());
    }
}

/// Asks once for each new version. Saying later leaves the button in the title bar.
#[component]
pub fn Prompt(state: State) -> impl IntoView {
    let later = RwSignal::new(None::<String>);
    let wanted = move || {
        state
            .update
            .get()
            .filter(|version| later.get().as_ref() != Some(version))
    };
    view! {
        <Show when=move || wanted().is_some() && !state.opening.get()>
            <div class="update-ask" role="dialog" aria-label="Update available">
                <strong>
                    {move || {
                        format!("Clipdeck {} is ready", state.update.get().unwrap_or_default())
                    }}
                </strong>
                <span class="muted">"Update now? Clipdeck restarts when it is done."</span>
                <div class="row">
                    <button class="primary" data-test="update-yes" on:click=move |_| {
                        later.set(state.update.get_untracked());
                        install(state)
                    }>"Update"</button>
                    <button class="quiet" on:click=move |_| later.set(state.update.get_untracked())>
                        "Later"
                    </button>
                </div>
            </div>
        </Show>
    }
}

fn check(state: State, said: RwSignal<String>) {
    said.set("Looking...".into());
    spawn_local(async move {
        let text = match ask().await {
            Ok(answer) => {
                let text = match &answer.available {
                    Some(version) => format!("Version {version} is ready."),
                    None => format!("Version {} is up to date.", answer.current),
                };
                state.update.set(answer.available);
                text
            }
            Err(e) => tidy(&e),
        };
        said.try_set(text);
    });
}

pub fn install(state: State) {
    state.toast.set("Downloading the update...".into());
    spawn_local(async move {
        if let Err(e) = call("install_update").await {
            state.toast.set(tidy(&e));
        }
    });
}

#[component]
pub fn Panel(state: State) -> impl IntoView {
    let said = RwSignal::new(String::new());
    view! {
        <div class="panel">
            <h3>"Updates"</h3>
            <p class="muted">
                "Updates come from GitHub. Press Update, allow it, and Clipdeck reopens. Computers you leave on older versions keep working."
            </p>
            <p data-test="update-status">{said}</p>
            <div class="row">
                <button data-test="check-update" on:click=move |_| check(state, said)>
                    "Check for updates"
                </button>
                <button
                    class="primary"
                    hidden=move || state.update.with(Option::is_none)
                    on:click=move |_| install(state)
                >
                    "Update now"
                </button>
            </div>
            <History />
        </div>
    }
}

#[derive(Clone, serde::Deserialize)]
struct Version {
    version: String,
    date: String,
    text: String,
}

#[derive(serde::Deserialize)]
struct News {
    versions: Vec<Version>,
}

/// Text with **bold** parts.
fn words(text: &str) -> impl IntoView {
    text.split("**")
        .enumerate()
        .map(|(n, part)| {
            let part = part.to_owned();
            if n % 2 == 1 {
                view! { <strong>{part}</strong> }.into_any()
            } else {
                part.into_any()
            }
        })
        .collect_view()
}

/// Paragraphs and bullet lists, as the notes are written.
fn written(text: &str) -> impl IntoView {
    text.split(
        "

",
    )
    .map(|block| {
        let lines: Vec<&str> = block.lines().collect();
        if lines.iter().all(|l| l.starts_with("- ")) {
            let items = lines
                .iter()
                .map(|l| view! { <li>{words(&l[2..])}</li> })
                .collect_view();
            view! { <ul>{items}</ul> }.into_any()
        } else {
            view! { <p>{words(&lines.join(" "))}</p> }.into_any()
        }
    })
    .collect_view()
}

fn heading(v: &Version) -> String {
    if v.date.is_empty() {
        format!("Version {}", v.version)
    } else {
        format!("Version {}, {}", v.version, v.date)
    }
}

/// Once after an update: what changed, one version at a time, newest first.
#[component]
pub fn WhatsNew(state: State) -> impl IntoView {
    let news = RwSignal::new(Vec::<Version>::new());
    let at = RwSignal::new(0usize);
    spawn_local(async move {
        if let Ok(value) = call("whats_new").await {
            if let Ok(found) = serde_wasm_bindgen::from_value::<News>(value) {
                news.try_set(found.versions);
            }
        }
    });
    let close = move || {
        news.set(Vec::new());
        spawn_local(async move {
            let _ = call("notes_seen").await;
        });
    };
    let count = move || news.with(Vec::len);
    let page = move || news.with(|all| all.get(at.get()).cloned());
    let escape = window_event_listener(leptos::ev::keydown, move |event| {
        if event.key() == "Escape" && news.with_untracked(|all| !all.is_empty()) {
            close();
        }
    });
    on_cleanup(move || escape.remove());
    view! {
        <Show when=move || count() != 0 && !state.opening.get()>
            <div class="whats-new" role="dialog" aria-label="What is new" data-test="whats-new">
                <div class="whats-new-head">
                    <h3>"What's new in Clipdeck"</h3>
                    <button class="quiet" aria-label="Close" data-test="whats-new-close"
                        on:click=move |_| close()>"X"</button>
                </div>
                {move || page().map(|v| view! {
                    <h4 data-test="whats-new-version">{heading(&v)}</h4>
                    <div class="notes">{written(&v.text)}</div>
                })}
                <div class="whats-new-foot">
                    <div class="pager" hidden=move || { count() < 2 }>
                        <button data-test="whats-new-newer" disabled=move || at.get() == 0
                            on:click=move |_| at.update(|n| *n = n.saturating_sub(1))>"Newer"</button>
                        <span class="muted" data-test="whats-new-count">
                            {move || format!("{} of {}", at.get() + 1, count())}
                        </span>
                        <button data-test="whats-new-older" disabled=move || { at.get() + 1 >= count() }
                            on:click=move |_| at.update(|n| *n += 1)>"Older"</button>
                    </div>
                    <button class="primary" data-test="whats-new-ok" on:click=move |_| close()>"Got it"</button>
                </div>
            </div>
        </Show>
    }
}

/// Every version's notes, in Settings.
#[component]
fn History() -> impl IntoView {
    let all = RwSignal::new(Vec::<Version>::new());
    let shown = RwSignal::new(false);
    let open = move |_| {
        shown.update(|s| *s = !*s);
        if all.with(Vec::is_empty) {
            spawn_local(async move {
                if let Ok(value) = call("patch_notes").await {
                    if let Ok(found) = serde_wasm_bindgen::from_value::<Vec<Version>>(value) {
                        all.try_set(found);
                    }
                }
            });
        }
    };
    view! {
        <div class="row">
            <button data-test="patch-notes" on:click=open>
                {move || if shown.get() { "Hide patch notes" } else { "Patch notes" }}
            </button>
        </div>
        <Show when=move || shown.get()>
            <div class="notes" data-test="patch-notes-list">
                <For
                    each=move || all.get()
                    key=|v| v.version.clone()
                    children=|v| {
                        view! {
                            <h4>{heading(&v)}</h4>
                            {written(&v.text)}
                        }
                    }
                />
            </div>
        </Show>
    }
}
