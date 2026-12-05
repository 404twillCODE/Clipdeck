//! The settings of the computer that keeps the clips, changed from a computer it trusts.
//! It can be switched off there, and some switches can only ever be flipped there.
use super::*;
use clip_core::profile::Profile;
use serde_json::{json, Value};
use tauri::async_runtime::block_on;

/// The switch, on the library computer, that allows any of this.
pub const ALLOW: &str = "remote_settings";
/// The only switches another computer may flip. Who may delete, and who may change settings,
/// are decided on the library computer alone.
const SWITCHES: [&str; 1] = ["notify"];

/// What another computer has reviewed but not applied. Kept apart from this computer's own,
/// which decides what the library is: looking must change nothing.
static REVIEWED: Mutex<Option<Profile>> = Mutex::new(None);

const OFF: &str = "Changing settings from other computers is turned off there";

fn system() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

/// What the other computer needs to show the settings. Only these are ever sent.
pub fn read(data: &Path) -> Value {
    let editable = preferences::enabled(data, ALLOW);
    // Switched off, the folders are not sent either.
    let saved = if editable {
        clip_core::settings::load(data)
    } else {
        Value::Null
    };
    json!({
        "os": system(),
        "editable": editable,
        "source": saved["source"],
        "library": saved["library"],
        "options": saved["options"],
        "notify": preferences::enabled(data, "notify"),
        "remote_delete": preferences::enabled(data, "remote_delete"),
    })
}

fn network(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//")
}

/// The folders a request names.
fn folders(args: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    found.extend(text(&args["source"]).lines().map(str::to_owned));
    found.push(text(&args["library"]));
    let options: Value = serde_json::from_str(&text(&args["options"])).unwrap_or_default();
    found.push(text(&options["vault"]));
    for rule in options["rules"].as_array().into_iter().flatten() {
        found.push(text(&rule["destination"]));
    }
    found.iter().map(|f| f.trim().to_owned()).collect()
}

/// Opening a network path signs this computer in to whoever is named, so another computer may
/// only send ones that were already set up here.
fn new_network_folder(data: &Path, args: &Value) -> bool {
    let saved = clip_core::settings::load(data);
    let mut here = saved.clone();
    here["options"] = saved["options"].to_string().into();
    let known = folders(&here);
    folders(args)
        .iter()
        .any(|folder| network(folder) && !known.contains(folder))
}

/// Why `command` may not be run from another computer, if it may not.
fn refusal(data: &Path, command: &str, args: &Value) -> Option<&'static str> {
    if !preferences::enabled(data, ALLOW) {
        return Some(OFF);
    }
    if new_network_folder(data, args) {
        return Some("Add network folders on the computer that keeps your clips");
    }
    if command == "set_setting" && !SWITCHES.contains(&args["key"].as_str().unwrap_or_default()) {
        return Some("That can only be changed on the computer that keeps your clips");
    }
    // Cleaning up removes files, so it follows the same switch as deleting.
    if command == "retention"
        && args["apply"] != json!(false)
        && !preferences::enabled(data, "remote_delete")
    {
        return Some("Deleting from other computers is turned off there, so cleanup is too");
    }
    None
}

