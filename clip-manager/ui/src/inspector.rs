//! The selected clip, filling the window: watching, trimming and details.
use super::*;
use crate::gallery::{file_url, Change, Entry, Id, Play, Poster};
use crate::icons::Icon;
use crate::util::{clock, day_label, duration, request, stem, tidy};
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
/// Clips shown under the player, either side of the open one.
const NEAR: usize = 3;
/// Shortest selection the trim handles allow, in seconds.
const MIN_TRIM: f64 = 0.1;
const SPEEDS: [&str; 5] = ["0.25", "0.5", "1", "1.5", "2"];

/// The one-press lengths offered for a clip: only ones shorter than it, and at most the
/// six longest, so a long recording is offered minutes rather than seconds.
fn lengths(total: f64) -> Vec<(u32, String)> {
    const CHOICES: [u32; 10] = [5, 10, 20, 30, 60, 120, 300, 600, 1200, 1800];
    let fitting: Vec<u32> = CHOICES
        .into_iter()
        .filter(|&seconds| f64::from(seconds) + 0.5 < total)
        .collect();
    let mut found = vec![(0, "Whole clip".to_owned())];
    found.extend(
        fitting[fitting.len().saturating_sub(6)..]
            .iter()
            .map(|&seconds| {
                let label = match seconds {
                    60 => "Last minute".to_owned(),
                    s if s < 60 => format!("Last {s} seconds"),
                    s => format!("Last {} minutes", s / 60),
                };
                (seconds, label)
            }),
    );
    found
}

