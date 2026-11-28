mod gallery;
mod mixer;
mod options;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_namespace=["window","__TAURI__","core"],js_name=invoke)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}
#[component]
fn NavIcon(name: &'static str) -> impl IntoView {
    let path = match name {
        "All" => "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
        "New" => "M3 14l3-9h12l3 9v5H3z M3 14h5l2 2h4l2-2h5",
        "Clips" => "M5 5h14v14H5z M10 9l5 3-5 3z",
        "Recordings" => "M3 6h12v12H3z M15 10l6-3v10l-6-3z",
        "Vault" => "M4 4h16v4H4z M6 8v12h12V8 M10 12h4",
        "Favorites" => "M12 3l3 6 6 1-5 5 1 6-5-3-5 3 1-6-5-5 6-1z",
        "By game" => "M5 8h14l3 9-3 2-4-4H9l-4 4-3-2z M6 11h4 M8 9v4 M16 11h1",
        "Editor" => "M3 17l12-12 4 4L7 21H3z M13 7l4 4",
        "Activity" => "M2 12h5l3-8 4 16 3-8h5",
        _ => "M3 6h18 M3 12h18 M3 18h18 M8 3v6 M16 9v6 M10 15v6",
    };
    view! {
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            width="16"
            height="16"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linejoin="round"
        >
            <path d=path />
        </svg>
    }
}
#[derive(serde::Serialize)]
struct Folders {
    source: String,
    library: String,
    options: String,
}
#[component]
fn App() -> impl IntoView {
    let filter = RwSignal::new(String::from("All"));
    let (screen, set_screen) = signal("Library");
    let (source, set_source) = signal(String::new());
    let (library, set_library) = signal(String::new());
    let (message, set_message) = signal(String::from(
        "Choose existing, separate folders. Preview before starting automatic copies.",
    ));
    let (health, set_health) = signal(Vec::<String>::new());
    let update_health = move || {
        spawn_local(async move {
            if let Ok(v) = invoke("health", js_sys::Object::new().into()).await {
                if let Ok(parts) = serde_wasm_bindgen::from_value(v) {
                    set_health.set(parts);
                }
            }
        })
    };
    let listener = window_event_listener(
        leptos::ev::Custom::new("splicestate"),
        move |_: web_sys::Event| update_health(),
    );
    on_cleanup(move || listener.remove());
    update_health();
    let (section, set_section) = signal("Sorting");
    let (step, set_step) = signal(0usize);
    let setup = move || screen.get() == "Setup";
    let discover = move |_| {
        spawn_local(async move {
            let value = invoke("capture_folders", js_sys::Object::new().into())
                .await
                .unwrap_or_else(|e| e);
            if let Ok(paths) = serde_wasm_bindgen::from_value::<Vec<String>>(value) {
                if paths.is_empty() {
                    set_message
                        .set("No standard capture folders found. Choose Add source folder.".into());
                } else {
                    set_source.set(paths.join("\n"));
                }
            }
        })
    };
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
            update_health();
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
        <main
            class="workspace"
            class:setup=setup
            class:settings=move || screen.get() == "Settings"
            data-section=section
        >
            <aside class="rail">
                <h1>
                    <img alt="" src="wren.svg" />
                    "SpliceWren"
                </h1>
                <nav aria-label="Workspace">
                    <span class="nav-label">"Library"</span>
                    {["All", "New", "Clips", "Recordings", "Vault", "Favorites", "By game"]
                        .map(|view| {
                            view! {
                                <button
                                    aria-pressed=move || {
                                        screen.get() == "Library" && filter.get() == view
                                    }
                                    on:click=move |_| {
                                        filter.set(view.into());
                                        set_screen.set("Library")
                                    }
                                >
                                    <NavIcon name=view />
                                    {view}
                                </button>
                            }
                        })}
                    <hr />
                    {["Editor", "Activity", "Settings"]
                        .map(|name| {
                            view! {
                                <button
                                    aria-pressed=move || screen.get() == name
                                    on:click=move |_| set_screen.set(name)
                                >
                                    <NavIcon name=name />
                                    {name}
                                </button>

                            }
                        })}
                </nav>
            </aside>
            <div class="content">
                <div hidden=move || !matches!(screen.get(), "Settings" | "Setup")>
                    <h2>
                        {move || {
                            if screen.get() == "Setup" { "Set up your library" } else { "Settings" }
                        }}
                    </h2>
                    <nav class="settings-tabs" hidden=setup aria-label="Settings sections">
                        {[
                            "Sorting",
                            "Naming",
                            "Vault",
                            "OBS",
                            "Companion",
                            "Cleanup",
                            "Startup",
                            "Advanced",
                        ]
                            .map(|s| {
                                view! {
                                    <button
                                        aria-pressed=move || section.get() == s
                                        on:click=move |_| set_section.set(s)
                                    >
                                        {s}
                                    </button>
                                }
                            })}
                    </nav>
                    <section id="capture">
                        <p class="step-label" hidden=move || !setup()>
                            {move || format!("Step {} of 3", step.get() + 1)}
                        </p>
                        <div data-group="Sorting" hidden=move || setup() && step.get() != 0>
                            <options::Software raw=options save=set_options />
                            <h2>"Capture folders"</h2>
                            <label>
                                "Capture sources (one folder per line)"
                                <textarea bind:value=(source, set_source)></textarea>
                            </label>

                            <button on:click=move |_| pick(true)>"Add source folder"</button>

                            <button on:click=discover>"Find standard capture folders"</button>
                            <button on:click=move |_| load(true)>"Import old settings"</button>
                        </div>
                        <div hidden=move || setup() && step.get() != 1>
                            <label>
                                "Library"
                                <input id="library-folder" bind:value=(library, set_library) />
                            </label>

                            <button data-group="Sorting" on:click=move |_| pick(false)>
                                "Choose library folder"
                            </button>

                            <options::Preset raw=options save=set_options />
                        </div>
                        <div hidden=move || setup() && step.get() != 2>
                            <options::Rules raw=options save=set_options />
                            <details data-group="Advanced">
                                <summary>"Advanced JSON"</summary>
                                <textarea rows="8" bind:value=(options, set_options)></textarea>
                            </details>

                            <button on:click=move |_| call("preview")>"Preview"</button>

                            <button class="primary" on:click=move |_| call("start")>
                                "Apply and start"
                            </button>

                            <button hidden=setup on:click=move |_| call("stop")>
                                "Pause"
                            </button>
                        </div>
                        <div hidden=move || !setup()>
                            <button
                                hidden=move || step.get() == 0
                                on:click=move |_| set_step.update(|n| *n = n.saturating_sub(1))
                            >
                                "Back"
                            </button>
                            <button
                                class="primary"
                                hidden=move || { step.get() >= 2 }
                                on:click=move |_| set_step.update(|n| *n = (*n + 1).min(2))
                            >
                                "Continue"
                            </button>
                        </div>

                    </section>
                </div>
                <section hidden=move || screen.get() != "Activity" id="activity">
                    <h2>"Activity"</h2>
                    <button on:click=move |_| call("logs")>"Open activity log"</button>
                    <pre class="activity-output">{message}</pre>
                    <button on:click=move |_| call("undo")>"Undo last library action"</button>

                    <button on:click=move |_| call(
                        "index_library",
                    )>"Index existing library"</button>

                    <button on:click=move |_| call("overview")>"Storage and history"</button>

                    <button on:click=move |_| call("recent")>"Recent clips"</button>

                </section>
                <div hidden=move || !matches!(screen.get(), "Library" | "Editor")>
                    <gallery::Gallery filter=filter screen=screen />
                </div>
                <div hidden=move || screen.get() != "Settings">
                    <section data-group="Cleanup">
                        <h2>"Cleanup"</h2>
                        <label>
                            "Keep unreviewed recordings for (days)"
                            <input bind:value=(days, set_days) />
                        </label>
                        <button on:click=move |_| retention(false)>"Preview retention"</button>
                        <button on:click=move |_| retention(true)>"Recycle previewed files"</button>
                    </section>
                    <section data-group="Startup">
                        <h2>"Startup"</h2>
                        <button on:click=move |_| startup(true)>"Start with Windows"</button>
                        <button on:click=move |_| startup(false)>"Disable startup"</button>
                    </section>
                    <section data-group="Advanced">
                        <button on:click=move |_| call("logs")>"View watcher log"</button>
                    </section>
                    <section data-group="Companion">
                        <h2>"Companion"</h2>
                        <button on:click=move |_| call("enable")>"Discover gaming PC"</button>
                        <button on:click=move |_| call("devices")>"Connection status"</button>
                    </section>
                    <section data-group="OBS">
                        <h2>"OBS connection"</h2>
                        <label>"Host"<input bind:value=(host, set_host) /></label>

                        <label>
                            "Password"<input type="password" bind:value=(password, set_password) />
                        </label>

                        <button on:click=connect>"Connect to OBS"</button>

                        <button on:click=move |_| replay(false)>"OBS status"</button>

                        <button on:click=move |_| replay(true)>"Save replay"</button>

                    </section>
                </div>
            </div>
            <footer role="status">
                <div class="health">
                    {move || {
                        health.get().into_iter().map(|s| view! { <span>{s}</span> }).collect_view()
                    }}
                </div>
                <div class="feedback">{message}</div>
            </footer>
        </main>
    }
}
fn main() {
    leptos::mount::mount_to_body(App);
}
