//! The selected clip, filling the window: watching, trimming and details.
use super::*;
use crate::gallery::{file_url, Change, Entry, Id};
use crate::icons::Icon;
use crate::util::{clock, day_label, duration, file_name, request, stem, tidy};
use serde::{Deserialize, Serialize};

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
const SPEEDS: [&str; 5] = ["0.25", "0.5", "1", "1.5", "2"];

/// Where the picture sits inside the video, leaving out black bars.
#[derive(Clone, Copy, Deserialize)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Size and position for the video element so the chosen part fits, or covers, the stage.
fn placement(stage: (f64, f64), video: (f64, f64), area: Option<Area>, fill: bool) -> String {
    let area = area.unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        w: video.0,
        h: video.1,
    });
    if stage.0 <= 0.0 || stage.1 <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return "width:100%;height:100%".to_owned();
    }
    let across = stage.0 / area.w;
    let down = stage.1 / area.h;
    let scale = if fill {
        across.max(down)
    } else {
        across.min(down)
    };
    format!(
        "width:{:.1}px;height:{:.1}px;left:{:.1}px;top:{:.1}px",
        video.0 * scale,
        video.1 * scale,
        (stage.0 - area.w * scale) / 2.0 - area.x * scale,
        (stage.1 - area.h * scale) / 2.0 - area.y * scale,
    )
}

