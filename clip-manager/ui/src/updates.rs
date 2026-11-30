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

/// Quietly at start and every few hours: only a newer version is worth mentioning.
pub fn look(state: State) {
    let once = move || {
        spawn_local(async move {
            if let Ok(answer) = ask().await {
                state.update.set(answer.available);
            }
        });
    };
    once();
    if let Ok(timer) = set_interval_with_handle(once, std::time::Duration::from_secs(3 * 60 * 60)) {
        on_cleanup(move || timer.clear());
    }
}

/// Asks once for each new version. Saying later leaves the button in the title bar.
#[component]
pub fn Prompt(state: State) -> impl IntoView {
    let later = RwSignal::new(None::<String>);
    let wanted = move || {
        state
            .update
            .get()
            .filter(|version| later.get().as_ref() != Some(version))
    };
    view! {
        <Show when=move || wanted().is_some() && !state.opening.get()>
            <div class="update-ask" role="dialog" aria-label="Update available">
                <strong>
                    {move || {
                        format!("Clipdeck {} is ready", state.update.get().unwrap_or_default())
                    }}
                </strong>
                <span class="muted">"Update now? Clipdeck restarts when it is done."</span>
                <div class="row">
                    <button class="primary" data-test="update-yes" on:click=move |_| {
                        later.set(state.update.get_untracked());
                        install(state)
                    }>"Update"</button>
                    <button class="quiet" on:click=move |_| later.set(state.update.get_untracked())>
                        "Later"
                    </button>
                </div>
            </div>
        </Show>
    }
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
