use leptos::prelude::*;

/// One stroke icon set, drawn on a 24px grid.
#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    let path = match name {
        "home" => "M4 11l8-7 8 7v9h-5v-6H9v6H4z",
        "review" => "M4 13l3-8h10l3 8v6H4z M4 13h5l2 3h2l2-3h5",
        "trim" => "M6 4a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z M6 15a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z M8 8l12 10 M8 16L20 6",
        "info" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z M12 11v6 M12 7.5v.5",
        "all" => "M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z M14 14h6v6h-6z",
        "new" => "M4 13l2.5-8h11L20 13v6H4z M4 13h5l1.5 2.5h3L15 13h5",
        "clips" => "M4 5h16v14H4z M10 9l5 3-5 3z",
        "recordings" => "M3 7h12v10H3z M15 10.5l6-3v9l-6-3",
        "vault" => "M4 4h16v4H4z M6 8v12h12V8 M10 12h4",
        "star" => "M12 3.5l2.6 5.3 5.9.9-4.2 4.1 1 5.8-5.3-2.8-5.3 2.8 1-5.8-4.2-4.1 5.9-.9z",
        "game" => "M7 8h10a4 4 0 0 1 4 4.5L20 17a2 2 0 0 1-3.4 1L14 15.5h-4L7.4 18A2 2 0 0 1 4 17l-1-4.5A4 4 0 0 1 7 8z M8 10.5v3 M6.5 12h3",
        "edit" => "M4 16.5V20h3.5L19 8.5 15.5 5z M13.5 7l3.5 3.5",
        "activity" => "M3 12h4l3-7 4 14 3-7h4",
        "settings" => "M4 7h10 M18 7h2 M4 17h4 M12 17h8 M16 4.5v5 M10 14.5v5",
        "search" => "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14z M16 16l4.5 4.5",
        "refresh" => "M20 11a8 8 0 1 0-2 6.5 M20 4v7h-7",
        "close" => "M6 6l12 12 M18 6L6 18",
        "play" => "M8 5l11 7-11 7z",
        "pause" => "M8 5v14 M16 5v14",
        "back" => "M17 6l-8 6 8 6z M6 6v12",
        "forward" => "M7 6l8 6-8 6z M18 6v12",
        "volume" => "M4 9h4l5-4v14l-5-4H4z M16.5 9a4 4 0 0 1 0 6",
        "muted" => "M4 9h4l5-4v14l-5-4H4z M16 10l5 4 M21 10l-5 4",
        "full" => "M4 9V4h5 M15 4h5v5 M20 15v5h-5 M9 20H4v-5",
        "copy" => "M9 9h11v11H9z M5 15H4V4h11v1",
        "folder" => "M3 6h6l2 2h10v11H3z",
        "trash" => "M4 7h16 M9 7V4h6v3 M6.5 7l1 13h9l1-13",
        "plus" => "M12 5v14 M5 12h14",
        "up" => "M12 19V5 M6 11l6-6 6 6",
        "down" => "M12 5v14 M6 13l6 6 6-6",
        "check" => "M5 12.5l4.5 4.5L19 7.5",
        "left" => "M15 5l-7 7 7 7",
        "right" => "M9 5l7 7-7 7",
        "arrow-back" => "M20 12H5 M11 6l-6 6 6 6",
        "share" => "M12 15V4 M7.5 8.5L12 4l4.5 4.5 M5 13v7h14v-7",
        "more" => "M5 12h.01 M12 12h.01 M19 12h.01",
        "back5" => "M11 6L5 12l6 6 M18 6l-6 6 6 6",
        "forward5" => "M13 6l6 6-6 6 M6 6l6 6-6 6",
        "previous" => "M18 6l-9 6 9 6z M6 6v12",
        "next" => "M6 6l9 6-9 6z M18 6v12",
        "loop" => "M17 3l3 3-3 3 M4 11V9a3 3 0 0 1 3-3h13 M7 21l-3-3 3-3 M20 13v2a3 3 0 0 1-3 3H4",
        "tracks" => "M4 7h9 M17 7h3 M4 17h3 M11 17h9 M15 5v4 M9 15v4",
        "minimize" => "M6 12h12",
        "maximize" => "M6 6h12v12H6z",
        _ => "M4 12h16",
    };
    view! {
        <svg class="icon" aria-hidden="true" viewBox="0 0 24 24">
            <path d=path />
        </svg>
    }
}
