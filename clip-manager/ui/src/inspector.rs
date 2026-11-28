//! The selected clip: player, details and trimming.
use super::*;
use crate::gallery::{file_url, Change, Entry, Id};
use crate::icons::Icon;
use crate::util::{clock, day_label, duration, file_name, request, stem, tidy};
use serde::Serialize;

#[derive(Serialize)]
struct Export {
    id: i64,
    start: f64,
    end: f64,
    mode: String,
}
#[derive(Serialize)]
struct ExportStatus {
    cancel: bool,
}
/// Shortest selection the trim handles allow, in seconds.
const MIN_TRIM: f64 = 0.1;

#[component]
pub fn Inspector(
    current: RwSignal<Option<Entry>>,
    mode: RwSignal<&'static str>,
    screen: ReadSignal<&'static str>,
    status: RwSignal<String>,
    refresh: Callback<()>,
    remote: ReadSignal<bool>,
) -> impl IntoView {
    let id = Memo::new(move |_| current.with(|c| c.as_ref().map_or(0, |e| e.id)));
    let entry = move || current.get();
    // Safe after an await: the Inspector, and `id` with it, may have been closed.
    let still_open = move |chosen: i64| {
        current.try_with_untracked(|c| c.as_ref().is_some_and(|e| e.id == chosen)) == Some(true)
    };
    let name = move || entry().map(|e| file_name(&e.path)).unwrap_or_default();

    let player = NodeRef::<leptos::html::Div>::new();
    let video = NodeRef::<leptos::html::Video>::new();
    let url = RwSignal::new(String::new());
    let audio = RwSignal::new(Vec::<String>::new());
    let interval = RwSignal::new(None::<f64>);
    let playing = RwSignal::new(false);
    let muted = RwSignal::new(false);
    let time = RwSignal::new(0.0f64);
    let length = RwSignal::new(0.0f64);
    let start = RwSignal::new(0.0f64);
    let end = RwSignal::new(0.0f64);

    let new_name = RwSignal::new(String::new());
    // Deleting cannot be undone, so the button asks for a second click.
    let confirm_delete = RwSignal::new(false);
    let tag = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());

    // A different clip resets the player. Renaming the open clip only moves its file.
    let path = Memo::new(move |_| current.with(|c| c.as_ref().map(|e| e.path.clone())));
    Effect::new(move |_| {
        let chosen = id.get();
        let Some(file) = path.get() else { return };
        new_name.set(stem(&file));
        confirm_delete.set(false);
        url.set(String::new());
        audio.set(Vec::new());
        interval.set(None);
        playing.set(false);
        time.set(0.0);
        length.set(0.0);
        start.set(0.0);
        end.set(0.0);
        spawn_local(async move {
            match request("playback", Id { id: chosen }).await {
                Ok(v) if still_open(chosen) => {
                    url.set(file_url(&v.as_string().unwrap_or_default()))
                }
                Ok(_) => {}
                Err(e) => status.set(e),
            }
            if let Ok(v) = request("frame_interval", Id { id: chosen }).await {
                if still_open(chosen) {
                    interval.set(v.as_f64());
                }
            }
        });
    });
    Effect::new(move |_| {
        if !matches!(screen.get(), "Library" | "Editor") {
            if let Some(v) = video.get_untracked() {
                let _ = v.pause();
            }
        }
    });

    let sync = move || crate::mixer::sync(audio.get_untracked().len());
    let toggle = move || {
        if let Some(v) = video.get_untracked() {
            if v.paused() {
                let _ = v.play();
            } else {
                let _ = v.pause();
            }
        }
    };
    let seek = move |to: f64| {
        if let Some(v) = video.get_untracked() {
            let to = to.clamp(0.0, length.get_untracked().max(0.0));
            v.set_current_time(to);
            time.set(to);
        }
    };
    let skip = move |by: f64| {
        if let Some(v) = video.get_untracked() {
            seek(v.current_time() + by);
        }
    };
    let step = move |direction: f64| {
        if let (Some(v), Some(frame)) = (video.get_untracked(), interval.get_untracked()) {
            let _ = v.pause();
            seek(v.current_time() + direction * frame);
        } else {
            status.set("Frame rate unavailable.".into());
        }
    };
    let fullscreen = move || {
        if document().fullscreen_element().is_some() {
            document().exit_fullscreen();
        } else if let Some(el) = player.get_untracked() {
            let _ = el.request_fullscreen();
        }
    };
    let set_start = move |value: f64| {
        let limit = (end.get_untracked() - MIN_TRIM).max(0.0);
        start.set(value.clamp(0.0, limit));
    };
    let set_end = move |value: f64| {
        let floor = start.get_untracked() + MIN_TRIM;
        let top = length.get_untracked();
        end.set(value.clamp(floor.min(top), top));
    };
    let percent = move |value: f64| {
        if length.get() > 0.0 {
            value / length.get() * 100.0
        } else {
            0.0
        }
    };

    let mix = move |_| {
        let chosen = id.get_untracked();
        status.set("Preparing audio tracks...".into());
        spawn_local(async move {
            match request("track_mix", Id { id: chosen }).await.and_then(|v| {
                serde_wasm_bindgen::from_value::<Vec<String>>(v).map_err(|e| e.to_string())
            }) {
                Ok(paths) if still_open(chosen) => {
                    audio.set(paths.iter().map(|p| file_url(p)).collect());
                    status.set(String::new())
                }
                Ok(_) => {}
                Err(e) => status.set(e),
            }
        });
    };
    let manage = move |action: &'static str, value: String| {
        let change = Change {
            id: id.get_untracked(),
            action: action.into(),
            value,
        };
        // Release the file before it is moved.
        if action == "delete" {
            current.set(None);
        }
        if matches!(action, "clipboard" | "reveal" | "download") && remote.get_untracked() {
            status.set("Getting the video from the streaming PC...".into());
        }
        spawn_local(async move {
            match request("manage", change).await {
                Ok(v) => {
                    status.set(match action {
                        "delete" => "Deleted.".into(),
                        "rename" => "Renamed.".into(),
                        "category" => "Moved.".into(),
                        "tag" => "Tag added.".into(),
                        "marker" => "Marker added.".into(),
                        "vault" => "Copied to the Vault.".into(),
                        "clipboard" => "File copied.".into(),
                        "reveal" => String::new(),
                        "download" => tidy(&v.as_string().unwrap_or_default()),
                        _ => tidy(&v.as_string().unwrap_or_default()),
                    });
                    refresh.run(());
                }
                Err(e) => status.set(tidy(&e)),
            }
        });
    };
    let favorite = move |_| {
        let chosen = id.get_untracked();
        spawn_local(async move {
            match request("favorite", Id { id: chosen }).await {
                Ok(_) => {
                    current.update(|c| {
                        if let Some(e) = c.as_mut().filter(|e| e.id == chosen) {
                            e.favorite = !e.favorite;
                        }
                    });
                    refresh.run(());
                }
                Err(e) => status.set(e),
            }
        });
    };
    let export = move |kind: &'static str| {
        let args = Export {
            id: id.get_untracked(),
            start: start.get_untracked(),
            end: end.get_untracked(),
            mode: kind.into(),
        };
        status.set("Exporting...".into());
        spawn_local(async move {
            match request("export_clip", args).await {
                Ok(v) => {
                    status.set(tidy(&v.as_string().unwrap_or_default()));
                    refresh.run(());
                }
                Err(e) => status.set(tidy(&e)),
            }
        });
    };
    let progress = move |cancel: bool| {
        spawn_local(async move {
            match request("export_status", ExportStatus { cancel }).await {
                Ok(v) => status.set(tidy(&v.as_string().unwrap_or_default())),
                Err(e) => status.set(e),
            }
        });
    };

    let expanded = move || mode.get() != "Details";

    view! {
        <aside class="inspector" class:expanded=expanded class:editing=move || mode.get() == "Editor">
            <header class="inspector-head">
                <h3 title=name>{name}</h3>
                <Show when=expanded>
                    <div class="segmented">
                        <ModeTabs mode=mode />
                    </div>
                </Show>
                <button
                    class="icon-button"
                    data-test="close-inspector"
                    aria-label="Close"
                    title="Close"
                    on:click=move |_| current.set(None)
                >
                    <Icon name="close" />
                </button>
            </header>
            <Show when=move || !expanded()>
                <div class="segmented">
                    <ModeTabs mode=mode />
                </div>
            </Show>
            <div class="inspector-body stack">
                <div
                    class="player"
                    node_ref=player
                    tabindex="0"
                    on:keydown=move |e| {
                        match e.key().as_str() {
                            " " | "k" | "K" => toggle(),
                            "j" | "J" => skip(-5.0),
                            "l" | "L" => skip(5.0),
                            "ArrowLeft" => skip(-1.0),
                            "ArrowRight" => skip(1.0),
                            "," => step(-1.0),
                            "." => step(1.0),
                            "f" | "F" => fullscreen(),
                            _ => return,
                        }
                        e.prevent_default()
                    }
                >
                    <video
                        id="clip-player"
                        node_ref=video
                        preload="metadata"
                        src=url
                        prop:muted=move || muted.get() || !audio.with(Vec::is_empty)
                        on:click=move |_| toggle()
                        on:loadedmetadata=move |_| {
                            if let Some(v) = video.get_untracked() {
                                length.set(v.duration());
                                start.set(0.0);
                                end.set(v.duration());
                            }
                        }
                        on:timeupdate=move |_| {
                            if let Some(v) = video.get_untracked() {
                                time.set(v.current_time());
                            }
                            sync()
                        }
                        on:play=move |_| {
                            playing.set(true);
                            sync()
                        }
                        on:pause=move |_| {
                            playing.set(false);
                            sync()
                        }
                        on:seeking=move |_| sync()
                    ></video>
                    <div class="controls">
                        <button
                            class="icon-button"
                            data-test="play"
                            aria-label=move || if playing.get() { "Pause" } else { "Play" }
                            title="Play or pause (Space)"
                            on:click=move |_| toggle()
                        >
                            <Show when=move || playing.get() fallback=|| view! { <Icon name="play" /> }>
                                <Icon name="pause" />
                            </Show>
                        </button>
                        <button
                            class="icon-button extra"
                            aria-label="Previous frame"
                            title="Previous frame (,)"
                            on:click=move |_| step(-1.0)
                        >
                            <Icon name="back" />
                        </button>
                        <button
                            class="icon-button extra"
                            aria-label="Next frame"
                            title="Next frame (.)"
                            on:click=move |_| step(1.0)
                        >
                            <Icon name="forward" />
                        </button>
                        <input
                            type="range"
                            aria-label="Position"
                            min="0"
                            step="0.001"
                            max=move || length.get().to_string()
                            prop:value=move || time.get().to_string()
                            on:input=move |e| {
                                if let Ok(v) = event_target_value(&e).parse() {
                                    seek(v)
                                }
                            }
                        />
                        <span class="time">
                            {move || format!("{} / {}", clock(time.get()), clock(length.get()))}
                        </span>
                        <button
                            class="icon-button extra"
                            aria-label="Mute"
                            title="Mute"
                            disabled=move || !audio.with(Vec::is_empty)
                            on:click=move |_| muted.update(|m| *m = !*m)
                        >
                            <Show when=move || muted.get() fallback=|| view! { <Icon name="volume" /> }>
                                <Icon name="muted" />
                            </Show>
                        </button>
                        <button
                            class="icon-button"
                            aria-label="Full screen"
                            title="Full screen (F)"
                            on:click=move |_| fullscreen()
                        >
                            <Icon name="full" />
                        </button>
                    </div>
                </div>

                <div class="stack" hidden=expanded>
                    <div class="tools">
                        <button
                            data-test="favorite"
                            aria-pressed=move || entry().is_some_and(|e| e.favorite).to_string()
                            on:click=favorite
                        >
                            <Icon name="star" />
                            "Favorite"
                        </button>
                        <button on:click=move |_| manage("vault", String::new())>
                            <Icon name="vault" />
                            "To Vault"
                        </button>
                        <button on:click=move |_| manage("clipboard", String::new())>
                            <Icon name="copy" />
                            "Copy file"
                        </button>
                        <button on:click=move |_| manage("reveal", String::new())>
                            <Icon name="folder" />
                            "Show file"
                        </button>
                        <Show when=move || remote.get()>
                            <button on:click=move |_| manage("download", String::new())>
                                <Icon name="down" />
                                "Keep here"
                            </button>
                        </Show>
                    </div>
                    <dl class="facts">
                        <dt>"Game"</dt>
                        <dd>
                            {move || {
                                entry()
                                    .map(|e| e.game)
                                    .filter(|g| !g.is_empty())
                                    .unwrap_or_else(|| "Unknown".into())
                            }}
                        </dd>
                        <dt>"Date"</dt>
                        <dd>{move || entry().map(|e| day_label(&e.day)).unwrap_or_default()}</dd>
                        <dt>"Length"</dt>
                        <dd>{move || entry().map(|e| duration(e.seconds)).unwrap_or_default()}</dd>
                        <dt>"Folder"</dt>
                        <dd>
                            {move || {
                                entry()
                                    .map(|e| {
                                        let path = tidy(&e.path);
                                        path.rsplit_once('\\')
                                            .map_or(path.clone(), |(dir, _)| dir.to_owned())
                                    })
                                    .unwrap_or_default()
                            }}
                        </dd>
                    </dl>
                    <form on:submit=move |e| {
                        e.prevent_default();
                        manage("rename", new_name.get_untracked())
                    }>
                        <label class="field">"Name"<input bind:value=new_name /></label>
                        <button type="submit">"Rename"</button>
                    </form>
                    <form on:submit=move |e| {
                        e.prevent_default();
                        manage("tag", tag.get_untracked())
                    }>
                        <label class="field">
                            "Tag"<input placeholder="clutch, funny..." bind:value=tag />
                        </label>
                        <button type="submit">"Add"</button>
                    </form>
                    <form on:submit=move |e| {
                        e.prevent_default();
                        manage("category", category.get_untracked())
                    }>
                        <label class="field">
                            "Category folder"<input placeholder="Highlights" bind:value=category />
                        </label>
                        <button type="submit">"Move"</button>
                    </form>
                    <div class="row">
                        <button on:click=move |_| manage("marker", format!("{:.3}", time.get_untracked()))>
                            <Icon name="plus" />
                            {move || format!("Marker at {}", clock(time.get()))}
                        </button>
                        <button
                            class="danger"
                            data-test="delete"
                            on:click=move |_| {
                                if confirm_delete.get_untracked() {
                                    manage("delete", String::new())
                                } else {
                                    confirm_delete.set(true)
                                }
                            }
                            on:blur=move |_| confirm_delete.set(false)
                        >
                            <Icon name="trash" />
                            {move || if confirm_delete.get() { "Delete forever?" } else { "Delete" }}
                        </button>
                    </div>
                </div>

                <div class="row">
                    <button class="quiet" data-test="mix" on:click=mix>
                        <Icon name="volume" />
                        "Mix audio tracks"
                    </button>
                </div>
                <crate::mixer::Mixer paths=audio.read_only() />

                <div class="trim" hidden=move || mode.get() != "Editor">
                    <div class="trim-track">
                        <div
                            class="trim-region"
                            style:left=move || format!("{}%", percent(start.get()))
                            style:width=move || format!("{}%", percent(end.get() - start.get()))
                        ></div>
                        <div class="playhead" style:left=move || format!("{}%", percent(time.get()))></div>
                        <input
                            type="range"
                            data-test="trim-start"
                            aria-label="Trim start"
                            min="0"
                            step="0.001"
                            max=move || length.get().to_string()
                            prop:value=move || start.get().to_string()
                            on:input=move |e| {
                                if let Ok(v) = event_target_value(&e).parse() {
                                    set_start(v);
                                    seek(start.get_untracked());
                                }
                            }
                        />
                        <input
                            type="range"
                            data-test="trim-end"
                            aria-label="Trim end"
                            min="0"
                            step="0.001"
                            max=move || length.get().to_string()
                            prop:value=move || end.get().to_string()
                            on:input=move |e| {
                                if let Ok(v) = event_target_value(&e).parse() {
                                    set_end(v);
                                    seek(end.get_untracked());
                                }
                            }
                        />
                    </div>
                    <div class="trim-fields">
                        <label class="field">
                            "Start (seconds)"
                            <input
                                type="number"
                                min="0"
                                step="0.1"
                                prop:value=move || format!("{:.2}", start.get())
                                on:change=move |e| {
                                    if let Ok(v) = event_target_value(&e).parse() {
                                        set_start(v)
                                    }
                                }
                            />
                        </label>
                        <button on:click=move |_| set_start(time.get_untracked())>"Set start here"</button>
                        <label class="field">
                            "End (seconds)"
                            <input
                                type="number"
                                min="0"
                                step="0.1"
                                prop:value=move || format!("{:.2}", end.get())
                                on:change=move |e| {
                                    if let Ok(v) = event_target_value(&e).parse() {
                                        set_end(v)
                                    }
                                }
                            />
                        </label>
                        <button on:click=move |_| set_end(time.get_untracked())>"Set end here"</button>
                        <span class="selection time">
                            {move || format!("Selection {}", clock(end.get() - start.get()))}
                        </span>
                    </div>
                    <div class="row">
                        <button class="primary" on:click=move |_| export("trim")>"Save trim"</button>
                        <button
                            title="Re-encodes so the cut lands on the exact frame"
                            on:click=move |_| export("precise")
                        >
                            "Precise trim"
                        </button>
                        <span class="muted">"Export as"</span>
                        <button class="quiet" on:click=move |_| export("remux")>"MP4"</button>
                        <button class="quiet" on:click=move |_| export("vertical")>"Vertical 9:16"</button>
                        <button class="quiet" on:click=move |_| export("gif")>"GIF"</button>
                        <button class="quiet" on:click=move |_| export("webm")>"WebM"</button>
                        <span class="grow"></span>
                        <button class="quiet" on:click=move |_| progress(false)>"Progress"</button>
                        <button class="quiet" on:click=move |_| progress(true)>"Cancel export"</button>
                    </div>
                </div>
            </div>
        </aside>
    }
}

#[component]
fn ModeTabs(mode: RwSignal<&'static str>) -> impl IntoView {
    [
        ("Details", "Details"),
        ("Player", "Watch"),
        ("Editor", "Trim"),
    ]
    .map(|(value, label)| {
        view! {
            <button
                data-test=format!("mode-{value}")
                aria-pressed=move || (mode.get() == value).to_string()
                on:click=move |_| mode.set(value)
            >
                {label}
            </button>
        }
    })
}
