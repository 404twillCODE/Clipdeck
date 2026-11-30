//! First launch: one question, then you are in.
use super::*;
use crate::state::State;
use crate::util::request;
use serde_json::json;

#[component]
pub fn Welcome(state: State) -> impl IntoView {
    let choose = move |role: &'static str| {
        spawn_local(async move {
            match request("choose_role", json!({ "role": role })).await {
                // Start again with the chosen job in place.
                Ok(_) => {
                    let _ = window().location().reload();
                }
                Err(e) => state.toast.set(e),
            }
        })
    };
    view! {
        <div class="page welcome">
            <h2>"What does this computer do?"</h2>
            <p class="muted">"One question, then you're in. You can change it later."</p>
            <div class="roles">
                <button data-test="role-library" on:click=move |_| choose("library")>
                    <strong>"It keeps the clips"</strong>
                    <span>
                        "Your recordings are saved here. It sorts them and shares them with your other computers."
                    </span>
                </button>
                <button data-test="role-viewer" on:click=move |_| choose("viewer")>
                    <strong>"It watches the clips"</strong>
                    <span>"Browse, edit and share clips that live on another computer."</span>
                </button>
            </div>
        </div>
    }
}
