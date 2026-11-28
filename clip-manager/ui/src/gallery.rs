use super::*;
use serde::{Deserialize, Serialize};
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=["window","__TAURI__","core"],js_name=convertFileSrc)]
    fn file_url(path: &str) -> String;
}
#[derive(Clone, Deserialize)]
struct Entry {
    id: i64,
    path: String,
    favorite: bool,
    day: String,
    game: String,
    seconds: i64,
}
#[derive(Clone, PartialEq)]
struct TileRow {
    first: usize,
    count: usize,
    top: usize,
    header: Option<String>,
}
fn group_name(e: &Entry, by_game: bool) -> &str {
    if by_game {
        &e.game
    } else {
        &e.day
    }
}
fn rows(entries: &[Entry], columns: usize, by_game: bool) -> Vec<TileRow> {
    let mut rows = Vec::new();
    let mut pos = 0;
    let mut top = 0;
    while pos < entries.len() {
        let label = group_name(&entries[pos], by_game).to_owned();
        let mut end = pos + 1;
        while end < entries.len() && group_name(&entries[end], by_game) == label {
            end += 1;
        }
        let mut header = Some(if label.is_empty() {
            "Unspecified".to_owned()
        } else {
            label
        });
        while pos < end {
            let count = columns.max(1).min(end - pos);
            let height = 176 + if header.is_some() { 28 } else { 0 };
            rows.push(TileRow {
                first: pos,
                count,
                top,
                header: header.take(),
            });
            pos += count;
            top += height;
        }
    }
    rows
}
#[derive(Serialize)]
struct Browse {
    view: String,
    query: String,
}
#[derive(Serialize)]
struct Id {
    id: i64,
}
async fn request<T: Serialize>(cmd: &str, args: T) -> Result<JsValue, String> {
    invoke(
        cmd,
        serde_wasm_bindgen::to_value(&args).map_err(|e| e.to_string())?,
    )
    .await
    .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))
}
#[component]
fn GameLabel(game: String) -> impl IntoView {
    let (icon, set_icon) = signal(None::<String>);
    let name = game.clone();
    if !name.is_empty() {
        spawn_local(async move {
            if let Ok(v) = request("game_icon", serde_json::json!({"game":name})).await {
                set_icon.try_set(v.as_string());
            }
        });
    }
    view! {
        <span>
            {move || icon.get().map(|src| view! { <img width="16" height="16" alt="" src=src /> })}
            {game}
        </span>
    }
}
#[component]
fn Thumbnail(id: i64) -> impl IntoView {
    let (src, set_src) = signal(String::new());
    let (failed, set_failed) = signal(false);
    spawn_local(async move {
        if let Ok(value) = request("thumbnail", Id { id }).await {
            set_src.try_set(value.as_string().unwrap_or_default());
        } else {
            set_failed.try_set(true);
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
            on:mouseenter=enter
            on:mouseleave=move |_| set_over.set(false)
        >
            <Show when=move || failed.get()>
                <span class="thumbnail-error">"Preview unavailable"</span>
            </Show>
            {move || {
                let img = src.get();
                (!img.is_empty()).then(|| view! { <img alt="" src=img /> })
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
                                v.set_current_time(
                                    v.duration()
                                        * (e.offset_x() as f64 / v.client_width().max(1) as f64)
                                            .clamp(0.0, 0.99),
                                );
                            }
                        }
                    }
                ></video>
            </Show>
        </div>
    }
}
#[component]
pub fn Gallery(filter: RwSignal<String>, screen: ReadSignal<&'static str>) -> impl IntoView {
    let (query, set_query) = signal(String::new());
    let (row, set_row) = signal(0usize);
    let (columns, set_columns) = signal(4usize);
    let (visible, set_visible) = signal(8usize);
    let viewport = NodeRef::<leptos::html::Div>::new();
    let measure = move || {
        if let Some(el) = viewport.get_untracked() {
            if el.client_width() > 0 {
                set_columns.set(((el.client_width() + 16) / 240).max(1) as usize);
                set_row.set(el.scroll_top().max(0) as usize);
                set_visible.set(el.client_height().max(0) as usize / 176 + 3);
            }
        }
    };
    let resize = window_event_listener(leptos::ev::resize, move |_| measure());
    on_cleanup(move || resize.remove());
    Effect::new(move |_| {
        screen.track();
        leptos::prelude::request_animation_frame(measure);
    });
    let (items, set_items) = signal(Vec::<Entry>::new());
    let layout =
        Memo::new(move |_| items.with(|v| rows(v, columns.get(), filter.get() == "By game")));
    let first = move || {
        layout.with(|all| {
            all.partition_point(|r| r.top <= row.get())
                .saturating_sub(1)
        })
    };
    let bottom = move || {
        layout.with(|all| {
            all.last()
                .map_or(0, |r| r.top + 176 + if r.header.is_some() { 28 } else { 0 })
        })
    };
    let (mode, set_mode) = signal("Details");
    let (interval, set_interval) = signal(None::<f64>);
    let (url, set_url) = signal(String::new());
    let (status, set_status) = signal(String::new());
    let (id, set_id) = signal(0i64);
    let (audio, set_audio) = signal(Vec::<String>::new());
    let mix = move |_| {
        let chosen = id.get_untracked();
        set_status.set("Preparing audio tracks...".into());
        spawn_local(async move {
            match request("track_mix", Id { id: chosen }).await.and_then(|v| {
                serde_wasm_bindgen::from_value::<Vec<String>>(v).map_err(|e| e.to_string())
            }) {
                Ok(paths) if id.get_untracked() == chosen => {
                    set_audio.set(paths.iter().map(|p| file_url(p)).collect());
                    set_status.set(String::new())
                }
                Ok(_) => {}
                Err(e) => set_status.set(e),
            }
        });
    };
    let (duration, set_duration) = signal(0.0f64);
    let (start, set_start) = signal(String::from("0"));
    let (end, set_end) = signal(String::from("10"));
    #[derive(Serialize)]
    struct Export {
        id: i64,
        start: f64,
        end: f64,
        mode: String,
    }
    let export = move |mode: &'static str| {
        let args = Export {
            id: id.get_untracked(),
            start: start.get_untracked().parse().unwrap_or(-1.0),
            end: end.get_untracked().parse().unwrap_or(-1.0),
            mode: mode.into(),
        };
        set_status.set("Exporting...".into());
        spawn_local(async move {
            match request("export_clip", args).await {
                Ok(v) => set_status.set(v.as_string().unwrap_or_default()),
                Err(e) => set_status.set(e),
            }
        });
    };
    let progress = move |cancel: bool| {
        #[derive(Serialize)]
        struct Request {
            cancel: bool,
        }
        spawn_local(async move {
            match request("export_status", Request { cancel }).await {
                Ok(v) => set_status.set(v.as_string().unwrap_or_default()),
                Err(e) => set_status.set(e),
            }
        });
    };
    let (batch, set_batch) = signal(Vec::<i64>::new());
    let refresh = move || {
        spawn_local(async move {
            match request(
                "browse",
                Browse {
                    view: filter.get_untracked(),
                    query: query.get_untracked(),
                },
            )
            .await
            .and_then(|v| serde_wasm_bindgen::from_value(v).map_err(|e| e.to_string()))
            {
                Ok(v) => {
                    set_items.set(v);
                    set_status.set(String::new())
                }
                Err(e) => set_status.set(e),
            }
        })
    };
    let listener = window_event_listener(
        leptos::ev::Custom::new("librarychange"),
        move |_: web_sys::Event| refresh(),
    );
    on_cleanup(move || listener.remove());
    refresh();
    Effect::new(move |_| {
        filter.track();
        if let Some(el) = viewport.get_untracked() {
            el.set_scroll_top(0);
        }
        set_row.set(0);
        refresh();
    });
    Effect::new(move |_| {
        if screen.get() == "Editor" {
            set_mode.set("Editor")
        }
    });
    let (value, set_value) = signal(String::new());
    let manage = move |action: &'static str| {
        #[derive(Serialize)]
        struct Edit {
            id: i64,
            action: String,
            value: String,
        }
        let args = Edit {
            id: id.get_untracked(),
            action: action.into(),
            value: value.get_untracked(),
        };
        if action == "recycle" {
            set_url.set(String::new());
            set_id.set(0);
        }
        spawn_local(async move {
            match request("manage", args).await {
                Ok(v) => {
                    refresh();
                    set_status.set(v.as_string().unwrap_or_default())
                }
                Err(e) => set_status.set(e),
            }
        });
    };
    let bulk = move |action: &'static str| {
        let ids = batch.get_untracked();
        let text = value.get_untracked();
        spawn_local(async move {
            let mut done = 0;
            for id in ids {
                #[derive(Serialize)]
                struct Change {
                    id: i64,
                    action: String,
                    value: String,
                }
                let result = if action == "favorite" {
                    request("favorite", Id { id }).await
                } else {
                    let name = text.replace("{n:3}", &format!("{:03}", done + 1));
                    request(
                        "manage",
                        Change {
                            id,
                            action: action.into(),
                            value: name,
                        },
                    )
                    .await
                };
                if let Err(e) = result {
                    set_status.set(format!("{done} completed. {e}"));
                    return;
                }
                done += 1;
                set_batch.update(|v| v.retain(|n| *n != id));
            }
            refresh();
            set_status.set(format!("{done} completed."));
        });
    };
    view! {
        <section id="library">
            <h2>
                {move || {
                    if screen.get() == "Editor" {
                        "Editor".to_owned()
                    } else if filter.get() == "All" {
                        "Library".to_owned()
                    } else {
                        filter.get()
                    }
                }}
            </h2>
            <input
                aria-label="Filter by filename"
                placeholder="Filter by filename, game folder, or tag"
                bind:value=(query, set_query)
            />
            <button on:click=move |_| {
                if let Some(el) = viewport.get_untracked() {
                    el.set_scroll_top(0);
                }
                set_row.set(0);
                refresh()
            }>"Search / refresh"</button>

            <Show when=move || items.get().is_empty() && status.get().is_empty()>
                <div class="empty">
                    <h3>"No clips to show"</h3>
                    <p>"Save a replay in a watched folder, or try another filter."</p>
                </div>
            </Show>
            <div class="day-header" hidden=move||row.get()==0>
                {move || {
                    layout
                        .with(|all| all.get(first()).map(|r| r.first))
                        .and_then(|i| {
                            items
                                .with(|v| {
                                    v.get(i)
                                        .map(|e| {
                                            if filter.get() == "By game" {
                                                e.game.clone()
                                            } else {
                                                e.day.clone()
                                            }
                                        })
                                })
                        })
                        .unwrap_or_default()
                }}
            </div>
            <div
                class="scroll-grid"
                node_ref=viewport
                on:scroll=move |_| measure()
                on:mouseenter=move |_| measure()
            >
                <div style:height=move || {
                    format!("{}px", layout.with(|all| all.get(first()).map_or(0, |r| r.top)))
                }></div>
                {move || {
                    layout
                        .with(|all| {
                            all.iter()
                                .skip(first())
                                .take(visible.get())
                                .cloned()
                                .collect::<Vec<_>>()
                        })
                        .into_iter()
                        .map(|r| {
                            let entries = items
                                .with(|v| {
                                    v.iter()
                                        .skip(r.first)
                                        .take(r.count)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                });
                            view! {
                                <div class="virtual-row">
                                    {r
                                        .header
                                        .map(|label| {
                                            view! { <div class="group-heading">{label}</div> }
                                        })}
                                    <div
                                        class="grid"
                                        style:grid-template-columns=move || {
                                            format!("repeat({},minmax(0,1fr))", columns.get())
                                        }
                                    >
                                        {entries
                                            .into_iter()
                                            .map(|entry| {
                                                let name = entry
                                                    .path
                                                    .rsplit('\\')
                                                    .next()
                                                    .unwrap_or(&entry.path)
                                                    .to_owned();
                                                view! {
                                                    <article
                                                        draggable="true"
                                                        on:dragstart=move |e| {
                                                            e.prevent_default();
                                                            spawn_local(async move {
                                                                if let Err(error) = request(
                                                                        "drag_clip",
                                                                        Id { id: entry.id },
                                                                    )
                                                                    .await
                                                                {
                                                                    set_status.set(error);
                                                                }
                                                            })
                                                        }
                                                    >
                                                        <input
                                                            type="checkbox"
                                                            aria-label=format!("Select {name}")
                                                            prop:checked=move || batch.get().contains(&entry.id)
                                                            on:change=move |_| {
                                                                set_batch
                                                                    .update(|v| {
                                                                        if v.contains(&entry.id) {
                                                                            v.retain(|n| *n != entry.id)
                                                                        } else {
                                                                            v.push(entry.id)
                                                                        }
                                                                    })
                                                            }
                                                        />
                                                        <button on:click=move |_| spawn_local(async move {
                                                            match request("playback", Id { id: entry.id }).await {
                                                                Ok(v) => {
                                                                    set_audio.set(Vec::new());
                                                                    set_id.set(entry.id);
                                                                    set_interval.set(None);
                                                                    spawn_local(async move {
                                                                        if let Ok(v) = request(
                                                                                "frame_interval",
                                                                                Id { id: entry.id },
                                                                            )
                                                                            .await
                                                                        {
                                                                            if id.get_untracked() == entry.id {
                                                                                set_interval.set(v.as_f64());
                                                                            }
                                                                        }
                                                                    });
                                                                    set_url.set(file_url(&v.as_string().unwrap_or_default()))
                                                                }
                                                                Err(e) => set_status.set(e),
                                                            }
                                                        })>
                                                            <Thumbnail id=entry.id />
                                                            <div class="tile-meta">
                                                                <GameLabel game=entry.game />
                                                                <span>
                                                                    {if entry.seconds > 0 {
                                                                        format!("{}:{:02}", entry.seconds / 60, entry.seconds % 60)
                                                                    } else {
                                                                        String::new()
                                                                    }}
                                                                </span>
                                                            </div>
                                                            {if entry.favorite { "Favorite: " } else { "" }}
                                                            {name}
                                                        </button>

                                                    </article>
                                                }
                                            })
                                            .collect_view()}
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()
                }}
                <div style:height=move || {
                    format!(
                        "{}px",
                        layout
                            .with(|all| {
                                all.get(first() + visible.get())
                                    .map_or(0, |r| bottom().saturating_sub(r.top))
                            }),
                    )
                }></div>
            </div>
            <Show when=move || { !batch.get().is_empty() }>
                <div class="bulk">
                    <label>
                        "Bulk name template, category or tag"<input bind:value=(value, set_value) />
                    </label>
                    {["rename", "category", "tag", "vault", "favorite", "recycle"]
                        .map(|action| {
                            view! { <button on:click=move |_| bulk(action)>{action}</button> }
                        })}
                </div>
            </Show>
            <Show when=move || { id.get() > 0 }>
                <aside class="inspector" class:expanded=move || mode.get() != "Details">
                    <h2>
                        {move || {
                            items
                                .with(|v| {
                                    v.iter()
                                        .find(|e| e.id == id.get())
                                        .map(|e| {
                                            e.path
                                                .rsplit(['/', '\\'])
                                                .next()
                                                .unwrap_or(&e.path)
                                                .to_owned()
                                        })
                                        .unwrap_or_default()
                                })
                        }}
                    </h2>
                    <nav>
                        {["Details", "Player", "Editor"]
                            .map(|m| {
                                view! {
                                    <button
                                        aria-pressed=move || mode.get() == m
                                        on:click=move |_| set_mode.set(m)
                                    >
                                        {m}
                                    </button>
                                }
                            })}
                    </nav>
                    <button on:click=move |_| {
                        set_id.set(0);
                        set_url.set(String::new())
                    }>"Close inspector"</button>

                    <video
                        id="clip-player"
                        on:loadedmetadata=move |e| {
                            use wasm_bindgen::JsCast;
                            if let Some(v) = e
                                .target()
                                .and_then(|t| t.dyn_into::<web_sys::HtmlVideoElement>().ok())
                            {
                                set_duration.set(v.duration());
                                set_start.set("0".into());
                                set_end.set(format!("{:.3}", v.duration()));
                            }
                        }
                        prop:muted=move || !audio.get().is_empty()
                        on:timeupdate=move |_| crate::mixer::sync(audio.get_untracked().len())
                        on:play=move |_| crate::mixer::sync(audio.get_untracked().len())
                        on:pause=move |_| crate::mixer::sync(audio.get_untracked().len())
                        on:seeking=move |_| crate::mixer::sync(audio.get_untracked().len())
                        controls
                        tabindex="0"
                        preload="metadata"
                        src=url
                        on:keydown=move |e| {
                            use wasm_bindgen::JsCast;
                            if let Some(v) = e
                                .target()
                                .and_then(|t| t.dyn_into::<web_sys::HtmlVideoElement>().ok())
                            {
                                match e.key().as_str() {
                                    " " | "k" | "K" => {
                                        if v.paused() {
                                            let _ = v.play();
                                        } else {
                                            let _ = v.pause();
                                        }
                                    }
                                    "j" | "J" => {
                                        v.set_current_time((v.current_time() - 5.0).max(0.0))
                                    }
                                    "l" | "L" => v.set_current_time(v.current_time() + 5.0),
                                    "ArrowLeft" => {
                                        v.set_current_time((v.current_time() - 1.0).max(0.0))
                                    }
                                    "ArrowRight" => v.set_current_time(v.current_time() + 1.0),
                                    "," | "." => {
                                        if let Some(dt) = interval.get_untracked() {
                                            let _ = v.pause();
                                            v.set_current_time(
                                                (v.current_time() + if e.key() == "." { dt } else { -dt })
                                                    .max(0.0),
                                            )
                                        } else {
                                            set_status.set("Frame rate unavailable.".into())
                                        }
                                    }
                                    _ => return,
                                }
                                e.prevent_default()
                            }
                        }
                    ></video>
                    <button on:click=mix>"Mix audio tracks"</button>

                    <crate::mixer::Mixer paths=audio />
                    <div hidden=move || mode.get() != "Details">
                        <button on:click=move |_| spawn_local(async move {
                            if let Err(e) = request("favorite", Id { id: id.get_untracked() }).await
                            {
                                set_status.set(e)
                            } else {
                                refresh()
                            }
                        })>"Toggle favorite"</button>

                        <label>
                            "New name, tag, or marker time"<input bind:value=(value, set_value) />
                        </label>

                        <button on:click=move |_| manage("rename")>"Rename"</button>

                        <button on:click=move |_| manage("category")>"Move to category"</button>

                        <button on:click=move |_| manage("tag")>"Tag"</button>

                        <button on:click=move |_| manage("marker")>"Add marker"</button>

                        <button on:click=move |_| manage("vault")>"Copy to Vault"</button>

                        <button on:click=move |_| manage("clipboard")>"Copy file"</button>

                        <button on:click=move |_| manage("reveal")>"Show in Explorer"</button>

                        <button on:click=move |_| manage("recycle")>"Move to Recycle Bin"</button>

                    </div>
                    <div hidden=move || mode.get() != "Editor">
                        <div class="trim-range">
                            <label>
                                "Trim start"
                                <input
                                    type="range"
                                    min="0"
                                    max=move || duration.get().to_string()
                                    step="0.001"
                                    prop:value=start
                                    on:input=move |e| set_start.set(event_target_value(&e))
                                />
                            </label>
                            <label>
                                "Trim end"
                                <input
                                    type="range"
                                    min="0"
                                    max=move || duration.get().to_string()
                                    step="0.001"
                                    prop:value=end
                                    on:input=move |e| set_end.set(event_target_value(&e))
                                />
                            </label>
                        </div>
                        <label>"In (seconds)"<input bind:value=(start, set_start) /></label>

                        <label>"Out (seconds)"<input bind:value=(end, set_end) /></label>

                        <button on:click=move |_| export("trim")>"Lossless trim"</button>

                        <button on:click=move |_| export("precise")>"Precise trim"</button>

                        <button on:click=move |_| export("remux")>"Remux to MP4"</button>

                        <button on:click=move |_| export("vertical")>"Vertical 9:16"</button>

                        <button on:click=move |_| export("gif")>"GIF"</button>

                        <button on:click=move |_| export("webm")>"WebM"</button>

                        <button on:click=move |_| progress(false)>"Export progress"</button>

                        <button on:click=move |_| progress(true)>"Cancel active export"</button>

                    </div>
                </aside>
            </Show>
            <p role="status">{status}</p>
        </section>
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
            [(0, 2, 0), (2, 1, 204), (3, 1, 380)]
        );
        assert_eq!(by_date[2].header.as_deref(), Some("yesterday"));
        assert_eq!(rows(&clips, 2, true).len(), 2);
        assert!(rows(&[], 4, false).is_empty());
    }
}
