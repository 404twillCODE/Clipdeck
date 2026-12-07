//! The selected clip, filling the window: watching, trimming and details.
use super::*;
use crate::editor::{Cuts, Editor, MIN_PIECE};
use crate::gallery::{file_url, Change, Entry, Id, Play, Poster};
use crate::icons::Icon;
use crate::util::{clock, day_label, duration, request, stem, tidy};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct ExportStatus {
    cancel: bool,
}
/// Clips shown under the player, either side of the open one.
const NEAR: usize = 3;
const SPEEDS: [&str; 5] = ["0.25", "0.5", "1", "1.5", "2"];

/// Where the picture sits inside the video, leaving out black bars.
#[derive(Clone, Copy, PartialEq, Deserialize)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

thread_local! {
    static AREAS: std::cell::RefCell<std::collections::HashMap<i64, Area>> = Default::default();
}

async fn look_for(id: i64) -> Option<Area> {
    let found = request("crop_detect", Id { id }).await.ok()?;
    let found = serde_wasm_bindgen::from_value::<Area>(found).ok()?;
    AREAS.with_borrow_mut(|a| a.insert(id, found));
    Some(found)
}

/// Where the video element sits on the stage so that the picture, without its bars, fits it:
/// left, top, and how many screen pixels one video pixel takes.
fn picture(stage: (f64, f64), video: (f64, f64), area: Option<Area>) -> Option<(f64, f64, f64)> {
    let area = area.unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        w: video.0,
        h: video.1,
    });
    if stage.0 <= 0.0 || stage.1 <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return None;
    }
    let scale = (stage.0 / area.w).min(stage.1 / area.h);
    Some((
        (stage.0 - area.w * scale) / 2.0 - area.x * scale,
        (stage.1 - area.h * scale) / 2.0 - area.y * scale,
        scale,
    ))
}

fn placement(stage: (f64, f64), video: (f64, f64), area: Option<Area>) -> String {
    match picture(stage, video, area) {
        Some((left, top, scale)) => format!(
            "width:{:.1}px;height:{:.1}px;left:{left:.1}px;top:{top:.1}px",
            video.0 * scale,
            video.1 * scale,
        ),
        None => "width:100%;height:100%".to_owned(),
    }
}

