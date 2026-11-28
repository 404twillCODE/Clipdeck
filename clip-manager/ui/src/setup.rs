//! First-run assistant.
use super::*;
use crate::forms::{LibraryField, Output, SourceList};
use crate::options::{Categories, Layout, MoveChoice, Naming, Software};
use crate::state::State;

#[component]
pub fn Setup(state: State) -> impl IntoView {
    let step = state.setup_step;
    let blocked = move || match step.get() {
        0 => state.source.with(|s| s.trim().is_empty()),
        1 => state.library.with(|s| s.trim().is_empty()),
        _ => false,
    };
    let moving = move || {
        serde_json::from_str::<serde_json::Value>(&state.options.get())
            .is_ok_and(|o| o["move_files"].as_bool() == Some(true))
    };
    let go = move |to: usize| {
        // Start from the capture folder: sorted videos can live in folders inside it.
        if to == 1 && state.library.with_untracked(|s| s.trim().is_empty()) {
            let first = state
                .source
                .with_untracked(|s| s.lines().next().unwrap_or_default().to_owned());
            state.library.set(first);
        }
        if to == 1 {
            state.plan_folders();
        }
        state.message.set(String::new());
        step.set(to);
        // The last step shows what will happen straight away; confirming is the only action.
        if to == 2 {
            state.run("preview");
        }
    };
    view! {
        <div class="page">
            <div class="wizard">
                <ol class="steps">
                    {["Captures", "Library", "Review"]
                        .into_iter()
                        .enumerate()
                        .map(|(n, label)| {
                            view! {
                                <li
                                    class:done=move || { step.get() > n }
                                    aria-current=move || (step.get() == n).then_some("step")
                                >
                                    {label}
                                </li>
                            }
                        })
                        .collect_view()}
                </ol>
                <div class="page-head">
                    <h2>
                        {move || match step.get() {
                            0 => "Where do your recordings land?",
                            1 => "Where should sorted videos go?",
                            _ => "Check it before anything is sorted",
                        }}
                    </h2>
                    <p class="muted">
                        {move || match step.get() {
                            0 => "Add the folders your recording software saves into.",
                            1 => {
                                "Each kind gets its own folder. They can sit inside the folder OBS saves into."
                            }
                            _ => "Nothing changes until you confirm.",
                        }}
                    </p>
                </div>
                <div class="panel" hidden=move || step.get() != 0>
                    <Software raw=state.options />
                    <SourceList state=state />
                </div>
                <div class="panel" hidden=move || step.get() != 1>
                    <LibraryField state=state />
                    <Categories state=state />
                    <MoveChoice raw=state.options />
                    <Naming raw=state.options />
                    <Layout raw=state.options />
                </div>
                <div class="panel" hidden=move || step.get() != 2>
                    <dl class="facts">
                        <dt>"From"</dt>
                        <dd class="lines">{state.source}</dd>
                        <dt>"To"</dt>
                        <dd>{state.library}</dd>
                        <dt>"Files are"</dt>
                        <dd>
                            {move || {
                                if moving() {
                                    "Moved into the folders you chose"
                                } else {
                                    "Copied; originals stay"
                                }
                            }}
                        </dd>
                    </dl>
                </div>
                <Output state=state />
                <div class="wizard-actions">
                    <button
                        class="quiet back"
                        hidden=move || step.get() == 0
                        on:click=move |_| go(step.get_untracked().saturating_sub(1))
                    >
                        "Back"
                    </button>
                    <button
                        class="primary"
                        data-test="continue"
                        hidden=move || { step.get() >= 2 }
                        disabled=blocked
                        on:click=move |_| go((step.get_untracked() + 1).min(2))
                    >
                        "Continue"
                    </button>
                    <button
                        hidden=move || step.get() != 2 || state.reviewed_current()
                        on:click=move |_| state.run("preview")
                    >
                        "Check again"
                    </button>
                    <button
                        class="primary"
                        data-test="apply"
                        hidden=move || step.get() != 2
                        disabled=move || !state.reviewed_current()
                        on:click=move |_| state.run("start")
                    >
                        "Confirm and start"
                    </button>
                </div>
            </div>
        </div>
    }
}
