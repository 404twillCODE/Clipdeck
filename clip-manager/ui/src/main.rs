mod activity;
mod computers;
mod editor;
mod forms;
mod gallery;
mod games_page;
mod home;
mod icons;
mod inspector;
mod menu;
mod mixer;
mod options;
mod review;
mod settings;
mod setup;
mod share;
mod state;
mod titlebar;
mod updates;
mod util;
mod welcome;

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
                std::time::Duration::from_secs(4),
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

/// Shown only until the first screen has something to draw.
#[component]
fn Opening() -> impl IntoView {
    view! {
        <div class="opening">
            <img alt="" src="logo.svg" />
            <strong>"Clipdeck"</strong>
            <span class="opening-bar"><span></span></span>
            <span class="muted">"Loading your clips"</span>
        </div>
    }
}

#[component]
fn App() -> impl IntoView {
    gallery::find_media_base();
    let state = State::new();
    menu::no_browser_menu();
    let section = RwSignal::new("Clips and folders");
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
    // Another computer changed the setup here: the form must not keep, and later apply, old values.
    let remade = window_event_listener(
        leptos::ev::Custom::new("settingschange"),
        move |_: web_sys::Event| {
            if !state.remote.get_untracked() {
                state.load(false);
                state.update_health();
            }
        },
    );
    on_cleanup(move || remade.remove());
    // The tray icon's "Name the game" opens Settings at the games.
    let games = window_event_listener(
        leptos::ev::Custom::new("opengames"),
        move |_: web_sys::Event| {
            state.open.set(None);
            state.searching.set(false);
            section.set("Games");
            state.screen.set("Settings");
        },
    );
    on_cleanup(move || games.remove());
    // Owned here, not by the viewer: it still runs after a delete has closed the viewer.
    let refresh = Callback::new(move |()| state.changed());
    state.start();
    updates::look(state);
    // The title bar needs a library before its pages mean anything.
    let ready = move || !matches!(screen.get(), "Setup" | "Welcome");

    view! {
        <main class="workspace" class:setup=move || !ready() data-section=section>
            <titlebar::TitleBar state=state section=section />
            <div class="content">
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
                    <Show when=move || screen.get() == "Games">
                        <div class="screen">
                            <games_page::GamesPage state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Computers">
                        <div class="screen">
                            <computers::Computers state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Welcome">
                        <div class="screen">
                            <welcome::Welcome state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Setup">
                        <div class="screen">
                            <setup::Setup state=state />
                        </div>
                    </Show>
                    <Show when=move || screen.get() == "Settings">
                        <div class="screen">
                            <settings::Settings state=state section=section />
                        </div>
                    </Show>
                </div>
                <Show when=move || state.open.with(Option::is_some)>
                    <inspector::Inspector
                        current=state.open
                        queue=state.queue.read_only()
                        mode=state.mode
                        status=state.toast
                        refresh=refresh
                        remote=state.remote.read_only()
                        rename=state.rename
                        searching=state.searching.read_only()
                    />
                </Show>

                <menu::ClipMenu state=state />
                <updates::Prompt state=state />
                <updates::WhatsNew state=state />
                <Toast state=state />
            </div>
            <Show when=move || state.opening.get()>
                <Opening />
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