/// The sorting screen's player: the viewer's picture, full screen and slim controls.
/// `full` lives with the caller, so sorting on to the next clip stays in full screen.
#[component]
pub fn ReviewPlayer(
    id: i64,
    url: RwSignal<String>,
    muted: RwSignal<bool>,
    full: RwSignal<bool>,
) -> impl IntoView {
    let video = NodeRef::<leptos::html::Video>::new();
    let stage = NodeRef::<leptos::html::Div>::new();
    let room = RwSignal::new((0.0f64, 0.0f64));
    let natural = RwSignal::new((0.0f64, 0.0f64));
    let area = RwSignal::new(AREAS.with_borrow(|a| a.get(&id).copied()));
    let time = RwSignal::new(0.0f64);
    let length = RwSignal::new(0.0f64);
    let playing = RwSignal::new(false);
    spawn_local(async move {
        if let Some(found) = look_for(id).await {
            area.try_set(Some(found));
        }
    });
    let measure = move || {
        if let Some(el) = stage.try_get_untracked().flatten() {
            let size = (f64::from(el.client_width()), f64::from(el.client_height()));
            if size.0 > 0.0 {
                room.try_set(size);
            }
        }
    };
    let remeasure = move || {
        leptos::prelude::request_animation_frame(measure);
        for wait in [60, 250] {
            set_timeout(measure, std::time::Duration::from_millis(wait));
        }
    };
    let resized = window_event_listener(leptos::ev::resize, move |_| {
        measure();
        remeasure();
    });
    on_cleanup(move || resized.remove());
    let idle = RwSignal::new(false);
    let latest_move = StoredValue::new(0u32);
    let stir = move || {
        idle.try_set(false);
        latest_move.update_value(|n| *n += 1);
        let mine = latest_move.get_value();
        set_timeout(
            move || {
                if latest_move.try_get_value() == Some(mine)
                    && full.try_get_untracked() == Some(true)
                {
                    idle.try_set(true);
                }
            },
            std::time::Duration::from_millis(2500),
        );
    };
    Effect::new(move |_| {
        full.track();
        stir();
        remeasure();
    });
    let toggle = move || {
        if let Some(v) = video.get_untracked() {
            if v.paused() {
                let _ = v.play();
            } else {
                let _ = v.pause();
            }
        }
    };
    // As in the viewer: the first half of a double click must not pause.
    let latest_click = StoredValue::new(0u32);
    let played = move || format!("{}%", 100.0 * time.get() / length.get().max(0.001));

    view! {
        <div
            class="player"
            class:faux-full=move || full.get()
            class:idle=move || idle.get() && full.get()
            on:mousemove=move |_| stir()
        >
            <div
                class="stage"
                node_ref=stage
                on:click=move |e| {
                    if e.detail() > 1 {
                        return;
                    }
                    latest_click.update_value(|n| *n += 1);
                    let mine = latest_click.get_value();
                    set_timeout(
                        move || {
                            if latest_click.try_get_value() == Some(mine) {
                                toggle()
                            }
                        },
                        std::time::Duration::from_millis(230),
                    );
                }
                on:dblclick=move |_| {
                    latest_click.update_value(|n| *n += 1);
                    full.update(|f| *f = !*f)
                }
            >
                <video
                    id="review-player"
                    node_ref=video
                    autoplay
                    loop
                    src=url
                    style=move || placement(room.get(), natural.get(), area.get())
                    prop:muted=move || muted.get()
                    on:loadedmetadata=move |_| {
                        if let Some(v) = video.get_untracked() {
                            length.set(v.duration());
                            natural.set((f64::from(v.video_width()), f64::from(v.video_height())));
                            remeasure();
                        }
                    }
                    on:timeupdate=move |_| {
                        if let Some(v) = video.get_untracked() {
                            time.set(v.current_time());
                        }
                    }
                    on:play=move |_| playing.set(true)
                    on:pause=move |_| playing.set(false)
                ></video>
            </div>
            <div class="idle-line" aria-hidden="true">
                <span style:width=played></span>
            </div>
            <div class="controls">
                <div class="timeline">
                    <span class="time">{move || clock(time.get())}</span>
                    <span class="track">
                        <input
                            type="range"
                            class="scrubber"
                            aria-label="Position"
                            min="0"
                            step="0.001"
                            max=move || length.get().to_string()
                            style:--played=played
                            prop:value=move || time.get().to_string()
                            on:input=move |e| {
                                if let (Some(v), Ok(to)) = (
                                    video.get_untracked(),
                                    event_target_value(&e).parse::<f64>(),
                                ) {
                                    v.set_current_time(to);
                                    time.set(to);
                                }
                            }
                        />
                    </span>
                    <span class="time">{move || clock(length.get())}</span>
                </div>
                <div class="control-row">
                    <div class="pill">
                        <button
                            class="icon-button"
                            title="Mute (M)"
                            aria-label="Mute"
                            on:click=move |_| muted.update(|m| *m = !*m)
                        >
                            <Show when=move || muted.get() fallback=|| view! { <Icon name="volume" /> }>
                                <Icon name="muted" />
                            </Show>
                        </button>
                    </div>
                    <div class="transport">
                        <button
                            class="play-big"
                            aria-label=move || if playing.get() { "Pause" } else { "Play" }
                            title="Play or pause (Space)"
                            on:click=move |_| toggle()
                        >
                            <Show when=move || playing.get() fallback=|| view! { <Icon name="play" /> }>
                                <Icon name="pause" />
                            </Show>
                        </button>
                    </div>
                    <div class="pill end">
                        <button
                            class="icon-button"
                            title="Full screen (F)"
                            aria-label="Full screen"
                            on:click=move |_| full.update(|f| *f = !*f)
                        >
                            <Icon name="full" />
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}

fn newest_first(list: &[Entry]) -> bool {
    match (list.first(), list.last()) {
        (Some(first), Some(last)) => (&first.day, first.id) > (&last.day, last.id),
        _ => true,
    }
}

#[component]
pub fn Inspector(
    current: RwSignal<Option<Entry>>,
    queue: ReadSignal<Vec<Entry>>,
    mode: RwSignal<&'static str>,
    status: RwSignal<String>,
    refresh: Callback<()>,
    remote: ReadSignal<bool>,
    rename: RwSignal<bool>,
    searching: ReadSignal<bool>,
) -> impl IntoView {
    let id = Memo::new(move |_| current.with(|c| c.as_ref().map_or(0, |e| e.id)));
    let entry = move || current.get();
    // Safe after an await: the Inspector, and `id` with it, may have been closed.
    let still_open = move |chosen: i64| {
        current.try_with_untracked(|c| c.as_ref().is_some_and(|e| e.id == chosen)) == Some(true)
    };

    let player = NodeRef::<leptos::html::Div>::new();
    let video = NodeRef::<leptos::html::Video>::new();
    let url = RwSignal::new(String::new());
    let audio = RwSignal::new(Vec::<String>::new());
    let interval = RwSignal::new(None::<f64>);
    let playing = RwSignal::new(false);
    let muted = RwSignal::new(false);
    let time = RwSignal::new(0.0f64);
    let length = RwSignal::new(0.0f64);
    let cuts = Cuts::new();
    let (start, end) = (cuts.start, cuts.end);
    // How far a save or export is; empty when neither is running.
    let working = RwSignal::new(String::new());

    let new_name = RwSignal::new(String::new());
    // Deleting cannot be undone, so the button asks for a second click.
    let confirm_delete = RwSignal::new(false);
    let tag = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());
    let game_name = RwSignal::new(String::new());
    // Trimming replaces the clip and cannot be undone, so it takes a second press.
    let confirm_trim = RwSignal::new(false);
    // When the first press happened, so a double-click cannot be both presses.
    let asked_at = StoredValue::new(0.0f64);
    let trimming = RwSignal::new(false);
    // Goes up after a trim, so the player and its pictures load the new file.
    let version = RwSignal::new(0u32);

    let speed = RwSignal::new(String::from("1"));
    let volume = RwSignal::new(1.0f64);
    let looping = RwSignal::new(false);
    let renaming = RwSignal::new(false);
    let sharing = RwSignal::new(false);
    let rename_box = NodeRef::<leptos::html::Input>::new();
    Effect::new(move |_| {
        if let Some(el) = rename_box.get() {
            let _ = el.focus();
            el.select();
        }
    });
    // Back and next walk through the list the clip was opened from.
    // Going on is toward newer clips and going back toward older ones, however the list
    // it was opened from is sorted. `1` is on, `-1` is back.
    let neighbour = move |on: isize| {
        let list = queue.get_untracked();
        let chosen = id.get_untracked();
        let Some(at) = list.iter().position(|e| e.id == chosen) else {
            return;
        };
        let by = if newest_first(&list) { -on } else { on };
        let next = (at as isize + by).rem_euclid(list.len() as isize) as usize;
        if next != at {
            mode.set("Player");
            current.set(Some(list[next].clone()));
        }
    };
    let area = RwSignal::new(None::<Area>);
    let natural = RwSignal::new((0.0f64, 0.0f64));
    let room = RwSignal::new((0.0f64, 0.0f64));
    let strip = RwSignal::new(Vec::<String>::new());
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
        // Full screen arrives in steps, so look again as it settles: the picture is
        // never left at an old size.
        for wait in [40, 120, 250, 500] {
            set_timeout(measure, std::time::Duration::from_millis(wait));
        }
    };
    Effect::new(move |_| {
        mode.track();
        audio.track();
        remeasure();
    });
    // Full screen hides the controls once the mouse has been still for a moment.
    let idle = RwSignal::new(false);
    // Full screen is the window itself going full screen with the player filling it: one
    // change of size, the same on every system. (The web view's own full screen resized in
    // steps and could get out of step with the window.)
    let faux = RwSignal::new(false);
    let latest_move = StoredValue::new(0u32);
    let stir = move || {
        idle.set(false);
        latest_move.update_value(|n| *n += 1);
        let mine = latest_move.get_value();
        set_timeout(
            move || {
                if latest_move.try_get_value() == Some(mine)
                    && faux.try_get_untracked() == Some(true)
                {
                    idle.try_set(true);
                }
            },
            std::time::Duration::from_millis(2500),
        );
    };
    let resized = window_event_listener(leptos::ev::resize, move |_| {
        // At once, so the picture is never drawn for the old size, then again as it settles.
        measure();
        remeasure();
    });
    on_cleanup(move || resized.remove());
    // The last click on the picture, so that a double click can call it off.
    let latest_click = StoredValue::new(0u32);
    let set_faux = move |on: bool| {
        faux.set(on);
        if on {
            stir();
        } else {
            idle.set(false);
        }
        spawn_local(async move {
            let _ = request("window_fullscreen", serde_json::json!({ "on": on })).await;
        });
        remeasure();
    };
    on_cleanup(move || {
        // Closed while full screen, such as by deleting the clip.
        if faux.try_get_untracked() == Some(true) {
            spawn_local(async move {
                let _ = request("window_fullscreen", serde_json::json!({ "on": false })).await;
            });
        }
    });
    // Another computer trimming the open clip changes its length: load the new file.
    let seconds = Memo::new(move |_| current.with(|c| c.as_ref().map(|e| (e.id, e.seconds))));
    Effect::new(move |before: Option<Option<(i64, i64)>>| {
        let now = seconds.get();
        if let (Some(Some((old_id, old))), Some((id, new))) = (before, now) {
            if old_id == id && old > 0 && old != new && !trimming.get_untracked() {
                version.update(|v| *v += 1);
            }
        }
        now
    });
    let asked_strip = StoredValue::new((0i64, 0u32));
    // A different clip resets the player. Renaming the open clip only moves its file.
    let path = Memo::new(move |_| current.with(|c| c.as_ref().map(|e| e.path.clone())));
    Effect::new(move |_| {
        let chosen = id.get();
        version.track();
        let Some(file) = path.get() else { return };
        new_name.set(stem(&file));
        confirm_trim.set(false);
        game_name.set(
            current.with_untracked(|c| c.as_ref().map_or_else(String::new, |e| e.game.clone())),
        );
        confirm_delete.set(false);
        renaming.set(rename.get_untracked());
        rename.set(false);
        sharing.set(false);
        url.set(String::new());
        audio.set(Vec::new());
        interval.set(None);
        playing.set(false);
        time.set(0.0);
        length.set(0.0);
        cuts.reset(0.0);
        area.set(None);
        natural.set((0.0, 0.0));
        strip.set(Vec::new());
        asked_strip.set_value((0, 0));
        speed.set("1".into());
        spawn_local(async move {
            match request(
                "playback",
                Play {
                    id: chosen,
                    prepare: true,
                },
            )
            .await
            {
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
        let chosen = id.get();
        let now = (chosen, version.get());
        let editing = mode.get() == "Editor";
        // Opening again, or renaming, empties the strip above: ask for it afresh.
        path.track();
        if asked_strip.get_value() == now {
            return;
        }
        let ask = move || {
            // Flicking through clips must not make pictures for every one of them.
            if !still_open(chosen) || asked_strip.try_get_value().is_none_or(|a| a == now) {
                return;
            }
            asked_strip.set_value(now);
            strip.set(Vec::new());
            spawn_local(async move {
                let frames = request("filmstrip", Id { id: chosen }).await.and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<String>>(v).map_err(|e| e.to_string())
                });
                if let Ok(frames) = frames {
                    // Not the pictures of a file that has since been trimmed.
                    if still_open(chosen) && asked_strip.try_get_value() == Some(now) {
                        strip.set(frames);
                    }
                }
            });
        };
        // The player's bar is plain, so only the editor needs the pictures.
        if editing {
            ask();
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
    // In the editor, Play runs through what is kept: from the start again once at its end.
    let play_cut = move || {
        let Some(v) = video.get_untracked() else {
            return;
        };
        if !v.paused() {
            let _ = v.pause();
            return;
        }
        let at = v.current_time();
        if at < start.get_untracked() - 0.05 || at >= end.get_untracked() - 0.05 {
            seek(start.get_untracked());
        }
        let _ = v.play();
    };
    let set_speed = move |value: String| {
        if let (Some(v), Ok(rate)) = (video.get_untracked(), value.parse::<f64>()) {
            v.set_playback_rate(rate);
        }
        speed.set(value);
    };
    let asked_area = StoredValue::new((0i64, 0u32));
    Effect::new(move |_| {
        let chosen = id.get();
        let now = (chosen, version.get());
        if asked_area.get_value() == now {
            return;
        }
        asked_area.set_value(now);
        if let Some(seen) = AREAS.with_borrow(|a| a.get(&chosen).copied()) {
            area.set(Some(seen));
        }
        let around: Vec<i64> = queue.with_untracked(|list| {
            let at = list.iter().position(|c| c.id == chosen);
            at.map_or_else(Vec::new, |at| {
                [at.checked_sub(1), Some(at + 1)]
                    .into_iter()
                    .flatten()
                    .filter_map(|n| list.get(n).map(|c| c.id))
                    .collect()
            })
        });
        spawn_local(async move {
            if let Some(found) = look_for(chosen).await {
                if still_open(chosen) && area.get_untracked() != Some(found) {
                    area.set(Some(found));
                }
            }
            for next in around {
                // Flicked past already: leave the other computer free for what is open.
                if !still_open(chosen) {
                    return;
                }
                if AREAS.with_borrow(|a| !a.contains_key(&next)) {
                    look_for(next).await;
                }
            }
        });
    });
    let fullscreen = move || set_faux(!faux.get_untracked());
    let set_start = move |value: f64| {
        let limit = (end.get_untracked() - MIN_PIECE).max(0.0);
        start.set(value.clamp(0.0, limit));
    };
    let set_end = move |value: f64| {
        let floor = start.get_untracked() + MIN_PIECE;
        let top = length.get_untracked();
        end.set(value.clamp(floor.min(top), top));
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
        let name =
            current.with_untracked(|c| c.as_ref().map(|e| stem(&e.path)).unwrap_or_default());
        // Release the file before it is moved.
        if action == "delete" {
            current.set(None);
        }
        if action == "vault" {
            // On to the next clip, or back to the list after the last one.
            let list = queue.get_untracked();
            let next = list
                .iter()
                .position(|e| e.id == change.id)
                .and_then(|at| list.get(at + 1).cloned());
            mode.set("Player");
            current.set(next);
        }
        if matches!(action, "clipboard" | "reveal" | "download") && remote.get_untracked() {
            status.set("Getting the video from the other computer...".into());
        }
        spawn_local(async move {
            match request("manage", change).await {
                Ok(v) => {
                    status.set(match action {
                        "delete" => "Deleted.".into(),
                        "rename" => "Renamed.".into(),
                        "category" => "Moved.".into(),
                        "tag" => "Tag added.".into(),
                        "game" => "Game set.".into(),
                        "marker" => "Marker added.".into(),
                        "vault" => format!("{name} moved to Vault"),
                        "clipboard" => "File copied.".into(),
                        "reveal" => String::new(),
                        "download" => tidy(&v.as_string().unwrap_or_default()),
                        _ => tidy(&v.as_string().unwrap_or_default()),
                    });
                    refresh.run(());
                }
                Err(e) if action == "vault" => {
                    status.set(format!("{name} not moved. {}", tidy(&e)))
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
    // Saving and exporting take a while on long clips: say how far they are.
    let watch_progress = move || {
        working.set("Working...".into());
        let tick = set_interval_with_handle(
            move || {
                spawn_local(async move {
                    if let Ok(v) = request("export_status", ExportStatus { cancel: false }).await {
                        if working.try_with_untracked(|w| !w.is_empty()) == Some(true) {
                            working.try_set(tidy(&v.as_string().unwrap_or_default()));
                        }
                    }
                });
            },
            std::time::Duration::from_millis(700),
        )
        .ok();
        move || {
            if let Some(tick) = tick {
                tick.clear();
            }
            working.try_set(String::new());
        }
    };
    let export = move |kind: &'static str| {
        let mut args = cuts.request(id.get_untracked());
        args["mode"] = kind.into();
        status.set("Exporting...".into());
        let done = watch_progress();
        spawn_local(async move {
            let result = request("export_clip", args).await;
            done();
            status.set(match result {
                Ok(v) => tidy(&v.as_string().unwrap_or_default()),
                Err(e) => tidy(&e),
            });
            refresh.run(());
        });
    };
    let save = move || {
        if trimming.get_untracked() {
            return;
        }
        if !confirm_trim.get_untracked() {
            confirm_trim.set(true);
            asked_at.set_value(js_sys::Date::now());
            return;
        }
        if js_sys::Date::now() - asked_at.get_value() < 600.0 {
            return;
        }
        confirm_trim.set(false);
        let mut args = cuts.request(id.get_untracked());
        // What was on screen, so a clip changed elsewhere is not cut by old marks.
        args["length"] = length.get_untracked().into();
        trimming.set(true);
        // Let go of the file before it is replaced.
        url.set(String::new());
        audio.set(Vec::new());
        playing.set(false);
        status.set("Saving...".into());
        let saving = id.get_untracked();
        let done = watch_progress();
        spawn_local(async move {
            let result = request("trim_clip", args).await;
            done();
            status.set(match &result {
                Ok(v) => v.as_string().unwrap_or_else(|| "Saved.".into()),
                // What an older library computer says to cuts and zoom.
                Err(e)
                    if remote.try_get_untracked() == Some(true)
                        && e.contains("End must follow start") =>
                {
                    "Update Clipdeck on the computer that keeps your clips to save that.".into()
                }
                Err(e) => tidy(e),
            });
            trimming.try_set(false);
            crate::gallery::files_changed();
            refresh.run(());
            // Another clip may be open by now: leave it, and any edit on it, alone.
            if !still_open(saving) {
                return;
            }
            if result.is_ok() {
                mode.try_set("Player");
                // The seconds change with it; do not load the same new file twice.
            }
            // Loads whatever is there now: the new clip, or the untouched original.
            version.try_update(|v| *v += 1);
        });
    };
    let stop = move || {
        spawn_local(async move {
            let _ = request("export_status", ExportStatus { cancel: true }).await;
        });
    };
    // Cancel forgets the edit and goes back to watching.
    let close_editor = move || {
        cuts.reset(length.get_untracked());
        confirm_trim.set(false);
        mode.set("Player");
    };
    // Dragging on the picture moves the zoom.
    let move_zoom = move |e: web_sys::PointerEvent| {
        if mode.get_untracked() != "Editor" || e.buttons() & 1 == 0 {
            return;
        }
        let (Some(el), Some((left, top, scale))) = (
            stage.get_untracked(),
            picture(
                room.get_untracked(),
                natural.get_untracked(),
                area.get_untracked(),
            ),
        ) else {
            return;
        };
        let bounds = el.get_bounding_client_rect();
        let size = natural.get_untracked();
        let x = (f64::from(e.client_x()) - bounds.left() - left) / (size.0 * scale);
        let y = (f64::from(e.client_y()) - bounds.top() - top) / (size.1 * scale);
        // The black bars that are hidden stay out of the zoom where it can.
        let (from, to) = match area.get_untracked() {
            Some(a) => (
                (a.x / size.0, a.y / size.1),
                ((a.x + a.w) / size.0, (a.y + a.h) / size.1),
            ),
            None => ((0.0, 0.0), (1.0, 1.0)),
        };
        let held = |at: f64, low: f64, high: f64, half: f64| {
            if high - low > half * 2.0 {
                at.clamp(low + half, high - half)
            } else {
                ((low + high) / 2.0).clamp(half, 1.0 - half)
            }
        };
        cuts.zoom.update(|z| {
            if let Some(z) = z {
                // Held inside the picture, so a drag back moves it at once.
                let half = 0.5 / z.times;
                z.x = held(x, from.0, to.0, half);
                z.y = held(y, from.1, to.1, half);
            }
        });
    };
    let zoom_style = move || {
        let zoom = cuts.zoom.get()?;
        let (left, top, scale) = picture(room.get(), natural.get(), area.get())?;
        let size = natural.get();
        let (x, y, w, h) = zoom.rect();
        Some(format!(
            "left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px",
            left + x * size.0 * scale,
            top + y * size.1 * scale,
            w * size.0 * scale,
            h * size.1 * scale,
        ))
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
            if sharing.get_untracked() {
                sharing.set(false);
            } else if faux.get_untracked() {
                set_faux(false);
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
        if typing
            || sharing.get_untracked()
            || e.ctrl_key()
            || e.alt_key()
            || (crate::util::mac() && e.meta_key())
        {
            return;
        }
        if mode.get_untracked() == "Editor" {
            let busy = !working.with_untracked(String::is_empty) || trimming.get_untracked();
            match e.key().as_str() {
                "s" | "S" if !busy => cuts.split(time.get_untracked()),
                "x" | "X" if !busy => cuts.toggle_piece(time.get_untracked()),
                "z" | "Z" if !busy => cuts.back(),
                " " | "k" | "K" => play_cut(),
                _ => {}
            }
            if matches!(
                e.key().as_str(),
                "s" | "S" | "x" | "X" | "z" | "Z" | " " | "k" | "K"
            ) {
                e.prevent_default();
                return;
            }
        }
        match e.key().as_str() {
            " " | "k" | "K" => toggle(),
            "j" | "J" => skip(-5.0),
            "l" | "L" => skip(5.0),
            "ArrowLeft" => skip(-1.0),
            "ArrowRight" => skip(1.0),
            "ArrowUp" => neighbour(-1),
            "ArrowDown" => neighbour(1),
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
    // The side buttons on a mouse go back and next too.
    let side_buttons = window_event_listener(leptos::ev::mouseup, move |e| {
        let forward = match e.button() {
            3 => false,
            4 => true,
            _ => return,
        };
        e.prevent_default();
        let list = queue.get_untracked();
        let on = if forward { 1 } else { -1 };
        // Stops at the ends instead of starting over.
        let by = if newest_first(&list) { -on } else { on };
        let chosen = id.get_untracked();
        let edge = match list.iter().position(|c| c.id == chosen) {
            Some(at) => (by < 0 && at == 0) || (by > 0 && at + 1 == list.len()),
            None => true,
        };
        if !edge {
            neighbour(on)
        }
    });
    on_cleanup(move || side_buttons.remove());
    // Black bars are always left out.
    let video_style = move || placement(room.get(), natural.get(), area.get());
    let copy_file = Callback::new(move |()| {
        sharing.set(false);
        manage("clipboard", String::new())
    });
    let save_file = Callback::new(move |()| {
        sharing.set(false);
        let action = if remote.get_untracked() {
            "download"
        } else {
            "reveal"
        };
        manage(action, String::new())
    });
    let close_share = Callback::new(move |()| sharing.set(false));
    let title = move || entry().map(|e| stem(&e.path)).unwrap_or_default();
    let facts = move || {
        entry()
            .map(|e| {
                [e.game.clone(), day_label(&e.day), duration(e.seconds)]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .unwrap_or_default()
    };
    let nearby = move || {
        let list = queue.get();
        let chosen = id.get();
        let Some(at) = list.iter().position(|e| e.id == chosen) else {
            return Vec::new();
        };
        let from = at.saturating_sub(NEAR);
        let to = (from + NEAR * 2 + 1).min(list.len());
        let from = to.saturating_sub(NEAR * 2 + 1);
        let mut near = list[from..to].to_vec();
        // Oldest on the left, so "next" is always to the right.
        if newest_first(&list) {
            near.reverse();
        }
        near
    };

    view! {
        <aside class="inspector viewer" class:editing=move || mode.get() == "Editor">
            <header class="inspector-head">
                <button
                    class="round"
                    data-test="close-inspector"
                    aria-label="Back"
                    title="Back (Esc)"
                    on:click=move |_| current.set(None)
                >
                    <Icon name="arrow-back" />
                </button>
                <span class="editing-tag">"Editing"</span>
                <div class="clip-title">
                    <Show
                        when=move || renaming.get()
                        fallback=move || {
                            view! {
                                <button
                                    class="clip-name"
                                    data-test="rename"
                                    title="Click to rename"
                                    on:click=move |_| renaming.set(true)
                                >
                                    {title}
                                </button>
                            }
                        }
                    >
                        <input
                            node_ref=rename_box
                            data-test="rename-input"
                            aria-label="Clip name"
                            prop:value=move || new_name.get_untracked()
                            on:input=move |e| new_name.set(event_target_value(&e))
                            on:keydown=move |e| {
                                e.stop_propagation();
                                match e.key().as_str() {
                                    "Enter" => {
                                        renaming.set(false);
                                        let wanted = new_name.get_untracked().trim().to_owned();
                                        if !wanted.is_empty() && wanted != title() {
                                            manage("rename", wanted)
                                        }
                                    }
                                    "Escape" => renaming.set(false),
                                    _ => {}
                                }
                            }
                            on:blur=move |_| {
                                renaming.try_set(false);
                            }
                        />
                    </Show>
                    <span class="muted">{facts}</span>
                </div>
                <button
                    class="quiet"
                    data-test="favorite"
                    aria-pressed=move || entry().is_some_and(|e| e.favorite).to_string()
                    on:click=favorite
                >
                    <Icon name="star" />
                    "Favorite"
                </button>
                <button class="vault" on:click=move |_| manage("vault", String::new())>
                    <Icon name="vault" />
                    "Vault"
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
                <button
                    class="icon-button"
                    data-test="mode-Details"
                    aria-label="Details"
                    title="Details, tags and folders"
                    aria-pressed=move || (mode.get() == "Details").to_string()
                    on:click=move |_| {
                        mode.set(if mode.get_untracked() == "Details" { "Player" } else { "Details" })
                    }
                >
                    <Icon name="info" />
                </button>
                <button
                    data-test="mode-Editor"
                    class="trim-toggle"
                    aria-pressed=move || (mode.get() == "Editor").to_string()
                    on:click=move |_| {
                        mode.set(if mode.get_untracked() == "Editor" { "Player" } else { "Editor" })
                    }
                >
                    <Icon name="trim" />
                    "Edit"
                </button>
                <button class="primary" data-test="share" on:click=move |_| sharing.set(true)>
                    <Icon name="share" />
                    "Share"
                </button>
            </header>
            <div class="viewer-body" class:with-side=move || mode.get() == "Details">
                <div class="viewer-main">
                    <div class="stage-row">
                    <div
                        class="player"
                        class:idle=move || idle.get()
                        class:faux-full=move || faux.get()
                        node_ref=player
                        on:mousemove=move |_| stir()
                    >
                        <div
                            class="stage"
                            node_ref=stage
                            on:click=move |e| {
                                if mode.get_untracked() != "Editor" {
                                    // Waits a moment: the first half of a double click must
                                    // not pause what is playing.
                                    if e.detail() > 1 {
                                        return;
                                    }
                                    latest_click.update_value(|n| *n += 1);
                                    let mine = latest_click.get_value();
                                    set_timeout(
                                        move || {
                                            if latest_click.try_get_value() == Some(mine) {
                                                toggle()
                                            }
                                        },
                                        std::time::Duration::from_millis(230),
                                    );
                                } else if cuts.zoom.with_untracked(Option::is_none) {
                                    play_cut()
                                }
                            }
                            on:pointerdown=move |e| {
                                if cuts.zoom.with_untracked(Option::is_some) {
                                    cuts.remember();
                                    move_zoom(e)
                                }
                            }
                            on:pointermove=move_zoom
                            on:dblclick=move |_| {
                                if mode.get_untracked() != "Editor" {
                                    latest_click.update_value(|n| *n += 1);
                                    fullscreen()
                                }
                            }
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
                                        cuts.reset(v.duration());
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
                                        // The editor plays only what is kept.
                                        if mode.get_untracked() == "Editor" && !v.paused() {
                                            if v.current_time() >= end.get_untracked() {
                                                let _ = v.pause();
                                            } else if let Some(to) = cuts.skip_from(v.current_time()) {
                                                v.set_current_time(to);
                                            }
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
                            {move || {
                                zoom_style()
                                    .filter(|_| mode.get() == "Editor")
                                    .map(|style| view! { <div class="zoom-box" style=style></div> })
                            }}
                        </div>
                        <div class="idle-line" aria-hidden="true">
                            <span style:width=move || {
                                format!("{}%", 100.0 * time.get() / length.get().max(0.001))
                            }></span>
                        </div>
                        <div class="controls">
                            <div class="timeline">
                                <span class="time">{move || clock(time.get())}</span>
                                <span class="track">
                                    <input
                                    type="range"
                                    class="scrubber"
                                    aria-label="Position"
                                    min="0"
                                    step="0.001"
                                    max=move || length.get().to_string()
                                    style:--played=move || {
                                        format!("{}%", 100.0 * time.get() / length.get().max(0.001))
                                    }
                                    prop:value=move || time.get().to_string()
                                    on:input=move |e| {
                                        if let Ok(v) = event_target_value(&e).parse() {
                                            seek(v)
                                        }
                                    }
                                />
                                </span>
                                <span class="time">{move || clock(length.get())}</span>
                            </div>
                            <div class="control-row">
                                <div class="pill">
                                    <button
                                        class="icon-button"
                                        title="Mute"
                                        aria-label="Mute"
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
                                </div>
                                <div class="transport">
                                    <button
                                        class="icon-button"
                                        data-test="prev-clip"
                                        title="Previous clip (Up arrow)"
                                        aria-label="Previous clip"
                                        on:click=move |_| neighbour(-1)
                                    >
                                        <Icon name="previous" />
                                    </button>
                                    <button
                                        class="icon-button"
                                        title="Back 5 seconds (J)"
                                        aria-label="Back 5 seconds"
                                        on:click=move |_| skip(-5.0)
                                    >
                                        <Icon name="back5" />
                                    </button>
                                    <button
                                        class="play-big"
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
                                        class="icon-button"
                                        title="Forward 5 seconds (L)"
                                        aria-label="Forward 5 seconds"
                                        on:click=move |_| skip(5.0)
                                    >
                                        <Icon name="forward5" />
                                    </button>
                                    <button
                                        class="icon-button"
                                        data-test="next-clip"
                                        title="Next clip (Down arrow)"
                                        aria-label="Next clip"
                                        on:click=move |_| neighbour(1)
                                    >
                                        <Icon name="next" />
                                    </button>
                                </div>
                                <div class="pill end">
                                    <button
                                        class="quiet speed"
                                        data-test="speed"
                                        title="Playback speed"
                                        on:click=move |_| {
                                            let now = speed.get_untracked();
                                            let at = SPEEDS.iter().position(|s| *s == now).unwrap_or(2);
                                            set_speed(SPEEDS[(at + 1) % SPEEDS.len()].to_owned())
                                        }
                                    >
                                        {move || format!("{}x", speed.get())}
                                    </button>
                                    <button
                                        class="icon-button"
                                        title="Loop"
                                        aria-label="Loop"
                                        aria-pressed=move || looping.get().to_string()
                                        on:click=move |_| looping.update(|l| *l = !*l)
                                    >
                                        <Icon name="loop" />
                                    </button>
                                    <button
                                        class="icon-button"
                                        data-test="mix"
                                        title="Audio tracks"
                                        aria-label="Audio tracks"
                                        on:click=mix
                                    >
                                        <Icon name="tracks" />
                                    </button>
                                    <button
                                        class="icon-button"
                                        title="Full screen (F)"
                                        aria-label="Full screen"
                                        on:click=move |_| fullscreen()
                                    >
                                        <Icon name="full" />
                                    </button>
                                </div>
                            </div>
                            <crate::mixer::Mixer paths=audio.read_only() />
                        </div>
                    </div>
                    </div>
                    <div class="nearby" hidden=move || mode.get() == "Editor">
                        <For
                            each=nearby
                            key=|e| (e.id, e.path.clone())
                            children=move |e| {
                                let chosen = e.id;
                                let opened = e.clone();
                                view! {
                                    <button
                                        class="near"
                                        title=stem(&e.path)
                                        aria-label=stem(&e.path)
                                        aria-current=move || (id.get() == chosen).to_string()
                                        on:click=move |_| current.set(Some(opened.clone()))
                                    >
                                        <Poster id=e.id seconds=e.seconds favorite=e.favorite />
                                    </button>
                                }
                            }
                        />
                    </div>

                    <div class="trim" hidden=move || mode.get() != "Editor">
                        <Editor
                            cuts=cuts
                            time=time
                            length=length
                            playing=playing
                            strip=strip
                            confirm=confirm_trim
                            working=working
                            seek=Callback::new(seek)
                            play=Callback::new(move |()| play_cut())
                            set_start=Callback::new(set_start)
                            set_end=Callback::new(set_end)
                            save=Callback::new(move |()| save())
                            export=Callback::new(export)
                            stop=Callback::new(move |()| stop())
                            close=Callback::new(move |()| close_editor())
                        />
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
                                        crate::util::folder_of(&tidy(&e.path))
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
                        manage("game", game_name.get_untracked())
                    }>
                        <label class="field">
                            "Game"<input data-test="game-name" bind:value=game_name />
                        </label>
                        <button type="submit" data-test="game-save">"Set"</button>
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
            <Show when=move || sharing.get()>
                <crate::share::Share
                    name=Signal::derive(title)
                    remote=remote
                    copy=copy_file
                    save=save_file
                    close=close_share
                />
            </Show>
        </aside>
    }
}
