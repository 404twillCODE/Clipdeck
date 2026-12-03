//! Display helpers. Windows paths are cleaned before they reach the screen.
use super::invoke;
use serde::Serialize;
use wasm_bindgen::JsValue;

pub async fn request<T: Serialize>(cmd: &str, args: T) -> Result<JsValue, String> {
    invoke(
        cmd,
        serde_wasm_bindgen::to_value(&args).map_err(|e| e.to_string())?,
    )
    .await
    .map_err(error_text)
}

pub async fn call(cmd: &str) -> Result<JsValue, String> {
    invoke(cmd, js_sys::Object::new().into())
        .await
        .map_err(error_text)
}

fn error_text(e: JsValue) -> String {
    e.as_string().unwrap_or_else(|| format!("{e:?}"))
}

/// Removes the extended-length prefix that canonical Windows paths carry.
pub fn tidy(text: &str) -> String {
    text.replace(r"\\?\UNC\", r"\\").replace(r"\\?\", "")
}

/// Running on a Mac. The screens are the same; a few words follow the Mac's names.
pub fn mac() -> bool {
    thread_local! {
        static MAC: bool = web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .is_some_and(|agent| agent.contains("Mac OS X"));
    }
    MAC.with(|mac| *mac)
}

/// Running on Linux, where the screens are the same and a few words follow the system's.
pub fn linux() -> bool {
    thread_local! {
        static LINUX: bool = web_sys::window()
            .and_then(|w| w.navigator().user_agent().ok())
            .is_some_and(|agent| agent.contains("Linux") && !agent.contains("Android"));
    }
    LINUX.with(|linux| *linux)
}

/// A Mac or a Linux computer: folders use `/`, and there is a Trash and "start at login".
pub fn unix() -> bool {
    mac() || linux()
}

/// The folder a file is in, whichever kind of computer the path came from.
pub fn folder_of(path: &str) -> String {
    path.rsplit_once(['\\', '/'])
        .map_or(path.to_owned(), |(dir, _)| dir.to_owned())
}

pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

pub fn stem(path: &str) -> String {
    let name = file_name(path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => name,
    }
}

pub fn duration(seconds: i64) -> String {
    if seconds <= 0 {
        String::new()
    } else if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

pub fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).floor() as u64;
    let (seconds, tenth) = (tenths / 10, tenths % 10);
    if seconds >= 3600 {
        let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        format!("{h}:{m:02}:{s:02}.{tenth}")
    } else {
        format!("{}:{:02}.{tenth}", seconds / 60, seconds % 60)
    }
}

/// Turns `2026-11-27` into `27 November 2026`, leaving other labels alone.
pub fn day_label(day: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let parts: Vec<_> = day.split('-').collect();
    if let [year, month, date] = parts.as_slice() {
        if let (Ok(month), Ok(date)) = (month.parse::<usize>(), date.parse::<u32>()) {
            if (1..=12).contains(&month) && year.len() == 4 {
                return format!("{date} {} {year}", MONTHS[month - 1]);
            }
        }
    }
    if day.is_empty() {
        "Undated".to_owned()
    } else {
        day.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_dates_are_readable() {
        assert_eq!(tidy(r"\\?\D:\Library\001.mp4"), r"D:\Library\001.mp4");
        assert_eq!(stem(r"D:\a\Last Light.mp4"), "Last Light");
        assert_eq!(day_label("2026-11-07"), "7 November 2026");
        assert_eq!(day_label("Summit Rally"), "Summit Rally");
        assert_eq!(duration(3723), "1:02:03");
        assert_eq!(clock(61.25), "1:01.2");
        assert_eq!(clock(3599.9), "59:59.9");
        assert_eq!(clock(5200.2), "1:26:40.2");
    }
}
