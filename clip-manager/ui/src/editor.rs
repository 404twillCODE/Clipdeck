//! Cutting a clip up: trim the ends, split, take pieces out and zoom in. Nothing touches the
//! file until Save clip (which replaces it) or Export as (which makes a separate copy).
use crate::icons::Icon;
use crate::util::clock;
use leptos::prelude::*;

/// Shortest piece worth keeping, in seconds. The same as the trim handles allow.
pub const MIN_PIECE: f64 = 0.1;

type Span = (f64, f64);

/// `span` with `gone` taken out of it.
fn without(span: Span, gone: Span) -> impl Iterator<Item = Span> {
    [(span.0, span.1.min(gone.0)), (span.0.max(gone.1), span.1)]
        .into_iter()
        .filter(|(a, b)| b > a)
}

/// What is left between the two ends once the removed parts are gone.
pub fn kept(start: f64, end: f64, removed: &[Span]) -> Vec<Span> {
    let mut left = vec![(start, end)];
    for &gone in removed {
        left = left.into_iter().flat_map(|s| without(s, gone)).collect();
    }
    left.retain(|(a, b)| b - a >= MIN_PIECE);
    left
}

/// The piece around `at`, between the nearest ends and splits.
fn piece_at(at: f64, start: f64, end: f64, splits: &[f64]) -> Span {
    let from = splits
        .iter()
        .copied()
        .filter(|&s| s <= at && s > start)
        .fold(start, f64::max);
    let to = splits
        .iter()
        .copied()
        .filter(|&s| s > at && s < end)
        .fold(end, f64::min);
    (from, to)
}

fn is_removed(at: f64, removed: &[Span]) -> bool {
    removed.iter().any(|&(a, b)| at >= a && at < b)
}

/// The zoom as fractions of the picture: where its centre is, and how many times closer.
#[derive(Clone, Copy, PartialEq)]
pub struct Zoom {
    pub x: f64,
    pub y: f64,
    pub times: f64,
}

impl Zoom {
    /// Left, top, width and height as fractions of the picture, never reaching outside it.
    pub fn rect(self) -> (f64, f64, f64, f64) {
        let side = 1.0 / self.times.max(1.0);
        let left = (self.x - side / 2.0).clamp(0.0, 1.0 - side);
        let top = (self.y - side / 2.0).clamp(0.0, 1.0 - side);
        (left, top, side, side)
    }
}

#[derive(Clone)]
struct Before {
    start: f64,
    end: f64,
    splits: Vec<f64>,
    removed: Vec<Span>,
    zoom: Option<Zoom>,
}

/// Everything chosen in the editor. The two ends belong to the player, which has keys for them.
#[derive(Clone, Copy)]
pub struct Cuts {
    pub start: RwSignal<f64>,
    pub end: RwSignal<f64>,
    splits: RwSignal<Vec<f64>>,
    removed: RwSignal<Vec<Span>>,
    pub zoom: RwSignal<Option<Zoom>>,
    undo: RwSignal<Vec<Before>>,
}

impl Cuts {
    pub fn new() -> Self {
        Self {
            start: RwSignal::new(0.0),
            end: RwSignal::new(0.0),
            splits: RwSignal::new(Vec::new()),
            removed: RwSignal::new(Vec::new()),
            zoom: RwSignal::new(None),
            undo: RwSignal::new(Vec::new()),
        }
    }

    /// A clip of this length, with nothing chosen yet.
    pub fn reset(self, length: f64) {
        self.start.set(0.0);
        self.end.set(length);
        self.splits.set(Vec::new());
        self.removed.set(Vec::new());
        self.zoom.set(None);
        self.undo.set(Vec::new());
    }

    pub fn remember(self) {
        let now = Before {
            start: self.start.get_untracked(),
            end: self.end.get_untracked(),
            splits: self.splits.get_untracked(),
            removed: self.removed.get_untracked(),
            zoom: self.zoom.get_untracked(),
        };
        self.undo.update(|u| u.push(now));
    }

