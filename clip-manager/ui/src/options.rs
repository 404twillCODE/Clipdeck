use super::*;
use serde_json::{json, Value};

fn edit(raw: ReadSignal<String>, save: WriteSignal<String>, fn_edit: impl FnOnce(&mut Value)) {
    if let Ok(mut opts) = serde_json::from_str(&raw.get_untracked()) {
        fn_edit(&mut opts);
        save.set(opts.to_string());
    }
}
#[component]
pub fn Rules(raw: ReadSignal<String>, save: WriteSignal<String>) -> impl IntoView {
    let (name, set_name) = signal(String::new());
    let (result, set_result) = signal(String::new());
    let change = move |i: usize, key: &str, value: String| {
        edit(raw, save, |o| o["rules"][i][key] = json!(value))
    };
    let shift = move |i: usize, dir: i32| {
        edit(raw, save, |o| {
            if let Some(rows) = o["rules"].as_array_mut() {
                let j = i.saturating_add_signed(dir as isize);
                if j < rows.len() {
                    rows.swap(i, j);
                }
            }
        })
    };
    let test = move |_| {
        spawn_local(async move {
            let args = json!({"options":raw.get_untracked(),"name":name.get_untracked()});
            let v = invoke(
                "test_filename",
                serde_wasm_bindgen::to_value(&args).unwrap(),
            )
            .await
            .unwrap_or_else(|e| e);
            set_result.set(v.as_string().unwrap_or_default());
        })
    };
    view! {
        <details data-group="Sorting">
            <summary>"Sorting rules"</summary>
            {move || {
                serde_json::from_str::<Value>(&raw.get())
                    .ok()
                    .and_then(|o| o["rules"].as_array().cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                    .map(|(i, row)| {
                        view! {
                            <fieldset>
                                <label>
                                    <input
                                        type="checkbox"
                                        prop:checked=row["enabled"].as_bool().unwrap_or(true)
                                        on:change=move |e| edit(
                                            raw,
                                            save,
                                            |o| {
                                                o["rules"][i]["enabled"] = json!(event_target_checked(&e));
                                            },
                                        )
                                    />
                                    "Enabled"
                                </label>
                                <label>
                                    "Category"
                                    <input
                                        prop:value=row["name"]
                                            .as_str()
                                            .unwrap_or_default()
                                            .to_string()
                                        on:change=move |e| change(i, "name", event_target_value(&e))
                                    />
                                </label>
                                <label>
                                    "Filename contains"
                                    <input
                                        prop:value=row["keywords"]
                                            .as_str()
                                            .unwrap_or_default()
                                            .to_string()
                                        on:change=move |e| change(
                                            i,
                                            "keywords",
                                            event_target_value(&e),
                                        )
                                    />
                                </label>
                                <label>
                                    "Destination override"
                                    <input
                                        prop:value=row["destination"]
                                            .as_str()
                                            .unwrap_or_default()
                                            .to_string()
                                        on:change=move |e| change(
                                            i,
                                            "destination",
                                            event_target_value(&e),
                                        )
                                    />
                                </label>
                                <button on:click=move |_| shift(i, -1)>"Move up"</button>
                                <button on:click=move |_| shift(i, 1)>"Move down"</button>
                                <button on:click=move |_| edit(
                                    raw,
                                    save,
                                    |o| {
                                        if let Some(rows) = o["rules"].as_array_mut() {
                                            rows.remove(i);
                                        }
                                    },
                                )>"Remove"</button>
                            </fieldset>
                        }
                    })
                    .collect_view()
            }}
            <button on:click=move |_| edit(
                raw,
                save,
                |o| {
                    if !o["rules"].is_array() {
                        o["rules"] = json!([]);
                    }
                    o["rules"]
                        .as_array_mut()
                        .unwrap()
                        .push(
                            json!(
                                {"name":"Highlights","keywords":"highlight","enabled":true,"destination":""}
                            ),
                        );
                },
            )>"Add rule"</button>
            <label>"Test filename"<input bind:value=(name, set_name) /></label>
            <button on:click=test>"Test rules"</button>
            <output>{result}</output>
        </details>
    }
}
#[component]
pub fn Preset(raw: ReadSignal<String>, save: WriteSignal<String>) -> impl IntoView {
    let field = move |key: &'static str| {
        let value = serde_json::from_str::<Value>(&raw.get()).unwrap_or_default();
        value[key].as_str().unwrap_or("").to_owned()
    };
    let layout = move || {
        if serde_json::from_str::<Value>(&raw.get()).unwrap_or_default()["classify"].as_bool()
            == Some(false)
        {
            "flat"
        } else {
            "dated"
        }
    };
    view! {
        <label data-group="Sorting">
            "Library layout"
            <select
                prop:value=layout
                on:change=move |e| edit(
                    raw,
                    save,
                    |o| o["classify"] = json!(event_target_value(&e)=="dated"),
                )
            >
                <option value="dated">"Category and date"</option>
                <option value="flat">"Single folder"</option>
            </select>
        </label>
        <label data-group="Naming">
            "Naming template"
            <input
                prop:value=move || field("template")
                on:change=move |e| edit(
                    raw,
                    save,
                    |o| o["template"] = json!(event_target_value(&e)),
                )
            />
        </label>
        <label data-group="Vault">
            "Vault folder"
            <input
                prop:value=move || field("vault")
                on:change=move |e| edit(raw, save, |o| o["vault"] = json!(event_target_value(&e)))
            />
        </label>
    }
}

#[component]
pub fn Software(raw: ReadSignal<String>, save: WriteSignal<String>) -> impl IntoView {
    let software = move || {
        serde_json::from_str::<Value>(&raw.get())
            .ok()
            .and_then(|o| o["capture_software"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "Other".into())
    };
    view! {
        <label>
            "Capture software"
            <select
                prop:value=software
                on:change=move |e| edit(
                    raw,
                    save,
                    |o| o["capture_software"] = json!(event_target_value(&e)),
                )
            >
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
                    .map(|s| view! { <option>{s}</option> })}
            </select>
        </label>
    }
}
