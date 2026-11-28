mod gallery;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_namespace=["window","__TAURI__","core"],js_name=invoke)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}
#[derive(serde::Serialize)]
struct Folders {
    source: String,
    library: String,
}
#[component]
fn App() -> impl IntoView {
    let (source, set_source) = signal(String::new());
    let (library, set_library) = signal(String::new());
    let (message, set_message) = signal(String::from(
        "Choose existing, separate folders. Preview before starting automatic copies.",
    ));
    let (host, set_host) = signal(String::from("127.0.0.1"));
    let (password, set_password) = signal(String::new());
    let connect = move |_| {
        #[derive(serde::Serialize)]
        struct Login {
            host: String,
            password: String,
        }
        let args = serde_wasm_bindgen::to_value(&Login {
            host: host.get_untracked(),
            password: password.get_untracked(),
        })
        .unwrap();
        spawn_local(async move {
            let res = invoke("connect_obs", args).await;
            set_message.set(res.unwrap_or_else(|e| e).as_string().unwrap_or_default());
        });
    };
    let call = move |cmd: &'static str| {
        let args = serde_wasm_bindgen::to_value(&Folders {
            source: source.get_untracked(),
            library: library.get_untracked(),
        })
        .unwrap();
        spawn_local(async move {
            let result = invoke(cmd, args).await;
            set_message.set(match result {
                Ok(v) => v.as_string().unwrap_or_default(),
                Err(e) => e.as_string().unwrap_or_else(|| format!("{e:?}")),
            });
        });
    };
    view! {<main><h1>"Clip Manager"</h1><section><h2>"Capture folders"</h2><label>"Capture source"<input bind:value=(source,set_source)/></label><label>"Library"<input bind:value=(library,set_library)/></label><button on:click=move |_| call("preview")>"Preview"</button><button on:click=move |_| call("start")>"Start copying"</button><button on:click=move |_| call("stop")>"Pause"</button></section><section><h2>"Activity"</h2><button on:click=move |_|call("index_library")>"Index existing library"</button><button on:click=move |_|call("recent")>"Recent clips"</button><pre role="status">{message}</pre></section><gallery::Gallery/><section><h2>"OBS connection"</h2><label>"Host"<input bind:value=(host,set_host)/></label><label>"Password"<input type="password" bind:value=(password,set_password)/></label><button on:click=connect>"Connect to OBS"</button></section></main>}
}
fn main() {
    leptos::mount::mount_to_body(App);
}