    pub fn back(self) {
        let mut last = None;
        self.undo.update(|u| last = u.pop());
        if let Some(b) = last {
            self.start.set(b.start);
            self.end.set(b.end);
            self.splits.set(b.splits);
            self.removed.set(b.removed);
            self.zoom.set(b.zoom);
        }
    }

    pub fn split(self, at: f64) {
        let (from, to) = piece_at(
            at,
            self.start.get_untracked(),
            self.end.get_untracked(),
            &self.splits.get_untracked(),
        );
        if at - from >= MIN_PIECE && to - at >= MIN_PIECE {
            self.remember();
            self.splits.update(|s| s.push(at));
        }
    }

    /// Takes out the piece under the playhead, or puts it back if it was already out.
    pub fn toggle_piece(self, at: f64) {
        let piece = piece_at(
            at,
            self.start.get_untracked(),
            self.end.get_untracked(),
            &self.splits.get_untracked(),
        );
        let out = is_removed(at, &self.removed.get_untracked());
        // The only piece left stays.
        if !out
            && self
                .pieces_untracked()
                .iter()
                .all(|&(a, b)| a >= piece.0 && b <= piece.1)
        {
            return;
        }
        self.remember();
        self.removed.update(|r| {
            if out {
                *r = r.iter().flat_map(|&s| without(s, piece)).collect();
            } else {
                r.push(piece);
            }
        });
    }

    pub fn pieces(self) -> Vec<Span> {
        self.removed
            .with(|r| kept(self.start.get(), self.end.get(), r))
    }

    pub fn pieces_untracked(self) -> Vec<Span> {
        self.removed
            .with_untracked(|r| kept(self.start.get_untracked(), self.end.get_untracked(), r))
    }

    pub fn length_kept(self) -> f64 {
        self.pieces().iter().map(|(a, b)| b - a).sum()
    }

    /// Whether saving would change anything.
    pub fn changed(self, length: f64) -> bool {
        let pieces = self.pieces();
        self.zoom.with(Option::is_some)
            || match pieces.as_slice() {
                [(a, b)] => *a > 0.05 || *b < length - 0.05,
                pieces => !pieces.is_empty(),
            }
    }

    /// Where playback should jump to, if it is inside a removed part.
    pub fn skip_from(self, at: f64) -> Option<f64> {
        self.removed.with_untracked(|r| {
            r.iter()
                .find(|&&(a, b)| at >= a && at < b - 0.02)
                .map(|&(_, b)| b)
        })
    }

    /// What the backend is told to keep.
    pub fn request(self, id: i64) -> serde_json::Value {
        let zoom = self.zoom.get_untracked().map(|z| {
            let (x, y, w, h) = z.rect();
            serde_json::json!({ "x": x, "y": y, "w": w, "h": h })
        });
        let pieces = self.pieces_untracked();
        let mut args = serde_json::json!({ "id": id, "pieces": pieces, "zoom": zoom });
        // An older library computer knows only a start and an end. Never sent with cuts or a
        // zoom: it would trim and silently leave those out.
        if let ([(a, b)], None) = (pieces.as_slice(), self.zoom.get_untracked()) {
            args["start"] = (*a).into();
            args["end"] = (*b).into();
        }
        args
    }
}

