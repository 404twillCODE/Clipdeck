//! Editors for the sorting options, which are stored as JSON.
use super::*;
use crate::icons::Icon;
use crate::state::{preset_rule, State, PRESETS};
use serde_json::{json, Value};

fn edit(raw: RwSignal<String>, change: impl FnOnce(&mut Value)) {
    if let Ok(mut opts) = serde_json::from_str(&raw.get_untracked()) {
        change(&mut opts);
        raw.set(serde_json::to_string_pretty(&opts).unwrap_or_default());
    }
}

fn value(raw: RwSignal<String>) -> Value {
    serde_json::from_str(&raw.get()).unwrap_or_default()
}

fn text(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or_default().to_owned()
}

fn with_rules(raw: RwSignal<String>, change: impl FnOnce(&mut Vec<Value>)) {
    edit(raw, |o| {
        if !o["rules"].is_array() {
            o["rules"] = json!([]);
        }
        if let Some(rules) = o["rules"].as_array_mut() {
            change(rules);
        }
    })
}

#[component]
fn CategoryCard(state: State, index: usize, row: Value) -> impl IntoView {
    let raw = state.options;
    let set = move |key: &'static str, new: Value| {
        with_rules(raw, |rules| {
            if let Some(rule) = rules.get_mut(index) {
                rule[key] = new;
            }
        })
    };
    let shift = move |dir: isize| {
        with_rules(raw, |rules| {
            let other = index.saturating_add_signed(dir);
            if other < rules.len() {
                rules.swap(index, other);
            }
        })
    };
    let name = text(&row, "name");
    let tall = row["tall"].as_bool().unwrap_or(name == "Vertical clips");
    let words = text(&row, "keywords");
    let leftovers = words.trim().is_empty() && !tall;
    let sep = if state.folders_unix() { '/' } else { '\\' };
    let folder_hint = format!("Main folder{sep}{name}");
    view! {
        <fieldset class="rule" data-test=format!("category-{name}")>
            <div class="rule-head">
                <input
                    class="category-name"
                    data-test="category-name"
                    aria-label="Category name"
                    prop:value=name.clone()
                    on:change=move |e| {
                        let new = event_target_value(&e).trim().to_owned();
                        let mut refused = false;
                        with_rules(raw, |rules| {
                            let taken = rules.iter().enumerate().any(|(i, r)| {
                                i != index
                                    && r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&new))
                            });
                            if new.is_empty() || taken || new.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
                                refused = true;
                            } else if let Some(rule) = rules.get_mut(index) {
                                // Keep the tall-video choice when the old name implied it.
                                rule["tall"] = json!(tall);
                                rule["name"] = json!(new);
                            }
                        });
                        if refused {
                            state.message.set(
                                "Use a unique category name without \\ / : * ? \" < > |".into(),
                            );
                            raw.notify();
                        }
                    }
                />
                <button class="icon-button" title="Move up" aria-label="Move up" on:click=move |_| shift(-1)>
                    <Icon name="up" />
                </button>
                <button class="icon-button" title="Move down" aria-label="Move down" on:click=move |_| shift(1)>
                    <Icon name="down" />
                </button>
                <button
                    class="icon-button"
                    title="Remove category"
                    aria-label="Remove category"
                    on:click=move |_| with_rules(
                        raw,
                        |rules| {
                            if index < rules.len() {
                                rules.remove(index);
                            }
                        },
                    )
                >
                    <Icon name="trash" />
                </button>
            </div>
            <div class="row nowrap end wide">
                <label class="field grow">
                    "Folder"
                    <input
                        data-test="category-folder"
                        placeholder=folder_hint
                        prop:value=text(&row, "destination")
                        on:change=move |e| set("destination", json!(event_target_value(&e).trim()))
                    />
                </label>
                <button
                    hidden=move || state.remote.get()
                    on:click=move |_| state.pick(move |path| set("destination", json!(path)))
                >
                    "Browse"
                </button>
            </div>
            <label class="field wide">
                "When the file name contains (separate words with commas)"
                <input
                    prop:value=words
                    placeholder=if tall { "" } else { "Empty: takes whatever matches nothing else" }
                    on:change=move |e| set("keywords", json!(event_target_value(&e)))
                />
            </label>
            <label class="check wide">
                <input
                    type="checkbox"
                    prop:checked=tall
                    on:change=move |e| set("tall", json!(event_target_checked(&e)))
                />
                "Also put tall (vertical) videos here"
            </label>
            <Show when=move || leftovers>
                <p class="muted wide">"Everything that matches no other category goes here."</p>
            </Show>
        </fieldset>
    }
}

