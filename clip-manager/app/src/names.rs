//! The user's own names for games. Renaming one fixes its clips now and everything sorted
//! under the old name later.
use super::*;
use std::collections::BTreeMap;

/// Detected name, in lowercase, to the name the user wants.
pub type Aliases = BTreeMap<String, String>;

const FILE: &str = "game-names.json";

pub fn load(data: &Path) -> Aliases {
    fs::read(data.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn resolve(aliases: &Aliases, detected: &str) -> String {
    aliases
        .get(&detected.to_lowercase())
        .cloned()
        .unwrap_or_else(|| detected.to_owned())
}

/// Records the new name, carrying along anything already renamed to the old one.
fn learn(aliases: &mut Aliases, from: &str, to: &str) {
    for name in aliases.values_mut() {
        if name.eq_ignore_ascii_case(from) {
            *name = to.to_owned();
        }
    }
    if from == to {
        aliases.remove(&from.to_lowercase());
    } else {
        aliases.insert(from.to_lowercase(), to.to_owned());
    }
}

fn apply(data: &Path, from: &str, to: &str) -> Result<usize> {
    let to = clip_core::games::tidy_name(to);
    ensure!(!from.is_empty() && !to.is_empty(), "Enter the game's name");
    let changed = clip_core::open_db(&data.join("library.sqlite"))?.execute(
        "UPDATE details SET game=?2 WHERE game=?1 COLLATE NOCASE",
        [from, to.as_str()],
    )?;
    // "Unknown game" is not a program, so there is nothing to remember about it.
    if !from.eq_ignore_ascii_case("Unknown game") {
        let mut aliases = load(data);
        learn(&mut aliases, from, &to);
        // Written aside and moved into place, so a crash cannot leave half a list.
        let mut stage = tempfile::NamedTempFile::new_in(data)?;
        std::io::Write::write_all(&mut stage, &serde_json::to_vec_pretty(&aliases)?)?;
        stage.as_file().sync_all()?;
        stage.persist(data.join(FILE))?;
    }
    Ok(changed)
}

#[tauri::command]
pub fn rename_game(state: State<Session>, from: String, to: String) -> Result<String, String> {
    apply(&state.data, from.trim(), to.trim())
        .map(|clips| format!("Renamed on {clips} clips."))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_name_sticks_and_follows_later_changes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = clip_core::open_db(&temp.path().join("library.sqlite"))?;
        db.execute("INSERT INTO details VALUES (1,'','Vera',3)", [])?;
        assert_eq!(apply(temp.path(), "Vera", "GTA V")?, 1);
        assert_eq!(resolve(&load(temp.path()), "VERA"), "GTA V");
        apply(temp.path(), "GTA V", "Grand Theft Auto V")?;
        assert_eq!(resolve(&load(temp.path()), "vera"), "Grand Theft Auto V");
        let now: String = db.query_row("SELECT game FROM details", [], |r| r.get(0))?;
        assert_eq!(now, "Grand Theft Auto V");
        assert!(apply(temp.path(), "x", "  ").is_err());
        Ok(())
    }
}
