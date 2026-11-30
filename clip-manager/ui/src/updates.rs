//! Looking for a newer version, and installing it with one press.
use super::*;
use crate::state::State;
use crate::util::{call, tidy};

#[derive(serde::Deserialize)]
struct Answer {
    current: String,
    available: Option<String>,
}

async fn ask() -> Result<Answer, String> {
    let value = call("check_update").await?;
    serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())
}

/// Quietly at start: only a newer version is worth mentioning.
pub fn look(state: State) {
    spawn_local(async move {
        if let Ok(answer) = ask().await {
            state.update.set(answer.available);
        }
    });
}

fn check(state: State, said: RwSignal<String>) {
    said.set("Looking...".into());
    spawn_local(async move {
        let text = match ask().await {
            Ok(answer) => {
                let text = match &answer.available {
                    Some(version) => format!("Version {version} is ready."),
                    None => format!("Version {} is up to date.", answer.current),
                };
                state.update.set(answer.available);
                text
            }
            Err(e) => tidy(&e),
        };
        said.try_set(text);
    });
}

pub fn install(state: State) {
    state.toast.set("Downloading the update...".into());
    spawn_local(async move {
        if let Err(e) = call("install_update").await {
            state.toast.set(tidy(&e));
        }
    });
}

#[component]
pub fn Panel(state: State) -> impl IntoView {
    let said = RwSignal::new(String::new());
    view! {
        <div class="panel">
            <h3>"Updates"</h3>
            <p class="muted">
                "Updates come from GitHub. Press Update, allow it, and Clipdeck reopens. Computers you leave on older versions keep working."
            </p>
            <p data-test="update-status">{said}</p>
            <div class="row">
                <button data-test="check-update" on:click=move |_| check(state, said)>
                    "Check for updates"
                </button>
                <button
                    class="primary"
                    hidden=move || state.update.with(Option::is_none)
                    on:click=move |_| install(state)
                >
                    "Update now"
                </button>
            </div>
        </div>
    }
}
