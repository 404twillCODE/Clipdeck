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
}
#[derive(Serialize)]
struct Browse {
    view: String,
    query: String,
    page: u32,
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
fn Thumbnail(id: i64) -> impl IntoView {
    let (src, set_src) = signal(String::new());
    spawn_local(async move {
        if let Ok(value) = request("thumbnail", Id { id }).await {
            set_src.try_set(value.as_string().unwrap_or_default());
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
    view! {<div class="poster" on:mouseenter=enter on:mouseleave=move |_|set_over.set(false)>{move||{let img=src.get();(!img.is_empty()).then(||view!{<img alt="" src=img/>})}}<Show when=move||over.get()&&!preview.get().is_empty()>
    <video muted preload="metadata" src=preview on:mousemove=move|e|{use wasm_bindgen::JsCast;if let Some(v)=e.target().and_then(|t|t.dyn_into::<web_sys::HtmlVideoElement>().ok()){if v.duration().is_finite()&&!v.seeking(){v.set_current_time(v.duration()*(e.offset_x()as f64/v.client_width().max(1)as f64).clamp(0.0,0.99));}}}>
    </video>
    </Show>
    </div>}
}
#[component]
pub fn Gallery() -> impl IntoView {
    let (filter, set_filter) = signal(String::from("All"));
    let (query, set_query) = signal(String::new());
    let (page, set_page) = signal(0u32);
    let (items, set_items) = signal(Vec::<Entry>::new());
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
                    page: page.get_untracked(),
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
    refresh();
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
    view! {<section id="library">
                <h2>"Library"</h2>
                <nav>{["All","New","Clips","Recordings","Vault","Favorites","Duplicates"].into_iter().map(|name|view!{<button aria-pressed=move||filter.get()==name on:click=move |_|{set_filter.set(name.into());set_page.set(0);refresh()}>{name}</button>
    }).collect_view()}</nav>
                <input aria-label="Filter by filename" placeholder="Filter by filename, game folder, or tag" bind:value=(query,set_query)/>
                <button on:click=move |_|{set_page.set(0);refresh()}>"Search / refresh"</button>

                <button on:click=move |_|{set_page.update(|v|*v=v.saturating_sub(1));refresh()}>"Previous"</button>

                <button on:click=move |_|{set_page.update(|v|*v+=1);refresh()}>"Next"</button>

                <Show when=move||items.get().is_empty()&&status.get().is_empty()>
                <div class="empty">
                <h3>"No clips to show"</h3>
                <p>"Save a replay in a watched folder, or try another filter."</p>
                </div>
                </Show>
                <div class="grid">{move||items.get().into_iter().map(|entry|{let name=entry.path.rsplit('\\').next().unwrap_or(&entry.path).to_owned();view!{<article draggable="true" on:dragstart=move|e|{e.prevent_default();spawn_local(async move{if let Err(error)=request("drag_clip",Id{id:entry.id}).await{set_status.set(error);}})}>
                <input type="checkbox" aria-label=format!("Select {name}") prop:checked=move||batch.get().contains(&entry.id) on:change=move |_|set_batch.update(|v|if v.contains(&entry.id){v.retain(|n|*n!=entry.id)}else{v.push(entry.id)})/>
                <button on:click=move |_|spawn_local(async move{match request("playback",Id{id:entry.id}).await{Ok(v)=>{set_audio.set(Vec::new());set_id.set(entry.id);set_interval.set(None);spawn_local(async move {if let Ok(v)=request("frame_interval",Id{id:entry.id}).await {if id.get_untracked()==entry.id {set_interval.set(v.as_f64());}}});set_url.set(file_url(&v.as_string().unwrap_or_default()))},Err(e)=>set_status.set(e)}})>
                <Thumbnail id=entry.id/>{if entry.favorite{"Favorite: "}else{""}}{name}</button>

                </article>}}).collect_view()}</div>
                <Show when=move||{!batch.get().is_empty()}>
                <label>"Bulk name template, category or tag"<input bind:value=(value,set_value)/>
                </label>
    {["rename","category","tag","vault","favorite","recycle"].map(|action|view!{<button on:click=move |_|bulk(action)>{action}</button>
    })}</Show>
                <Show when=move ||{id.get()>0}>
                <aside class="inspector">
                <button on:click=move |_|{set_id.set(0);set_url.set(String::new())}>"Close inspector"</button>

                <video id="clip-player" prop:muted=move||!audio.get().is_empty() on:timeupdate=move |_|crate::mixer::sync(audio.get_untracked().len()) on:play=move |_|crate::mixer::sync(audio.get_untracked().len()) on:pause=move |_|crate::mixer::sync(audio.get_untracked().len()) on:seeking=move |_|crate::mixer::sync(audio.get_untracked().len()) controls tabindex="0" preload="metadata" src=url on:keydown=move|e|{use wasm_bindgen::JsCast;if let Some(v)=e.target().and_then(|t|t.dyn_into::<web_sys::HtmlVideoElement>().ok()){match e.key().as_str(){" "|"k"|"K"=>{if v.paused(){let _=v.play();}else{let _=v.pause();}},"j"|"J"=>v.set_current_time((v.current_time()-5.0).max(0.0)),"l"|"L"=>v.set_current_time(v.current_time()+5.0),"ArrowLeft"=>v.set_current_time((v.current_time()-1.0).max(0.0)),"ArrowRight"=>v.set_current_time(v.current_time()+1.0),","|"."=>{if let Some(dt)=interval.get_untracked(){let _=v.pause();v.set_current_time((v.current_time()+if e.key()=="."{dt}else{-dt}).max(0.0))}else{set_status.set("Frame rate unavailable.".into())}},_=>return}e.prevent_default()}}>
                </video>
                <button on:click=mix>"Mix audio tracks"</button>

                <crate::mixer::Mixer paths=audio/>
                <button on:click=move |_|spawn_local(async move{if let Err(e)=request("favorite",Id{id:id.get_untracked()}).await{set_status.set(e)}else{refresh()}})>"Toggle favorite"</button>

                <label>"New name, tag, or marker time"<input bind:value=(value,set_value)/>
                </label>

                <button on:click=move |_|manage("rename")>"Rename"</button>

                <button on:click=move |_|manage("category")>"Move to category"</button>

                <button on:click=move |_|manage("tag")>"Tag"</button>

                <button on:click=move |_|manage("marker")>"Add marker"</button>

                <button on:click=move |_|manage("vault")>"Copy to Vault"</button>

                <button on:click=move |_|manage("clipboard")>"Copy file"</button>

                <button on:click=move |_|manage("reveal")>"Show in Explorer"</button>

                <button on:click=move |_|manage("recycle")>"Move to Recycle Bin"</button>

                <label>"In (seconds)"<input bind:value=(start,set_start)/>
                </label>

                <label>"Out (seconds)"<input bind:value=(end,set_end)/>
                </label>

                <button on:click=move |_|export("trim")>"Lossless trim"</button>

                <button on:click=move |_|export("precise")>"Precise trim"</button>

                <button on:click=move |_|export("remux")>"Remux to MP4"</button>

                <button on:click=move |_|export("vertical")>"Vertical 9:16"</button>

                <button on:click=move |_|export("gif")>"GIF"</button>

                <button on:click=move |_|export("webm")>"WebM"</button>

                <button on:click=move |_|progress(false)>"Export progress"</button>

                <button on:click=move |_|progress(true)>"Cancel active export"</button>

                </aside>
                </Show>
                <p role="status">{status}</p>
                </section>}
}