#[component]
pub fn Inspector(
    current: RwSignal<Option<Entry>>,
    mode: RwSignal<&'static str>,
    status: RwSignal<String>,
    refresh: Callback<()>,
    remote: ReadSignal<bool>,
    searching: ReadSignal<bool>,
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

    let speed = RwSignal::new(String::from("1"));
    let volume = RwSignal::new(1.0f64);
    let looping = RwSignal::new(false);
    let zoom = RwSignal::new(String::from("auto"));
    let area = RwSignal::new(None::<Area>);
    let natural = RwSignal::new((0.0f64, 0.0f64));
    let room = RwSignal::new((0.0f64, 0.0f64));
    let strip = RwSignal::new(Vec::<String>::new());
    // Playing just the trim selection stops at its end.
    let previewing = RwSignal::new(false);
    let stage = NodeRef::<leptos::html::Div>::new();
    let measure = move || {
        if let Some(el) = stage.try_get_untracked().flatten() {
            let size = (f64::from(el.client_width()), f64::from(el.client_height()));
            if size.0 > 0.0 {
                room.try_set(size);
            }
        }
    };
    // Layout changes settle a moment after the signal that caused them.
    let remeasure = move || {
        leptos::prelude::request_animation_frame(measure);
        set_timeout(measure, std::time::Duration::from_millis(250));
    };
    Effect::new(move |_| {
        mode.track();
        audio.track();
        remeasure();
    });
    let resized = window_event_listener(leptos::ev::resize, move |_| remeasure());
    on_cleanup(move || resized.remove());
    let full_changed = window_event_listener(
        leptos::ev::Custom::new("fullscreenchange"),
        move |_: web_sys::Event| {
            let on = document().fullscreen_element().is_some();
            spawn_local(async move {
                let _ = request("window_fullscreen", serde_json::json!({ "on": on })).await;
            });
            remeasure();
        },
    );
    on_cleanup(move || {
        full_changed.remove();
        if document().fullscreen_element().is_some() {
            document().exit_fullscreen();
        }
        spawn_local(async move {
            let _ = request("window_fullscreen", serde_json::json!({ "on": false })).await;
        });
    });
    let asked_strip = StoredValue::new(0i64);
    Effect::new(move |_| {
        let chosen = id.get();
        if mode.get() != "Editor" || asked_strip.get_value() == chosen {
            return;
        }
        asked_strip.set_value(chosen);
        spawn_local(async move {
            let frames = request("filmstrip", Id { id: chosen }).await.and_then(|v| {
                serde_wasm_bindgen::from_value::<Vec<String>>(v).map_err(|e| e.to_string())
            });
            if let Ok(frames) = frames {
                if still_open(chosen) {
                    strip.set(frames);
                }
            }
        });
    });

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
        area.set(None);
        natural.set((0.0, 0.0));
        strip.set(Vec::new());
        previewing.set(false);
        speed.set("1".into());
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
    let play_selection = move || {
        if let Some(v) = video.get_untracked() {
            seek(start.get_untracked());
            previewing.set(true);
            let _ = v.play();
        }
    };
    let set_speed = move |value: String| {
        if let (Some(v), Ok(rate)) = (video.get_untracked(), value.parse::<f64>()) {
            v.set_playback_rate(rate);
        }
        speed.set(value);
    };
    let asked_area = StoredValue::new(0i64);
    Effect::new(move |_| {
        let chosen = id.get();
        if zoom.get() == "original" || asked_area.get_value() == chosen {
            return;
        }
        asked_area.set_value(chosen);
        spawn_local(async move {
            let found = request("crop_detect", Id { id: chosen })
                .await
                .and_then(|v| serde_wasm_bindgen::from_value::<Area>(v).map_err(|e| e.to_string()));
            if let Ok(found) = found {
                if still_open(chosen) {
                    area.set(Some(found));
                }
            }
        });
    });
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
    let nudge = move |direction: f64, at_start: bool| {
        if at_start {
            set_start(start.get_untracked() + direction * 0.1);
            seek(start.get_untracked());
        } else {
            set_end(end.get_untracked() + direction * 0.1);
            seek(end.get_untracked());
        }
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

    let keys = window_event_listener(leptos::ev::keydown, move |e| {
        use wasm_bindgen::JsCast;
        // The search box takes its keys first.
        if searching.get_untracked() {
            return;
        }
        let typing = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| matches!(el.tag_name().as_str(), "INPUT" | "SELECT" | "TEXTAREA"));
        if e.key() == "Escape" {
            if document().fullscreen_element().is_some() {
                document().exit_fullscreen();
            } else if typing {
                if let Some(field) = e
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    let _ = field.blur();
                }
            } else {
                current.set(None);
            }
            return;
        }
        if typing || e.ctrl_key() || e.alt_key() {
            return;
        }
        match e.key().as_str() {
            " " | "k" | "K" => toggle(),
            "j" | "J" => skip(-5.0),
            "l" | "L" => skip(5.0),
            "ArrowLeft" => skip(-1.0),
            "ArrowRight" => skip(1.0),
            "," => step(-1.0),
            "." => step(1.0),
            "f" | "F" => fullscreen(),
            "i" | "I" => set_start(time.get_untracked()),
            "o" | "O" => set_end(time.get_untracked()),
            _ => return,
        }
        e.prevent_default()
    });
    on_cleanup(move || keys.remove());
    let video_style = move || {
        let choice = zoom.get();
        let crop = (choice != "original").then(|| area.get()).flatten();
        placement(room.get(), natural.get(), crop, choice == "fill")
    };

    view! {
        <aside class="inspector viewer" class:editing=move || mode.get() == "Editor">
            <header class="inspector-head">
                <button
                    class="icon-button"
                    data-test="close-inspector"
                    aria-label="Back"
                    title="Back (Esc)"
                    on:click=move |_| current.set(None)
                >
                    <Icon name="close" />
                </button>
                <h3 title=name>{name}</h3>
                <button
                    class="quiet"
                    data-test="favorite"
                    aria-pressed=move || entry().is_some_and(|e| e.favorite).to_string()
                    on:click=favorite
                >
                    <Icon name="star" />
                    "Favorite"
                </button>
                <button class="quiet" on:click=move |_| manage("vault", String::new())>
                    <Icon name="vault" />
                    "Vault"
                </button>
                <button class="quiet" on:click=move |_| manage("clipboard", String::new())>
                    <Icon name="copy" />
                    "Copy file"
                </button>
                <Show when=move || remote.get()>
                    <button class="quiet" on:click=move |_| manage("download", String::new())>
                        <Icon name="down" />
                        "Keep here"
                    </button>
                </Show>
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
                <button
                    class="quiet"
                    data-test="mode-Details"
                    aria-pressed=move || (mode.get() == "Details").to_string()
                    on:click=move |_| {
                        mode.set(if mode.get_untracked() == "Details" { "Player" } else { "Details" })
                    }
                >
                    <Icon name="info" />
                    "Details"
                </button>
            </header>
            <div class="viewer-body" class:with-side=move || mode.get() == "Details">
                <div class="viewer-main">
                    <div class="player" node_ref=player>
                        <div
                            class="stage"
                            node_ref=stage
                            on:click=move |_| toggle()
                            on:dblclick=move |_| fullscreen()
                        >
                            <video
                                id="clip-player"
                                node_ref=video
                                preload="auto"
                                autoplay
                                src=url
                                style=video_style
                                prop:muted=move || muted.get() || !audio.with(Vec::is_empty)
                                prop:loop=move || looping.get()
                                on:loadedmetadata=move |_| {
                                    if let Some(v) = video.get_untracked() {
                                        length.set(v.duration());
                                        start.set(0.0);
                                        end.set(v.duration());
                                        natural
                                            .set((
                                                f64::from(v.video_width()),
                                                f64::from(v.video_height()),
                                            ));
                                        v.set_volume(volume.get_untracked());
                                        remeasure();
                                    }
                                }
                                on:timeupdate=move |_| {
                                    if let Some(v) = video.get_untracked() {
                                        time.set(v.current_time());
                                        if previewing.get_untracked()
                                            && v.current_time() >= end.get_untracked()
                                        {
                                            previewing.set(false);
                                            let _ = v.pause();
                                        }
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
                                on:ratechange=move |_| sync()
                            ></video>
                        </div>
                        <div class="controls">
                            <input
                                type="range"
                                class="scrubber"
                                aria-label="Position"
                                min="0"
                                step="0.001"
                                max=move || length.get().to_string()
                                prop:value=move || time.get().to_string()
                                on:input=move |e| {
                                    if let Ok(v) = event_target_value(&e).parse() {
                                        previewing.set(false);
                                        seek(v)
                                    }
                                }
                            />
                            <div class="control-row">
                                <button
                                    class="icon-button"
                                    data-test="play"
                                    aria-label=move || if playing.get() { "Pause" } else { "Play" }
                                    title="Play or pause (Space)"
                                    on:click=move |_| toggle()
                                >
                                    <Show
                                        when=move || playing.get()
                                        fallback=|| view! { <Icon name="play" /> }
                                    >
                                        <Icon name="pause" />
                                    </Show>
                                </button>
                                <button
                                    class="quiet"
                                    title="Back 5 seconds (J)"
                                    on:click=move |_| skip(-5.0)
                                >
                                    "-5s"
                                </button>
                                <button
                                    class="quiet"
                                    title="Forward 5 seconds (L)"
                                    on:click=move |_| skip(5.0)
                                >
                                    "+5s"
                                </button>
                                <button
                                    class="icon-button"
                                    title="Previous frame (,)"
                                    on:click=move |_| step(-1.0)
                                >
                                    <Icon name="back" />
                                </button>
                                <button
                                    class="icon-button"
                                    title="Next frame (.)"
                                    on:click=move |_| step(1.0)
                                >
                                    <Icon name="forward" />
                                </button>
                                <span class="time">
                                    {move || {
                                        format!("{} / {}", clock(time.get()), clock(length.get()))
                                    }}
                                </span>
                                <span class="grow"></span>
                                <div class="seg-group" role="group" aria-label="Speed">
                                    {SPEEDS
                                        .map(|value| {
                                            view! {
                                                <button
                                                    class="seg"
                                                    data-test=format!("speed-{value}")
                                                    aria-pressed=move || {
                                                        (speed.get() == value).to_string()
                                                    }
                                                    on:click=move |_| set_speed(value.to_owned())
                                                >
                                                    {format!("{value}x")}
                                                </button>
                                            }
                                        })}
                                </div>
                                <div class="seg-group" role="group" aria-label="Zoom">
                                    {[("auto", "No bars"), ("original", "Original"), ("fill", "Fill")]
                                        .map(|(value, label)| {
                                            view! {
                                                <button
                                                    class="seg"
                                                    data-test=format!("zoom-{value}")
                                                    aria-pressed=move || {
                                                        (zoom.get() == value).to_string()
                                                    }
                                                    on:click=move |_| zoom.set(value.to_owned())
                                                >
                                                    {label}
                                                </button>
                                            }
                                        })}
                                </div>
                                <button
                                    class="icon-button"
                                    title="Mute"
                                    disabled=move || !audio.with(Vec::is_empty)
                                    on:click=move |_| muted.update(|m| *m = !*m)
                                >
                                    <Show
                                        when=move || muted.get()
                                        fallback=|| view! { <Icon name="volume" /> }
                                    >
                                        <Icon name="muted" />
                                    </Show>
                                </button>
                                <input
                                    type="range"
                                    class="volume"
                                    aria-label="Volume"
                                    min="0"
                                    max="1"
                                    step="0.05"
                                    prop:value=move || volume.get().to_string()
                                    on:input=move |e| {
                                        if let (Some(v), Ok(level)) = (
                                            video.get_untracked(),
                                            event_target_value(&e).parse::<f64>(),
                                        ) {
                                            volume.set(level);
                                            muted.set(false);
                                            v.set_volume(level);
                                        }
                                    }
                                />
                                <button
                                    class="quiet"
                                    aria-pressed=move || looping.get().to_string()
                                    on:click=move |_| looping.update(|l| *l = !*l)
                                >
                                    "Loop"
                                </button>
                                <button class="quiet" data-test="mix" on:click=mix>
                                    "Audio tracks"
                                </button>
                                <button
                                    data-test="mode-Editor"
                                    class="trim-toggle"
                                    aria-pressed=move || (mode.get() == "Editor").to_string()
                                    on:click=move |_| {
                                        mode.set(
                                            if mode.get_untracked() == "Editor" {
                                                "Player"
                                            } else {
                                                "Editor"
                                            },
                                        )
                                    }
                                >
                                    <Icon name="trim" />
                                    "Trim"
                                </button>
                                <button
                                    class="icon-button"
                                    title="Full screen (F)"
                                    on:click=move |_| fullscreen()
                                >
                                    <Icon name="full" />
                                </button>
                            </div>
                            <crate::mixer::Mixer paths=audio.read_only() />
                        </div>
                    </div>

                    <div class="trim" hidden=move || mode.get() != "Editor">
                        <div
                            class="trim-track"
                            on:click=move |e| {
                                use wasm_bindgen::JsCast;
                                if let Some(track) = e
                                    .current_target()
                                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                                {
                                    let bounds = track.get_bounding_client_rect();
                                    let part = (f64::from(e.client_x()) - bounds.left())
                                        / bounds.width();
                                    previewing.set(false);
                                    seek(part * length.get_untracked());
                                }
                            }
                        >
                            <div class="filmstrip">
                                {move || {
                                    strip
                                        .get()
                                        .into_iter()
                                        .map(|src| view! { <img alt="" src=src /> })
                                        .collect_view()
                                }}
                            </div>
                            <div
                                class="trim-shade"
                                style:left="0"
                                style:width=move || format!("{}%", percent(start.get()))
                            ></div>
                            <div
                                class="trim-shade"
                                style:right="0"
                                style:width=move || format!("{}%", 100.0 - percent(end.get()))
                            ></div>
                            <div
                                class="trim-region"
                                style:left=move || format!("{}%", percent(start.get()))
                                style:width=move || {
                                    format!("{}%", percent(end.get() - start.get()))
                                }
                            ></div>
                            <div
                                class="playhead"
                                style:left=move || format!("{}%", percent(time.get()))
                            ></div>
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
                            <div class="point">
                                <span class="muted">"Start"</span>
                                <button class="quiet" on:click=move |_| nudge(-1.0, true)>
                                    "-0.1"
                                </button>
                                <strong>{move || clock(start.get())}</strong>
                                <button class="quiet" on:click=move |_| nudge(1.0, true)>
                                    "+0.1"
                                </button>
                                <button
                                    title="I"
                                    on:click=move |_| set_start(time.get_untracked())
                                >
                                    "Set here"
                                </button>
                            </div>
                            <div class="point">
                                <span class="muted">"End"</span>
                                <button class="quiet" on:click=move |_| nudge(-1.0, false)>
                                    "-0.1"
                                </button>
                                <strong>{move || clock(end.get())}</strong>
                                <button class="quiet" on:click=move |_| nudge(1.0, false)>
                                    "+0.1"
                                </button>
                                <button title="O" on:click=move |_| set_end(time.get_untracked())>
                                    "Set here"
                                </button>
                            </div>
                            <button on:click=move |_| play_selection()>
                                <Icon name="play" />
                                "Play selection"
                            </button>
                            <span class="selection time">
                                {move || format!("Selection {}", clock(end.get() - start.get()))}
                            </span>
                        </div>
                        <div class="row">
                            <button class="primary" on:click=move |_| export("trim")>
                                "Save trim"
                            </button>
                            <button
                                title="Re-encodes so the cut lands on the exact frame"
                                on:click=move |_| export("precise")
                            >
                                "Precise trim"
                            </button>
                            <span class="muted">"Export as"</span>
                            <button class="quiet" on:click=move |_| export("remux")>"MP4"</button>
                            <button class="quiet" on:click=move |_| export("vertical")>
                                "Vertical 9:16"
                            </button>
                            <button class="quiet" on:click=move |_| export("gif")>"GIF"</button>
                            <button class="quiet" on:click=move |_| export("webm")>"WebM"</button>
                            <span class="grow"></span>
                            <button class="quiet" on:click=move |_| progress(false)>
                                "Progress"
                            </button>
                            <button class="quiet" on:click=move |_| progress(true)>
                                "Cancel export"
                            </button>
                        </div>
                    </div>
                </div>
                <div class="stack side" hidden=move || mode.get() != "Details">
                    <div class="row">
                        <button on:click=move |_| manage("reveal", String::new())>
                            <Icon name="folder" />
                            "Show file"
                        </button>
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
                    </div>
                </div>

            </div>
        </aside>
    }
}
