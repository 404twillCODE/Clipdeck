mod gallery;
mod mixer;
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
    options: String,
}
#[component]
fn App() -> impl IntoView {
    let (screen, set_screen) = signal("Library");
    let (source, set_source) = signal(String::new());
    let (library, set_library) = signal(String::new());
    let (message, set_message) = signal(String::from(
        "Choose existing, separate folders. Preview before starting automatic copies.",
    ));
    let (host, set_host) = signal(String::from("127.0.0.1"));
    let (password, set_password) = signal(String::new());
    let replay = move |save: bool| {
        #[derive(serde::Serialize)]
        struct Cmd {
            save: bool,
        }
        spawn_local(async move {
            let v = invoke(
                "replay",
                serde_wasm_bindgen::to_value(&Cmd { save }).unwrap(),
            )
            .await
            .unwrap_or_else(|e| e);
            set_message.set(v.as_string().unwrap_or_default());
        });
    };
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
    let (options, set_options) = signal(String::from(
        r#"{"recursive":false,"classify":true,"move_files":false,"full_hash":false,"template":"{n:3}","clip_seconds":180,"vault":"","rules":[]}"#,
    ));
    let load = move |legacy: bool| {
        #[derive(serde::Serialize)]
        struct Which {
            legacy: bool,
        }
        let args = serde_wasm_bindgen::to_value(&Which { legacy }).unwrap();
        spawn_local(async move {
            match invoke("configuration", args).await {
                Ok(v) => {
                    if let Ok(cfg) = serde_wasm_bindgen::from_value::<serde_json::Value>(v) {
                        if !legacy && cfg["library"].as_str().unwrap_or_default().is_empty() {
                            set_screen.set("Setup");
                        }
                        if let Some(s) = cfg["source"].as_str() {
                            set_source.set(s.into());
                        }
                        if let Some(s) = cfg["library"].as_str() {
                            set_library.set(s.into());
                        }
                        if cfg["options"].is_object() {
                            set_options.set(serde_json::to_string_pretty(&cfg["options"]).unwrap());
                        }
                    }
                }
                Err(e) => set_message.set(e.as_string().unwrap_or_default()),
            }
        });
    };
    load(false);
    let startup = move |enable: bool| {
        #[derive(serde::Serialize)]
        struct Choice {
            enable: bool,
        }
        spawn_local(async move {
            let v = invoke(
                "startup",
                serde_wasm_bindgen::to_value(&Choice { enable }).unwrap(),
            )
            .await
            .unwrap_or_else(|e| e);
            set_message.set(v.as_string().unwrap_or_default());
        });
    };
    let pick = move |capture: bool| {
        spawn_local(async move {
            if let Ok(v) = invoke("pick_folder", js_sys::Object::new().into()).await {
                if let Some(path) = v.as_string() {
                    if capture {
                        set_source.update(|s| {
                            if !s.is_empty() {
                                s.push('\n');
                            }
                            s.push_str(&path);
                        });
                    } else {
                        set_library.set(path);
                    }
                }
            }
        });
    };
    let (days, set_days) = signal(String::from("30"));
    let retention = move |apply: bool| {
        #[derive(serde::Serialize)]
        struct Policy {
            apply: bool,
            days: u32,
        }
        let args = Policy {
            apply,
            days: days.get_untracked().parse().unwrap_or(0),
        };
        spawn_local(async move {
            let v = invoke("retention", serde_wasm_bindgen::to_value(&args).unwrap())
                .await
                .unwrap_or_else(|e| e);
            set_message.set(v.as_string().unwrap_or_default());
        });
    };
    let call = move |cmd: &'static str| {
        let args = serde_wasm_bindgen::to_value(&Folders {
            source: source.get_untracked(),
            library: library.get_untracked(),
            options: options.get_untracked(),
        })
        .unwrap();
        spawn_local(async move {
            let result = invoke(cmd, args).await;
            set_message.set(match result {
                Ok(v) => {
                    if cmd == "start" {
                        set_screen.set("Library");
                    }
                    v.as_string().unwrap_or_default()
                }
                Err(e) => e.as_string().unwrap_or_else(|| format!("{e:?}")),
            });
        });
    };
    view! {
        <main class="workspace">
        <aside class="rail">
            <h1>
            <img alt="" src="wren.svg"/>"SpliceWren"</h1>
            <nav aria-label="Workspace">
        {["Library","Activity","Settings"].map(|name|view!{
          <button aria-pressed=move||screen.get()==name on:click=move |_|set_screen.set(name)>{name}</button>

        })}
        </nav>
            </aside>
        <div class="content">
        <div hidden=move||!matches!(screen.get(),"Settings"|"Setup")>
        <h2>{move||if screen.get()=="Setup" {"Set up your library"}else{"Settings"}}</h2>
        <section id="capture">
            <h2>"Capture folders"</h2>
            <label>"Capture sources (one folder per line)"<textarea bind:value=(source,set_source)>
            </textarea>
            </label>

            <button on:click=move |_|pick(true)>"Add source folder"</button>

            <label>"Library"<input id="library-folder" bind:value=(library,set_library)/>
            </label>

            <button on:click=move |_|pick(false)>"Choose library folder"</button>

            <details>
            <summary>"Sorting options"</summary>
            <textarea rows="8" bind:value=(options,set_options)>
            </textarea>
            </details>
            <button on:click=move |_|load(true)>"Import old settings"</button>

            <button on:click=move |_| call("preview")>"Preview"</button>

            <button class="primary" on:click=move |_| call("start")>"Apply and start"</button>

            <button on:click=move |_| call("stop")>"Pause"</button>

            </section>
            </div>
            <section hidden=move||screen.get()!="Activity" id="activity">
            <h2>"Activity"</h2>
            <button on:click=move |_|call("undo")>"Undo last library action"</button>

            <button on:click=move |_|call("index_library")>"Index existing library"</button>

            <button on:click=move |_|call("overview")>"Storage and history"</button>

            <button on:click=move |_|call("recent")>"Recent clips"</button>

            </section>
            <div hidden=move||screen.get()!="Library">
            <gallery::Gallery/>
            </div>
            <div hidden=move||screen.get()!="Settings">
            <details>
            <summary>"Retention, startup and logs"</summary>
            <label>"Keep unreviewed recordings for (days)"<input bind:value=(days,set_days)/>
            </label>

            <button on:click=move |_|retention(false)>"Preview retention"</button>

            <button on:click=move |_|retention(true)>"Recycle previewed files"</button>

            <button on:click=move |_|startup(true)>"Start with Windows"</button>

            <button on:click=move |_|startup(false)>"Disable startup"</button>

            <button on:click=move |_|call("logs")>"View watcher log"</button>

            </details>
            <section>
            <h2>"Companion"</h2>
    <button on:click=move |_|call("enable")>"Discover gaming PC"</button>
    <button on:click=move |_|call("status")>"Connection status"</button>
    <h2>"OBS connection"</h2>
            <label>"Host"<input bind:value=(host,set_host)/>
            </label>

            <label>"Password"<input type="password" bind:value=(password,set_password)/>
            </label>

            <button on:click=connect>"Connect to OBS"</button>

            <button on:click=move |_|replay(false)>"OBS status"</button>

            <button on:click=move |_|replay(true)>"Save replay"</button>

            </section>
            </div>
            </div>
            <footer role="status">{message}</footer>
            </main>}
}
fn main() {
    leptos::mount::mount_to_body(App);
}