/// Runs one of the commands that look at or change this computer's setup.
pub fn run(app: &tauri::AppHandle, command: &str, args: &Value) -> Result<Value, String> {
    let state = || app.state::<Session>();
    let text = |key: &str| args[key].as_str().unwrap_or_default().to_owned();
    if let Some(why) = refusal(&state().data, command, args) {
        return Err(why.into());
    }
    let said = |message: String| Ok(Value::from(message));
    match command {
        "suggest_folders" => watch::suggest_folders(text("library")),
        "capture_folders" => Ok(json!(desktop::capture_folders())),
        "test_filename" => said(watch::test_filename(text("options"), text("name"))?),
        "preview" => {
            let (profile, plan) = block_on(watch::plan(
                app.clone(),
                text("source"),
                text("library"),
                text("options"),
            ))?;
            *REVIEWED.lock().unwrap() = Some(profile);
            said(plan)
        }
        "start" => {
            let profile = Profile::parse(&text("source"), &text("library"), &text("options"))
                .map_err(|e| e.to_string())?;
            if REVIEWED.lock().unwrap().as_ref() != Some(&profile) {
                return Err("Preview these settings first".into());
            }
            *state().preview.lock().unwrap() = Some(profile);
            let message = watch::start(
                app.clone(),
                text("source"),
                text("library"),
                text("options"),
                state(),
            )?;
            note(app, "Another computer changed how videos are sorted.");
            // Only this changes the form, so only this makes an open one read it again.
            desktop::tell_screens(app, "settingschange");
            said(message)
        }
        "stop" => {
            let message = crate::stop(app.clone(), state());
            note(app, "Another computer paused sorting.");
            said(message)
        }
        "set_setting" => {
            let value = args["value"].as_bool().ok_or("Missing value")?;
            preferences::set_preference(state(), text("key"), value)?;
            note(app, "Another computer changed a setting.");
            desktop::tell_screens(app, "preferencechange");
            Ok(Value::Null)
        }
        "connect_obs" => said(block_on(obs::connect_obs(
            app.clone(),
            text("host"),
            text("password"),
        ))?),
        "retention" => {
            let days = args["days"].as_u64().unwrap_or_default();
            let days = u32::try_from(days).map_err(|_| "Too many days")?;
            // Anything but a plain "no" counts as applying, as in the check above.
            let apply = args["apply"] != json!(false);
            said(retention::retention(state(), days, apply)?)
        }
        _ => Err(share::UNSUPPORTED.into()),
    }
}

fn note(app: &tauri::AppHandle, text: &str) {
    desktop::record(&app.state::<Session>().data, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(preferences: Value) -> tempfile::TempDir {
        let data = tempfile::tempdir().unwrap();
        clip_core::settings::save(data.path(), &json!({ "preferences": preferences })).unwrap();
        data
    }

    #[test]
    fn who_may_delete_or_change_settings_is_decided_there() {
        let data = with(json!({}));
        for key in ["remote_delete", ALLOW, "", "anything"] {
            let args = json!({"key": key, "value": true});
            assert!(
                refusal(data.path(), "set_setting", &args).is_some(),
                "{key}"
            );
        }
        let args = json!({"key": "notify", "value": false});
        assert_eq!(refusal(data.path(), "set_setting", &args), None);
    }

    #[test]
    fn switching_it_off_stops_every_command() {
        let data = with(json!({ ALLOW: false }));
        for command in [
            "preview",
            "start",
            "stop",
            "set_setting",
            "retention",
            "connect_obs",
        ] {
            assert_eq!(refusal(data.path(), command, &json!({})), Some(OFF));
        }
        clip_core::settings::save(
            data.path(),
            &json!({"library": "x", "preferences": { ALLOW: false }}),
        )
        .unwrap();
        assert_eq!(read(data.path())["editable"], false);
        assert!(read(data.path())["library"].is_null());
    }

    #[test]
    fn cleanup_follows_the_delete_switch() {
        let data = with(json!({ "remote_delete": false }));
        let refused = |args: Value| refusal(data.path(), "retention", &args).is_some();
        assert!(refused(json!({"apply": true, "days": 30})));
        assert!(refused(json!({"days": 30})), "a missing flag is not a no");
        assert!(!refused(json!({"apply": false, "days": 30})));
    }

    #[test]
    fn a_new_network_folder_is_not_taken_from_another_computer() {
        let data = tempfile::tempdir().unwrap();
        let nas = r"\\nas\clips";
        clip_core::settings::save(data.path(), &json!({"library": nas})).unwrap();
        let refused = |args: Value| refusal(data.path(), "preview", &args).is_some();
        assert!(!refused(json!({"library": nas})));
        for args in [
            json!({"library": r"\\other\x"}),
            json!({"source": "C:\\a\n//other/x"}),
            json!({"options": json!({"vault": r"\\other\x"}).to_string()}),
            json!({"options": json!({"rules": [{"destination": r"\\?\UNC\other\x"}]}).to_string()}),
        ] {
            assert!(refused(args.clone()), "{args}");
        }
    }

    #[test]
    fn only_the_settings_themselves_are_sent() {
        let data = tempfile::tempdir().unwrap();
        clip_core::settings::save(data.path(), &json!({"source": "a", "secret": "b"})).unwrap();
        let sent = read(data.path());
        assert_eq!(sent["source"], "a");
        assert!(sent.get("secret").is_none());
    }
}
