use super::*;
use crate::forms::Output;
use crate::state::State;

/// Command, title, explanation and button label.
const ACTIONS: [(&str, &str, &str, &str); 5] = [
    (
        "undo",
        "Undo the last change",
        "Reverses the latest rename, move or Vault copy. Deleting cannot be undone.",
        "Undo",
    ),
    (
        "recent",
        "Recently sorted",
        "Lists the latest files added to your library.",
        "Show",
    ),
    (
        "index_library",
        "Index existing videos",
        "Adds videos already in the library folder without moving them.",
        "Index",
    ),
    (
        "overview",
        "Storage and history",
        "Space used, missing files and recent operations.",
        "Show",
    ),
    (
        "logs",
        "Activity log",
        "Details for working out why something did not sort.",
        "Open",
    ),
];

#[component]
pub fn Activity(state: State) -> impl IntoView {
    view! {
        <div class="page">
            <div class="page-head">
                <h2>"Activity"</h2>
            </div>
            <div class="action-list">
                {ACTIONS
                    .map(|(cmd, title, text, button)| {
                        view! {
                            <div>
                                <div>
                                    <h3>{title}</h3>
                                    <p>{text}</p>
                                </div>
                                <button
                                    data-test=format!("activity-{cmd}")
                                    on:click=move |_| state.run(cmd)
                                >
                                    {button}
                                </button>
                            </div>
                        }
                    })}
            </div>
            <div class="activity-output">
                <Output state=state />
            </div>
        </div>
    }
}
