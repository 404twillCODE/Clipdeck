//! Settings shared by the setup assistant, Settings and Activity.
use super::*;
use crate::gallery::Entry;
use crate::util::{call, request, tidy};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize)]
struct Folders {
    source: String,
    library: String,
    options: String,
}

/// Ready-made categories: name, suggested folder key, filename words, takes tall videos.
pub const PRESETS: [(&str, &str, &str, bool); 3] = [
    ("Horizontal clips", "horizontal", "replay", false),
    ("Vertical clips", "vertical", "backtrack, vertical", true),
    ("Recordings", "recordings", "", false),
];

pub fn preset_rule(name: &str, keywords: &str, tall: bool, destination: &str) -> Value {
    json!({"name": name, "keywords": keywords, "tall": tall, "destination": destination, "enabled": true})
}

const DEFAULT_OPTIONS: &str = r#"{"recursive":false,"classify":true,"game_folders":false,"move_files":true,"full_hash":false,"template":"{n:3}","clip_seconds":180,"vault":"","rules":[]}"#;

#[derive(Clone, Copy)]
pub struct State {
    pub screen: RwSignal<&'static str>,
    pub source: RwSignal<String>,
    pub library: RwSignal<String>,
    pub options: RwSignal<String>,
    pub message: RwSignal<String>,
    pub health: RwSignal<Vec<String>>,
    pub setup_step: RwSignal<usize>,
    /// True on a computer that watches another one's library.
    pub remote: RwSignal<bool>,
    /// The library computer's system, as it said: "windows", "mac" or "linux".
    pub library_os: RwSignal<String>,
    pub reviewed: RwSignal<String>,
    pub planned_for: RwSignal<String>,
    pub obs_host: RwSignal<String>,
    pub obs_password: RwSignal<String>,
    pub cleanup_days: RwSignal<String>,
    /// The clip in the viewer, which may be opened from any screen.
    pub open: RwSignal<Option<Entry>>,
    pub mode: RwSignal<&'static str>,
    pub toast: RwSignal<String>,
    /// Goes up whenever the library changes, so open screens reload.
    pub revision: RwSignal<u32>,
    /// Which library tab is showing.
    pub tab: RwSignal<String>,
    pub searching: RwSignal<bool>,
    /// Clips marked for deletion during Review, waiting for one confirmation.
    pub marked: RwSignal<Vec<i64>>,
    /// The clips around the open one, for the back and next arrows.
    pub queue: RwSignal<Vec<Entry>>,
    /// A game chosen on Home, for the library to show.
    pub wanted_game: RwSignal<String>,
    /// A newer version that can be installed.
    pub update: RwSignal<Option<String>>,
    /// True until the first screen has something to draw.
    pub opening: RwSignal<bool>,
    /// The right-click menu on a clip, while it is open.
    pub menu: RwSignal<crate::menu::Open>,
    /// Set when the viewer should open ready to rename.
    pub rename: RwSignal<bool>,
}

impl State {
    pub fn new() -> Self {
        Self {
            screen: RwSignal::new("Home"),
            source: RwSignal::new(String::new()),
            library: RwSignal::new(String::new()),
            options: RwSignal::new(DEFAULT_OPTIONS.to_owned()),
            message: RwSignal::new(String::new()),
            health: RwSignal::new(Vec::new()),
            setup_step: RwSignal::new(0),
            remote: RwSignal::new(false),
            library_os: RwSignal::new(String::new()),
            reviewed: RwSignal::new(String::new()),
            planned_for: RwSignal::new(String::new()),
            obs_host: RwSignal::new(String::from("127.0.0.1")),
            obs_password: RwSignal::new(String::new()),
            cleanup_days: RwSignal::new(String::from("30")),
            open: RwSignal::new(None),
            mode: RwSignal::new("Player"),
            toast: RwSignal::new(String::new()),
            revision: RwSignal::new(0),
            tab: RwSignal::new(String::from("All")),
            searching: RwSignal::new(false),
            marked: RwSignal::new(Vec::new()),
            queue: RwSignal::new(Vec::new()),
            wanted_game: RwSignal::new(String::new()),
            update: RwSignal::new(None),
            opening: RwSignal::new(true),
            menu: RwSignal::new(None),
            rename: RwSignal::new(false),
        }
    }

