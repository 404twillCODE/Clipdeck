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
pub fn Gallery() -> impl IntoView {
    let (query, set_query) = signal(String::new());
    let (page, set_page) = signal(0u32);
    let (items, set_items) = signal(Vec::<Entry>::new());
    let (url, set_url) = signal(String::new());
    let (status, set_status) = signal(String::new());
    let (id, set_id) = signal(0i64);
    let refresh = move || {
        spawn_local(async move {
            match request(
                "browse",
                Browse {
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
    view! {<section><h2>"Library"</h2><input aria-label="Filter by filename" placeholder="Filter by filename" bind:value=(query,set_query)/><button on:click=move |_|{set_page.set(0);refresh()}>"Search / refresh"</button><button on:click=move |_|{set_page.update(|v|*v=v.saturating_sub(1));refresh()}>"Previous"</button><button on:click=move |_|{set_page.update(|v|*v+=1);refresh()}>"Next"</button><div class="grid">{move||items.get().into_iter().map(|entry|{let name=entry.path.rsplit('\\').next().unwrap_or(&entry.path).to_owned();view!{<button on:click=move |_|spawn_local(async move{match request("playback",Id{id:entry.id}).await{Ok(v)=>{set_id.set(entry.id);set_url.set(file_url(&v.as_string().unwrap_or_default()))},Err(e)=>set_status.set(e)}})>{if entry.favorite{"★ "}else{""}}{name}</button>}}).collect_view()}</div><Show when=move ||{id.get()>0}><video controls preload="metadata" src=url></video><button on:click=move |_|spawn_local(async move{if let Err(e)=request("favorite",Id{id:id.get_untracked()}).await{set_status.set(e)}else{refresh()}})>"Toggle favorite"</button></Show><p role="status">{status}</p></section>}
}