/// The user's own list of categories, each with a folder and what belongs in it.
#[component]
pub fn Categories(state: State) -> impl IntoView {
    let raw = state.options;
    let example = RwSignal::new(String::new());
    let result = RwSignal::new(String::new());
    let rules = Memo::new(move |_| value(raw)["rules"].as_array().cloned().unwrap_or_default());
    let missing =
        move |name: &str| !rules.with(|all| all.iter().any(|r| r["name"].as_str() == Some(name)));
    let add_preset =
        move |(name, key, words, tall): (&'static str, &'static str, &'static str, bool)| {
            let library = state.library.get_untracked();
            spawn_local(async move {
                let found = crate::util::request("suggest_folders", json!({ "library": library }))
                    .await
                    .ok()
                    .and_then(|v| serde_wasm_bindgen::from_value::<Value>(v).ok())
                    .unwrap_or_default();
                with_rules(raw, |all| {
                    all.push(preset_rule(
                        name,
                        words,
                        tall,
                        found[key].as_str().unwrap_or_default(),
                    ))
                });
            })
        };
    let add_custom = move |_| {
        with_rules(raw, |all| {
            let taken = |n: &str| all.iter().any(|r| r["name"].as_str() == Some(n));
            let name = (1..)
                .map(|n| format!("Category {n}"))
                .find(|n| !taken(n))
                .unwrap_or_default();
            all.push(preset_rule(&name, "", false, ""));
        })
    };
    let test = move || {
        spawn_local(async move {
            let args = json!({"options": raw.get_untracked(), "name": example.get_untracked()});
            let answer = crate::util::request("test_filename", args).await;
            result.set(match answer {
                Ok(v) => format!("Goes to: {}", v.as_string().unwrap_or_default()),
                Err(e) => e,
            });
        })
    };
    view! {
        <div class="stack">
            <div>
                <h3>"Categories"</h3>
                <p class="muted">
                    "Rename, remove or add your own. When two match, the one higher up wins."
                </p>
            </div>
            {move || {
                rules
                    .get()
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| view! { <CategoryCard state=state index=index row=row /> })
                    .collect_view()
            }}
            <div class="row">
                <button data-test="add-category" on:click=add_custom>
                    <Icon name="plus" />
                    "Add category"
                </button>
                {PRESETS
                    .map(|preset| {
                        view! {
                            <button
                                class="quiet"
                                hidden=move || !missing(preset.0)
                                on:click=move |_| add_preset(preset)
                            >
                                {format!("Add {}", preset.0)}
                            </button>
                        }
                    })}
            </div>
            <form
                class="row nowrap"
                on:submit=move |e| {
                    e.prevent_default();
                    test()
                }
            >
                <input
                    class="grow"
                    aria-label="Try a filename"
                    placeholder="Try a filename to see where it goes"
                    bind:value=example
                />
                <button type="submit">"Test"</button>
            </form>
            <output class="muted">{result}</output>
        </div>
    }
}