#[component]
pub fn Editor(
    cuts: Cuts,
    time: RwSignal<f64>,
    length: RwSignal<f64>,
    playing: RwSignal<bool>,
    strip: RwSignal<Vec<String>>,
    confirm: RwSignal<bool>,
    /// Saving or exporting: how far it is, or empty when idle.
    working: RwSignal<String>,
    seek: Callback<f64>,
    play: Callback<()>,
    set_start: Callback<f64>,
    set_end: Callback<f64>,
    save: Callback<()>,
    export: Callback<&'static str>,
    stop: Callback<()>,
    close: Callback<()>,
) -> impl IntoView {
    let exporting = RwSignal::new(false);
    let percent = move |value: f64| {
        if length.get() > 0.0 {
            value / length.get() * 100.0
        } else {
            0.0
        }
    };
    let busy = move || !working.with(String::is_empty);
    let out = move || cuts.removed.with(|r| is_removed(time.get(), r));
    view! {
        <div class="edit-bar">
            <button data-test="play-cut" on:click=move |_| play.run(())>
                <Show when=move || playing.get() fallback=|| view! { <Icon name="play" /> "Play" }>
                    <Icon name="pause" />
                    "Pause"
                </Show>
            </button>
            <span class="time">{move || format!("{} / {}", clock(time.get()), clock(length.get()))}</span>
            <span class="grow"></span>
            <button data-test="split" title="Split here (S)" on:click=move |_| cuts.split(time.get_untracked())>
                <Icon name="trim" />
                "Split"
                <kbd>"S"</kbd>
            </button>
            <button
                data-test="remove-piece"
                title="Take out the piece under the line (X)"
                on:click=move |_| cuts.toggle_piece(time.get_untracked())
            >
                <Icon name="trash" />
                {move || if out() { "Put piece back" } else { "Remove piece" }}
            </button>
            <button
                data-test="zoom"
                aria-pressed=move || cuts.zoom.with(Option::is_some).to_string()
                on:click=move |_| {
                    cuts.remember();
                    cuts.zoom
                        .update(|z| {
                            *z = if z.is_some() {
                                None
                            } else {
                                Some(Zoom { x: 0.5, y: 0.5, times: 1.5 })
                            };
                        });
                }
            >
                <Icon name="search" />
                "Zoom"
            </button>
            <Show when=move || cuts.zoom.with(Option::is_some)>
                <input
                    type="range"
                    class="zoom-amount"
                    aria-label="How far to zoom"
                    min="1.1"
                    max="4"
                    step="0.1"
                    prop:value=move || cuts.zoom.get().map_or(1.5, |z| z.times).to_string()
                    on:input=move |e| {
                        if let Ok(times) = event_target_value(&e).parse() {
                            cuts.zoom
                                .update(|z| {
                                    if let Some(z) = z {
                                        z.times = times;
                                    }
                                });
                        }
                    }
                />
            </Show>
            <button
                data-test="undo-edit"
                title="Undo (Z)"
                disabled=move || cuts.undo.with(Vec::is_empty)
                on:click=move |_| cuts.back()
            >
                <Icon name="arrow-back" />
                "Undo"
            </button>
        </div>
        <div
            class="trim-track"
            on:click=move |e| {
                use wasm_bindgen::JsCast;
                if let Some(track) = e
                    .current_target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                {
                    let bounds = track.get_bounding_client_rect();
                    let part = (f64::from(e.client_x()) - bounds.left()) / bounds.width();
                    seek.run(part * length.get_untracked());
                }
            }
        >
            <div class="filmstrip">
                {move || {
                    strip.get().into_iter().map(|src| view! { <img alt="" src=src /> }).collect_view()
                }}
            </div>
            <div
                class="trim-shade"
                style:left="0"
                style:width=move || format!("{}%", percent(cuts.start.get()))
            ></div>
            <div
                class="trim-shade"
                style:right="0"
                style:width=move || format!("{}%", 100.0 - percent(cuts.end.get()))
            ></div>
            {move || {
                cuts.removed
                    .get()
                    .into_iter()
                    .map(|(a, b)| {
                        view! {
                            <div
                                class="cut-out"
                                style:left=format!("{}%", percent(a))
                                style:width=format!("{}%", percent(b - a))
                            ></div>
                        }
                    })
                    .collect_view()
            }}
            {move || {
                cuts.pieces()
                    .into_iter()
                    .map(|(a, b)| {
                        view! {
                            <div
                                class="trim-region"
                                style:left=format!("{}%", percent(a))
                                style:width=format!("{}%", percent(b - a))
                            ></div>
                        }
                    })
                    .collect_view()
            }}
            {move || {
                cuts.splits
                    .get()
                    .into_iter()
                    .map(|at| {
                        view! { <div class="split-line" style:left=format!("{}%", percent(at))></div> }
                    })
                    .collect_view()
            }}
            <div class="playhead" style:left=move || format!("{}%", percent(time.get()))></div>
            <input
                type="range"
                data-test="trim-start"
                aria-label="Trim start"
                min="0"
                step="0.001"
                max=move || length.get().to_string()
                prop:value=move || cuts.start.get().to_string()
                on:pointerdown=move |_| cuts.remember()
                on:input=move |e| {
                    if let Ok(v) = event_target_value(&e).parse() {
                        set_start.run(v);
                        seek.run(cuts.start.get_untracked());
                    }
                }
            />
            <input
                type="range"
                data-test="trim-end"
                aria-label="Trim end"
                min="0"
                step="0.001"
                max=move || length.get().to_string()
                prop:value=move || cuts.end.get().to_string()
                on:pointerdown=move |_| cuts.remember()
                on:input=move |e| {
                    if let Ok(v) = event_target_value(&e).parse() {
                        set_end.run(v);
                        seek.run(cuts.end.get_untracked());
                    }
                }
            />
        </div>
        <div class="edit-facts">
            <span class="muted">
                {move || {
                    if cuts.pieces().len() > 1 || cuts.zoom.with(Option::is_some) {
                        "Drag the ends to trim. Split to cut out the middle."
                    } else {
                        "Drag the ends to trim, or Split. A trim can start a few seconds early, on a keyframe."
                    }
                }}
            </span>
            <span class="selection time">
                {move || format!("New length {}", clock(cuts.length_kept()))}
            </span>
        </div>
        <div class="edit-foot">
            <button class="quiet" data-test="cancel-edit" disabled=busy on:click=move |_| close.run(())>
                "Cancel"
            </button>
            <span class="grow"></span>
            <Show when=busy>
                <span class="muted">{move || working.get()}</span>
                <button class="quiet" on:click=move |_| stop.run(())>"Stop"</button>
            </Show>
            <Show when=move || exporting.get() && !busy()>
                {[("trim", "Video"), ("vertical", "Vertical 9:16"), ("gif", "GIF"), ("webm", "WebM")]
                    .map(|(kind, label)| {
                        view! {
                            <button
                                data-test=format!("export-{kind}")
                                on:click=move |_| {
                                    exporting.set(false);
                                    export.run(kind);
                                }
                            >
                                {label}
                            </button>
                        }
                    })}
            </Show>
            <button
                data-test="export-as"
                title="Makes a separate copy in Exports and leaves the clip as it is"
                aria-pressed=move || exporting.get().to_string()
                disabled=busy
                on:click=move |_| exporting.update(|e| *e = !*e)
            >
                "Export as…"
            </button>
            <button
                class="primary"
                data-test="save-trim"
                class:danger-fill=move || confirm.get()
                disabled=move || busy() || !cuts.changed(length.get())
                on:click=move |_| save.run(())
                on:blur=move |_| confirm.set(false)
            >
                {move || {
                    if !confirm.get() {
                        "Save clip"
                    } else if cuts.pieces().len() > 1 || cuts.zoom.with(Option::is_some) {
                        "Replace the clip? It will be re-encoded"
                    } else {
                        "Replace the clip with this part?"
                    }
                }}
            </button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_parts_leave_the_pieces_around_them() {
        assert_eq!(kept(0.0, 10.0, &[]), [(0.0, 10.0)]);
        assert_eq!(kept(1.0, 9.0, &[(3.0, 5.0)]), [(1.0, 3.0), (5.0, 9.0)]);
        // An end dragged into a removed part, and slivers too short to keep.
        assert_eq!(kept(4.0, 9.0, &[(3.0, 5.0), (8.95, 9.0)]), [(5.0, 8.95)]);
        assert!(kept(3.0, 5.0, &[(0.0, 10.0)]).is_empty());
        assert_eq!(piece_at(4.0, 1.0, 9.0, &[3.0, 6.0, 0.5]), (3.0, 6.0));
    }

    #[test]
    fn a_zoom_never_reaches_outside_the_picture() {
        let z = Zoom {
            x: 0.99,
            y: 0.0,
            times: 2.0,
        };
        assert_eq!(z.rect(), (0.5, 0.0, 0.5, 0.5));
    }
}
