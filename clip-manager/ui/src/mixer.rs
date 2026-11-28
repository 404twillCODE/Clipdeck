use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlAudioElement, HtmlVideoElement};
fn video() -> Option<HtmlVideoElement> {
    document().get_element_by_id("clip-player")?.dyn_into().ok()
}
fn track(n: usize) -> Option<HtmlAudioElement> {
    document()
        .get_element_by_id(&format!("audio-track-{n}"))?
        .dyn_into()
        .ok()
}
pub fn sync(count: usize) {
    let Some(v) = video() else { return };
    for n in 0..count {
        if let Some(a) = track(n) {
            let t = v.current_time();
            if (a.current_time() - t).abs() > 0.15 {
                a.set_current_time(t);
            }
            a.set_playback_rate(v.playback_rate());
            if v.paused() || v.seeking() {
                let _ = a.pause();
            } else if a.paused() {
                let _ = a.play();
            }
        }
    }
}
#[component]
pub fn Mixer(paths: ReadSignal<Vec<String>>) -> impl IntoView {
    view! {
        <div class="mixer">
            {move || {
                paths
                    .get()
                    .into_iter()
                    .enumerate()
                    .map(|(n, path)| {
                        view! {
                            <label>
                                {format!("Track {}", n + 1)}
                                <input
                                    type="range"
                                    min="0"
                                    max="1"
                                    step="0.01"
                                    value="1"
                                    on:input=move |e| {
                                        if let (Some(a), Ok(gain)) = (
                                            track(n),
                                            event_target_value(&e).parse::<f64>(),
                                        ) {
                                            a.set_volume(gain);
                                        }
                                    }
                                />
                            </label>
                            <audio id=format!("audio-track-{n}") preload="auto" src=path></audio>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}
