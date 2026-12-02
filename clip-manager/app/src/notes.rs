//! Patch notes: every version's, and the ones to show after an update.
use super::*;
use serde_json::{json, Value};

const NOTES: &str = include_str!("../../PATCH-NOTES.md");
const SEEN: &str = "seen-version.txt";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Each `## version (date)` part of the file: the version, the date and the text, newest first.
fn versions() -> Vec<(String, String, String)> {
    let mut found: Vec<(String, String, String)> = Vec::new();
    for line in NOTES.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let (version, date) = heading.split_once(' ').unwrap_or((heading, ""));
            let date = date.trim_matches(|c| c == '(' || c == ')');
            found.push((version.to_owned(), date.to_owned(), String::new()));
        } else if let Some(last) = found.last_mut() {
            last.2.push_str(line);
            last.2.push('\n');
        }
    }
    for part in &mut found {
        part.2 = part.2.trim().to_owned();
    }
    found
}

fn listing(parts: &[(String, String, String)]) -> Value {
    parts
        .iter()
        .map(|(version, date, text)| json!({"version": version, "date": date, "text": text}))
        .collect()
}

/// Every version's notes, for Settings.
#[tauri::command]
pub fn patch_notes() -> Value {
    listing(&versions())
}

/// What is new since the version last used, or nothing. A first install has nothing to read.
fn since(seen: Option<&str>, existing_user: bool) -> Vec<(String, String, String)> {
    let all = versions();
    let Some(seen) = seen else {
        // From before this was kept: whoever already set the app up has just updated.
        return all
            .into_iter()
            .filter(|(v, ..)| existing_user && v == CURRENT)
            .collect();
    };
    let older = update::numbers(seen);
    all.into_iter()
        .filter(|(v, ..)| match (update::numbers(v), older) {
            (Some(v), Some(seen)) => v > seen && v <= update::numbers(CURRENT).unwrap_or(v),
            _ => false,
        })
        .collect()
}

/// The notes to show once after an update.
#[tauri::command]
pub fn whats_new(state: State<Session>) -> Value {
    let seen = fs::read_to_string(state.data.join(SEEN)).ok();
    let parts = since(
        seen.as_deref().map(str::trim),
        role::load(&state.data).is_some(),
    );
    if parts.is_empty() {
        // Remember the version, so a later update has something to compare with.
        if seen.as_deref().map(str::trim) != Some(CURRENT) {
            let _ = fs::write(state.data.join(SEEN), CURRENT);
        }
    }
    json!({"current": CURRENT, "versions": listing(&parts)})
}

/// The notes were read: they are not shown again.
#[tauri::command]
pub fn notes_seen(state: State<Session>) {
    let _ = fs::write(state.data.join(SEEN), CURRENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_cover_this_version_first() {
        let all = versions();
        assert_eq!(all[0].0, CURRENT, "write the notes before the release");
        assert!(all.iter().all(|(_, _, text)| !text.is_empty()));
        let numbers: Vec<_> = all.iter().map(|(v, ..)| update::numbers(v)).collect();
        assert!(numbers.iter().all(Option::is_some));
        assert!(numbers.windows(2).all(|w| w[0] > w[1]), "newest first");
        // The notes shown after an update are also what the release page says.
        let release = include_str!("../../RELEASE-NOTES.md");
        assert!(release.contains("PATCH-NOTES.md"));
    }

    #[test]
    fn only_what_is_new_is_shown() {
        let names = |parts: Vec<(String, String, String)>| -> Vec<String> {
            parts.into_iter().map(|p| p.0).collect()
        };
        assert_eq!(
            names(since(Some("1.0.1"), true))
                .first()
                .map(String::as_str),
            Some(CURRENT)
        );
        assert_eq!(
            names(since(Some("1.0.1"), true)).last().map(String::as_str),
            Some("1.0.2")
        );
        assert!(since(Some(CURRENT), true).is_empty());
        assert!(since(Some("9.0.0"), true).is_empty());
        assert!(since(None, false).is_empty());
        assert_eq!(names(since(None, true)), [CURRENT]);
    }
}