#[component]
pub fn Layout(raw: RwSignal<String>) -> impl IntoView {
    let flat = move || value(raw)["classify"].as_bool() == Some(false);
    let by_game = move || value(raw)["game_folders"].as_bool() == Some(true);
    view! {
        <label class="field">
            "Library layout"
            <select prop:value=move || if flat() { "flat" } else { "dated" } on:change=move |e| edit(
                raw,
                |o| o["classify"] = json!(event_target_value(&e) == "dated"),
            )>
                <option value="dated" selected=move || !flat()>
                    "A new folder for each day"
                </option>
                <option value="flat" selected=flat>
                    "No day folders"
                </option>
            </select>
        </label>
        <label class="field">
            "Games"
            <select
                data-test="game-folders"
                prop:value=move || if by_game() { "each" } else { "together" }
                on:change=move |e| edit(
                    raw,
                    |o| o["game_folders"] = json!(event_target_value(&e) == "each"),
                )
            >
                <option value="together" selected=move || !by_game()>
                    "All games together"
                </option>
                <option value="each" selected=by_game>
                    "A folder for each game"
                </option>
            </select>
        </label>
    }
}

/// File name patterns offered in plain words.
const NAMES: [(&str, &str); 4] = [
    (
        "{n:3}",
        "Numbered, counting up in each folder: 001, 002, 003",
    ),
    ("{original}", "Keep the name OBS gave it"),
    ("{date} {time}", "Date and time recorded"),
    ("{game} {date} {time}", "Game, date and time"),
];

#[component]
pub fn Naming(raw: RwSignal<String>) -> impl IntoView {
    let template = move || text(&value(raw), "template");
    let custom = move || !NAMES.iter().any(|(pattern, _)| *pattern == template());
    let save = move |pattern: String| edit(raw, |o| o["template"] = json!(pattern));
    view! {
        <label class="field">
            "Name the sorted files"
            <select prop:value=template on:change=move |e| save(event_target_value(&e))>
                {NAMES
                    .map(|(pattern, label)| {
                        view! {
                            <option value=pattern selected=move || template() == pattern>
                                {label}
                            </option>
                        }
                    })}
                <Show when=custom>
                    <option value=template selected=true>
                        {move || format!("Custom: {}", template())}
                    </option>
                </Show>
            </select>
        </label>
    }
}

#[component]
pub fn MoveChoice(raw: RwSignal<String>) -> impl IntoView {
    let moving = move || value(raw)["move_files"].as_bool() == Some(true);
    view! {
        <label class="field">
            "After a video is sorted"
            <select
                data-test="move-choice"
                prop:value=move || if moving() { "move" } else { "copy" }
                on:change=move |e| edit(
                    raw,
                    |o| o["move_files"] = json!(event_target_value(&e) == "move"),
                )
            >
                <option value="move" selected=moving>
                    "Move it out of the capture folder"
                </option>
                <option value="copy" selected=move || !moving()>
                    "Copy it and leave the original"
                </option>
            </select>
        </label>
    }
}

#[component]
pub fn Vault(state: State) -> impl IntoView {
    let raw = state.options;
    let browse = move |_| state.pick(move |path| edit(raw, |o| o["vault"] = json!(path)));
    view! {
        <div class="row nowrap end">
            <label class="field grow">
                "Vault folder"
                <input
                    prop:value=move || text(&value(raw), "vault")
                    on:change=move |e| edit(raw, |o| o["vault"] = json!(event_target_value(&e)))
                />
            </label>
            <button hidden=move || state.remote.get() on:click=browse>"Browse"</button>
        </div>
    }
}

#[component]
pub fn Software(raw: RwSignal<String>) -> impl IntoView {
    let software = move || {
        value(raw)["capture_software"]
            .as_str()
            .unwrap_or("Other")
            .to_owned()
    };
    view! {
        <label class="field">
            "Recording software"
            <select prop:value=software on:change=move |e| edit(
                raw,
                |o| o["capture_software"] = json!(event_target_value(&e)),
            )>
                {[
                    "Other",
                    "OBS Studio",
                    "NVIDIA App",
                    "AMD ReLive",
                    "Xbox Game Bar",
                    "Steam",
                    "Medal",
                    "Outplayed",
                ]
                    .map(|s| view! { <option selected=move || software() == s>{s}</option> })}
            </select>
        </label>
    }
}
