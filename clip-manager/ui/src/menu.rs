//! The menu for a clip, opened with the right mouse button.
use super::*;
use crate::gallery::{Change, Entry, Id};
use crate::icons::Icon;
use crate::state::State;
use crate::util::{request, stem, tidy};

/// Where the pointer was, and the clip under it.
pub type Open = Option<(i32, i32, Entry)>;

/// Opens the menu for `entry` in place of the web view's own.
pub fn open(menu: RwSignal<Open>, event: &web_sys::MouseEvent, entry: &Entry) {
    event.prevent_default();
    menu.set(Some((event.client_x(), event.client_y(), entry.clone())));
}

/// The web view's own menu (Back, Reload, Inspect) only stays where text is typed.
pub fn no_browser_menu() {
    let listener = window_event_listener(leptos::ev::contextmenu, |event| {
        use wasm_bindgen::JsCast;
        let typing = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|e| matches!(e.tag_name().as_str(), "INPUT" | "TEXTAREA"));
        if !typing {
            event.prevent_default();
        }
    });
    on_cleanup(move || listener.remove());
}

/// Opens `entry` in the viewer from the menu.
fn view(state: State, entry: Entry, mode: &'static str, rename: bool) {
    state.menu.set(None);
    state.rename.set(rename);
    state.show(entry, mode);
}

fn manage(state: State, id: i64, action: &'static str, done: &'static str) {
    state.menu.set(None);
    if matches!(action, "clipboard" | "reveal") && state.remote.get_untracked() {
        state
            .toast
            .set("Getting the video from the other computer...".into());
    }
    spawn_local(async move {
        let change = Change {
            id,
            action: action.into(),
            value: String::new(),
        };
        match request("manage", change).await {
            Ok(_) => {
                state.toast.set(done.into());
                if matches!(action, "delete" | "vault") {
                    state.changed();
                }
            }
            Err(e) => state.toast.set(tidy(&e)),
        }
    });
}

/// The player lets go of the video before it is removed.
fn remove(state: State, id: i64) {
    if state
        .open
        .with_untracked(|o| o.as_ref().is_some_and(|o| o.id == id))
    {
        state.open.set(None);
    }
    manage(state, id, "delete", "Deleted.");
}

fn star(state: State, id: i64) {
    state.menu.set(None);
    spawn_local(async move {
        match request("favorite", Id { id }).await {
            Ok(_) => state.changed(),
            Err(e) => state.toast.set(tidy(&e)),
        }
    });
}

#[component]
pub fn ClipMenu(state: State) -> impl IntoView {
    let sure = RwSignal::new(false);
    let close = move || {
        state.menu.set(None);
        sure.set(false);
    };
    let escape = window_event_listener(leptos::ev::keydown, move |event| {
        if event.key() == "Escape" && state.menu.with_untracked(Option::is_some) {
            close();
        }
    });
    on_cleanup(move || escape.remove());
    view! {
        {move || state.menu.get().map(|(x, y, entry)| {
            sure.set(false);
            let width = window().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1280.0);
            let height = window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
            let left = f64::from(x).min(width - 300.0).max(4.0);
            let top = f64::from(y).min(height - 290.0).max(4.0);
            let id = entry.id;
            let favorite = entry.favorite;
            let (a, b, c, d) = (entry.clone(), entry.clone(), entry.clone(), entry.clone());
            view! {
                <div class="menu-shade" on:mousedown=move |_| close()></div>
                <div class="clip-menu" role="menu" data-test="clip-menu"
                    style:left=format!("{left}px") style:top=format!("{top}px")>
                    <span class="clip-menu-name">{stem(&entry.path)}</span>
                    <div class="menu-icons">
                        <button role="menuitem" class="go" data-test="menu-play" aria-label="Play" title="Play"
                            on:click=move |_| view(state, a.clone(), "Player", false)>
                            <Icon name="play" />
                        </button>
                        <button role="menuitem" data-test="menu-trim" aria-label="Edit" title="Edit"
                            on:click=move |_| view(state, b.clone(), "Editor", false)>
                            <Icon name="trim" />
                        </button>
                        <button role="menuitem" data-test="menu-copy" aria-label="Copy file" title="Copy file"
                            on:click=move |_| manage(state, id, "clipboard", "File copied.")>
                            <Icon name="copy" />
                        </button>
                        <button role="menuitem" class="vault" data-test="menu-vault" aria-label="Move to Vault" title="Move to Vault"
                            on:click=move |_| manage(state, id, "vault", "Moved to Vault.")>
                            <Icon name="vault" />
                        </button>
                        <button role="menuitem" class="danger" class:sure=sure data-test="menu-delete"
                            aria-label="Delete" title="Delete"
                            on:click=move |e| {
                                if e.detail() > 1 {
                                    return;
                                }
                                if sure.get_untracked() { remove(state, id) } else { sure.set(true) }
                            }>
                            <Icon name="trash" />
                            {move || sure.get().then_some("Delete forever?")}
                        </button>
                    </div>
                    <hr />
                    <button role="menuitem" data-test="menu-rename"
                        on:click=move |_| view(state, c.clone(), "Player", true)>
                        <Icon name="edit" />"Rename"
                    </button>
                    <button role="menuitem" data-test="menu-favorite" on:click=move |_| star(state, id)>
                        <Icon name="star" />
                        {if favorite { "Remove favorite" } else { "Favorite" }}
                    </button>
                    <button role="menuitem" data-test="menu-reveal" on:click=move |_| manage(state, id, "reveal", "")>
                        <Icon name="folder" />"Show in folder"
                    </button>
                    <button role="menuitem" data-test="menu-export" on:click=move |_| view(state, d.clone(), "Editor", false)>
                        <Icon name="share" />"Export as…"
                    </button>
                </div>
            }
        })}
    }
}
