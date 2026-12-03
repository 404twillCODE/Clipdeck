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
            let left = f64::from(x).min(width - 232.0).max(4.0);
            let top = f64::from(y).min(height - 360.0).max(4.0);
            let id = entry.id;
            let show = {
                let entry = entry.clone();
                move |mode: &'static str, rename: bool| {
                    close();
                    state.rename.set(rename);
                    state.show(entry.clone(), mode);
                }
            };
            let (play, trim, rename) = (show.clone(), show.clone(), show);
            let manage = move |action: &'static str, done: &'static str| {
                close();
                if matches!(action, "clipboard" | "reveal") && state.remote.get_untracked() {
                    state.toast.set("Getting the video from the other computer...".into());
                }
                spawn_local(async move {
                    let change = Change { id, action: action.into(), value: String::new() };
                    match request("manage", change).await {
                        Ok(_) => {
                            state.toast.set(done.into());
                            if action == "delete" {
                                state.changed();
                            }
                        }
                        Err(e) => state.toast.set(tidy(&e)),
                    }
                });
            };
            let delete = move |_| {
                if !sure.get_untracked() {
                    sure.set(true);
                    return;
                }
                // The player lets go of the video before it is removed.
                if state.open.with_untracked(|o| o.as_ref().is_some_and(|o| o.id == id)) {
                    state.open.set(None);
                }
                manage("delete", "Deleted.");
            };
            let favorite = move |_| {
                close();
                spawn_local(async move {
                    match request("favorite", Id { id }).await {
                        Ok(_) => state.changed(),
                        Err(e) => state.toast.set(tidy(&e)),
                    }
                });
            };
            view! {
                <div class="menu-shade" on:mousedown=move |_| close()></div>
                <div class="clip-menu" role="menu" data-test="clip-menu"
                    style:left=format!("{left}px") style:top=format!("{top}px")>
                    <span class="clip-menu-name">{stem(&entry.path)}</span>
                    <button role="menuitem" data-test="menu-play" on:click=move |_| play("Player", false)>
                        <Icon name="play" />"Play"
                    </button>
                    <button role="menuitem" data-test="menu-trim" on:click=move |_| trim("Editor", false)>
                        <Icon name="trim" />"Trim"
                    </button>
                    <button role="menuitem" data-test="menu-favorite" on:click=favorite>
                        <Icon name="star" />
                        {if entry.favorite { "Remove favorite" } else { "Favorite" }}
                    </button>
                    <hr />
                    <button role="menuitem" data-test="menu-copy"
                        on:click=move |_| manage("clipboard", "File copied.")>
                        <Icon name="copy" />"Copy file"
                    </button>
                    <button role="menuitem" data-test="menu-reveal" on:click=move |_| manage("reveal", "")>
                        <Icon name="folder" />"Show in folder"
                    </button>
                    <button role="menuitem" data-test="menu-rename" on:click=move |_| rename("Player", true)>
                        <Icon name="edit" />"Rename"
                    </button>
                    <hr />
                    <button role="menuitem" class="danger" data-test="menu-delete" on:click=delete>
                        <Icon name="trash" />
                        {move || if sure.get() { "Delete forever?" } else { "Delete" }}
                    </button>
                </div>
            }
        })}
    }
}
