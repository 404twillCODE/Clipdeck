//! Folder fields and shared output panel.
use super::*;
use crate::icons::Icon;
use crate::state::State;

#[component]
pub fn SourceList(state: State) -> impl IntoView {
    let typed = RwSignal::new(String::new());
    let add_typed = move || {
        state.add_source(&typed.get_untracked());
        typed.set(String::new());
    };
    let remove = move |folder: String| {
        state.source.update(|s| {
            *s = s
                .lines()
                .filter(|l| *l != folder)
                .collect::<Vec<_>>()
                .join("\n");
        })
    };
    view! {
        <div class="stack">
            <ul class="folder-list">
                <li class="none" hidden=move || !state.source.with(|s| s.trim().is_empty())>
                    "No capture folders yet."
                </li>
                {move || {
                    state
                        .source
                        .get()
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .map(str::to_owned)
                        .map(|folder| {
                            let gone = folder.clone();
                            view! {
                                <li>
                                    <Icon name="folder" />
                                    <span>{folder}</span>
                                    <button
                                        class="icon-button"
                                        aria-label="Remove folder"
                                        title="Remove"
                                        on:click=move |_| remove(gone.clone())
                                    >
                                        <Icon name="close" />
                                    </button>
                                </li>
                            }
                        })
                        .collect_view()
                }}
            </ul>
            <div class="row">
                <button
                    hidden=move || state.remote.get()
                    on:click=move |_| state.pick(move |p| state.add_source(&p))
                >
                    <Icon name="plus" />
                    "Add folder"
                </button>
                <button class="quiet" on:click=move |_| state.find_capture_folders()>
                    "Find common folders"
                </button>
                <button
                    class="quiet"
                    hidden=move || state.remote.get()
                    on:click=move |_| state.load(true)
                >
                    "Import old settings"
                </button>
            </div>
            <form
                class="row nowrap"
                on:submit=move |e| {
                    e.prevent_default();
                    add_typed()
                }
            >
                <input
                    class="grow"
                    data-test="source-input"
                    aria-label="Capture folder path"
                    placeholder="Or paste a folder path"
                    bind:value=typed
                />
                <button type="submit" data-test="source-add">"Add"</button>
            </form>
        </div>
    }
}

#[component]
pub fn LibraryField(state: State) -> impl IntoView {
    view! {
        <div class="row nowrap end">
            <label class="field grow">
                "Main video folder"
                <input
                    data-test="library-folder"
                    prop:value=state.library
                    on:input=move |e| state.library.set(event_target_value(&e))
                    on:change=move |_| state.plan_folders()
                />
            </label>
            <button
                hidden=move || state.remote.get()
                on:click=move |_| {
                    state
                        .pick(move |p| {
                            state.library.set(p);
                            state.plan_folders();
                        })
                }
            >
                "Browse"
            </button>
        </div>
    }
}

#[component]
pub fn Output(state: State) -> impl IntoView {
    view! {
        <pre class="output" data-test="output" hidden=move || state.message.with(String::is_empty)>
            {state.message}
        </pre>
    }
}

/// The on/off choices kept outside the sorting options.
#[derive(Clone, Copy, Default, serde::Deserialize)]
pub struct Preferences {
    pub notify: bool,
    pub remote_delete: bool,
    pub remote_settings: bool,
    pub startup: bool,
}

#[component]
pub fn Switch(
    label: &'static str,
    detail: &'static str,
    test: &'static str,
    on: Signal<bool>,
    flip: Callback<bool>,
) -> impl IntoView {
    view! {
        <div class="setting">
            <div>
                <strong>{label}</strong>
                <p class="muted">{detail}</p>
            </div>
            <button
                class="switch"
                role="switch"
                data-test=test
                aria-label=label
                aria-checked=move || on.get().to_string()
                on:click=move |_| flip.run(!on.get_untracked())
            >
                <span></span>
            </button>
        </div>
    }
}

pub fn load_preferences(into: RwSignal<Preferences>) {
    spawn_local(async move {
        if let Ok(v) = crate::util::call("preferences").await {
            if let Ok(found) = serde_wasm_bindgen::from_value(v) {
                into.try_set(found);
            }
        }
    });
}