    /// Whether the folders being edited are on a Mac or Linux computer.
    pub fn folders_unix(self) -> bool {
        if self.remote.get_untracked() {
            self.library_os.with_untracked(|os| os != "windows")
        } else {
            crate::util::unix()
        }
    }

    /// Fills the form with what the library computer has now.
    pub fn take_settings(self, value: &Value) {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        self.library_os.set(text("os"));
        self.source.set(text("source"));
        self.library.set(text("library"));
        self.planned_for.set(text("library"));
        self.options.set(if value["options"].is_object() {
            serde_json::to_string_pretty(&value["options"]).unwrap_or_default()
        } else {
            DEFAULT_OPTIONS.to_owned()
        });
        self.reviewed.set(String::new());
    }

    /// Opens a clip in the viewer.
    pub fn show(self, entry: Entry, mode: &'static str) {
        self.searching.set(false);
        self.mode.set(mode);
        self.open.set(Some(entry));
    }

    /// Reloads the screens, and keeps the open clip's details current.
    pub fn changed(self) {
        crate::gallery::files_changed();
        self.revision.update(|n| *n += 1);
        let Some(open) = self.open.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let found = request("browse", json!({"view": "All", "query": ""}))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Vec<Entry>>(v).map_err(|e| e.to_string())
                });
            let Ok(found) = found else {
                return;
            };
            let latest = found.into_iter().find(|e| e.id == open.id);
            let still = self.open.get_untracked().is_some_and(|c| c.id == open.id);
            if let Some(latest) = latest.filter(|l| still && *l != open) {
                self.open.set(Some(latest));
            }
        });
    }

    pub fn say(self, result: Result<JsValue, String>) {
        let text = match result {
            Ok(v) => v.as_string().unwrap_or_default(),
            Err(e) => e,
        };
        self.message.set(tidy(&text));
    }

    pub fn update_health(self) {
        spawn_local(async move {
            if let Ok(v) = call("health").await {
                if let Ok(parts) = serde_wasm_bindgen::from_value(v) {
                    self.health.set(parts);
                }
            }
        })
    }

    /// Runs a command that may use the folders currently in the form.
    pub fn run(self, cmd: &'static str) {
        let asked = self.snapshot_untracked();
        let args = Folders {
            source: self.source.get_untracked(),
            library: self.library.get_untracked(),
            options: self.options.get_untracked(),
        };
        spawn_local(async move {
            let result = request(cmd, args).await;
            self.update_health();
            if cmd == "preview" {
                self.reviewed
                    .set(if result.is_ok() { asked } else { String::new() });
            }
            let started = cmd == "start" && result.is_ok();
            // A watching computer stays on Settings, where the answer is shown.
            if started && !self.remote.get_untracked() {
                self.screen.set("Home");
            }
            self.say(result);
            if started {
                // Show the videos that were already sorted before this app.
                if call("index_library").await.is_ok() {
                    if let Ok(event) = web_sys::Event::new("librarychange") {
                        let _ = window().dispatch_event(&event);
                    }
                }
            }
        });
    }

    fn snapshot_untracked(self) -> String {
        format!(
            "{}|{}|{}",
            self.source.get_untracked(),
            self.library.get_untracked(),
            self.options.get_untracked()
        )
    }

    fn snapshot(self) -> String {
        format!(
            "{}|{}|{}",
            self.source.get(),
            self.library.get(),
            self.options.get()
        )
    }

    /// True once the preview on screen matches the settings that would be applied.
    pub fn reviewed_current(self) -> bool {
        let now = self.snapshot();
        self.reviewed.with(|seen| *seen == now)
    }

    /// Suggests folders for the starting categories, and follows a change of main folder.
    /// Categories the user added or removed are left as they chose.
    pub fn plan_folders(self) {
        let library = self.library.get_untracked().trim().to_owned();
        let before = self.planned_for.get_untracked();
        if library.is_empty() || library.eq_ignore_ascii_case(&before) {
            return;
        }
        spawn_local(async move {
            let found = request("suggest_folders", json!({ "library": library }))
                .await
                .and_then(|v| {
                    serde_wasm_bindgen::from_value::<Value>(v).map_err(|e| e.to_string())
                });
            let found = match found {
                Ok(found) => found,
                Err(e) => return self.message.set(e),
            };
            let Ok(mut options) = serde_json::from_str::<Value>(&self.options.get_untracked())
            else {
                return;
            };
            let mut rules = options["rules"].as_array().cloned().unwrap_or_default();
            let suggested = |key: &str| found[key].as_str().unwrap_or_default().to_owned();
            if rules.is_empty() && before.is_empty() {
                rules = PRESETS
                    .iter()
                    .map(|(name, key, words, tall)| {
                        preset_rule(name, words, *tall, &suggested(key))
                    })
                    .collect();
            } else if !before.is_empty() {
                // Move folders that were inside the old main folder to the new one.
                // A Mac folder uses '/', a Windows one '\\'.
                let sep = if before.contains('\\') { '\\' } else { '/' };
                let old = format!("{}{sep}", before.trim_end_matches(sep)).to_lowercase();
                for rule in &mut rules {
                    let inside = rule["destination"]
                        .as_str()
                        .is_some_and(|d| d.to_lowercase().starts_with(&old));
                    if !inside {
                        continue;
                    }
                    let preset = PRESETS.iter().find(|p| rule["name"].as_str() == Some(p.0));
                    rule["destination"] = json!(preset.map_or(String::new(), |p| suggested(p.1)));
                }
            }
            options["rules"] = Value::Array(rules);
            if options["vault"].as_str().unwrap_or_default().is_empty() {
                if let Some(vault) = found["vault"].as_str() {
                    options["vault"] = json!(vault);
                }
            }
            self.planned_for.set(library);
            self.options
                .set(serde_json::to_string_pretty(&options).unwrap_or_default());
        });
    }

    pub fn send<T: Serialize + 'static>(self, cmd: &'static str, args: T) {
        spawn_local(async move {
            let result = request(cmd, args).await;
            self.update_health();
            self.say(result);
        });
    }

    /// Finds out what this computer does, then fills the first screen.
    pub fn start(self) {
        self.update_health();
        // Nothing may keep the opening screen up for long.
        set_timeout(
            move || {
                self.opening.try_set(false);
            },
            std::time::Duration::from_secs(4),
        );
        spawn_local(async move {
            let mode = call("app_mode").await.ok().and_then(|m| m.as_string());
            match mode.as_deref() {
                Some("new") => {
                    self.opening.set(false);
                    self.screen.set("Welcome");
                }
                other => {
                    self.remote.set(other == Some("remote"));
                    self.load(false);
                }
            }
        });
    }

    pub fn load(self, legacy: bool) {
        spawn_local(async move {
            let result = request("configuration", serde_json::json!({ "legacy": legacy })).await;
            let value = match result.and_then(|v| {
                serde_wasm_bindgen::from_value::<serde_json::Value>(v).map_err(|e| e.to_string())
            }) {
                Ok(v) => v,
                Err(e) => return self.message.set(e),
            };
            if !legacy && value["library"].as_str().unwrap_or_default().is_empty() {
                self.opening.set(false);
                self.screen.set("Setup");
            }
            if let Some(s) = value["source"].as_str() {
                self.source.set(s.into());
            }
            if let Some(s) = value["library"].as_str() {
                self.library.set(s.into());
                // Saved folders are the user's choice; only a new main folder moves them.
                self.planned_for
                    .set(if legacy { String::new() } else { s.into() });
            }
            if value["options"].is_object() {
                self.options
                    .set(serde_json::to_string_pretty(&value["options"]).unwrap_or_default());
            }
            if legacy {
                self.plan_folders();
                self.message
                    .set("Old settings imported. Review them below.".into());
            }
        });
    }

    pub fn add_source(self, path: &str) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.source.update(|s| {
            if !s.lines().any(|line| line.eq_ignore_ascii_case(path)) {
                if !s.is_empty() {
                    s.push('\n');
                }
                s.push_str(path);
            }
        });
    }

    pub fn pick(self, apply: impl FnOnce(String) + 'static) {
        spawn_local(async move {
            if let Ok(v) = call("pick_folder").await {
                if let Some(path) = v.as_string() {
                    apply(path);
                }
            }
        });
    }

    pub fn find_capture_folders(self) {
        spawn_local(async move {
            let found = call("capture_folders").await.and_then(|v| {
                serde_wasm_bindgen::from_value::<Vec<String>>(v).map_err(|e| e.to_string())
            });
            match found {
                Ok(paths) if paths.is_empty() => self
                    .message
                    .set("No standard capture folders found. Choose Add folder.".into()),
                Ok(paths) => paths.iter().for_each(|p| self.add_source(p)),
                Err(e) => self.message.set(e),
            }
        })
    }
}
