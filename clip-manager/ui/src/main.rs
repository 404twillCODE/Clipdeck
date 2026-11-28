mod activity;
mod forms;
mod gallery;
mod icons;
mod inspector;
mod mixer;
mod options;
mod settings;
mod setup;
mod state;
mod util;

use icons::Icon;
use leptos::prelude::*;
use state::State;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_namespace=["window","__TAURI__","core"],js_name=invoke)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
}

const VIEWS: [(&str, &str); 7] = [
    ("All", "all"),
    ("New", "new"),
    ("Clips", "clips"),
    ("Recordings", "recordings"),
    ("Vault", "vault"),
    ("Favorites", "star"),
    ("By game", "game"),
];
const PAGES: [(&str, &str); 3] = [
    ("Editor", "edit"),
    ("Activity", "activity"),
    ("Settings", "settings"),
];

#[component]
fn Health(state: State) -> impl IntoView {
    view! {
        <div class="health">
            {move || {
                state
                    .health
                    .get()
                    .into_iter()
                    .enumerate()
                    .map(|(n, text)| {
                        let on = text == "Watching" || text == "OBS connected"
                            || text.starts_with("Companion connected")
                            || text == "Stream PC connected";
                        // The fourth entry is the newest sorted file, not a service.
                        let latest = n == 3;
                        let label = if latest && text != "No recent clip" {
                            format!("Latest: {text}")
                        } else {
                            text
                        };
                        view! {
                            <span class:on=on class:latest=latest>
                                {label}
                            </span>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}

#[component]
fn App() -> impl IntoView {
    let state = State::new();
    let filter = RwSignal::new(String::from("All"));
    let section = RwSignal::new("Sorting");
    let screen = state.screen;
    let listener = window_event_listener(
        leptos::ev::Custom::new("splicestate"),
        move |_: web_sys::Event| state.update_health(),
    );
    on_cleanup(move || listener.remove());
    state.detect_mode();
    state.update_health();
    state.load(false);
    let open = move |name: &'static str| {
        if screen.get_untracked() != name {
            state.message.set(String::new());
        }
        screen.set(name);
    };

    view! {
        <main class="workspace" class:setup=move || screen.get() == "Setup" data-section=section>
            <aside class="rail">
                <h1 class="brand">
                    <img alt="" src="wren.svg" />
                    "SpliceWren"
                </h1>
                <span class="rail-label">"Library"</span>
                {VIEWS
                    .map(|(view, icon)| {
                        view! {
                            <button
                                data-test=format!("nav-{view}")
                                aria-pressed=move || {
                                    (screen.get() == "Library" && filter.get() == view).to_string()
                                }
                                on:click=move |_| {
                                    filter.set(view.into());
                                    open("Library")
                                }
                            >
                                <Icon name=icon />
                                {view}
                            </button>
                        }
                    })}
                <hr />
                {PAGES
                    .map(|(name, icon)| {
                        view! {
                            <button
                                data-test=format!("nav-{name}")
                                aria-pressed=move || (screen.get() == name).to_string()
                                on:click=move |_| open(name)
                            >
                                <Icon name=icon />
                                {name}
                            </button>
                        }
                    })}
            </aside>
            <div class="content">
                <div class="fill" hidden=move || !matches!(screen.get(), "Library" | "Editor")>
                    <gallery::Gallery
                        filter=filter
                        screen=screen.read_only()
                        remote=state.remote.read_only()
                    />
                </div>
                <Show when=move || screen.get() == "Setup">
                    <setup::Setup state=state />
                </Show>
                <Show when=move || screen.get() == "Settings" && !state.remote.get()>
                    <settings::Settings state=state section=section />
                </Show>
                <Show when=move || screen.get() == "Settings" && state.remote.get()>
                    <settings::RemoteSettings state=state />
                </Show>
                <Show when=move || screen.get() == "Activity">
                    <activity::Activity state=state />
                </Show>
            </div>
            <footer class="statusbar" role="status">
                <Health state=state />
                // Other screens show the full message in their own panel.
                <div
                    class="feedback"
                    hidden=move || !matches!(screen.get(), "Library" | "Editor")
                    title=move || state.message.get()
                >
                    {move || util::summary(&state.message.get())}
                </div>
            </footer>
        </main>
    }
}

fn main() {
    leptos::mount::mount_to_body(App);
}
