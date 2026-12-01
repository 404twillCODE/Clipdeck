//! Games the person pointed out, or renamed, or said are not games. Saved on this computer and
//! remembered the next time the program is open.
use super::*;
use clip_core::games::{self, Choices};
use serde_json::{json, Value};

const FILE: &str = "game-programs.json";

pub fn load(data: &Path) -> Choices {
    fs::read(data.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Written aside and moved into place, so a crash cannot leave half a list.
fn save(data: &Path, choices: &Choices) -> Result<()> {
    let mut stage = tempfile::NamedTempFile::new_in(data)?;
    std::io::Write::write_all(&mut stage, &serde_json::to_vec_pretty(choices)?)?;
    stage.as_file().sync_all()?;
    stage.persist(data.join(FILE))?;
    Ok(())
}

/// Changes the list, saves it and hands it to the game tracker.
fn change(data: &Path, edit: impl FnOnce(&mut Choices)) -> Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut choices = load(data);
    edit(&mut choices);
    save(data, &choices)?;
    games::set_choices(choices);
    Ok(())
}

/// Makes `name` the game's name for this program from now on, and counts it as a game.
fn name(data: &Path, key: &str, name: &str) -> Result<String> {
    let name = games::tidy_name(name);
    ensure!(!name.is_empty(), "Enter the game's name");
    ensure!(!key.is_empty(), "No program to name");
    change(data, |c| {
        c.not_games.remove(key);
        c.games.insert(key.to_owned(), name.clone());
    })?;
    Ok(name)
}

/// Counts a program with a window as the game, from now on.
pub fn pick(data: &Path, program: &games::Program) -> Result<String> {
    let key = games::key_of(&program.exe);
    let chosen = name(data, &key, &games::name_for(&program.exe))?;
    games::hold(program.process, program.exe.clone(), chosen.clone());
    Ok(chosen)
}

/// The game now, and whether the person chose it.
#[tauri::command]
pub fn game_now() -> Value {
    match games::current_program() {
        Some((key, name, _)) => {
            json!({"name": name, "picked": games::choices().games.contains_key(&key)})
        }
        None => json!({"name": "", "picked": false}),
    }
}

/// Names the game now, and remembers it for the program.
#[tauri::command]
pub fn name_game(state: State<Session>, new_name: String) -> Result<String, String> {
    let (key, ..) = games::current_program()
        .ok_or("No game is detected. Choose it from the Clipdeck icon by the clock first.")?;
    name(&state.data, &key, new_name.trim()).map_err(|e| e.to_string())
}

/// The program counted as the game is not one, and never will be.
#[tauri::command]
pub fn not_a_game(state: State<Session>) -> Result<String, String> {
    let (key, name, _) = games::current_program().ok_or("No game is detected")?;
    change(&state.data, |c| {
        c.games.remove(&key);
        c.not_games.insert(key.clone());
    })
    .map_err(|e| e.to_string())?;
    Ok(format!("{name} is not counted as a game now."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_for_next_time() -> Result<()> {
        let temp = tempfile::tempdir()?;
        assert_eq!(load(temp.path()), Choices::default());
        assert_eq!(name(temp.path(), "vera", " GTA: V ")?, "GTA V");
        let saved = load(temp.path());
        assert_eq!(saved.games.get("vera").map(String::as_str), Some("GTA V"));
        // Saying it is not a game, then naming it again, puts it back.
        change(temp.path(), |c| {
            c.games.remove("vera");
            c.not_games.insert("vera".into());
        })?;
        assert!(load(temp.path()).not_games.contains("vera"));
        name(temp.path(), "vera", "Grand Theft Auto V")?;
        let again = load(temp.path());
        assert!(again.not_games.is_empty() && again.games.len() == 1);
        assert!(name(temp.path(), "vera", "  ").is_err());
        Ok(())
    }
}