/// Where the picture sits inside the video, leaving out black bars.
#[derive(Clone, Copy, Deserialize)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Size and position for the video element so the picture, without its bars, fits the stage.
fn placement(stage: (f64, f64), video: (f64, f64), area: Option<Area>) -> String {
    let area = area.unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        w: video.0,
        h: video.1,
    });
    if stage.0 <= 0.0 || stage.1 <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return "width:100%;height:100%".to_owned();
    }
    let scale = (stage.0 / area.w).min(stage.1 / area.h);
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
    let start = RwSignal::new(0.0f64);
    let end = RwSignal::new(0.0f64);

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
    let neighbour = move |by: isize| {
        let list = queue.get_untracked();
        let chosen = id.get_untracked();
        let Some(at) = list.iter().position(|e| e.id == chosen) else {
            return;
        };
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
    // Full screen hides the controls once the mouse has been still for a moment.
    let idle = RwSignal::new(false);
    // Some web views (the Mac's) ignore the browser's full screen request. Then the window itself
    // goes full screen and the player fills it.
    let faux = RwSignal::new(false);
    let latest_move = StoredValue::new(0u32);
    let stir = move || {
        idle.set(false);
        latest_move.update_value(|n| *n += 1);
        let mine = latest_move.get_value();
        set_timeout(
            move || {
                if latest_move.try_get_value() == Some(mine)
                    && (document().fullscreen_element().is_some()
                        || faux.try_get_untracked() == Some(true))
                {
                    idle.try_set(true);
                }
            },
            std::time::Duration::from_millis(2500),
        );
    };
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
    let full_changed = window_event_listener(
        leptos::ev::Custom::new("fullscreenchange"),
        move |_: web_sys::Event| {
            let on = document().fullscreen_element().is_some();
            if on {
                stir();
            } else {
                idle.set(false);
            }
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
    let asked_strip = StoredValue::new((0i64, 0u32));
    Effect::new(move |_| {
        let chosen = id.get();
        let now = (chosen, version.get());
        if mode.get() != "Editor" || asked_strip.get_value() == now {
            return;
        }
        asked_strip.set_value(now);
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
        start.set(0.0);
        end.set(0.0);
        area.set(None);
        natural.set((0.0, 0.0));
        strip.set(Vec::new());
        previewing.set(false);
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
    let asked_area = StoredValue::new((0i64, 0u32));
    Effect::new(move |_| {
        let chosen = id.get();
        let now = (chosen, version.get());
        if asked_area.get_value() == now {
            return;
        }
        asked_area.set_value(now);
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
        } else if faux.get_untracked() {
            set_faux(false);
        } else if let Some(el) = player.get_untracked() {
            if el.request_fullscreen().is_err() {
                set_faux(true);
                return;
            }
            // A web view that ignores the request never says so: if nothing happened, do it ourselves.
            set_timeout(
                move || {
                    if document().fullscreen_element().is_none()
                        && faux.try_get_untracked() == Some(false)
                    {
                        set_faux(true);
                    }
                },
                std::time::Duration::from_millis(400),
            );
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
    let trim = move || {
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
        let args = serde_json::json!({
            "id": id.get_untracked(),
            "start": start.get_untracked(),
            "end": end.get_untracked(),
            // What was on screen, so a clip changed elsewhere is not cut by old marks.
            "length": length.get_untracked(),
        });
        trimming.set(true);
        previewing.set(false);
        // Let go of the file before it is replaced.
        url.set(String::new());
        audio.set(Vec::new());
        status.set("Trimming...".into());
        spawn_local(async move {
            let result = request("trim_clip", args).await;
            status.set(match &result {
                Ok(v) => v.as_string().unwrap_or_else(|| "Trimmed.".into()),
                Err(e) => tidy(e),
            });
            trimming.try_set(false);
            if result.is_ok() {
                mode.try_set("Player");
                // The seconds change with it; do not load the same new file twice.
            }
            // Loads whatever is there now: the new clip, or the untouched original.
            crate::gallery::files_changed();
            version.try_update(|v| *v += 1);
            refresh.run(());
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
            if sharing.get_untracked() {
                sharing.set(false);
            } else if document().fullscreen_element().is_some() {
                document().exit_fullscreen();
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
        let by = match e.button() {
            3 => -1,
            4 => 1,
            _ => return,
        };
        e.prevent_default();
        neighbour(by)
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
    let keep_last = move |seconds: f64| {
        let total = length.get_untracked();
        let from = if seconds <= 0.0 {
            0.0
        } else {
            (total - seconds).max(0.0)
        };
        end.set(total);
        start.set(from);
        seek(from);
    };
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
        list[from..to].to_vec()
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
                <button class="quiet" on:click=move |_| manage("vault", String::new())>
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
                    "Trim"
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
                            <div class="timeline">
                                <span class="time">{move || clock(time.get())}</span>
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
                        <div class="trim-lengths">
                            <span class="muted">"Keep the"</span>
                            <For
                                each=move || lengths(length.get())
                                key=|(seconds, _)| *seconds
                                children=move |(seconds, label)| {
                                    view! {
                                        <button
                                            class="chip"
                                            data-test=format!("keep-{seconds}")
                                            on:click=move |_| keep_last(f64::from(seconds))
                                        >
                                            {label}
                                        </button>
                                    }
                                }
                            />
                            <span class="selection time">
                                {move || format!("{} kept", clock(end.get() - start.get()))}
                            </span>
                        </div>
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
                        <div class="row">
                            <span class="muted">
                                "Drag either yellow end. A trim can start a few seconds early, on the nearest earlier keyframe."
                            </span>
                            <span class="grow"></span>
                            <button on:click=move |_| play_selection()>
                                <Icon name="play" />
                                "Play selection"
                            </button>
                            <button
                                class="primary"
                                data-test="save-trim"
                                class:danger-fill=move || confirm_trim.get()
                                on:click=move |_| trim()
                                on:blur=move |_| confirm_trim.set(false)
                            >
                                {move || {
                                    if confirm_trim.get() {
                                        "Replace the clip with this part?"
                                    } else {
                                        "Trim clip"
                                    }
                                }}
                            </button>
                        </div>
                        <details>
                            <summary>"Exact cut and other formats"</summary>
                            <div class="row">
                                <span class="muted">"Separate copies, saved in Exports:"</span>
                                <button
                                    data-test="save-copy"
                                    on:click=move |_| export("trim")
                                >
                                    "Selection"
                                </button>
                                <button
                                    title="Re-encodes so the cut lands on the exact frame"
                                    on:click=move |_| export("precise")
                                >
                                    "Exact cut"
                                </button>
                                <button on:click=move |_| export("remux")>"MP4"</button>
                                <button on:click=move |_| export("vertical")>"Vertical 9:16"</button>
                                <button on:click=move |_| export("gif")>"GIF"</button>
                                <button on:click=move |_| export("webm")>"WebM"</button>
                                <span class="grow"></span>
                                <button class="quiet" on:click=move |_| progress(false)>
                                    "Progress"
                                </button>
                                <button class="quiet" on:click=move |_| progress(true)>
                                    "Cancel export"
                                </button>
                            </div>
                        </details>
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lengths_shorter_than_the_clip_are_offered() {
        let seconds = |total| lengths(total).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(seconds(3.0), [0]);
        assert_eq!(seconds(45.0), [0, 5, 10, 20, 30]);
        // A clip of exactly a minute is not offered its own last minute.
        assert_eq!(seconds(60.0), [0, 5, 10, 20, 30]);
        assert_eq!(seconds(90.0), [0, 5, 10, 20, 30, 60]);
        assert_eq!(seconds(7200.0), [0, 60, 120, 300, 600, 1200, 1800]);
        assert_eq!(lengths(90.0).last().unwrap().1, "Last minute");
    }
}
