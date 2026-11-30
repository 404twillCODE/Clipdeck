mod activity;
mod forms;
mod gallery;
mod home;
mod icons;
mod inspector;
mod mixer;
mod options;
mod review;
mod search;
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

/// The whole sidebar. The pill behind the active item slides by this order.
const PAGES: [(&str, &str); 4] = [
    ("Home", "home"),
    ("Library", "all"),
    ("Review", "review"),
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
                    .take(3)
                    .map(|text| {
                        let on = text == "Watching" || text == "OBS connected"
                            || text.starts_with("Companion connected")
                            || text == "Stream PC connected";
                        // The rail is narrow: a short name, with the full state on hover.
                        let short = match text.as_str() {
                            "Watching" => "Sorting",
                            "Watcher paused" => "Paused",
                            t if t.starts_with("OBS") => "OBS",
                            _ => "Link",
                        };
                        view! {
                            <span class:on=on title=text>
                                {short}
                            </span>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}

#[component]
fn Toast(state: State) -> impl IntoView {
    let ticket = StoredValue::new(0u32);
    Effect::new(move |_| {
        let text = state.toast.get();
        let mine = ticket.get_value() + 1;
        ticket.set_value(mine);
        // Results fade on their own; anything still running or needing a read stays.
        if !text.is_empty() && !text.ends_with("...") {
            set_timeout(
                move || {
                    if ticket.try_get_value() == Some(mine) {
                        state.toast.set(String::new());
                    }
                },
                std::time::Duration::from_secs(6),
            );
        }
    });
    view! {
        <Show when=move || !state.toast.with(String::is_empty)>
            <div class="toast" role="status">
                <span>{move || util::tidy(&state.toast.get())}</span>
                <button
                    class="icon-button"
                    aria-label="Dismiss"
                    on:click=move |_| state.toast.set(String::new())
                >
                    <Icon name="close" />
                </button>
            </div>
        </Show>
    }
}

#[component]
fn App() -> impl IntoView {
    let state = State::new();
    let section = RwSignal::new("Sorting");
    let screen = state.screen;
    let listener = window_event_listener(
        leptos::ev::Custom::new("clipstate"),
        move |_: web_sys::Event| state.update_health(),
    );
    on_cleanup(move || listener.remove());
    let changed = window_event_listener(
        leptos::ev::Custom::new("librarychange"),
        move |_: web_sys::Event| {
            state.changed();
            state.update_health();
        },
    );
    on_cleanup(move || changed.remove());
    let keys = window_event_listener(leptos::ev::keydown, move |e| {
        if e.ctrl_key() && e.key().eq_ignore_ascii_case("k") && screen.get_untracked() != "Setup" {
            e.prevent_default();
            state.searching.update(|s| *s = !*s);
        }
    });
    on_cleanup(move || keys.remove());
    // Owned here, not by the viewer: it still runs after a delete has closed the viewer.
    let refresh = Callback::new(move |()| state.changed());
    state.detect_mode();
    state.update_health();
    state.load(false);
    // Choosing a sidebar item leaves the open clip, which also stops its sound.
    let open = move |name: &'static str| {
        state.open.set(None);
        state.searching.set(false);
        if screen.get_untracked() != name {
            state.message.set(String::new());
        }
        screen.set(name);
    };
    let place = move || {
        PAGES
            .iter()
            .position(|(name, _)| *name == screen.get())
            .unwrap_or(0)
    };
    let title = move || match screen.get() {
        "Home" => "Home",
        "Library" => "Library",
        "Review" => "Review",
        "Settings" => "Settings",
        _ => "",
    };

    view! {
        <main class="workspace" class:setup=move || screen.get() == "Setup" data-section=section>
            <aside class="rail">
                <img class="brand" alt="Clipdeck" src="wren.svg" />
                <nav>
                    <span class="nav-pill" style:top=move || format!("{}px", place() * 68)></span>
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
                </nav>
                <Health state=state />
            </aside>
            <div class="content">
                <header class="topbar" hidden=move || screen.get() == "Setup">
                    <h1>{title}</h1>
                    <button
                        class="search-button"
                        data-test="open-search"
                        on:click=move |_| state.searching.set(true)
                    >
                        <Icon name="search" />
                        <span>"Search clips and actions"</span>
                        <kbd>"Ctrl K"</kbd>
                    </button>
                </header>
                <div class="screens">
                    <div class="screen" hidden=move || screen.get() != "Home">
                        <home::Home state=state />
                    </div>
                    <div class="screen" hidden=move || screen.get() != "Library">
                        <gallery::Gallery state=state />
                    </div>
                    <Show when=move || screen.get() == "Review">
                        <div class="screen">
                            <review::Review state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Setup">
                        <div class="screen">
                            <setup::Setup state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Settings" && !state.remote.get()>
                        <div class="screen">
                            <settings::Settings state=state section=section />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Settings" && state.remote.get()>
                        <div class="screen">
                            <settings::RemoteSettings state=state />
                        </div>
                    </Show>
                </div>
                <Show when=move || state.open.with(Option::is_some)>
                    <inspector::Inspector
                        current=state.open
                        mode=state.mode
                        status=state.toast
                        refresh=refresh
                        remote=state.remote.read_only()
                        searching=state.searching.read_only()
                    />
                </Show>
                <Toast state=state />
            </div>
            <Show when=move || state.searching.get()>
                <search::Search state=state section=section />
            </Show>
        </main>
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

fn main() {
    // Without this a crash only says "unreachable".
    std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
    leptos::mount::mount_to_body(App);
}
